#!/bin/bash
# Puts adamite-unlock in the initramfs, in place of systemd's text prompt for disk passwords. The text prompt stays
# as what starts if adamite-unlock fails, or when Esc ends it.

check() {
    require_binaries adamite-unlock || return 1
    # Only when asked for.
    return 255
}

depends() {
    echo systemd-ask-password drm
}

installkernel() {
    # Touchscreens and controllers, and the buses they're on.
    hostonly='' instmods hid-multitouch hid-generic i2c-hid-acpi usbhid xpad hid-asus hid-steam hid-sony hid-playstation \
        hid-microsoft hid-nintendo virtio_input "=drivers/input/touchscreen" "=drivers/i2c/busses"
}

install() {
    inst_multiple adamite-unlock /usr/share/fonts/adwaita-sans-fonts/AdwaitaSans-Regular.ttf
    inst_simple "$moddir/adamite-unlock.path" "$systemdsystemunitdir/adamite-unlock.path"
    inst_simple "$moddir/adamite-unlock.service" "$systemdsystemunitdir/adamite-unlock.service"
    $SYSTEMCTL -q --root "$initdir" add-wants sysinit.target adamite-unlock.path
    # Both would read the same keyboard.
    rm -f -- "$initdir$systemdsystemunitdir/sysinit.target.wants/systemd-ask-password-console.path"
}
