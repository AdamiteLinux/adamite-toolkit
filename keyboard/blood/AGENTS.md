# keyboard/blood

The Blood port of the keyboard. `keyboard/src` is still the running Rust program.

- `lib.blood`: the XKB keymap text and the character-to-key map.
- `model.blood`: the press and button types, the pages, accents, shift and controller navigation.
- `typing.blood`: types through the compositor's virtual keyboard.
- `pad.blood`: finds game controllers and reads their buttons.
- `native/`: the C behind those two. `virtual-keyboard.c` and `.h` are made from the `.xml` by `wayland-scanner`
  (`client-header` and `private-code`), so edit neither.
- `tools/ui-touch.patch`: touchscreen support for Blood's `ui`, kept here until Blood handles `wl_touch`.
  `tools/prepare-blood.sh` makes a Blood checkout with it applied. Blood v0.0.29 is the toolchain.

Test with `nix develop` at the root of the repository, then `blood test` here. Never run something that types on your own desktop
to test it: it types into the focused window. Use a headless labwc in a container.

Not ported yet: the window, with `src/main.rs`. The touch patch follows one finger and turns drags into scrolling, as
the toolkit needs. A keyboard needs every finger, and a key that acts when the finger lands.
