// Touchscreens, the console's keyboard, and systemd's password requests.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/kd.h>
#include <linux/vt.h>
#include <poll.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <sys/reboot.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#define DEVICES 8
#define SLOTS 16

struct touch {
    int fd, number, slot;
    bool many;  // Knows several fingers.
    struct input_absinfo x, y;
    struct finger { int x, y; bool on, was, moved; } fingers[SLOTS];
};

static struct touch touches[DEVICES];
static int touch_count;
static int watch = -1, terminal = -1, before;
static volatile sig_atomic_t stopped;

static bool has(const uint8_t *bits, int bit) { return bits[bit / 8] >> bit % 8 & 1; }

// Opens the touchscreens that weren't yet.
void blood_unlock_touch_look(void) {
    for (int n = 0; n < 64 && touch_count < DEVICES; n++) {
        bool open_already = false;
        for (int i = 0; i < touch_count; i++) open_already |= touches[i].number == n;
        char path[32];
        snprintf(path, sizeof path, "/dev/input/event%d", n);
        int fd = open_already ? -1 : open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
        if (fd < 0) continue;
        uint8_t props[INPUT_PROP_MAX / 8 + 1] = {0}, axes[ABS_MAX / 8 + 1] = {0};
        struct touch t = {.fd = fd, .number = n};
        // A touchpad isn't direct: its touches aren't places on the screen.
        bool ok = ioctl(fd, EVIOCGPROP(sizeof props), props) >= 0 && has(props, INPUT_PROP_DIRECT) &&
                  ioctl(fd, EVIOCGBIT(EV_ABS, sizeof axes), axes) >= 0;
        t.many = ok && has(axes, ABS_MT_SLOT) && has(axes, ABS_MT_POSITION_X);
        ok = ok && ioctl(fd, EVIOCGABS(t.many ? ABS_MT_POSITION_X : ABS_X), &t.x) >= 0 &&
             ioctl(fd, EVIOCGABS(t.many ? ABS_MT_POSITION_Y : ABS_Y), &t.y) >= 0 &&
             t.x.maximum > t.x.minimum && t.y.maximum > t.y.minimum;
        if (ok) touches[touch_count++] = t;
        else close(fd);
    }
}

static void touch_event(struct touch *t, const struct input_event *e) {
    struct finger *f = &t->fingers[t->slot];
    if (e->type == EV_KEY && e->code == BTN_TOUCH && !t->many) f->on = e->value;
    if (e->type != EV_ABS) return;
    if (t->many && e->code == ABS_MT_SLOT && e->value >= 0 && e->value < SLOTS) t->slot = e->value;
    if (t->many && e->code == ABS_MT_TRACKING_ID) f->on = e->value >= 0;
    if (e->code == (t->many ? ABS_MT_POSITION_X : ABS_X)) f->x = e->value, f->moved = true;
    if (e->code == (t->many ? ABS_MT_POSITION_Y : ABS_Y)) f->y = e->value, f->moved = true;
}

// Fills `out` with fingers that did something: 0 for down, 1 for moved or 2 for up, which finger, and where in
// shares of the panel. Returns how many.
int32_t blood_unlock_touch_read(float *out, size_t size) {
    size_t count = 0;
    for (int i = 0; i < touch_count; i++) {
        struct touch *t = &touches[i];
        struct input_event e;
        ssize_t n = 0;
        // One report at a time, and only if there's room for all its fingers.
        while (count + SLOTS <= size / 4 && (n = read(t->fd, &e, sizeof e)) == sizeof e) {
            if (e.type != EV_SYN || e.code != SYN_REPORT) {
                touch_event(t, &e);
                continue;
            }
            for (int s = 0; s < SLOTS; s++) {
                struct finger *f = &t->fingers[s];
                if (f->on != f->was || (f->on && f->moved)) {
                    out[count * 4] = !f->on ? 2 : f->was ? 1 : 0;
                    out[count * 4 + 1] = (float)(i * SLOTS + s);
                    out[count * 4 + 2] = (float)(f->x - t->x.minimum) / (t->x.maximum - t->x.minimum);
                    out[count * 4 + 3] = (float)(f->y - t->y.minimum) / (t->y.maximum - t->y.minimum);
                    count++;
                }
                f->was = f->on;
                f->moved = false;
            }
        }
        if (n < 0 && errno == ENODEV) {
            close(t->fd);
            touches[i--] = touches[--touch_count];
        }
    }
    return (int32_t)count;
}

static void on_stop(int number) {
    (void)number;
    stopped = 1;
}

bool blood_unlock_stopped(void) { return stopped; }

// Takes a console of its own, so that systemd's text prompt stays on the other one. The console knows the
// layout of the real keyboard.
void blood_unlock_start(const uint8_t *dir, size_t size) {
    struct sigaction stop = {.sa_handler = on_stop};
    sigaction(SIGTERM, &stop, NULL);
    sigaction(SIGINT, &stop, NULL);
    char path[256];
    watch = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    if (size < sizeof path) {
        memcpy(path, dir, size);
        path[size] = 0;
        inotify_add_watch(watch, path, IN_CLOSE_WRITE | IN_MOVED_TO | IN_DELETE);
    }
    inotify_add_watch(watch, "/dev/dri", IN_CREATE | IN_ONLYDIR);

    int any = open("/dev/tty0", O_RDWR | O_NOCTTY | O_CLOEXEC), number = -1;
    struct vt_stat state = {0};
    if (any < 0) return;
    if (ioctl(any, VT_GETSTATE, &state) == 0 && ioctl(any, VT_OPENQRY, &number) == 0 && number > 0) {
        snprintf(path, sizeof path, "/dev/tty%d", number);
        terminal = open(path, O_RDWR | O_NOCTTY | O_NONBLOCK | O_CLOEXEC);
    }
    close(any);
    if (terminal < 0) return;
    before = state.v_active;
    struct termios raw;
    if (tcgetattr(terminal, &raw) == 0) {
        cfmakeraw(&raw);
        tcsetattr(terminal, TCSANOW, &raw);
    }
    ioctl(terminal, KDSKBMODE, K_UNICODE);
    ioctl(terminal, VT_ACTIVATE, number);
    ioctl(terminal, VT_WAITACTIVE, number);
    ioctl(terminal, KDSETMODE, KD_GRAPHICS);
}

void blood_unlock_end(void) {
    if (terminal < 0) return;
    ioctl(terminal, KDSETMODE, KD_TEXT);
    ioctl(terminal, VT_ACTIVATE, before);
    ioctl(terminal, VT_WAITACTIVE, before);
    close(terminal);
    terminal = -1;
}

// What was typed on a real keyboard, in UTF-8.
int32_t blood_unlock_typed(uint8_t *out, size_t size) {
    ssize_t n = terminal < 0 ? 0 : read(terminal, out, size);
    return n > 0 ? (int32_t)n : 0;
}

// What changed since the last time: 1 for the password requests, 2 for the graphics driver, 3 for both.
int32_t blood_unlock_changed(void) {
    _Alignas(struct inotify_event) char events[4096];
    int32_t what = 0;
    for (ssize_t n; (n = read(watch, events, sizeof events)) > 0;) {
        for (char *at = events; at < events + n; at += sizeof(struct inotify_event) + ((struct inotify_event *)at)->len)
            what |= ((struct inotify_event *)at)->mask & IN_CREATE ? 2 : 1;
    }
    return what;
}

// Waits until there's something to read, here or in `files`, or this many milliseconds.
void blood_unlock_wait(const int32_t *files, size_t count, int32_t ms) {
    struct pollfd all[64];
    nfds_t n = 0;
    all[n++] = (struct pollfd){.fd = watch, .events = POLLIN};
    all[n++] = (struct pollfd){.fd = terminal, .events = POLLIN};
    for (int i = 0; i < touch_count; i++) all[n++] = (struct pollfd){.fd = touches[i].fd, .events = POLLIN};
    for (size_t i = 0; i < count && n < 64; i++) all[n++] = (struct pollfd){.fd = files[i], .events = POLLIN};
    poll(all, n, ms);
}

// Whether the program that asked is still there.
bool blood_unlock_alive(int32_t pid) { return pid > 0 && (kill(pid, 0) == 0 || errno == EPERM); }

// Microseconds on the clock that requests end by.
uint64_t blood_unlock_clock(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000000 + (uint64_t)now.tv_nsec / 1000;
}

// Sends the answer to the program that asked: a plus and the password.
bool blood_unlock_answer(const uint8_t *path, size_t path_size, const uint8_t *answer, size_t size) {
    struct sockaddr_un to = {.sun_family = AF_UNIX};
    if (path_size >= sizeof to.sun_path) return false;
    memcpy(to.sun_path, path, path_size);
    int fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return false;
    bool sent = sendto(fd, answer, size, MSG_NOSIGNAL, (struct sockaddr *)&to, sizeof to) == (ssize_t)size;
    close(fd);
    return sent;
}

void blood_unlock_power_off(void) {
    sync();
    reboot(RB_POWER_OFF);
}
