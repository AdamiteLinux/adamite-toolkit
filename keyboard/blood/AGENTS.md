# keyboard/blood

The Blood port of the keyboard. `keyboard/src` is still the running Rust program.

- `lib.blood`: the XKB keymap text and the character-to-key map.
- `model.blood`: the press and button types, the pages, accents, shift and controller navigation.
- `tools/ui-touch.patch`: touchscreen support for Blood's `ui`, kept here until Blood handles `wl_touch`.
  `tools/prepare-blood.sh` makes a Blood checkout with it applied. Blood v0.0.29 is the toolchain.

Test with `nix develop` at the root of the repository, then `blood test` here. Without clang: `blood test --engine vm`.
