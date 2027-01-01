// What the keyboard needs from Linux that Blood has no binding for: typing through the compositor's
// virtual keyboard, and reading game controllers.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>

#include "virtual-keyboard.h"

// A program types with one keyboard, over a connection of its own.
static struct wl_display *display;
static struct wl_seat *seat;
static struct zwp_virtual_keyboard_manager_v1 *manager;
static struct zwp_virtual_keyboard_v1 *keyboard;

static void global(void *data, struct wl_registry *registry, uint32_t name, const char *interface, uint32_t version) {
    (void)data;
    (void)version;
    if (!seat && !strcmp(interface, wl_seat_interface.name))
        seat = wl_registry_bind(registry, name, &wl_seat_interface, 1);
    else if (!manager && !strcmp(interface, zwp_virtual_keyboard_manager_v1_interface.name))
        manager = wl_registry_bind(registry, name, &zwp_virtual_keyboard_manager_v1_interface, 1);
}
static void global_remove(void *data, struct wl_registry *registry, uint32_t name) {
    (void)data;
    (void)registry;
    (void)name;
}
static const struct wl_registry_listener globals = {.global = global, .global_remove = global_remove};

static bool write_all(int fd, const void *data, size_t size) {
    for (const char *at = data; size;) {
        ssize_t n = write(fd, at, size);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return false;
        at += n;
        size -= (size_t)n;
    }
    return true;
}

void blood_keyboard_type_close(void) {
    if (!display) return;
    if (keyboard) zwp_virtual_keyboard_v1_destroy(keyboard);
    if (manager) zwp_virtual_keyboard_manager_v1_destroy(manager);
    if (seat) wl_seat_destroy(seat);
    wl_display_disconnect(display);
    display = NULL;
    seat = NULL;
    manager = NULL;
    keyboard = NULL;
}

// 0, or why it can't type: 1 without a compositor, 2 if the compositor has no virtual keyboard, 3 if it
// refused the layout.
int32_t blood_keyboard_type_open(const uint8_t *layout, size_t size) {
    blood_keyboard_type_close();
    display = wl_display_connect(NULL);
    if (!display) return 1;
    struct wl_registry *registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &globals, NULL);
    int done = wl_display_roundtrip(display);
    wl_registry_destroy(registry);
    if (done < 0 || !seat || !manager) {
        blood_keyboard_type_close();
        return done < 0 ? 1 : 2;
    }
    keyboard = zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(manager, seat);
    // The compositor reads it from a file without a name, with a zero at the end.
    int fd = memfd_create("layout", MFD_CLOEXEC);
    bool sent = fd >= 0 && write_all(fd, layout, size) && write_all(fd, "", 1);
    if (sent) {
        zwp_virtual_keyboard_v1_keymap(keyboard, WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, (uint32_t)size + 1);
        sent = wl_display_roundtrip(display) >= 0;
    }
    if (fd >= 0) close(fd);
    if (sent) return 0;
    blood_keyboard_type_close();
    return 3;
}

// Presses a key and lets it go, while holding some modifiers. False if the compositor is gone.
bool blood_keyboard_type_press(uint32_t key, uint32_t held) {
    if (!keyboard) return false;
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    uint32_t ms = (uint32_t)(now.tv_sec * 1000 + now.tv_nsec / 1000000);
    zwp_virtual_keyboard_v1_modifiers(keyboard, held, 0, 0, 0);
    zwp_virtual_keyboard_v1_key(keyboard, ms, key, WL_KEYBOARD_KEY_STATE_PRESSED);
    zwp_virtual_keyboard_v1_key(keyboard, ms, key, WL_KEYBOARD_KEY_STATE_RELEASED);
    zwp_virtual_keyboard_v1_modifiers(keyboard, 0, 0, 0, 0);
    return wl_display_roundtrip(display) >= 0;
}

// Opens a controller, or returns -1. `alone` keeps what it does from every other program until it's closed.
// `range` gets the lowest and highest value of the left stick, sideways and then up and down. They're equal
// if it has none.
int32_t blood_keyboard_pad_open(const uint8_t *path, size_t path_size, bool alone, int32_t *range, size_t range_size) {
    char name[256];
    if (path_size >= sizeof name || range_size != 4) return -1;
    memcpy(name, path, path_size);
    name[path_size] = 0;
    int fd = open(name, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return -1;
    if (alone && ioctl(fd, EVIOCGRAB, 1) < 0) perror("other programs also see this controller");
    for (int axis = 0; axis < 2; axis++) {
        struct input_absinfo info = {0};
        bool known = ioctl(fd, EVIOCGABS(axis), &info) >= 0;
        range[axis * 2] = known ? info.minimum : 0;
        range[axis * 2 + 1] = known ? info.maximum : 0;
    }
    return fd;
}

// Reads what happened, as a type, a code and a value each. Returns how many there were, 0 for nothing new,
// or -1 if the controller was unplugged.
int32_t blood_keyboard_pad_read(int32_t fd, int32_t *out, size_t out_size) {
    struct input_event events[32];
    size_t room = out_size / 3 < 32 ? out_size / 3 : 32;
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

void blood_keyboard_pad_close(int32_t fd) { close(fd); }

// Whether this is the only keyboard, which it stays until it ends. If there already was one, that one is told
// to close. `path` is a file that both know.
bool blood_keyboard_alone(const uint8_t *path, size_t path_size) {
    char name[256];
    if (path_size >= sizeof name) return true;
    memcpy(name, path, path_size);
    name[path_size] = 0;
    // It stays open: closing it would give up the lock.
    int fd = open(name, O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600);
    if (fd < 0) return true;
    struct flock lock = {.l_type = F_WRLCK, .l_whence = SEEK_SET};
    if (fcntl(fd, F_SETLK, &lock) == 0) return true;
    // The kernel says who has it, so this can't hit another program that got an old number.
    if (fcntl(fd, F_GETLK, &lock) == 0 && lock.l_type != F_UNLCK && lock.l_pid > 0) kill(lock.l_pid, SIGTERM);
    close(fd);
    return false;
}
