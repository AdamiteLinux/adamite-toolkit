# AGENTS.md

adamite-greeter is a graphical, touch-friendly login window for Adamite. It runs on greetd, inside the
Cage compositor, and has its own touch keyboard. The same window is also the lock screen, as a second
program, `adamite-lock`, that runs inside the desktop. It is written in Rust with GTK 4 and
libadwaita (gtk4-rs bindings).

Read [HANDOFF.md](HANDOFF.md) before starting work. It holds the full requirements, the checked facts
and the open questions. This file is the short list of rules. If a decision changes, update both.

Adamite has no Rust, so build in the container: see "Building" in HANDOFF.md. Run `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings` and `cargo test` before calling a change done, and look at
interface changes with `./try.sh`. Run `./lock-test.sh` after changing the window, `src/lock.rs` or `src/pam.rs`.

## Screens

The same window has to work on every screen size in this range, always 16:9. These are the two ends:

| Screen | Resolution | Density | Input |
|---|---|---|---|
| 7-inch touchscreen (2023 ROG Ally) | 1920×1080 | about 315 PPI | Touch, no keyboard |
| 27-inch monitor | 3840×2160 | about 163 PPI | Keyboard and mouse |

- The small screen is the denser one. Never pick sizes from the resolution alone: something sized
  well in pixels on the monitor is about half as big on the 7-inch screen.
- Everything, including the open touch keyboard, must fit on the 7-inch screen without covering the
  focused field. Keys and buttons must be easy to hit with a finger.
- On the 27-inch monitor, keep the content at a sensible width instead of stretching it. Only the touch
  keyboard fills the whole width, and its height and text grow along.
- Use layouts that adapt, not fixed positions or one layout per device.
- Make every control touch-friendly at every size. Nothing may depend on hover, right-click or a
  physical keyboard.
- Check every interface change at both ends of the range and at a laptop size in between, with touch
  only and with keyboard only.
- `data/adamite-greeter-screen` picks the scale from the screen size: 2 at 7 inches, 1 at 27 inches.
  Cage doesn't do this by itself. Don't hard-code a scale in the greeter.

## Scope

- Build the "Must have" list in HANDOFF.md first.
- Don't add themes, wallpaper syncing, plugins, X11 sessions, remote login or automatic login.
- No Qt. No new dependency, crates included, without a reason written in HANDOFF.md.
- The touch keyboard is built in, from our own library adamite-keyboard. Don't add Stevia, `ibus` or Maliit, and
  don't run that library's program here.

## Cage and the touch keyboard

- Opening or closing the keyboard must not move anything but its own button, which rides on top of it.
  The greeter always keeps its room free.
- Keys act when pressed, not when released, and have no gaps between them. Fast typing depends on it.
  Only choosing an accent waits for the release, and then it replaces the letter already typed.
- The keyboard must reach every printable ASCII character. A test in adamite-keyboard checks this.
- No control outside the password box may take the focus when pressed (`set_focus_on_click(false)`), or
  typing on a physical keyboard afterwards would do nothing.
- `data/adamite-greeter-session` starts Cage. It has to be with `-m last`, or the window is stretched across
  all screens, and with `-s`, or there is no way to a text login.

## Speed

- The first picture has to be complete, and comes within 70 ms of greetd starting the launcher on a 2023
  laptop. Run `./bench.sh` after changing how the greeter starts or draws. It fails if that got slower or
  if another program was started.
- The settings in `data/adamite-greeter-session` are most of the speed. "Starting fast" in HANDOFF.md says
  what each one does.
- No `adw::Application`: it connects to the session bus, which starts other programs.
- `src/adwaita.css` holds only the part of libadwaita's style that this window needs. A new kind of widget
  looks plain until its rules are copied there.

## Security

- The greeter runs as the unprivileged `greetd` user and never checks passwords itself. Only the lock
  screen does, as the user who locked it, through PAM. Ship no setuid file, polkit rule or root helper.
- Never log, save or print a password or PAM response, including in debug output and crash reports.
  The password field keeps its text until Escape, also after switching users or a wrong password.
  Clear it when PAM asks another question, which may show its answer on screen.
- The touch keyboard must not remember, suggest or log what was typed, nor save who uses the PIN pad.
  The same goes for game controller buttons. Don't light up the key they press on the PIN pad. On the
  letters, the frame that shows where the controller is has to leave the last letter after Enter.
- Nothing on the login screen may open a terminal or another program.
- Treat usernames, session files and the state file as untrusted. Damaged state means default
  settings, not a crash.
- Write the state file atomically, readable only by `greetd`.
- Don't reveal whether an account exists beyond what the user list shows.
- Don't ship an SELinux policy change without showing that it's needed.

## Lock screen

- The desktop keeps the screen locked, not our window. Only call `unlock` after PAM said yes. Every other way
  to end, crashes included, must leave the screen locked.
- Never lock when unlocking can't work, for example without PAM's `adamite-lock` file.
- `ui.rs` must not use `lock.rs`, `pam.rs` or `gtk4_session_lock`: the greeter would then load their libraries
  and start slower.
- Popups don't show on a locked screen. Put what has to be seen in the window or in an `adw::Dialog`.
- The page moves between windows when a monitor comes or goes. Don't tie anything to one window.
- Don't offer power off or restart there: whoever walks by could lose someone's open work.

## greetd and sessions

- Never block the GTK main loop while waiting for greetd. `Client` blocks, so `ui.rs` calls it on
  another thread, with `wait`.
- PAM can send any number of messages in any order. Never assume a single password question.
- Show `info` and `error` messages, then answer them without a response.
- After an `auth_error`, start a new session before trying again.
- Messages are a 32-bit native-endian length, then UTF-8 JSON. Replies can arrive in pieces, so read
  exactly the announced length, and refuse absurd lengths.
- Parse `Exec` as the Desktop Entry specification says and quote every argument, because greetd runs the
  command with `sh -c`.
- The session starts only after the greeter exits.
- greetd can't cancel while PAM waits for a finger. Only start the reader when someone presses its button, and
  keep its timeout in `data/*.pam` short.

## Interface

- Everything must work with touch alone, with Tab, arrow keys, Enter and Escape alone, and with a game
  controller alone (`navigate`).
- What turns the screen on must not do anything else. New ways to press something have to ask `wake` first,
  and what opens on top of the window needs `wake_from`.
- Alt with an arrow key, or Super with H, J, K or L, moves around the page. Add new controls to the rows in
  `move_focus`, and call `on_direction` for anything that opens on top of the window.
- Dark, with Adamite's turquoise.
- Give every control an accessible name.

## Tests

- Protocol changes need automated tests against a fake greetd socket: split replies, several
  questions, an expired password, errors and a closed connection.
- Parsing changes need tests for session files and for missing or damaged state files.
- To try the window without logging out, use `./try.sh`.
- VM and hardware tests are listed in HANDOFF.md. Say which ones you did not run.
