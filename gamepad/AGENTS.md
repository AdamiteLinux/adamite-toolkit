# gamepad

`adamite-gamepad`: drives niri and Hyprland with a game controller. Adamite ships it as `adamite-gamepad` in
`adamite-pkgs`. The service that starts it is in the image's repository, in `files/gamepad`. Ported from a Python program
that was there too.

To release it, change the version in `package.blood` and tag it `gamepad-v<version>`.

- `pad.blood`: what buttons and sticks do. It touches nothing, so the tests cover it.
- `main.blood`: reads the controllers and tells the desktop.
- `native/gamepad.c`: the devices, which Blood has no binding for.

Build in the distrobox from the main `AGENTS.md`: `blood test && blood build gamepad.main -o adamite-gamepad`.
Don't run it beside the image's `adamite-gamepad.service`, or everything happens twice.

Unlike the Python version, it uses the right stick of Xbox controllers that report it on other axes over Bluetooth.
There the Python version took that stick for the right trigger.
