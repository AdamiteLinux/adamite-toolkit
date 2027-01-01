// What adamite-gamepad needs from Linux that Blood has no binding for: controllers, and a mouse of its own.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/uinput.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <unistd.h>

// Opens a controller, or returns -1 if it's something else, gone already or not ours to read.
int32_t blood_gamepad_open(const uint8_t *path, size_t size) {
    char file[256], name[256] = "a controller";
    if (size >= sizeof file) return -1;
    memcpy(file, path, size);
    file[size] = 0;
    int fd = open(file, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return -1;
    uint8_t keys[KEY_MAX / 8 + 1] = {0};
    if (ioctl(fd, EVIOCGBIT(EV_KEY, sizeof keys), keys) < 0 || !(keys[BTN_SOUTH / 8] >> BTN_SOUTH % 8 & 1)) {
        close(fd);
        return -1;
    }
    ioctl(fd, EVIOCGNAME(sizeof name - 1), name);
    printf("Using %s (%s)\n", name, file);
    fflush(stdout);
    return fd;
}

void blood_gamepad_close(int32_t fd) { close(fd); }

// Where an axis is, and its lowest and highest value. False if it has no such axis, or was unplugged.
bool blood_gamepad_axis(int32_t fd, uint32_t axis, int32_t *out, size_t size) {
    uint8_t axes[ABS_MAX / 8 + 1] = {0};
    struct input_absinfo info = {0};
    if (size != 3 || axis > ABS_MAX || ioctl(fd, EVIOCGBIT(EV_ABS, sizeof axes), axes) < 0) return false;
    if (!(axes[axis / 8] >> axis % 8 & 1) || ioctl(fd, EVIOCGABS(axis), &info) < 0) return false;
    out[0] = info.value;
    out[1] = info.minimum;
    out[2] = info.maximum;
    return true;
}

// Reads what happened, as a type, a code and a value each. Returns how many there were, or -1 if it was unplugged.
int32_t blood_gamepad_read(int32_t fd, int32_t *out, size_t size) {
    struct input_event events[32];
    size_t room = size / 3 < 32 ? size / 3 : 32;
    ssize_t n = read(fd, events, room * sizeof *events);
    if (n < 0) return errno == EAGAIN || errno == EINTR ? 0 : -1;
    if (n == 0) return -1;
    int32_t count = (int32_t)((size_t)n / sizeof *events);
    for (int32_t i = 0; i < count; i++) {
        out[i * 3] = events[i].type;
        out[i * 3 + 1] = events[i].code;
        out[i * 3 + 2] = events[i].value;
    }
    return count;
}

// Tells when something is plugged in. A new device isn't ours until logind changes who may open it, which is
// the second of these.
int32_t blood_gamepad_watch(void) {
    int fd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    if (fd >= 0 && inotify_add_watch(fd, "/dev/input", IN_CREATE | IN_ATTRIB) < 0) perror("/dev/input");
    return fd;
}

// Whether something was, since the last time.
bool blood_gamepad_plugged(int32_t fd) {
    _Alignas(struct inotify_event) char events[4096];
    bool any = false;
    while (read(fd, events, sizeof events) > 0) any = true;
    return any;
}

// Waits until one of these has something to read, or this many milliseconds. -1 is forever.
void blood_gamepad_wait(const int32_t *fds, size_t count, int32_t ms) {
    struct pollfd all[64];
    if (count > 64) count = 64;
    for (size_t i = 0; i < count; i++) all[i] = (struct pollfd){.fd = fds[i], .events = POLLIN};
    poll(all, count, ms);
}

// A mouse with two buttons, or -1.
int32_t blood_gamepad_mouse_open(void) {
    int fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return -1;
    struct uinput_setup setup = {.id = {BUS_USB, 1, 1, 1}, .name = "Adamite controller mouse"};
    if (ioctl(fd, UI_SET_EVBIT, EV_KEY) < 0 || ioctl(fd, UI_SET_EVBIT, EV_REL) < 0 ||
        ioctl(fd, UI_SET_KEYBIT, BTN_LEFT) < 0 || ioctl(fd, UI_SET_KEYBIT, BTN_RIGHT) < 0 ||
        ioctl(fd, UI_SET_RELBIT, REL_X) < 0 || ioctl(fd, UI_SET_RELBIT, REL_Y) < 0 ||
        ioctl(fd, UI_DEV_SETUP, &setup) < 0 || ioctl(fd, UI_DEV_CREATE) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}

static void send_events(int fd, struct input_event *events, size_t size) {
    if (write(fd, events, size) < 0) perror("the controller's mouse");
}

void blood_gamepad_click(int32_t mouse, uint32_t button, bool down) {
    struct input_event events[] = {{.type = EV_KEY, .code = (uint16_t)button, .value = down}, {.type = EV_SYN}};
    send_events(mouse, events, sizeof events);
}

void blood_gamepad_move(int32_t mouse, int32_t x, int32_t y) {
    struct input_event events[] = {
        {.type = EV_REL, .code = REL_X, .value = x}, {.type = EV_REL, .code = REL_Y, .value = y}, {.type = EV_SYN}};
    send_events(mouse, events, sizeof events);
}
