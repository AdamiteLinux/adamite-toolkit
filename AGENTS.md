# AGENTS.md

Notes for agents continuing work on adamite-toolkit. Read `HANDOFF.md` for the original design brief.

## What this is

A CLI for the Adamite distro, written in [Blood](https://github.com/anomalyco/blood), (bootc, Fedora 45 based). `adamite-gui` is a small window over the same checks. The binary and the Blood package are both `adamite`. v0.1.0 was written in Rust.

The first feature is Hyprland plugin support. The host `hyprpm` manages and loads plugins, and the compiling happens in the user's `fedora` Space (anatase `spaces`), so the host needs no compiler.

```
adamite check hyprpm   # read-only; prints ok/FAIL with the exact fix, exits 1 on any failure
adamite setup hyprpm   # creates and fixes what check reports, with the user confirming each change
adamite install bazaar # installs or updates the Bazaar app store from Flathub, system-wide
adamite install vscode|brave-origin|code-cursor|intellij-idea|pycharm|android-studio|github-desktop # the same for a Nix package, in the user's own profile
adamite games          # lists the GPUs and which one each installed Steam game uses
adamite games APPID auto|GPU  # changes it, with the GPU's number from that list
adamite nap [stop]     # Agent Nap: locked, screens off, sleep blocked, agents keep running
```

## Layout

- `src/main.blood` holds the CLI and the Hyprland plugin code; `src/games.blood` the GPU choice for Steam games; `src/nap.blood` Agent Nap; `src/user.blood` the saved fingerprints. Tests are in the `_tests.blood` file next to each.
- `references/` is ignored by Git. `references/blood` is a clone of Blood at the version in use; its `skills/blood/SKILL.md` is the language guide.
- `gui/` is the window, a separate package so the CLI has no dependencies. It is a settings window with a sidebar behind a menu button; under 640 points wide the sidebar opens over the page. It copies the look of GTK 4 (Adwaita, dark only) with its own colors in `gui.blood`. Buttons use the local `button` (48 points high or more, for fingers), not `ui.kit.button`. Pages: Apps (`APPS` in `src/main.blood`), Games (a GPU for each Steam game), Window manager (Hyprland plugin checks) and User (password and fingerprints). A new feature is a `Page` variant plus its draw function. Setting up plugins opens in `foot`, since it has wizards. Apps are a grid of 3:4 cards with an icon and Install or Remove; `tools/build-gui.sh` turns `gui/icons/*.png` into constants, since Blood can't embed files, so a new app also needs an icon there and in `upload_icons`. The logo in a card's corner says whether it comes from Flatpak or Nix. `gui/job.blood` runs the app's command detached, with its output in `$XDG_RUNTIME_DIR/adamite-gui-PID.log`, and the window polls that file for the progress bar (Flatpak's percentages, Nix's `internal-json` log). One app at a time, since two Nix commands would both rewrite the profile. Errors show in a popup. The window has no update button; `adamite install` updates.
- `package.blood` is the manifest. The CLI uses only the Blood standard library. Arguments are matched by hand, since there are only a few subcommands.
- The companion package work lives in `~/Projects/adamite-pkgs`, on branch `hyprpm-space-builds`:
  - `specs/hyprland/hyprland.spec` builds `hyprland`, `hyprpm` (host manager, no compiler) and `adamite-hyprland-plugin-sdk` (headers, `hyprland.pc`, `hyprland-version.json` and the toolchain, for the Space).
  - `specs/hyprland/hyprpm-packaged-headers.patch` (~740 lines) makes `hyprpm` build plugins in the Space. When you edit it, update its checksum in `specs/hyprland/sources`.

## Building and testing

- The host has Blood in `~/.blood` but no Clang. Build in the Space or a container that has `clang` (16+). Blood is pre-alpha with no backward compatibility, so install the version this code was written for:
  `curl -fsSLO https://github.com/anomalyco/blood/raw/HEAD/tools/install/install.sh && sh install.sh --version 0.0.29` (installs to `~/.blood`)
- Then: `blood test && blood check && blood lint && blood build adamite.main -o ./adamite`
- `blood lint` warns `empty_catch_swallow` where errors are ignored on purpose.
- The window: `tools/build-gui.sh`, which builds inside a clone of Blood (in `target/blood`, where the package build puts its own copy; delete that folder after changing the tag). Adding `ui` as an ordinary dependency does not work: Blood 0.0.19 compiled external C code without inline assembly, which `ui` needs on Linux. Not tried again on 0.0.24, whose notes mention a fix.
  Build it in a Fedora 45 distrobox, which shares the home folder and so `~/.blood`: `distrobox create --name adamite-build --image registry.fedoraproject.org/fedora:45 --additional-packages "clang lld git patch unzip wayland-devel libxcb-devel libxkbcommon-devel freetype-devel harfbuzz-devel fontconfig-devel dbus-devel"`. The script downloads wgpu-native, pinned by checksum, and links it statically, so the host needs nothing new.
  `tools/ui-touch.patch` adds touchscreens: Blood's `ui` ignores `wl_touch`, and Hyprland does not turn touch into mouse clicks. A tap clicks and a drag scrolls. Drop it once Blood does this itself.
  Install `adamite` and `adamite-gui` in the same folder.
- Run the binary on the host: `./adamite check hyprpm`. It links only glibc.
- Throwaway tests use `podman` with `registry.fedoraproject.org/fedora:45`. **Never mount `~/Projects` with `:Z`.** Relabeling hides the folder from the Space. Use `--security-opt label=disable`, and if it already happened, fix it with `restorecon -RF <path>`.
- `hyprpm` refuses to run as root. Container tests need an ordinary user, plus a fake `spaces` and a fake Hyprland socket.
- Anything that needs root or a polkit prompt (`spaces delete`, `spaces enter --root`, `sudo`) fails without a tty. Give the user the command to run instead.

## How it works

The checks, in order:
1. **Host Hyprland:** the installed RPM's `.fcNN` tag gives the Fedora release the Space must use.
2. **Space:** read from `/var/lib/spaces/fedora/info.json`. Never call `spaces enter` just to test whether a Space exists, because it creates a missing Space and enables its autostart.
3. **Space release:** `info.json` `distribution.version` must match.
4. **Shared build folder:** `~/HyprpmBuilds` must exist on the host, be in `info.json` `permissions.users[uid].permissions.home`, and be visible from the Space (tested by writing a probe file).
5. **Plugin SDK:** installed in the Space, matching the host's architecture, with an `abiHash` equal to the host's `Hyprland --version-json`. The package release is deliberately ignored, the same as `hyprpm` does.

`setup` order: create `~/HyprpmBuilds` → `spaces create fedora --no-enable` (wizard) → release check (never deletes or replaces a Space) → `spaces configure fedora` (wizard) → add the repo file and `dnf install` the matching SDK in the Space as root → re-check the SDK.

## Known limits and workarounds

- **Nix apps can't use the host's GPU drivers** (see the image's readme), so VS Code and Brave may draw on the CPU. That is why Zed and Godot, which need the GPU, are not in `APPS`.
- **Nix refuses two packages with the same file in one profile**, such as VS Code and VSCodium. Try a new app together with the rest of `APPS` before adding it.
- **Brave Origin is in the image as an RPM** with the same launcher entry names as the Nix package, and `/usr/share` comes first, so the app menu opens the RPM. The window shows "Included in Adamite" when `/usr/bin/brave-origin` exists.
- **`spaces enter SPACE -- CMD` always exits 0.** `spaces.priv` uses `machinectl shell`, which doesn't pass on the exit status. `systemd-run --machine=… --uid=… --wait --pipe|--pty` does (verified: it returns 7 for `exit 7`). Until upstream fixes it:
  - The toolkit's `space_run` / `guest_status` print `$?` as the last output line and parse it.
  - The `hyprpm` patch writes the status to `HyprpmBuilds/<job>.status`.
  - Remove both once `spaces` is fixed.
- **`spaces create` can't pick the release or extra shared folders unattended.** `--preset` always takes the default release (44) and a fixed folder list, so `setup` has to open the wizards. Upstream proposal: `--release` on `create`, and a repeatable `--share` on `create` and `configure`.
- **`info.json` is not a documented interface.** There's no `spaces list` or `spaces info`. A JSON info command upstream would replace reading the file directly.
- **Only top-level home folders can be shared**, which is why the build folder is `~/HyprpmBuilds` and not under `~/.cache`.
- Upstream issues for the above go to https://github.com/anatase-org/spaces. Check the tracker for what has been filed.

## Current state (2026-12-10)

- Toolkit: on GitHub at `AdamiteLinux/adamite-toolkit` (public, AGPL-3.0-only), released as v0.1.0 with a vendor tarball, and packaged as `adamite-toolkit` in `adamite-pkgs` `master` (2026-12-16). Not in the Adamite image yet. v0.1.0 and v0.2.0 are the Rust versions. v0.3.0 (2026-12-22) is the first Blood release, with `adamite-toolkit` and `adamite-toolkit-gui` packaged in `adamite-pkgs` from a pinned prebuilt Blood compiler and wgpu-native.
- `adamite-pkgs`: two commits on `hyprpm-space-builds`; `master` is unchanged and nothing is pushed. Check whether pushing triggers RPM publishing before you push.
- Built RPMs are in `adamite-pkgs/out/built/` (`0.57.2-2`). They predate the `adamite check hyprpm` hint rename, so rebuild before you use them.
- The SDK is not published to `pkgs.adamite.org`, so `setup`'s install step reports "No match". For local testing, install the RPM by hand: `spaces enter --root fedora -- dnf install --setopt=install_weak_deps=False ~/Projects/adamite-pkgs/out/built/adamite-hyprland-plugin-sdk-*.rpm`
- The user's `fedora` Space was recreated: Fedora 45, only `Downloads` shared, no SDK, no cargo. `check` currently fails the shared folder and SDK checks.
- Verified end to end on the old Space: all four `hyprwm/hyprland-plugins` built in the Space, and `enable`, `reload` and `disable` worked on the live compositor. Failure cases (ABI mismatch, missing SDK, missing Space, a failed build during `update`, recovery) passed in a container.

## Choosing which GPU each game uses

`src/games.blood`. Lets the user pick a GPU for each Steam game, or leave it on Automatic.

**Why:** native OpenGL games run on the desktop's GPU, usually the integrated one. Project Zomboid does this on an Intel + RTX 4060 laptop. Windows games mostly pick the discrete GPU themselves, through DXVK or VKD3D-Proton. Don't move all of Steam to the discrete GPU instead: Flathub [removed that hint](https://github.com/flathub/com.valvesoftware.Steam/commit/fdbd21c0) because Steam's interface failed to start that way, and it can keep the GPU awake.

**How it works:**
- **GPUs:** `switcherooctl list` prints each GPU's name and the variables that select it, which are used as they are. Needs `switcheroo-control` installed and its service running; without the service the list is empty.
- **Games:** Steam is the Flatpak. `config/libraryfolders.vdf` lists the libraries, and each `steamapps/appmanifest_*.acf` has an `appid` and `name`. Proton, Steam Linux Runtime and Steamworks redistributables are hidden.
- **Saving:** the variables go at the start of the game's `LaunchOptions`, in `userdata/<account>/config/localconfig.vdf`. The account is the one marked `MostRecent` in `config/loginusers.vdf`; Steam can leave that mark out (seen 2026-12-26), so otherwise it is the one with the newest `timestamp`.

**Must hold:**
- Refuse to save while Steam is running: it keeps this file in memory and can overwrite the change.
- Back up to `localconfig.vdf.adamite-backup`, then replace the file atomically. Change only that game's `LaunchOptions` and leave the rest byte for byte.
- Keep the user's own launch options. Automatic removes only the GPU variables. Options without `%command%` are game arguments, so they go after it.
- Options that run several commands (`cd x && %command%`) are refused, since leading variables would reach only the first one.
- Show when a saved GPU is no longer connected. `is_gpu_var` lists every variable name switcheroo-control 3.0 sets so that these can be recognized; update it if switcheroo-control adds one.

**Checked on 2026-12-26** (that laptop, NVIDIA 620.85.02):
- Inside Steam's Flatpak, NVIDIA's variables moved an OpenGL test program from Intel to the RTX 4060, and `VK_LOADER_DRIVERS_SELECT=*nvidia*` also works inside Steam's `soldier` runtime container. Without it Vulkan still lists every GPU, so it is what makes choosing the integrated GPU stick.
- The CLI and the window saved, changed and removed a choice on a copy of a real Steam folder.
- Not checked: a real game started with saved options, Gaming Mode, AMD GPUs, or two GPUs from the same vendor, where `VK_LOADER_DRIVERS_SELECT` matches both. Two NVIDIA GPUs get the same variables, so they can't be told apart.

**Not covered:** non-Steam shortcuts (binary `shortcuts.vdf`), Heroic, Lutris and Bottles.

**Other repos:** `adamite-pkgs` requires `switcheroo-control` on branch `smarter-builds`. Its `blood_version` is 0.0.29, the same as the toolchain here. Adamite's image installs only `adamite-toolkit`, so it also needs `adamite-toolkit-gui` for the page to reach users.

## Agent Nap

`src/nap.blood`. `adamite nap` locks through Noctalia, or with `adamite-lock.service` if Noctalia's lock screen is off, then starts `adamite-nap.service`, a transient user unit that holds the sleep block. `adamite nap run` inside it polls logind's `LockedHint` (Adamite's lock screen) and Noctalia every 5 seconds and exits when neither says the screen is locked. logind alone isn't enough: on Hyprland, Noctalia runs as a service, doesn't find its session, and neither reports there nor listens to `loginctl lock-session` (seen in a VM on 2026-12-31).

- **Cleanup is in the unit's `ExecStopPost`**, so it also runs if the nap is killed: monitors on, USB service stopped.
- **`swayidle` turns the monitors off and on**, since Hyprland doesn't turn them on at a key press by default. It respects idle inhibitors, so Caffeine or a playing video keeps the monitors on.
- **Low battery (10%):** `nap run` exits with 10, and `ExecStopPost` suspends, since the sleep block is gone only by then.
- **The image has the root half**, `adamite-nap-usb.service` and its polkit rule (`files/nap/` in `adamite`). Without it the nap works but uses more battery.
- **Nothing is frozen on purpose.** Measured on 2026-12-27 on an Acer Nitro ANV15-52: freezing the desktop and services saved nothing on battery, while letting the USB keyboard and mouse sleep took it from about 8 W to 3 W.

## User page

`gui/finger.blood` and `src/user.blood`.

- **Password:** opens `passwd` in `foot`. Blood's `ui` has no field that hides what is typed, so don't ask for a password in the window until it does.
- **Fingerprints:** runs `fprintd-enroll` and `fprintd-delete` in the background, the way apps are installed, and turns their output into hints. fprintd asks polkit, so the desktop needs a polkit agent to show the password prompt.
- **Two minutes at most** (`timeout`): `fprintd-enroll` waits forever without a touch and would keep the reader busy, also after the window is closed.
- **Needs `fprintd`**, which Adamite's image has since 2026-12-31. Without it the page says so. Using the saved fingers is up to adamite-greeter's login and lock screens.
- **Checked on 2026-12-31** in a container with the real `fprintd` commands and a pretend reader: add, retry, remove, cancel, a finger saved twice, and changing the password. Not checked: a real reader and the polkit prompt.

## Next steps

1. Test `adamite setup hyprpm` from zero on the recreated Space; the user runs it in a host terminal.
2. Rebuild the RPMs and publish the signed SDK.
3. After publishing, update `~/Projects/adamite`: `.github/scripts/image-packages.sh`, `check-candidate-image.sh` (it still compiles headers on the host and only tests `PluginAPI.hpp`, which misses the renderer's `glslang` include), `readme.md` and `documentation/TESTING.md`.
4. Not tested yet: a Fedora 44 Space via `hyprpm`, installed vs running Hyprland mismatch, an ABI-changing upgrade.
5. Open questions:
   - Ruizite also uses `adamite-pkgs`. This `hyprpm` can only build through a Space, so Ruizite may need a local build fallback.
   - The `hyprpm` patch must be rebased with every Hyprland release. If that gets painful, move the build logic into the toolkit and shrink the patch.

## Rules

- `check` never changes anything. `setup` changes things only through the `spaces` wizards and dnf's own prompt.
- Don't install packages, create or replace a Space, or enable services as a side effect of `hyprpm add` or `update`. Keep upstream `hyprpm`'s trust prompt.
- Don't publish RPMs or switch the host deployment as a test.
- Commit or push only when the user asks.
