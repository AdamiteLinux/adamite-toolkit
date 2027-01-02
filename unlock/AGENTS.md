# adamite-unlock

Unlocks the disk at startup with touch, a mouse, a game controller or a keyboard. unl0kr from
[buffybox](https://gitlab.postmarketos.org/postmarketOS/buffybox) gave the idea; no code is taken from it (it's GPL, this is AGPL).

- `main.blood`: the loop, the screen's contents and systemd's requests. `ask.blood`: reading requests, and the password field.
- `native/screen.c`: drawing with the processor on DRM dumb buffers, and FreeType. `native/input.c`: touch, mice and touchpads, the console's
  keyboard, and the requests' sockets.
- The keys, held letters and controllers are the package in `../keyboard/blood`. Its close key shows the password here.
  They hide while there's a real keyboard, unless there's a controller, which needs them. A button shows or hides them.
- `dracut/70adamite-unlock`: puts it in the initramfs, only when a dracut config asks for it. systemd's text prompt starts
  if the program fails: Esc, no screen for 10 seconds, or a crash.

`./build.sh` in the Fedora distrobox runs the tests and builds `./adamite-unlock`. Never run it on your own desktop: it takes
the screen. Try it in a virtual machine with an encrypted disk, a `virtio-multitouch-pci` device and QMP's `input-send-event`.

Keep the password out of logs, and clear what held it.
