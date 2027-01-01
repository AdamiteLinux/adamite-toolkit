# adamite-greeter: handoff

Status on 2026-12-14: the "Must have" list is built and works in a container and in a VM, with real
greetd, PAM and Cage, also installed from an Adamite ISO. It hasn't run on real hardware yet. See "Tests it
has to pass".

adamite-greeter is a graphical, touch-friendly login window for [Adamite](https://github.com/AdamiteLinux/adamite).
It runs on [greetd](https://git.sr.ht/~kennylevinsen/greetd), which does the actual logging in. Since
2026-12-31 the same window is also a lock screen. See "Lock screen".

Facts marked **(checked)** were confirmed on 2026-12-13 in Adamite's experimental image, which is
built on Fedora bootc 45. Everything else is a decision or still needs testing.

## Why build it

| Option | Added size | Problem |
|---|---|---|
| tuigreet | 4 MB | Text only, needs a keyboard |
| GDM, cut down | about 97 MB with `ibus` | Large, and needs packages removed by force |
| Noctalia Greeter | about 6 MB | No on-screen keyboard |
| phrog | 414 MiB (normal install) | Deprecated |
| **adamite-greeter** | **Cage (73 KB), plus the greeter (under 1 MB)** | Has to be written |

The main target without a keyboard is the 2023 ASUS ROG Ally. It must also work on an ordinary
laptop with a keyboard, including one with NVIDIA graphics. Screens range from 7-inch 1080p
touchscreens to 27-inch 4K monitors, all 16:9.

## Decisions

- **greetd** starts sessions and talks to PAM. The greeter never runs as root and never checks a
  password itself. The lock screen does, as the user, because greetd isn't there for that.
- **Rust with GTK 4 and libadwaita**, through the gtk4-rs bindings. The image already has both
  libraries (checked: GTK 4.24.2, libadwaita 1.10.0), so only the compiled greeter adds size.
- **Cage** is the compositor (checked: 0.3.1 is in Fedora 45, 73 KB installed, and needs nothing the
  image doesn't have). phoc did this job while Stevia was the touch keyboard, which needed it. Cage
  doesn't pick a scale, so a small launcher script does, with `wlr-randr`. The image has that already.
- **No Qt.** Adamite's experimental image fails to build if a Qt package gets in.
- **The touch keyboard is part of the greeter's process.** The code is in our own library,
  [adamite-keyboard](https://github.com/AdamiteLinux/adamite-keyboard), with the code that reads controllers, because the
  installer and the desktops use it too. `Cargo.toml` names the version. It replaced Stevia, which needed
  2 seconds to settle at startup, didn't open when it saw a physical keyboard, and is a separate program
  that sees the password. `ibus` isn't needed.
- **No dependencies beyond these** without a reason written down here. The only other crates are
  `serde_json`, because greetd's messages are JSON (the state file uses it too), and `adamite-keyboard`. That
  brings `glib-unix`, which waits for a controller, and nothing else. `gtk4-session-lock` is only for the
  lock screen: a desktop only lets a program lock it through a Wayland protocol that GTK doesn't speak. It
  needs the C library `gtk4-layer-shell`. PAM has no crate here: `src/pam.rs` declares the five functions it
  calls.

## First version

### Must have

1. **Users:** a carousel of the people who can log in, with the last one used in the middle and faint
   neighbours on both sides. Everyone has a card with their name and a round picture with the first
   letter of their username. Swipe, tap a card or a round arrow button, or use the arrow keys to
   change user. Dots below show the position. Leave out system accounts.
2. **Password:** a box with the question and a show/hide button inside it, submitted with Enter or an
   arrow button. PAM accepts a user without a password before anything is asked. They still have to press
   the arrow, or choosing them would log them in.
3. **Sessions:** read `/usr/share/wayland-sessions/*.desktop`. Skip entries with `Hidden=true` or
   `NoDisplay=true`, or whose `TryExec` is missing. Remember the last choice for each user.
   Hyprland is the default. The list is in the top left and shows each desktop's logo. Session files
   don't name one, so the logos are built in, chosen by `DesktopNames`. Others get a plain screen icon.
4. **Touch keyboard:** opens by itself if there's a touchscreen, or when a finger touches the password
   box. A button in the bottom right opens and closes it, and rides on top of it. Without a controller, that's
   the only way to close it, so the button must never be covered. Nothing else moves when it opens. The keys
   are laid out as on a phone, reach every printable ASCII character and are big enough for a 7-inch 1080p screen.
   Holding a letter shows its accents, and sliding sideways picks one. Pressing shift twice locks it, and
   holding backspace repeats. The PIN button next to the keyboard button switches to a pad with only
   numbers, until it's pressed again or the greeter ends. A game controller can type on both. See
   "Game controllers".
5. **Power:** one button opens an overlay with power off, restart, sleep and cancel. Choosing one acts
   at once, so cancel has the focus first. No extra rights beyond what logind and polkit already give
   the greeter's user.
6. **Messages:** show what PAM sends, including wrong password, expired password and locked account.
   After a failure, let the user try again. The wrong password stays, selected, so typing replaces it.
7. **Physical keyboard:** everything works with Tab, arrow keys, Enter and Escape. Alt with an arrow key,
   or Super with H, J, K or L, moves between the rows of the page: session and power, users, password,
   keyboard buttons. Up and down go to the first control of a row. On the users, left and right change
   user. They also work in the session list and the power menu. It has the system's layout, and the
   password box says so while Caps Lock is on. See "Keyboard layout".
8. **Look:** dark, with Adamite's turquoise. Readable and touch-friendly at every size from a 7-inch
   1080p screen to a 27-inch 4K monitor.
9. **Clock:** the time, large, in the top center, with the date below it. 24 hours, in the system's
   time zone.
10. **Screen off:** after two minutes without anyone there. See "Turning the screen off".

### Should have

- **Battery and network:** built. Icons in the top right for the charge and the Wi-Fi signal, or the cable.
  They only show the state, so there's no way to choose a network. What a device doesn't have stays
  hidden. They come from UPower and NetworkManager, which both run in the image and let any user read
  this (checked). No volume: each user has their own sound server, so it wouldn't be theirs.
- A button that shows the keyboard layout and changes it, for people who use more than one.
- Names on every control, so a screen reader could use them.

### Left out on purpose

Themes, wallpaper syncing, plugins, X11 sessions, remote login and automatic login.

## Cage and the touch keyboard

- `data/adamite-greeter-session` starts Cage and the greeter at the same time. Inside Cage,
  `data/adamite-greeter-screen` sets the scale and tells the greeter the display's name. It uses phoc's
  rule, which gives 2 for a 7-inch 1080p screen and 1 for a 27-inch 4K monitor, if the screen reports its
  real size. The layout and the keyboard work at both. A test checks the rule. A screen plugged in later
  stays at 1.
- Start Cage with `-m last`. By default it stretches the window across all screens (checked in its
  source). With it, only one screen is used and the others stay off (checked).
- Start it with `-s`, or Ctrl+Alt+F2 doesn't reach a text login. That's the only shortcut Cage has
  (checked in its source). Escape also quits it in debug builds, but not in Fedora's (checked).
- Cage ends when `adamite-greeter-screen` has, and that ends when the greeter has, because nobody reads
  its output any more. If Cage ends first, so does the greeter. greetd's stop signal only reaches the
  launcher, which passes it on (all checked).
- Cage only reports touch when there's a touchscreen (checked in its source). The greeter uses that to
  decide whether the keyboard starts open.
- Unlike phoc, Cage doesn't turn the picture on screens built in sideways (checked in its source). The
  2023 ROG Ally shouldn't need it, but some other handhelds do.
- Scroll the carousel only once it has a size. Before that it sometimes stops at the first user and
  reports them as chosen, about 1 start in 8 (checked).
- The keyboard and the PIN pad are as wide as the screen and 37% of its height, so the keys keep their
  shape: 200 pixels on the 7-inch screen, where a letter is about 15 by 8 mm, and 400 on a 1080p one at
  scale 1. The text has three sizes, in `src/style.css`.
- Don't use `adw::Breakpoint` for the layout. It drops the focus when it applies (checked).
- A `GtkButton` also acts when the finger lifts, so keys have their own gesture and leave `clicked`
  alone. With both, every key types twice (checked).
- A letter is typed when the finger lands, and choosing an accent replaces it. GTK's long press gesture
  can't do this: it ends as soon as the finger slides (checked in its source).
  The bubble must ignore touch and the pointer, or Cage stops sending the finger to the key once it slides
  onto the bubble (checked).

Touch works in a VM with a pretend touchscreen: typing with two overlapping fingers, accents and swiping
(checked). Not tested yet: a real touchscreen and real graphics hardware.

## Game controllers

Everything works with a controller alone. While the keyboard is closed, the D-pad or the left stick moves
around the page by the same rows as Alt with the arrow keys, A presses what has the focus, and B closes
the session list or the power menu. On the password, A opens the keyboard. So does Menu from anywhere.

The keyboard and the PIN pad have their own buttons, which the keys show while a controller is connected.
Menu switches between the two, and B closes them.

On the letters, the D-pad moves a white frame over the keys and A presses the one inside. Holding the D-pad
keeps moving, and the edges lead to the other side. These work from anywhere:

| Key | Button | Key | Button |
|---|---|---|---|
| Shift | LT | Backspace | X, repeats when held |
| Symbols | LB | Space | Y |
| Enter | RT | | |

Pressing LT twice locks shift. The PIN pad has the same buttons for the digits as in Windows:

| Key | Button | Key | Button |
|---|---|---|---|
| 1, 2, 3, 4 | D-pad up, left, down, right | 9, 0 | Y, X |
| 5, 6 | LT, RT | Backspace | View |
| 7, 8 | LB, RB | Enter | A |

- The first time, a controller opens the PIN pad, which has a button for every key. On a touchscreen the
  letters are already open.
- The left stick works like the D-pad, except on the PIN pad, where every direction is a digit. It has to go
  far to count, and the kernel says how far it can go, because every controller differs.
- On the PIN pad, a key doesn't light up when its button is pressed, or someone watching could read the
  number. On the letters the frame can't be hidden. Enter moves it back to the g, so it doesn't stay on the
  last letter.
- Not built: accents, which need a finger.
- Cage doesn't pass controllers on, so `gamepad.rs` in adamite-keyboard reads them from the kernel, in `/dev/input`. systemd
  lets the user of the active screen do that. No right or package was added.
- It looks for new ones every 2 seconds. SELinux doesn't let the greeter watch that folder (checked in a VM).
- The kernel keeps sending after a switch to a text login, so the greeter ignores buttons then.

## Turning the screen off

- After two minutes without a touch, a key, the mouse or a controller, `wlr-randr` turns the screen off. Any
  of them turns it on again, and does nothing else: nobody could see what they pressed.
- What's typed stays, as everywhere else. The session list and the power menu close.
- If it doesn't turn on, the next key or touch tries again. The greeter looks at whether there's a screen, not
  at what it asked for last, so it can't keep ignoring keys while one is on.
- Without a screen Cage doesn't tell the window about the mouse (checked in a VM), only its own idle
  detection. `swayidle` listens to that. That's why it's a dependency: 42 KB, and it needs nothing that isn't
  in the image. It only runs while the screen is off.
- GTK makes up mouse movements after drawing, for example when the clock changes. They have no time, and don't
  count.
- During a text login the greeter leaves the screen alone.
- The device doesn't go to sleep by itself. The power menu does that.

## Lock screen

`adamite-lock` shows the login window on top of a running desktop. The greeter can't do that itself: greetd only
runs it while nobody is logged in.

- It uses the Wayland protocol ext-session-lock-v1, which Hyprland, Niri and labwc have. Plasma doesn't let other
  programs lock it, and keeps its own lock screen. There this gives up without locking.
- The desktop does the locking. If the program crashes, the screen goes black and stays locked (checked with
  labwc), and `adamite-lock.service` starts it again. Hyprland refuses that second start unless
  `misc:allow_session_lock_restore` is on (both checked). Without it, only a text login gets out.
- Different from the greeter: only the user who locked, no sessions, and only Sleep in the power menu, because a
  passer-by could lose someone's open work. The desktop turns the screen off, not this.
- Every monitor has a window. The page is on the one that gets the keys, and moves when that changes or when
  the monitor is unplugged. What was typed stays (checked).
- `src/pam.rs` answers like greetd, over a socket pair inside the program, so `ui.rs` treats both the same. PAM's
  settings are in `data/adamite-lock.pam`. pam_unix checks the user's own password through its own helper, so we
  need no rights. Without that file it doesn't lock, because nothing could unlock it.
- Escape before the first answer doesn't reach PAM, which would count it as a wrong password.
- Lock with `systemctl --user start adamite-lock`. It returns once the screen is locked, and logind's `LockedHint`
  is set by then. Doing it twice does nothing (all checked). Don't run the program directly: the service has the
  settings that `adamite-greeter-session` has for the greeter.
- `adamite-lock-watch.service` runs `swayidle`, to lock for `loginctl lock-session` and before sleep (both
  checked). Only turn it on where no other lock screen does this: with Noctalia running, Noctalia got there first
  and ours was refused (seen on labwc).
- It takes controllers for itself, so a game behind it gets nothing.
- It's a second program because its libraries made the greeter start about 3 ms slower. The linker still
  gives the greeter `gtk4-layer-shell`, which costs about 1 ms, so that package is needed for both.

Limits:

- `gtk4-layer-shell` doesn't show popups on a locked screen (checked in its source). adamite-keyboard shows the
  accents inside the window since 0.1.1, because our page is a `gtk::Overlay` (checked). The menu of the password
  box stays invisible.
- `loginctl unlock-session` does nothing.
- If it can't be unlocked, a text login on Ctrl+Alt+F2 can end the session, and its open work with it.

Still to do in Adamite: Noctalia locks the screen there. Turn its lock screen off, which also turns off its locking
for logind and before sleep. Point its session menu, idle lock and the desktops' shortcuts here, turn on
`adamite-lock-watch.service` and Hyprland's setting, and let `adamite nap` ask logind instead of Noctalia.

## Keyboard layout

- Cage only knows US, unless the `XKB_DEFAULT_*` variables say otherwise. A right password would then come
  out wrong on a Brazilian or German keyboard. So `data/adamite-greeter-session` sets them first.
- It reads `/etc/vconsole.conf`, where `localectl` saves the layout, or else
  `/etc/X11/xorg.conf.d/00-keyboard.conf`, where the installer does (checked). Without either it's US. Only
  plain names are taken, and nothing in the files runs.
- A layout that doesn't exist counts as none. With one, Cage ignores the keyboard, even Ctrl+Alt+F2 (checked
  in a VM).
- With several layouts the first one counts, and the shortcut saved with them switches.
- All this takes about 4 ms.
- The touch keyboard and controllers type characters, not keys, so neither the layout nor Caps Lock
  changes them.
- Cage doesn't say when a keyboard is unplugged. If Caps Lock was on, its label stays until the next key.

## Starting fast

Measured on 2026-12-14 on a 2023 laptop, without a real screen. `./bench.sh` repeats the new ones.

| From greetd starting the launcher to the first picture | Before | Now |
|---|---|---|
| Everything in memory | 522 ms | 65 ms |
| Nothing in memory, as after turning the computer on | 1164 ms | 178 ms |
| A whole boot in a VM, from greetd starting, with its own login | 1.9 s | 0.5 s |

What made the difference, largest first:

- **No graphics card.** Drawing this window takes a few milliseconds, but loading the drivers took over
  100 in the greeter (`GSK_RENDERER=cairo`) and 50 in Cage, or 260 from the disk (`WLR_RENDERER=pixman`).
  The price: GTK then redraws the whole window for every change, a bug it has with two buffers (checked in
  its source). A key shows up about 8 ms later. Sliding still reaches 120 pictures a second, except for the
  power menu's fade on a 4K screen, with about 94.
- **Cage only does this if all connected screens are on one card.** Otherwise the picture would have to go
  from one card to the other without a driver, and many can't show that. NVIDIA is the case to fear. Then
  the launcher leaves Cage alone, which takes about 50 ms more, or 260 from the disk. With one card it
  also hides the others from Cage, so a monitor plugged into those during the login stays off.
- **No other programs.** GTK started the desktop portal, gvfs, dconf and the accessibility bus, and would
  wait up to 25 s for a portal that hangs. All are off now.
- **Cage and the greeter start together.** The greeter loads its libraries, the users and the sessions, and
  begins the last user's login, while Cage starts.
- **A small style sheet.** Reading all of libadwaita's took 35 ms. `src/adwaita.css` has the 156 of its rules
  that can apply here, from version 1.10. `GTK_THEME` names a theme that doesn't exist, which stops
  libadwaita from loading its own.
- **The first picture is final.** The window is laid out for the screen's size before it opens. The touch
  keyboard is made right after that picture, or before it if there's a touchscreen.
- Smaller ones: simple pictures instead of `adw::Avatar`, no font hinting, and naming the dot that hides
  the password, which GTK otherwise looks for in several fonts.

**The accessibility bus is off**, so a screen reader can't read the window. None could be started here
anyway, and every control still has its name. Take out `GTK_A11Y=none` when that changes. It costs 16 ms.

Not worth it: loading the fonts early (1 ms), reading the libraries ahead (no gain), and starting before
Plymouth ends, which greetd's service decides.

## Talking to greetd

From greetd-ipc(7) (checked):

- The socket path is in `GREETD_SOCK`.
- Each message is a 32-bit length in native byte order, then UTF-8 JSON.
- Requests: `create_session` (username), `post_auth_message_response` (optional response),
  `start_session` (cmd, env), `cancel_session`.
- Responses: `success`, `error` (`auth_error` or `error`) and `auth_message` (`visible`, `secret`,
  `info` or `error`).
- The session starts only after the greeter exits.

Rules for the code:

- **Don't assume one password question.** PAM can send any number of messages, in any order. An
  expired password can ask for the old one and then the new one twice. greetd 0.10.3 doesn't get that
  far, though: it never calls PAM's password change, so the login just fails with `NEW_AUTHTOK_REQD`
  (checked). The greeter tells the user to change the password from a text login.
- Answer `info` and `error` messages without a response, after showing them.
- After an `auth_error`, start a new session before trying again. greetd keeps the failed one until
  `cancel_session`, and refuses a new one until then (checked in its source).
- Never block the window while waiting for greetd.
- Read exactly the announced number of bytes, since a reply can arrive in pieces. Refuse absurd lengths.
- Parse `Exec` as the Desktop Entry specification says and pass it as a list. greetd joins that list
  with spaces and runs it with `sh -c` (checked in its source), so quote every argument.
- Set `XDG_SESSION_TYPE=wayland`, plus `XDG_CURRENT_DESKTOP` and `XDG_SESSION_DESKTOP` based on the
  session file.

Sessions in the image today (checked):

| Name | Exec | DesktopNames |
|---|---|---|
| Hyprland | `/usr/bin/start-hyprland` | `Hyprland` |
| labwc | `labwc` | `labwc;wlroots` |
| Niri | `niri-session` | `niri` |

## Building

Adamite has no Rust, so everything runs in a container described by `Containerfile.dev`.

- `./try.sh` builds the greeter and opens it in a window with Cage and greetd, all in a
  container. Its users are in `Containerfile.dev`. Everyone's password is `password`, except for
  `guest`, who has none. It doesn't use `greetd-fakegreet`, which only accepts one user.
- To check a change:

```sh
podman build -t adamite-greeter-dev -f Containerfile.dev .
podman run --rm --security-opt label=disable -v "$PWD:/w" -w /w \
    -v adamite-greeter-cargo:/root/.cargo adamite-greeter-dev \
    sh -c 'cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test'
```

- `./bench.sh` measures the speed, in the same container, and fails if the greeter got slow.
- `./lock-test.sh` locks and unlocks a desktop in the same container, with real PAM. With a folder as its
  argument, it puts pictures of the lock screen there.

To install: `target/release/adamite-greeter`, `data/adamite-greeter-session` and `data/adamite-greeter-screen`
go in `/usr/bin`, and `data/adamite-greeter.conf` in `/usr/lib/tmpfiles.d`. They need `greetd`, `cage`,
`wlr-randr`, `swayidle` and `awk`. For the lock screen, `target/release/adamite-lock` goes in `/usr/bin`,
`data/adamite-lock.pam` in `/etc/pam.d/adamite-lock`, and the two `data/adamite-lock*.service` files in
`/usr/lib/systemd/user`. It needs `gtk4-layer-shell` and `pam`, and `pam-devel` and `gtk4-layer-shell-devel` to
build. `cargo test` uses PAM's modules. "Fingerprint" says where its two files go.

The license is AGPL 3.0 only, in `LICENSE`. Two parts keep their own: `src/adwaita.css` (LGPL 2.1 or later,
from libadwaita) and the logos in `data/desktops/`.

| File | Job |
|---|---|
| `src/main.rs`, `src/bin/adamite-lock.rs` | The two programs. `src/lib.rs` is what they share |
| `src/ui.rs` | The window, and the conversation with greetd |
| `src/lock.rs`, `src/pam.rs` | Locking the screen, and checking the password to unlock it |
| `src/status.rs` | The battery and network icons |
| `src/greetd.rs` | greetd's protocol |
| `src/sessions.rs`, `src/users.rs` | What can be chosen |
| `src/state.rs` | The last choices, in `~greetd/.local/share/adamite-greeter/state.json` |
| `src/style.css`, `src/adwaita.css` | The look: our own, and the part of libadwaita's that is needed |
| `data/adamite-greeter-session` | What greetd runs: starts Cage and the greeter, set up to be fast |
| `data/adamite-greeter-screen` | What Cage runs: sets the scale and tells the greeter the display |
| `data/adamite-greeter.conf` | Creates the folder for the last choices at boot |
| `data/adamite-lock.service`, `data/adamite-lock-watch.service` | The lock screen, and what starts it before sleep |
| `data/adamite-lock.pam` | How PAM checks the password to unlock |
| `data/adamite-greeter.pam`, `data/adamite-lock-fingerprint.pam` | How PAM asks for a finger |
| `lock-test.sh`, `lock-test.py` | Tests for the lock screen |
| `tests/launcher.rs` | Tests for these two scripts |
| `bench.sh`, `bench.py` | The speed test |
| `pretend-status.py` | The battery and Wi-Fi in `try.sh`, which has no real ones |
| `data/desktops/` | Desktop logos, built into the program. `SOURCES.md` has their licenses |

## Security

- Run as the unprivileged `greetd` user, and the lock screen as whoever locked it. Ship no setuid file, polkit rule or root helper.
- Never log, save or print a password or a PAM response, including in debug mode and crash reports.
- The password field keeps its text until Escape, also after switching users or a wrong password. This
  was asked for. It means a typed password stays in memory, and behind the show button, if someone walks
  away. It's cleared when PAM asks another question, which may show its answer on screen.
- The touch keyboard is in the same process, so no other program sees the password. It must not
  remember, suggest or log what was typed. Don't save that someone uses the PIN pad either: it would tell
  that their password is a number.
- Nobody may reach a terminal or another program from the login screen. Switching to a text login is the
  only exception.
- Cage has no option to turn off X11 programs. It only starts Xwayland if one connects (checked in its
  source), and the greeter never does.
- Treat usernames, session files and the saved state as untrusted. A damaged state file must mean
  default settings, not a crash.
- Write the state file atomically, readable only by the `greetd` user.
- Don't reveal whether an account exists beyond what the user list shows.
- SELinux stays enforcing. Don't ship a policy change without showing that it's needed.

## Fitting into Adamite

- greetd's account on Fedora is `greetd`, with its home in `/var/lib/greetd` (checked).
- The image empties `/var` as its last build step, so the package has a `tmpfiles.d` entry for the state
  folder.
- greetd's configuration is `/etc/greetd/config.toml`, and comes from Adamite. The command is
  `systemd-cat -t adamite-greeter adamite-greeter-session`, as user `greetd` on virtual terminal 1. So if the
  window doesn't open, `journalctl -b -t adamite-greeter` says why (checked).
- greetd loads `/etc/profile` before the greeter, which takes about 35 ms (checked). Don't turn that off with
  `source_profile`: it would also be off for the sessions, and they get the paths for Nix and Homebrew from
  it.
- greetd gives up when the greeter fails five times in a row. Adamite then opens a text login on the same
  screen (checked).
- Switching to a text login with Ctrl+Alt+F2 and back works (checked in a VM).
- `/etc/pam.d/greetd` on Fedora already calls `pam_oo7`, which unlocks the keyring with the login
  password (checked). greetd with tuigreet worked in the VM with the keyring, SELinux and all three
  desktops.
- `greetd-selinux` has to be installed along with greetd. The package requires both.
- It's a signed RPM from [adamite-pkgs](https://github.com/AdamiteLinux/adamite-pkgs), built from a pinned release. The
  README there says how to make a new version.
- Only Adamite's experimental image uses it. The normal one keeps Plasma's login screen, so people can still
  switch between it and Anatase.

## Fingerprint

The button next to the password box starts the reader, on the login and the lock screen. It only shows if fprintd
finds a reader, which is asked after the first picture. Saving a finger is the desktop's job (`fprintd-enroll`).

- It needs `fprintd` and `fprintd-pam`, about 2 MB. Without them there is just no button.
- greetd handles one attempt at a time, and holds a lock while PAM works (read in its source, 0.10.3). So a finger
  and a password can't be checked side by side, and a waiting reader can't be cancelled. That's why there's a button,
  and why the reader gives up after 10 seconds without a finger, or 3 wrong ones. A password entered meanwhile is
  sent after that.
- Login: `data/adamite-greeter.pam` goes in `/etc/pam.d/adamite-greeter`, and greetd's configuration needs
  `service = "adamite-greeter"` under `[general]`. greetd can't pass on which method was chosen, so the greeter
  writes the user into `/var/lib/greetd/.local/share/adamite-greeter/fingerprint` just for that attempt, and PAM only
  asks for a finger if the user is in there. The file can't let anyone in: the finger still has to match.
- Without that setting the button still shows, but only says that there was no finger to compare with.
- Lock screen: `data/adamite-lock-fingerprint.pam` goes in `/etc/pam.d/adamite-lock-fingerprint`. `pam.rs` checks the
  finger while the password question stays open, so a wrong finger doesn't count as a wrong password.
- A fingerprint carries no password, so the keyring stays locked after such a login.
- Don't combine this with `authselect enable-feature with-fingerprint`. That puts the reader before the password in
  `system-auth`, which both of our PAM setups include, so every login would first wait for a finger (read in
  authselect's template, not tried). Adamite's readme suggests that command.
- Checked with the real greetd and `pam_fprintd` and a pretend fprintd (`pretend-status.py`, also in `./try.sh`):
  right, wrong and no saved finger, and a password typed meanwhile. Not checked: a real reader, SELinux (greetd has to
  read that file), and polkit, which has to let the lock screen's service use the reader.
- The 2023 ROG Ally ships with one of two sensors:

| Sensor | USB ID | State with libfprint 1.94.100 |
|---|---|---|
| EgisTec | `1c7a:0588` | Supported, but reports differ. [One owner](https://gitlab.freedesktop.org/libfprint/libfprint/-/merge_requests/545) has it working, [another](https://gitlab.freedesktop.org/libfprint/libfprint/-/issues/909) can enroll but nothing is saved |
| FocalTech | `2808:a753` | Not supported |

To find out which one a device has: `lsusb | grep -iE '1c7a|2808'`.

## Tests it has to pass

1 and 2 pass. 3 works. In a container with real greetd and PAM these also worked: a wrong password and
then the right one, an expired password, picking another user, logging in with only the touch keyboard
(by clicking), and remembering the last user and session.

4 passed on 2026-12-14, in a VM installed from an ISO with this greeter, with an encrypted disk, Secure Boot
and SELinux enforcing. Earlier VM tests also covered two graphics cards. 5 is still to do.

1. **Protocol:** automated tests against a fake greetd socket, covering split replies, several
   questions, an expired password, errors and a closed connection.
2. **Parsing:** automated tests for session files and for missing or damaged state files.
3. **By hand, no logout needed:** `./try.sh`.
4. **In a VM** installed from the Adamite ISO, with Secure Boot and SELinux enforcing:
   - log in to Hyprland, labwc and Niri
   - the last user and session are remembered after a restart
   - the keyring is unlocked after login
   - log in using only a simulated touchscreen, with a password that has capitals, digits and symbols
   - a physical keyboard works, with the touch keyboard open and closed
   - no shortcut opens a terminal or another program, and switching to a text login works
   - a wrong password, then the right one
   - no failed services and no new SELinux denials
   - if the greeter crashes, there's still a way to log in
5. **On real hardware:** the 2023 ROG Ally and a laptop with NVIDIA graphics. Measure the time from
   greetd starting to a usable window.
6. **The lock screen.** `./lock-test.sh` passes. On 2026-12-31 these passed in a VM started from an Adamite image
   (not installed from the ISO, no Secure Boot), with SELinux enforcing and no denials, on Hyprland, Niri and
   labwc: a wrong and a right password, a crash, a text login meanwhile, unlocking with only a simulated
   touchscreen, `loginctl lock-session`, and locking before sleep and unlocking after it. Sleep was the kernel's
   `pm_test`, which only puts the devices to sleep. Fingerprints passed on Hyprland with a pretend reader, for
   logging in and unlocking. Still to do on real hardware: real sleep, and whether the picture comes back after it
   (the VM's graphics lose it, also when nothing is locked), a real reader, unplugging a monitor, and a controller
   with a game behind the lock.

## Open questions

- **Recovery without a keyboard:** greetd can restart the greeter, and a text login is the fallback,
  but neither helps on an Ally if the window never opens. What should happen then?
- **Scaling:** does the Ally's screen report its real size, so that the launcher picks scale 2?
- **Several monitors:** which one does `-m last` pick, and is that the right one? What if it is
  switched off?
- **Touch keyboard layouts:** it's QWERTY only, with accents on held letters. Is that enough?

Outside this project, but needed for the Ally: the disk passphrase and the one-time Secure Boot key
step both come before the login window, and will probably need a USB keyboard for now.
