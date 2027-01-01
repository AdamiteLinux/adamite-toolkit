# gamepad

`adamite-gamepad`: drives niri and Hyprland with a game controller. Ported from `files/gamepad/adamite-gamepad` in the
image's repository, which is still the one Adamite ships, with the service that starts it.

- `pad.blood`: what buttons and sticks do. It touches nothing, so the tests cover it.
- `main.blood`: reads the controllers and tells the desktop.
- `native/gamepad.c`: the devices, which Blood has no binding for.

Build in the distrobox from the main `AGENTS.md`: `blood test && blood build gamepad.main -o adamite-gamepad`.
Don't run it beside the image's `adamite-gamepad.service`, or everything happens twice.

Unlike the Python version, it uses the right stick of Xbox controllers that report it on other axes over Bluetooth.
There the Python version took that stick for the right trigger.
