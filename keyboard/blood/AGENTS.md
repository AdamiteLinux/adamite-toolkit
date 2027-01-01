# keyboard/blood

The keyboard Adamite ships, as `adamite-keyboard` in `adamite-pkgs`. `keyboard/src` is the Rust one it was ported from,
which the greeter and installer still embed.

To release it, change the version in `package.blood` and tag it `keyboard-v<version>`.

- `lib.blood`: the XKB keymap text and the character-to-key map.
- `model.blood`: the press and button types, the pages, accents, shift and controller navigation.
- `typing.blood`: types through the compositor's virtual keyboard.
- `pad.blood`: finds game controllers and reads their buttons.
- `native/`: the C behind those two. `virtual-keyboard.c` and `.h` are made from the `.xml` by `wayland-scanner`
  (`client-header` and `private-code`), so edit neither.
- `board.blood`: what fingers, the mouse and controller buttons do to the keys. No drawing, so the tests cover it.
- `window/`: the program: draws the board and runs it. It's a package of its own, because it needs `ui`.
- `tools/ui-touch.patch`: changes to Blood's `ui`, kept here until Blood handles `wl_touch`. Not the toolkit's patch,
  which follows one finger and turns drags into scrolling. This one reports every finger, and lets a layer window be
  taller than the room it takes, for the accents above the top row.
- `tools/build.sh`: tests, then builds `./adamite-keyboard` in a patched Blood v0.0.29 checkout in `target/blood`.
  After changing the patch, delete that checkout: it's only patched once.

Test with `blood test` here, or `tools/build.sh` for the program, in the distrobox from the main `AGENTS.md`.
Never run something that types on your own desktop to test it: it types into the focused window. Use a headless labwc in a container.

The greeter and installer still need the Rust keyboard: they embed it in GTK windows. Its PIN pad is only for them, so
it isn't ported.
