// Touchscreens, mice and touchpads, the console's keyboard, and systemd's password requests.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/kd.h>
#include <linux/vt.h>
#include <math.h>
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

// A mouse, or a touchpad, which moves the pointer by how a finger moves on it.
struct mouse {
    int fd, number;
    bool pad, on, fresh, keys;  // Some receivers are a mouse and a keyboard in one.
    struct input_absinfo x, y;
    float at_x, at_y, dx, dy, far;
    int64_t since;
};

static struct mouse mice[DEVICES];
static int mouse_count;
static bool keyboard;
static float mouse_x = -1, mouse_y;
static int watch = -1, terminal = -1, before;
static volatile sig_atomic_t stopped;

static bool has(const uint8_t *bits, int bit) { return bits[bit / 8] >> bit % 8 & 1; }

// Opens the touchscreens, mice and touchpads that weren't yet, and looks for a real keyboard.
void blood_unlock_touch_look(void) {
    keyboard = false;
    for (int i = 0; i < mouse_count; i++) keyboard |= mice[i].keys;
    for (int n = 0; n < 64; n++) {
        bool open_already = false;
        for (int i = 0; i < touch_count; i++) open_already |= touches[i].number == n;
        for (int i = 0; i < mouse_count; i++) open_already |= mice[i].number == n;
        char path[32];
        snprintf(path, sizeof path, "/dev/input/event%d", n);
        int fd = open_already ? -1 : open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
        if (fd < 0) continue;
        uint8_t props[INPUT_PROP_MAX / 8 + 1] = {0}, axes[ABS_MAX / 8 + 1] = {0}, rels[REL_MAX / 8 + 1] = {0},
                keys[KEY_MAX / 8 + 1] = {0};
        ioctl(fd, EVIOCGPROP(sizeof props), props);
        ioctl(fd, EVIOCGBIT(EV_ABS, sizeof axes), axes);
        ioctl(fd, EVIOCGBIT(EV_REL, sizeof rels), rels);
        ioctl(fd, EVIOCGBIT(EV_KEY, sizeof keys), keys);
        bool letters = has(keys, KEY_Q) && has(keys, KEY_A) && has(keys, KEY_Z) && has(keys, KEY_SPACE) && has(keys, KEY_ENTER);
        keyboard |= letters;
        struct touch t = {.fd = fd, .number = n};
        struct mouse m = {.fd = fd, .number = n, .keys = letters,
                          .pad = has(props, INPUT_PROP_POINTER) && has(axes, ABS_X)};
        if (has(props, INPUT_PROP_DIRECT)) {
            t.many = has(axes, ABS_MT_SLOT) && has(axes, ABS_MT_POSITION_X);
            if (touch_count < DEVICES && ioctl(fd, EVIOCGABS(t.many ? ABS_MT_POSITION_X : ABS_X), &t.x) >= 0 &&
                ioctl(fd, EVIOCGABS(t.many ? ABS_MT_POSITION_Y : ABS_Y), &t.y) >= 0 &&
                t.x.maximum > t.x.minimum && t.y.maximum > t.y.minimum) {
                touches[touch_count++] = t;
                continue;
            }
        } else if (mouse_count < DEVICES && has(keys, BTN_LEFT)) {
            bool ok = m.pad ? ioctl(fd, EVIOCGABS(ABS_X), &m.x) >= 0 && ioctl(fd, EVIOCGABS(ABS_Y), &m.y) >= 0 &&
                              m.x.maximum > m.x.minimum && m.y.maximum > m.y.minimum
                            : has(rels, REL_X) && has(rels, REL_Y);
            if (ok) {
                mice[mouse_count++] = m;
                continue;
            }
        }
        close(fd);
    }
}

// Whether there was a real keyboard at the last look.
bool blood_unlock_keyboard(void) { return keyboard; }

// Fills `out` with what the mice did: 0 for pressed, 1 for moved or 2 for let go, and where the pointer is, in a
// drawing of this size. Returns how many.
int32_t blood_unlock_mouse_read(float width, float height, float *out, size_t size) {
    size_t count = 0;
    if (mouse_x < 0) mouse_x = width / 2, mouse_y = height / 4;
    for (int i = 0; i < mouse_count; i++) {
        struct mouse *m = &mice[i];
        struct input_event e;
        ssize_t n = 0;
        // Three is the most that one event adds.
        while (count + 3 <= size / 3 && (n = read(m->fd, &e, sizeof e)) == sizeof e) {
            int did[2], all = 0;
            int64_t now = (int64_t)e.input_event_sec * 1000 + e.input_event_usec / 1000;
            if (e.type == EV_REL && e.code == REL_X) m->dx += e.value * .8f;
            if (e.type == EV_REL && e.code == REL_Y) m->dy += e.value * .8f;
            if (m->pad && e.type == EV_ABS && (e.code == ABS_X || e.code == ABS_Y)) {
                bool across = e.code == ABS_X;
                const struct input_absinfo *a = across ? &m->x : &m->y;
                float at = (float)(e.value - a->minimum) / (a->maximum - a->minimum) * (across ? width : height);
                float *last = across ? &m->at_x : &m->at_y;
                // Where a finger lands isn't a movement.
                if (m->on && !m->fresh) *(across ? &m->dx : &m->dy) += at - *last;
                *last = at;
            }
            if (m->pad && e.type == EV_KEY && e.code == BTN_TOUCH) {
                m->on = e.value;
                // A short touch that stays in place is a click.
                if (!m->on && now - m->since < 200 && m->far < 8) did[all++] = 0, did[all++] = 2;
                if (m->on) m->since = now, m->far = 0;
            }
            // Also when fingers are added or lifted: the place can jump to another one.
            if (m->pad && e.type == EV_KEY && e.code >= BTN_TOOL_PEN && e.code <= BTN_TOOL_QUADTAP) m->fresh = true;
            if (e.type == EV_KEY && e.code == BTN_LEFT && e.value < 2) {
                did[all++] = e.value ? 0 : 2;
                m->far = 1000;
            }
            if (e.type == EV_SYN) {
                if (m->dx != 0 || m->dy != 0) did[all++] = 1;
                mouse_x = fminf(fmaxf(mouse_x + m->dx, 0), width - 1);
                mouse_y = fminf(fmaxf(mouse_y + m->dy, 0), height - 1);
                m->far += fabsf(m->dx) + fabsf(m->dy);
                m->dx = m->dy = 0;
                m->fresh = false;
            }
            for (int d = 0; d < all; d++, count++) {
                out[count * 3] = did[d];
                out[count * 3 + 1] = mouse_x;
                out[count * 3 + 2] = mouse_y;
            }
        }
        if (n < 0 && errno == ENODEV) {
            close(m->fd);
            mice[i--] = mice[--mouse_count];
        }
    }
    return (int32_t)count;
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
    for (int i = 0; i < mouse_count; i++) all[n++] = (struct pollfd){.fd = mice[i].fd, .events = POLLIN};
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
