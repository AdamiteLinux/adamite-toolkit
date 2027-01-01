//! The login window and the conversation behind it.

use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use adamite_keyboard::gamepad::{self, Button};
use adamite_keyboard::keyboard::{self, GAMEPAD, LETTERS_VIEW, PIN_VIEW, Press};
use adw::prelude::*;
use gtk::{DirectionType, gdk, gio, glib, pango};

use crate::greetd::{Client, Error, Reply};
use crate::sessions::{self, Session};
use crate::state::State;
use crate::status;
use crate::users::{self, User};

const SESSIONS: &str = "/usr/share/wayland-sessions";
const DEFAULT_SESSION: &str = "hyprland";
/// The screen turns off after this long without a touch, a key, the mouse or a controller.
const IDLE: Duration = Duration::from_secs(120);

struct Ui {
    /// The one with the page. While the screen is locked, every monitor has a window.
    window: RefCell<adw::Window>,
    /// Everything in the window.
    page: gtk::Overlay,
    /// Set when this unlocks the screen of a running session, instead of starting one.
    lock: Option<Box<dyn Lock>>,
    connect: Connect,
    carousel: adw::Carousel,
    /// One for each of `users`, in the same order.
    faces: Vec<gtk::Button>,
    previous: gtk::Button,
    next: gtk::Button,
    session: gtk::DropDown,
    /// Shows the question when the empty entry can't.
    prompt: gtk::Label,
    /// The entry with the peek button on top.
    field: gtk::Overlay,
    entry: gtk::Entry,
    peek: gtk::ToggleButton,
    /// Uses the fingerprint reader. Hidden without one.
    finger: gtk::Button,
    submit: gtk::Button,
    message: gtk::Label,
    power: gtk::Button,
    /// Opens and closes the touch keyboard.
    keyboard: gtk::Button,
    /// Switches the open keyboard between letters and the PIN pad.
    view: gtk::Button,
    /// The touch keyboard.
    keys: gtk::Revealer,
    users: Vec<User>,
    /// The chosen one of `users`.
    selected: Cell<usize>,
    sessions: Vec<Session>,
    state: RefCell<State>,
    state_path: PathBuf,
    client: RefCell<Option<Client>>,
    /// The login that began before the window, until its answer is shown.
    login: Cell<Option<Login>>,
    /// A request is on its way, so greetd can't take another one.
    busy: Cell<bool>,
    /// Shows that it takes long, if `busy` lasts.
    wait: RefCell<Option<glib::SourceId>>,
    /// PAM is waiting for an answer.
    asking: Cell<bool>,
    /// PAM is waiting for a finger, not for an answer.
    scanning: Cell<bool>,
    /// Enter was pressed on a password meanwhile.
    entered: Cell<bool>,
    /// PAM accepted the user without asking anything, and the arrow hasn't been pressed yet.
    ready: Cell<bool>,
    /// The last touch, key, or anything else from a person.
    used: Cell<Instant>,
    /// The name and scale of the screen that was turned off last.
    screen: RefCell<Option<(String, f64)>>,
    /// The screen is being turned off or on.
    switching: Cell<bool>,
    /// Waits for the mouse while the screen is off.
    mouse: RefCell<Option<gio::Subprocess>>,
}

/// What the window shows, and the login of the last user, which is already on its way.
pub struct Start {
    users: Vec<User>,
    selected: usize,
    sessions: Vec<Session>,
    state: State,
    state_path: PathBuf,
    connect: Connect,
    login: Option<Login>,
}

/// Keeps the desktop hidden until the password is right.
pub trait Lock {
    /// Locks the screen, and gets a window for every monitor, also for those plugged in later.
    fn lock(&self, window_for: Box<dyn Fn(&gdk::Monitor) -> adw::Window>);
    fn unlock(&self);
}

/// Connects to what checks the password.
type Connect = fn() -> Result<Client, Error>;

/// The answer is only good for the user it names.
type Login = JoinHandle<Result<(Client, String, Reply), Error>>;

/// Doesn't need GTK, so it can run while GTK starts.
pub fn prepare() -> Start {
    let mut users = users::load();
    let state_path = glib::user_data_dir().join("adamite-greeter/state.json");
    let state = State::load(&state_path);
    // Or this login would ask for a finger, if the greeter was killed while the last one did.
    let _ = std::fs::remove_file(finger_list(&state_path));
    let selected = users::center(&mut users, &state.last_user);
    Start {
        login: users.get(selected).map(|user| log_in_early(connect, user)),
        sessions: sessions::load(Path::new(SESSIONS)),
        users,
        selected,
        state,
        state_path,
        connect,
    }
}

/// The same for unlocking, which only the user running this can do.
pub fn prepare_lock(connect: Connect) -> Start {
    let me = users::me();
    Start {
        login: Some(log_in_early(connect, &me)),
        sessions: Vec::new(),
        users: vec![me],
        selected: 0,
        state: State::default(),
        // Nothing is saved. Only the list for the reader goes there.
        state_path: glib::user_runtime_dir().join("adamite-lock/state.json"),
        connect,
    }
}

fn log_in_early(connect: Connect, user: &User) -> Login {
    let user = user.name.clone();
    thread::spawn(move || {
        let client = connect()?;
        let reply = log_in(&client, &user, None)?;
        Ok((client, user, reply))
    })
}

fn connect() -> Result<Client, Error> {
    Client::connect(&std::env::var("GREETD_SOCK").map_err(|_| "GREETD_SOCK isn't set")?)
}

/// With `finger_list`, PAM asks for a finger before the password. adamite-greeter.pam looks into that file.
fn log_in(client: &Client, user: &str, finger_list: Option<&Path>) -> Result<Reply, Error> {
    // greetd refuses a new login while the last one, even a failed one, is there.
    client.cancel_session()?;
    let Some(list) = finger_list else {
        return client.create_session(user);
    };
    if let Some(folder) = list.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(list, user)?;
    let reply = client.create_session_with_finger(user);
    // PAM has read it before it says anything.
    std::fs::remove_file(list)?;
    reply
}

fn finger_list(state_path: &Path) -> PathBuf {
    state_path.with_file_name("fingerprint")
}

/// Does something slow on another thread.
async fn wait<T: Send + 'static>(slow: impl FnOnce() -> T + Send + 'static) -> T {
    gio::spawn_blocking(slow).await.expect("a thread failed")
}

pub fn open(start: Start, lock: Option<Box<dyn Lock>>) {
    let locking = lock.is_some();
    let Start {
        users,
        selected,
        sessions,
        state,
        state_path,
        connect,
        login,
    } = start;

    let carousel = adw::Carousel::builder().hexpand(true).build();
    let (faces, avatars): (Vec<_>, Vec<_>) = users.iter().map(face).unzip();
    for face in &faces {
        carousel.append(face);
    }
    let dots = adw::CarouselIndicatorDots::builder()
        .carousel(&carousel)
        .visible(users.len() > 1)
        .build();
    let previous = icon_button("go-previous-symbolic", "Previous user");
    let next = icon_button("go-next-symbolic", "Next user");
    for arrow in [&previous, &next] {
        arrow.add_css_class("circular");
        arrow.set_valign(gtk::Align::Center);
        arrow.set_visible(users.len() > 1);
        // Only for fingers and the mouse. The arrow keys do this in the carousel.
        arrow.set_focusable(false);
    }
    let people = row();
    people.append(&previous);
    people.append(&carousel);
    people.append(&next);
    let session = session_picker(&sessions);
    session.set_visible(!locking);

    let prompt = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .build();
    // This buffer keeps the text in memory that isn't swapped out.
    let entry = gtk::Entry::builder()
        .buffer(&gtk::PasswordEntryBuffer::new())
        .hexpand(true)
        .enable_undo(false)
        // What GTK would pick, after loading several fonts to look for it.
        .invisible_char('•'.into())
        // Or the menu offers GTK's emoji picker.
        .input_hints(gtk::InputHints::NO_EMOJI)
        .build();
    let peek = gtk::ToggleButton::builder()
        .icon_name("view-reveal-symbolic")
        .css_classes(["flat", "peek"])
        .halign(gtk::Align::End)
        .valign(gtk::Align::Center)
        .focus_on_click(false)
        .build();
    name(&peek, "Show password");
    // Synced from the start, or the first password would be shown.
    peek.bind_property("active", &entry, "visibility")
        .sync_create()
        .build();
    let submit = icon_button(
        "go-next-symbolic",
        if locking { "Unlock" } else { "Log in" },
    );
    submit.add_css_class("suggested-action");
    submit.set_focus_on_click(false);
    // A button on top of the field, not the field's own icon: Tab can't reach that one.
    let field = gtk::Overlay::builder().child(&entry).build();
    field.add_overlay(&peek);
    let caps_lock = gtk::Label::builder()
        .label("Caps Lock")
        .css_classes(["caps-lock"])
        .halign(gtk::Align::End)
        .valign(gtk::Align::Center)
        .can_target(false)
        .visible(false)
        .build();
    field.add_overlay(&caps_lock);
    let answer = row();
    answer.add_css_class("answer");
    warn_of_caps_lock(&caps_lock, &answer);
    let finger = icon_button("auth-fingerprint-symbolic", "Use fingerprint");
    finger.set_focus_on_click(false);
    finger.set_visible(false);
    answer.append(&field);
    answer.append(&finger);
    answer.append(&submit);
    let question = gtk::Box::new(gtk::Orientation::Vertical, 6);
    question.append(&prompt);
    question.append(&answer);
    let question = adw::Clamp::builder()
        .maximum_size(380)
        .child(&question)
        .build();

    let message = gtk::Label::builder()
        .justify(gtk::Justification::Center)
        .wrap(true)
        // Stays clear of the buttons on top of the keyboard on a 7-inch screen.
        .margin_start(190)
        .margin_end(190)
        .build();

    let form = gtk::Box::new(gtk::Orientation::Vertical, 6);
    form.append(&people);
    form.append(&dots);
    form.append(&question);
    form.append(&message);
    let form = adw::Clamp::builder()
        .maximum_size(800)
        .tightening_threshold(800)
        .child(&form)
        .vexpand(true)
        .valign(gtk::Align::Center)
        .build();

    session.set_valign(gtk::Align::Start);
    let power = corner_button("system-shutdown-symbolic", "Power");
    let buttons = row();
    buttons.set_valign(gtk::Align::Start);
    buttons.append(&status::new());
    buttons.append(&power);
    let clock = clock();
    let bar = gtk::CenterBox::builder()
        .start_widget(&session)
        .center_widget(&clock)
        .end_widget(&buttons)
        .build();

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&bar);
    content.append(&form);
    // Scrolls only if a long message doesn't fit above the touch keyboard.
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&content)
        .build();
    let keys = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .valign(gtk::Align::End)
        .build();
    // Grows along with the keyboard, under the button, so the button rides on top of it.
    let lift = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .child(&gtk::Box::new(gtk::Orientation::Vertical, 0))
        .build();
    keys.bind_property("reveal-child", &lift, "reveal-child")
        .sync_create()
        .build();
    let keyboard = corner_button("input-keyboard-symbolic", "Keyboard");
    let view = gtk::Button::builder()
        .label("PIN")
        .css_classes(["corner", "view"])
        .focus_on_click(false)
        .build();
    let view_place = badged(&view, &[keyboard::badge(Button::Menu)]);
    keys.bind_property("reveal-child", &view_place, "visible")
        .sync_create()
        .build();
    let (open, close) = (keyboard::badge(Button::Menu), keyboard::badge(Button::B));
    keys.bind_property("reveal-child", &open, "visible")
        .sync_create()
        .invert_boolean()
        .build();
    keys.bind_property("reveal-child", &close, "visible")
        .sync_create()
        .build();
    let keyboard_place = badged(&keyboard, &[open, close]);
    let on_top = row();
    on_top.set_halign(gtk::Align::End);
    on_top.set_margin_end(12);
    on_top.set_margin_bottom(12);
    on_top.append(&view_place);
    on_top.append(&keyboard_place);
    let corner = gtk::Box::new(gtk::Orientation::Vertical, 0);
    corner.set_halign(gtk::Align::End);
    corner.set_valign(gtk::Align::End);
    corner.append(&on_top);
    corner.append(&lift);
    // Keeps the keyboard's room free while it's closed, so the rest doesn't move when it opens.
    let room = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let below = gtk::Box::new(gtk::Orientation::Vertical, 0);
    below.append(&scroll);
    below.append(&room);
    let page = gtk::Overlay::builder().child(&below).build();
    page.add_overlay(&corner);
    page.add_overlay(&keys);

    let ui = Rc::new(Ui {
        window: RefCell::new(new_window(locking)),
        page,
        lock,
        connect,
        carousel,
        faces,
        previous,
        next,
        session,
        prompt,
        field,
        entry,
        peek,
        finger,
        submit,
        message,
        power,
        keyboard,
        view,
        keys,
        users,
        selected: Cell::new(selected),
        sessions,
        state: RefCell::new(state),
        state_path,
        client: RefCell::default(),
        login: Cell::new(login),
        busy: Cell::default(),
        wait: RefCell::default(),
        asking: Cell::default(),
        scanning: Cell::default(),
        entered: Cell::default(),
        ready: Cell::default(),
        used: Cell::new(Instant::now()),
        screen: RefCell::default(),
        switching: Cell::default(),
        mouse: RefCell::default(),
    });

    ui.select_session();
    ui.show_selected();
    ui.carousel.connect_position_notify(glib::clone!(
        #[strong]
        ui,
        move |_| ui.fade()
    ));
    ui.carousel.connect_page_changed(glib::clone!(
        #[strong]
        ui,
        move |_, i| ui.choose(i as usize)
    ));
    for (i, face) in ui.faces.iter().enumerate() {
        face.connect_clicked(glib::clone!(
            #[strong]
            ui,
            move |_| {
                if i == ui.selected.get() {
                    ui.focus_answer();
                } else {
                    ui.choose(i);
                }
            }
        ));
    }
    ui.previous.connect_clicked(glib::clone!(
        #[strong]
        ui,
        move |_| ui.choose(ui.selected.get().saturating_sub(1))
    ));
    ui.next.connect_clicked(glib::clone!(
        #[strong]
        ui,
        move |_| ui.choose(ui.selected.get() + 1)
    ));
    let arrows = gtk::EventControllerKey::builder()
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    arrows.connect_key_pressed(glib::clone!(
        #[strong]
        ui,
        move |_, key, _, _| {
            let i = ui.selected.get();
            match key {
                gdk::Key::Left => ui.choose(i.saturating_sub(1)),
                gdk::Key::Right => ui.choose(i + 1),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        }
    ));
    ui.carousel.add_controller(arrows);
    // The desktop does this itself while it's locked.
    if !locking {
        ui.turn_off_when_idle();
    }
    if let Some((list, rows, chosen)) = ui.session_list() {
        ui.wake_from(&list);
        // Or the first arrow key would go to the first row, not to the one next to the chosen one.
        list.connect_show(glib::clone!(
            #[weak]
            rows,
            #[weak]
            chosen,
            move |_| rows.scroll_to(chosen.selected(), gtk::ListScrollFlags::FOCUS, None)
        ));
        on_direction(
            &list,
            glib::clone!(
                #[strong]
                ui,
                move |direction| ui.move_in_list(direction)
            ),
        );
        // Or the list would keep the focus, and typing the password would do nothing.
        list.connect_closed(glib::clone!(
            #[strong]
            ui,
            move |_| {
                // Only once GTK has given the focus back to the list.
                let ui = ui.clone();
                glib::idle_add_local_once(move || ui.focus_answer());
            }
        ));
    }
    ui.entry.connect_activate(glib::clone!(
        #[strong]
        ui,
        move |_| ui.submit()
    ));
    ui.submit.connect_clicked(glib::clone!(
        #[strong]
        ui,
        move |_| ui.submit()
    ));
    ui.finger.connect_clicked(glib::clone!(
        #[strong]
        ui,
        move |_| ui.scan()
    ));
    let finger = ui.finger.clone();
    // After the first picture: this can start fprintd.
    glib::spawn_future_local(async move { finger.set_visible(status::has_finger_reader().await) });
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[strong]
        ui,
        move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            ui.entry.set_text("");
            ui.start_over();
            glib::Propagation::Stop
        }
    ));
    ui.entry.add_controller(keys);
    ui.keyboard.connect_clicked(glib::clone!(
        #[strong]
        ui,
        move |_| ui.keys.set_reveal_child(!ui.keys.reveals_child())
    ));
    let touch = gtk::GestureClick::builder()
        .touch_only(true)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    touch.connect_pressed(glib::clone!(
        #[strong]
        ui,
        move |_, _, _, _| ui.keys.set_reveal_child(true)
    ));
    ui.entry.add_controller(touch);
    ui.power.connect_clicked(glib::clone!(
        #[strong]
        ui,
        move |_| ui.power_menu()
    ));

    let add_keyboard = glib::clone!(
        #[strong]
        ui,
        #[strong]
        room,
        move || {
            let (keys, controller) = keyboard::new(glib::clone!(
                #[strong]
                ui,
                move |press| ui.press(press)
            ));
            let is_pin = |keys: &gtk::Stack| keys.visible_child_name().as_deref() == Some(PIN_VIEW);
            ui.view.connect_clicked(glib::clone!(
                #[weak]
                keys,
                move |_| keys.set_visible_child_name(if is_pin(&keys) {
                    LETTERS_VIEW
                } else {
                    PIN_VIEW
                })
            ));
            keys.connect_visible_child_name_notify(glib::clone!(
                #[strong]
                ui,
                move |keys| ui.view.set_label(if is_pin(keys) { "abc" } else { "PIN" })
            ));
            // The first time it's the PIN pad, where a controller has a button for every key.
            let opened = Cell::new(false);
            let press = glib::clone!(
                #[strong]
                ui,
                #[weak]
                keys,
                move |button, stick| match button {
                    Button::Released => controller(button),
                    _ if ui.wake() => {}
                    _ if ui.navigate(button) => {}
                    _ if !ui.keys.reveals_child() => {
                        if !opened.replace(true) {
                            keys.set_visible_child_name(PIN_VIEW);
                        }
                        ui.keys.set_reveal_child(true);
                    }
                    Button::B => ui.keys.set_reveal_child(false),
                    Button::Menu => ui.view.emit_clicked(),
                    // There every direction is a digit, and a stick is moved too easily.
                    _ if stick && is_pin(&keys) => {}
                    _ => controller(button),
                }
            );
            let connected = glib::clone!(
                #[strong]
                ui,
                move |connected| if connected {
                    ui.page.add_css_class(GAMEPAD);
                } else {
                    ui.page.remove_css_class(GAMEPAD);
                }
            );
            // The first picture doesn't wait for this. Behind a locked screen, a game may still be running, and
            // must not get the buttons too.
            glib::idle_add_local_once(move || gamepad::watch(locking, press, connected));
            keys.add_css_class("keys");
            keys.set_height_request(room.height_request());
            ui.keys.set_child(Some(&keys));
        }
    );
    // Without a touchscreen, the button opens it.
    let display = gtk::prelude::WidgetExt::display(&ui.page);
    let seat = gdk::prelude::DisplayExt::default_seat(&display);
    let touch = seat.is_some_and(|s| s.capabilities().contains(gdk::SeatCapabilities::TOUCH));
    if touch {
        add_keyboard();
        ui.keys.set_reveal_child(true);
    }
    // Not an `adw::Breakpoint`: it hides the content for a moment, which takes the focus.
    let fit = glib::clone!(
        #[strong(rename_to = keys)]
        ui.keys,
        move |height| {
            let keys_height = keyboard::height(height);
            room.set_height_request(keys_height);
            for revealer in [&keys, &lift] {
                if let Some(child) = revealer.child() {
                    child.set_height_request(keys_height);
                }
            }
            let (picture, time) = match height - keys_height {
                ..500 => (72, "small"),
                500..600 => (128, "medium"),
                600..1000 => (160, "medium"),
                _ => (160, "large"),
            };
            for avatar in &avatars {
                resize_avatar(avatar, picture);
            }
            clock.set_css_classes(&["clock", "numeric", time]);
            keys.set_css_classes(keyboard::size(height));
        }
    );
    // Cage makes the window as large as the screen. Knowing it now spares the first frame a new layout.
    let screen = display.monitors().item(0);
    if let Some(screen) = screen.and_downcast::<gdk::Monitor>() {
        fit(screen.geometry().height());
    }
    let add_window = glib::clone!(
        #[strong]
        ui,
        #[strong]
        fit,
        move |window: &adw::Window| {
            on_direction(
                window,
                glib::clone!(
                    #[strong]
                    ui,
                    move |direction| ui.move_focus(direction)
                ),
            );
            let (ui, fit, add_keyboard) = (ui.clone(), fit.clone(), add_keyboard.clone());
            window.connect_realize(move |window| {
                let Some(surface) = window.surface() else {
                    return;
                };
                surface.connect_height_notify(glib::clone!(
                    #[strong]
                    ui,
                    #[strong]
                    fit,
                    #[weak]
                    window,
                    move |surface| if *ui.window.borrow() == window {
                        fit(surface.height());
                    }
                ));
                let (ui, add_keyboard) = (ui.clone(), add_keyboard.clone());
                let first = Cell::new(true);
                surface.connect_layout(move |_, _, _| {
                    if !first.take() {
                        return;
                    }
                    // Before the carousel has a size, it would stop at the first user and report them as chosen.
                    if let Some(face) = ui.faces.get(ui.selected.get()) {
                        ui.carousel.scroll_to(face, false);
                    }
                    // A closed keyboard can wait until the rest is on screen.
                    if ui.keys.child().is_none() {
                        glib::idle_add_local_once(add_keyboard.clone());
                    }
                });
            });
        }
    );

    // What PAM nearly always asks. Typing works right away, before it did.
    ui.set_prompt("Password");
    if let Some(lock) = &ui.lock {
        ui.hold(&**lock, add_window, fit);
        return ui.talk(None);
    }
    let window = ui.window.borrow().clone();
    add_window(&window);
    window.set_content(Some(&ui.page));
    ui.entry.grab_focus();
    window.present();
    if ui.sessions.is_empty() {
        ui.show("No desktop session is installed.");
    } else {
        ui.talk(None);
    }
}

fn new_window(locking: bool) -> adw::Window {
    let window = adw::Window::builder()
        .title(if locking { "Locked" } else { "Log in" })
        .maximized(!locking)
        .build();
    // Only a login closes the window, not a shortcut such as Alt+F4.
    window.connect_close_request(|_| glib::Propagation::Stop);
    window
}

impl Ui {
    /// Locks the screen, with a window on every monitor. The page is on the one that gets the keys.
    fn hold(
        self: &Rc<Self>,
        lock: &dyn Lock,
        add_window: impl Fn(&adw::Window) + 'static,
        fit: impl Fn(i32) + Clone + 'static,
    ) {
        let window_for = glib::clone!(
            #[strong(rename_to = ui)]
            self,
            #[strong]
            fit,
            move |monitor: &gdk::Monitor| {
                let window = new_window(true);
                add_window(&window);
                if ui.page.root().is_none() {
                    fit(monitor.geometry().height());
                    ui.move_to(&window);
                }
                let (ui, fit) = (ui.clone(), fit.clone());
                window.connect_is_active_notify(move |window| {
                    if !window.is_active() {
                        return;
                    }
                    // Not while GTK is still handling the change.
                    glib::idle_add_local_once(glib::clone!(
                        #[strong]
                        ui,
                        #[strong]
                        fit,
                        #[weak]
                        window,
                        move || if window.is_active() {
                            fit(window.height());
                            ui.move_to(&window);
                        }
                    ));
                });
                window
            }
        );
        let display = gtk::prelude::WidgetExt::display(&self.page);
        display.monitors().connect_items_changed(glib::clone!(
            #[strong(rename_to = ui)]
            self,
            move |_, _, _, _| {
                let (ui, fit) = (ui.clone(), fit.clone());
                // Once the unplugged monitor's window is gone.
                glib::idle_add_local_once(move || {
                    let mut windows = gtk::Window::list_toplevels().into_iter();
                    let other = windows
                        .find(|w| w.is_mapped())
                        .and_downcast::<adw::Window>();
                    if let Some(window) = other.filter(|_| ui.page.root().is_none()) {
                        fit(window.height());
                        ui.move_to(&window);
                    }
                });
            }
        ));
        lock.lock(Box::new(window_for));
    }

    fn move_to(&self, window: &adw::Window) {
        let old = self.window.replace(window.clone());
        if self.page.root().is_some() {
            if old == *window {
                return;
            }
            if let Some(dialog) = old.visible_dialog() {
                dialog.force_close();
            }
            old.set_content(None::<&gtk::Widget>);
        }
        window.set_content(Some(&self.page));
        self.focus_answer();
    }

    fn selected_user(&self) -> Option<&User> {
        self.users.get(self.selected.get())
    }

    fn choose(self: &Rc<Self>, i: usize) {
        if i == self.selected.get() || i >= self.users.len() {
            return;
        }
        self.selected.set(i);
        self.carousel.scroll_to(&self.faces[i], true);
        self.show_selected();
        self.select_session();
        self.start_over();
    }

    /// Makes the chosen user the only one that Tab reaches. The arrow keys reach the others.
    fn show_selected(&self) {
        let focused = self.in_carousel();
        for (i, face) in self.faces.iter().enumerate() {
            face.set_focusable(i == self.selected.get());
        }
        if focused {
            self.faces[self.selected.get()].grab_focus();
        }
        self.previous.set_sensitive(self.selected.get() > 0);
        self.next
            .set_sensitive(self.selected.get() + 1 < self.faces.len());
        self.fade();
    }

    /// Makes everyone but the user in the middle faint and smaller.
    fn fade(&self) {
        let position = match self.carousel.width() {
            // It hasn't scrolled to the chosen user yet.
            0 => self.selected.get() as f64,
            _ => self.carousel.position(),
        };
        for (i, face) in self.faces.iter().enumerate() {
            let distance = (i as f64 - position).abs().min(1.0);
            face.set_opacity(1.0 - 0.45 * distance);
            if distance < 0.5 {
                face.add_css_class("middle");
            } else {
                face.remove_css_class("middle");
            }
        }
    }

    /// Moves over the page by its rows. GTK's own search gets stuck on the button on top of the entry.
    fn move_focus(self: &Rc<Self>, direction: DirectionType) {
        let i = self.selected.get();
        match direction {
            DirectionType::Left if self.in_carousel() => return self.choose(i.saturating_sub(1)),
            DirectionType::Right if self.in_carousel() => return self.choose(i + 1),
            _ => {}
        }
        let mut rows: Vec<Vec<&gtk::Widget>> = vec![
            vec![self.session.upcast_ref(), self.power.upcast_ref()],
            self.faces
                .get(i)
                .map(|f| f.upcast_ref())
                .into_iter()
                .collect(),
            vec![
                self.entry.upcast_ref(),
                self.peek.upcast_ref(),
                self.finger.upcast_ref(),
                self.submit.upcast_ref(),
            ],
            vec![self.view.upcast_ref(), self.keyboard.upcast_ref()],
        ];
        for row in &mut rows {
            row.retain(|w| w.is_mapped() && w.is_sensitive());
        }
        rows.retain(|row| !row.is_empty());
        let here = rows.iter().enumerate().find_map(|(y, row)| {
            let x = row.iter().position(|w| has_focus(*w))?;
            Some((y, x))
        });
        let Some((y, x)) = here else {
            return self.focus_answer();
        };
        let next = match direction {
            DirectionType::Left => x.checked_sub(1).map(|x| rows[y][x]),
            DirectionType::Right => rows[y].get(x + 1).copied(),
            DirectionType::Up => y.checked_sub(1).map(|y| rows[y][0]),
            _ => rows.get(y + 1).map(|row| row[0]),
        };
        if let Some(next) = next {
            next.grab_focus();
        }
    }

    /// Moves through the open list of sessions.
    fn move_in_list(&self, direction: DirectionType) {
        let Some((_, rows, chosen)) = self.session_list() else {
            return;
        };
        let i = match direction {
            DirectionType::Up => chosen.selected().wrapping_sub(1),
            DirectionType::Down => chosen.selected().wrapping_add(1),
            _ => return,
        };
        if i < chosen.n_items() {
            // Enter takes the selected row, not the focused one.
            let both = gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT;
            rows.scroll_to(i, both, None);
        }
    }

    fn session_list(&self) -> Option<(gtk::Popover, gtk::ListView, gtk::SingleSelection)> {
        let list = self.session.last_child().and_downcast::<gtk::Popover>()?;
        let rows = find::<gtk::ListView>(list.upcast_ref())?;
        let chosen = rows.model().and_downcast()?;
        Some((list, rows, chosen))
    }

    /// Moves around with a game controller, unless it's typing. Returns whether the button was for this.
    fn navigate(self: &Rc<Self>, button: Button) -> bool {
        let window = self.window.borrow().clone();
        let dialog = window.visible_dialog();
        let list = self.session_list().map(|(list, ..)| list);
        let list = list.filter(|list| list.is_visible());
        // These two open on top of everything, also the keyboard.
        let on_top = dialog.is_some() || list.is_some();
        if !on_top && self.keys.reveals_child() {
            return false;
        }
        let direction = match button {
            Button::Up => DirectionType::Up,
            Button::Left => DirectionType::Left,
            Button::Down => DirectionType::Down,
            Button::Right => DirectionType::Right,
            // Opens the keyboard.
            Button::A if !on_top && has_focus(&self.entry) => return false,
            Button::A => {
                if let Some(here) = GtkWindowExt::focus(&window) {
                    here.activate();
                }
                return true;
            }
            Button::B => {
                if let Some(list) = list {
                    list.popdown();
                } else if let Some(dialog) = dialog {
                    dialog.close();
                }
                return true;
            }
            _ => return on_top,
        };
        window.set_focus_visible(true);
        if list.is_some() {
            self.move_in_list(direction);
        } else if let Some(dialog) = dialog {
            dialog.child_focus(direction);
        } else {
            self.move_focus(direction);
        }
        true
    }

    /// Lets any input inside this widget turn the screen on, instead of what it would do. Like
    /// `on_direction`, what opens on top of the window needs its own.
    fn wake_from(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let input = gtk::EventControllerLegacy::builder()
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        input.connect_event(glib::clone!(
            #[strong(rename_to = ui)]
            self,
            move |_, event| {
                use gdk::EventType as Type;
                let person = match event.event_type() {
                    // GTK makes up movements of a still mouse after drawing. Those have no time.
                    Type::MotionNotify => event.time() != 0,
                    Type::KeyPress
                    | Type::ButtonPress
                    | Type::Scroll
                    | Type::TouchBegin
                    | Type::TouchUpdate => true,
                    _ => false,
                };
                if person && ui.wake() {
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        widget.add_controller(input);
    }

    fn turn_off_when_idle(self: &Rc<Self>) {
        self.wake_from(&*self.window.borrow());
        glib::timeout_add_seconds_local(
            5,
            glib::clone!(
                #[strong(rename_to = ui)]
                self,
                move || {
                    // Someone may be using a text login, and the screen is theirs meanwhile.
                    if !gamepad::on_screen() {
                        ui.used.set(Instant::now());
                    } else if ui.used.get().elapsed() >= IDLE {
                        ui.turn_off();
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    fn monitor(&self) -> Option<gdk::Monitor> {
        let display = gtk::prelude::WidgetExt::display(&self.page);
        display.monitors().item(0).and_downcast()
    }

    fn turn_off(self: &Rc<Self>) {
        // Without one it's already off.
        let Some(screen) = self.monitor() else {
            return;
        };
        let Some(name) = screen.connector() else {
            return;
        };
        // An open list keeps all keys to itself, so they wouldn't turn the screen on.
        close_popovers(self.page.upcast_ref());
        // Or it would still be on Restart, for example, without showing it.
        if let Some(power) = self.window.borrow().visible_dialog() {
            power.close();
        }
        self.screen
            .replace(Some((name.to_string(), screen.scale())));
        self.switch_screen(&["--output", &name, "--off"]);
        self.wait_for_mouse();
    }

    /// Cage doesn't tell the window about the mouse while there's no screen to point at, but it does tell
    /// swayidle. That prints a line as soon as someone is there.
    fn wait_for_mouse(self: &Rc<Self>) {
        let command = ["swayidle", "timeout", "1", "true", "resume", "echo"].map(OsStr::new);
        let waiting = match gio::Subprocess::newv(&command, gio::SubprocessFlags::STDOUT_PIPE) {
            Ok(waiting) => waiting,
            Err(e) => return eprintln!("the mouse can't turn the screen on: {e}"),
        };
        // A game controller may have turned it on last time, which swayidle doesn't see.
        if let Some(old) = self.mouse.replace(Some(waiting.clone())) {
            old.force_exit();
        }
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let Some(output) = waiting.stdout_pipe() else {
                return;
            };
            let line = output.read_bytes_future(1, glib::Priority::DEFAULT).await;
            // Nothing means that it was stopped.
            if line.is_ok_and(|line| !line.is_empty()) {
                ui.wake();
                waiting.force_exit();
            }
        });
    }

    /// Notes that someone is there. If the screen is off it goes on, and this returns true: they couldn't
    /// see what they pressed, so it must not do anything else.
    fn wake(self: &Rc<Self>) -> bool {
        self.used.set(Instant::now());
        // Not what was asked of Cage last, but what it did: it also turns screens on by itself, when another
        // one is unplugged.
        if self.monitor().is_some() {
            return false;
        }
        let Some((name, scale)) = self.screen.borrow().clone() else {
            return false;
        };
        self.switch_screen(&["--output", &name, "--on", "--scale", &scale.to_string()]);
        true
    }

    /// If it doesn't work, the next key or touch tries again.
    fn switch_screen(self: &Rc<Self>, how: &[&str]) {
        if self.switching.replace(true) {
            return;
        }
        let command: Vec<_> = ["wlr-randr"].iter().chain(how).map(OsStr::new).collect();
        let started = gio::Subprocess::newv(&command, gio::SubprocessFlags::NONE);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let done = match started {
                Ok(started) => started.wait_check_future().await,
                Err(e) => Err(e),
            };
            if let Err(e) = done {
                eprintln!("can't turn the screen off or on: {e}");
            }
            ui.switching.set(false);
        });
    }

    fn in_carousel(&self) -> bool {
        has_focus(&self.carousel)
    }

    /// Selects what this user chose last time, or the default.
    fn select_session(&self) {
        let Some(user) = self.selected_user() else {
            return;
        };
        let state = self.state.borrow();
        let find = |id: &str| self.sessions.iter().position(|s| s.id == id);
        let i = state
            .session(&user.name)
            .and_then(find)
            .or_else(|| find(DEFAULT_SESSION));
        self.session.set_selected(i.unwrap_or(0) as u32);
    }

    /// Lets PAM ask for a finger. If that fails, it asks for the password again.
    fn scan(self: &Rc<Self>) {
        if !self.busy.get() {
            self.ready.set(false);
            self.message.set_text("");
            self.scanning.set(true);
            // The password can be typed while the reader waits.
            self.entry.grab_focus();
            self.talk(None);
        }
    }

    fn submit(self: &Rc<Self>) {
        if self.busy.get() {
            // The reader can't be stopped, so the password has to wait until it gives up.
            self.entered
                .set(self.scanning.get() && !self.entry.text().is_empty());
            return;
        }
        if self.ready.get() {
            return self.talk(None);
        }
        if !self.asking.get() {
            return self.start_over();
        }
        let answer = self.entry.text().to_string();
        // An accidental Enter would count as a failed login, and those can lock the account.
        if answer.is_empty() && self.peek.is_visible() {
            return;
        }
        self.message.set_text("");
        self.talk(Some(answer));
    }

    fn start_over(self: &Rc<Self>) {
        if !self.busy.get() {
            self.ready.set(false);
            self.message.set_text("");
            self.talk(None);
        }
    }

    /// Adds a message to those shown since the last answer, and reads it out.
    fn show(&self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let shown = self.message.text();
        self.message.set_text(format!("{shown}\n{text}").trim());
        self.message
            .announce(text, gtk::AccessibleAnnouncementPriority::High);
    }

    /// Types what was pressed on the touch keyboard.
    fn press(self: &Rc<Self>, press: Press) {
        let entry = &self.entry;
        match press {
            Press::Enter => self.submit(),
            // There's nothing to type for someone without a password.
            _ if !self.field.is_visible() => {}
            Press::Char(c) => {
                entry.delete_selection();
                let mut at = entry.position();
                entry.insert_text(c.encode_utf8(&mut [0; 4]), &mut at);
                entry.set_position(at);
            }
            Press::Swap(old, new) => {
                let at = entry.position();
                let before = usize::try_from(at - 1).ok();
                // Another finger may have typed meanwhile, or the entry been cleared.
                if before.and_then(|i| entry.text().chars().nth(i)) == Some(old) {
                    entry.delete_text(at - 1, at);
                    self.press(Press::Char(new));
                }
            }
            Press::Backspace if entry.selection_bounds().is_some() => entry.delete_selection(),
            Press::Backspace => {
                let at = entry.position();
                if at > 0 {
                    entry.delete_text(at - 1, at);
                }
            }
        }
    }

    fn focus_answer(&self) {
        if self.ready.get() {
            self.submit.grab_focus();
        } else {
            self.entry.grab_focus();
        }
    }

    /// Answers PAM's question. With `None` it starts the session if PAM is `ready`, or else a new
    /// login for the selected user.
    fn talk(self: &Rc<Self>, answer: Option<String>) {
        self.asking.set(false);
        self.set_busy(true);
        let ui = self.clone();
        let user = self.selected.get();
        glib::spawn_future_local(async move {
            if let Err(e) = ui.converse(answer).await {
                eprintln!("greetd: {e}");
                ui.client.take();
                ui.show("The login service isn't answering. Try again.");
            }
            ui.scanning.set(false);
            let entered = ui.entered.take();
            ui.set_busy(false);
            if ui.selected.get() != user {
                return ui.start_over();
            }
            // Someone using the arrow keys may not have reached the right user yet.
            if !ui.in_carousel() {
                ui.focus_answer();
            }
            if entered && ui.asking.get() {
                ui.submit();
            }
        });
    }

    fn set_busy(self: &Rc<Self>, busy: bool) {
        self.busy.set(busy);
        if let Some(wait) = self.wait.take() {
            wait.remove();
        }
        if busy {
            // Most answers come at once, and then this would only flicker.
            let ui = self.clone();
            let wait = glib::timeout_add_local_once(Duration::from_millis(400), move || {
                ui.wait.take();
                ui.submit.set_sensitive(ui.scanning.get());
                ui.finger.set_sensitive(false);
            });
            self.wait.replace(Some(wait));
            return;
        }
        self.submit.set_sensitive(true);
        self.finger.set_sensitive(true);
        let ready = self.ready.get();
        self.field.set_visible(!ready);
        self.submit.set_hexpand(ready);
        if !ready && !self.asking.get() {
            self.set_prompt("Press the arrow to try again");
        }
    }

    /// Shows what to enter inside the empty entry, or above it if it's too long to fit.
    fn set_prompt(&self, text: &str) {
        let text = text.trim().trim_end_matches(':').trim_end();
        let fits = text.chars().count() <= 28;
        self.entry.set_placeholder_text(fits.then_some(text));
        self.entry
            .update_property(&[gtk::accessible::Property::Label(text)]);
        self.prompt.set_text(text);
        self.prompt.set_visible(!fits);
    }

    /// Talks to greetd until PAM asks something, the login fails for good, or the session starts.
    async fn converse(&self, mut answer: Option<String>) -> Result<(), Error> {
        let Some(user) = self.selected_user() else {
            self.show("No user can log in here.");
            return Ok(());
        };
        let selected = self.selected.get();
        let mut early = None;
        let known = self.client.borrow().clone();
        let client = match (known, self.login.take()) {
            (Some(client), _) => client,
            (None, Some(login)) => {
                let (client, name, reply) =
                    wait(move || login.join().expect("the first login failed")).await?;
                early = (name == user.name).then_some(reply);
                client
            }
            (None, None) => wait(self.connect).await?,
        };
        self.client.replace(Some(client.clone()));
        let mut failed = false;
        loop {
            // Asking for a finger again after a failure would never end.
            let scanning = self.scanning.get() && !failed;
            let confirmed = self.ready.take();
            let first = answer.is_none();
            let answered = answer.is_some() || confirmed || scanning;
            let greetd = client.clone();
            let mut reply = match (answer.take(), early.take()) {
                (Some(answer), _) => wait(move || greetd.answer(Some(&answer))).await?,
                (None, _) if confirmed => Reply::Success,
                (None, Some(reply)) => reply,
                (None, None) => {
                    let user = user.name.clone();
                    let list = scanning.then(|| finger_list(&self.state_path));
                    wait(move || log_in(&greetd, &user, list.as_deref())).await?
                }
            };
            while let Reply::Notice(text) = reply {
                if scanning {
                    // The reader says something for every try.
                    self.message.set_text("");
                }
                self.show(&text);
                let greetd = client.clone();
                reply = wait(move || greetd.answer(None)).await?;
            }
            // Someone else was chosen meanwhile. `talk` starts over for them.
            if self.selected.get() != selected {
                return Ok(());
            }
            if reply == Reply::Success {
                // Only looking at a user without a password must not log them in.
                if !answered {
                    self.ready.set(true);
                    return Ok(());
                }
                if let Some(lock) = &self.lock {
                    lock.unlock();
                    say_locked(false).await;
                    std::process::exit(0);
                }
                reply = self.start_session(client.clone(), user).await?;
            }
            match reply {
                Reply::Question { text, secret } => {
                    if scanning && self.message.text().is_empty() {
                        self.show("The fingerprint reader found no finger to compare with.");
                    }
                    // What's in the entry stays there, except for another question: that may be about
                    // something else, or show its answer on screen.
                    if !first || !secret {
                        self.entry.set_text("");
                    } else if failed {
                        // So that typing replaces the wrong password.
                        self.entry.select_region(0, -1);
                    }
                    self.ask(&text, secret);
                    return Ok(());
                }
                Reply::Failure { auth, text } => {
                    self.show(&explain(auth, &text, self.lock.is_some()));
                    // Ask again, unless it failed by itself: that would repeat forever.
                    if !answered {
                        return Ok(());
                    }
                    failed = true;
                }
                Reply::Success | Reply::Notice(_) => return Ok(()),
            }
        }
    }

    fn ask(&self, text: &str, secret: bool) {
        self.set_prompt(text);
        self.peek.set_active(!secret);
        self.peek.set_visible(secret);
        self.entry.set_input_purpose(if secret {
            gtk::InputPurpose::Password
        } else {
            gtk::InputPurpose::FreeForm
        });
        self.asking.set(true);
    }

    async fn start_session(&self, greetd: Client, user: &User) -> Result<Reply, Error> {
        let Some(session) = self.sessions.get(self.session.selected() as usize) else {
            return Ok(Reply::Failure {
                auth: false,
                text: "no session is selected".to_owned(),
            });
        };
        let (cmd, env) = (session.cmd.clone(), session.env());
        let reply = wait(move || greetd.start_session(&cmd, &env)).await?;
        if reply == Reply::Success {
            let mut state = self.state.borrow_mut();
            state.remember(&user.name, &session.id);
            if let Err(e) = state.save(&self.state_path) {
                eprintln!("can't save {}: {e}", self.state_path.display());
            }
            // greetd starts the session once the greeter is gone.
            std::process::exit(0);
        }
        Ok(reply)
    }

    /// Covers the window with the power choices.
    fn power_menu(self: &Rc<Self>) {
        let choices = row();
        choices.set_homogeneous(true);
        let cancel = gtk::Button::builder()
            .label("Cancel")
            .halign(gtk::Align::Center)
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
        content.append(&choices);
        content.append(&cancel);
        let dialog = adw::Dialog::builder()
            .title("Power")
            .child(&content)
            .follows_content_size(true)
            .presentation_mode(adw::DialogPresentationMode::Floating)
            // There's no second question, so pressing Enter twice must not turn the device off.
            .focus_widget(&cancel)
            .build();
        dialog.add_css_class("power");
        self.wake_from(&dialog);
        on_direction(
            &dialog,
            glib::clone!(
                #[weak]
                dialog,
                move |direction| {
                    dialog.child_focus(direction);
                }
            ),
        );
        cancel.connect_clicked(glib::clone!(
            #[weak]
            dialog,
            move |_| {
                dialog.close();
            }
        ));
        let all = [
            ("system-shutdown-symbolic", "Power off", "PowerOff"),
            ("system-reboot-symbolic", "Restart", "Reboot"),
            ("weather-clear-night-symbolic", "Sleep", "Suspend"),
        ];
        // Whoever walks by a locked screen must not lose its user's open work.
        let offered = if self.lock.is_some() { &all[2..] } else { &all };
        for &(icon, label, method) in offered {
            let face = gtk::Box::new(gtk::Orientation::Vertical, 12);
            face.set_valign(gtk::Align::Center);
            face.append(&gtk::Image::builder().icon_name(icon).pixel_size(48).build());
            face.append(&gtk::Label::new(Some(label)));
            let button = gtk::Button::builder()
                .child(&face)
                .css_classes(["choice"])
                .build();
            button.update_property(&[gtk::accessible::Property::Label(label)]);
            button.connect_clicked(glib::clone!(
                #[strong(rename_to = ui)]
                self,
                #[weak]
                dialog,
                move |_| {
                    dialog.close();
                    let ui = ui.clone();
                    glib::spawn_future_local(async move {
                        if let Err(e) = logind("", "Manager", method, false).await {
                            eprintln!("{method}: {e}");
                            ui.show(&format!("{label} didn't work."));
                        }
                    });
                }
            ));
            choices.append(&button);
        }
        dialog.present(Some(&*self.window.borrow()));
    }
}

/// A button with pictures of controller buttons after its name.
fn badged(button: &gtk::Button, badges: &[gtk::Widget]) -> gtk::Overlay {
    let place = gtk::Overlay::builder()
        .child(button)
        .css_classes(["badged"])
        .build();
    for badge in badges {
        badge.set_valign(gtk::Align::Center);
        place.add_overlay(badge);
    }
    place
}

fn close_popovers(widget: &gtk::Widget) {
    if let Some(popover) = widget.downcast_ref::<gtk::Popover>() {
        popover.popdown();
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        close_popovers(&widget);
        child = widget.next_sibling();
    }
}

fn has_focus(widget: &impl IsA<gtk::Widget>) -> bool {
    let flags = widget.state_flags();
    flags.contains(gtk::StateFlags::FOCUS_WITHIN)
}

/// The first widget of this kind inside another.
fn find<T: IsA<gtk::Widget>>(widget: &gtk::Widget) -> Option<T> {
    let mut children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    children.find_map(|w| w.clone().downcast().ok().or_else(|| find(&w)))
}

/// Calls `go` for the shortcuts that move the focus. What opens on top of the window needs its own,
/// because GTK keeps all keys there.
fn on_direction(widget: &impl IsA<gtk::Widget>, go: impl Fn(DirectionType) + 'static) {
    let keys = gtk::EventControllerKey::builder()
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    keys.connect_key_pressed(move |keys, key, _, held| {
        let Some(direction) = direction(key, held) else {
            return glib::Propagation::Proceed;
        };
        // GTK only shows where the focus is after Tab or a plain arrow key.
        let root = keys.widget().and_then(|w| w.root());
        if let Some(window) = root.and_downcast::<gtk::Window>() {
            window.set_focus_visible(true);
        }
        go(direction);
        glib::Propagation::Stop
    });
    widget.add_controller(keys);
}

/// Where Alt with an arrow key, or Super with H, J, K or L, moves the focus.
fn direction(key: gdk::Key, held: gdk::ModifierType) -> Option<DirectionType> {
    use DirectionType::{Down, Left, Right, Up};
    use gdk::ModifierType as Held;
    let modifiers = Held::CONTROL_MASK | Held::SHIFT_MASK | Held::ALT_MASK | Held::SUPER_MASK;
    match (held & modifiers, key.to_lower()) {
        (Held::ALT_MASK, gdk::Key::Left) | (Held::SUPER_MASK, gdk::Key::h) => Some(Left),
        (Held::ALT_MASK, gdk::Key::Down) | (Held::SUPER_MASK, gdk::Key::j) => Some(Down),
        (Held::ALT_MASK, gdk::Key::Up) | (Held::SUPER_MASK, gdk::Key::k) => Some(Up),
        (Held::ALT_MASK, gdk::Key::Right) | (Held::SUPER_MASK, gdk::Key::l) => Some(Right),
        _ => None,
    }
}

/// greetd reports a PAM failure as the name of its error code.
fn explain(auth: bool, text: &str, locked: bool) -> String {
    let what = if locked { "Unlocking" } else { "Login" };
    if !auth {
        return format!("{what} failed: {text}");
    }
    if text.contains("NEW_AUTHTOK_REQD") {
        // greetd 0.10 never asks for a new password.
        "The password has expired. Change it from a text login.".to_owned()
    } else if text.contains("ACCT_EXPIRED") {
        "This account has expired.".to_owned()
    } else {
        format!("{what} failed. Check the password and try again.")
    }
}

/// Everything used here takes one yes or no.
async fn logind(path: &str, of: &str, method: &str, value: bool) -> Result<(), glib::Error> {
    gio::bus_get_future(gio::BusType::System)
        .await?
        .call_future(
            Some("org.freedesktop.login1"),
            &format!("/org/freedesktop/login1{path}"),
            &format!("org.freedesktop.login1.{of}"),
            method,
            Some(&(value,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1000,
        )
        .await?;
    Ok(())
}

/// Lets other programs ask logind whether the screen is locked.
pub async fn say_locked(locked: bool) {
    if let Err(e) = logind("/session/auto", "Session", "SetLockedHint", locked).await {
        eprintln!("can't tell logind about the lock: {e}");
    }
}

/// Shows `label` in the password box while Caps Lock is on, also for keyboards plugged in later.
fn warn_of_caps_lock(label: &gtk::Label, answer: &gtk::Box) {
    let Some(seat) = gdk::Display::default().and_then(|display| display.default_seat()) else {
        return;
    };
    let update = glib::clone!(
        #[weak]
        label,
        #[weak]
        answer,
        move |on: bool| {
            if on == label.is_visible() {
                return;
            }
            label.set_visible(on);
            // Makes room, or a long password would run under the label.
            if on {
                answer.add_css_class("caps");
                label.announce(
                    "Caps Lock is on",
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            } else {
                answer.remove_css_class("caps");
            }
        }
    );
    let follow = glib::clone!(
        #[strong]
        update,
        move |device: &gdk::Device| {
            let update = update.clone();
            device.connect_caps_lock_state_notify(move |device| update(device.is_caps_locked()));
        }
    );
    if let Some(keyboard) = seat.keyboard() {
        follow(&keyboard);
        update(keyboard.is_caps_locked());
    }
    // shortcut: Cage doesn't say when one is unplugged, so the label stays until the next key.
    seat.connect_device_added(move |_, device| follow(device));
}

fn row() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, 12)
}

/// The first letter of a name, in a circle. Looks like an `adw::Avatar`, which takes far longer to make.
fn avatar(name: &str) -> gtk::Label {
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let hash = name.bytes().fold(5381, |hash: u32, byte| {
        hash.wrapping_mul(33).wrapping_add(byte as i8 as u32)
    });
    gtk::Label::builder()
        .label(initial)
        .css_name("avatar")
        .css_classes([format!("color{}", hash % 14 + 1)])
        .halign(gtk::Align::Center)
        .build()
}

fn resize_avatar(avatar: &gtk::Label, size: i32) {
    avatar.set_size_request(size, size);
    avatar.set_margin_top(size / 10);
    // The letter fills the square inside the circle, with some room around it.
    let side = f64::from(size);
    let letter = side / std::f64::consts::SQRT_2 - (side * 0.4 - 5.0);
    let attributes = pango::AttrList::new();
    attributes.insert(pango::AttrSize::new_size_absolute(
        (letter * f64::from(pango::SCALE)) as i32,
    ));
    avatar.set_attributes(Some(&attributes));
}

/// A user's picture and name.
fn face(user: &User) -> (gtk::Button, gtk::Label) {
    let avatar = avatar(&user.name);
    let label = gtk::Label::builder()
        .label(&user.label)
        .ellipsize(pango::EllipsizeMode::End)
        // The width comes from style.css, or one long name would widen every slot.
        .max_width_chars(1)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 4);
    content.append(&avatar);
    content.append(&label);
    let button = gtk::Button::builder()
        .child(&content)
        .css_classes(["face"])
        .focus_on_click(false)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&user.label)]);
    (button, avatar)
}

fn clock() -> gtk::Box {
    let time = gtk::Label::builder().css_classes(["time"]).build();
    let date = gtk::Label::builder().css_classes(["date"]).build();
    let clock = gtk::Box::new(gtk::Orientation::Vertical, 0);
    clock.append(&time);
    clock.append(&date);
    let show = glib::clone!(
        #[weak]
        time,
        #[weak]
        date,
        #[upgrade_or]
        glib::ControlFlow::Break,
        move || {
            if let Ok(now) = glib::DateTime::now_local() {
                for (label, format) in [(&time, "%H:%M"), (&date, "%a, %b %-d, %Y")] {
                    label.set_label(&now.format(format).unwrap_or_default());
                }
            }
            glib::ControlFlow::Continue
        }
    );
    show();
    // Every second, so it's right again soon after sleep or a time change.
    glib::timeout_add_seconds_local(1, show);
    clock
}

/// The list of desktops, each with its logo.
fn session_picker(sessions: &[Session]) -> gtk::DropDown {
    let faces: Rc<Vec<_>> = Rc::new(
        sessions
            .iter()
            .map(|s| (s.id.clone(), s.name.clone(), logo(&s.desktops)))
            .collect(),
    );
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        // Not by position: the button shows its one item as the first.
        let id = item.item().and_downcast::<gtk::StringObject>();
        let face = faces
            .iter()
            .find(|f| id.as_ref().is_some_and(|id| id.string() == f.0));
        let Some((_, name, logo)) = face else {
            return;
        };
        let image = gtk::Image::builder().gicon(logo).pixel_size(36).build();
        let content = row();
        content.append(&image);
        content.append(&gtk::Label::new(Some(name)));
        item.set_child(Some(&content));
        item.set_accessible_label(name);
    });
    let ids: Vec<_> = sessions.iter().map(|s| s.id.as_str()).collect();
    let list = gtk::DropDown::from_strings(&ids);
    list.set_factory(Some(&factory));
    list.add_css_class("sessions");
    name(&list, "Session");
    // Pressing it must not take the focus from the password.
    if let Some(button) = list.first_child() {
        button.set_focus_on_click(false);
    }
    list
}

/// The logo for an XDG_CURRENT_DESKTOP value. Session files don't name one.
fn logo(desktops: &str) -> gio::Icon {
    let png: &[u8] = match desktops.split(':').next().unwrap_or_default() {
        "Hyprland" => include_bytes!("../data/desktops/hyprland.png"),
        "KDE" => include_bytes!("../data/desktops/kde.png"),
        "labwc" => include_bytes!("../data/desktops/labwc.png"),
        "niri" => include_bytes!("../data/desktops/niri.png"),
        "sway" => include_bytes!("../data/desktops/sway.png"),
        "gamescope" => return gio::ThemedIcon::new("input-gaming-symbolic").upcast(),
        _ => return gio::ThemedIcon::new("video-display-symbolic").upcast(),
    };
    gio::BytesIcon::new(&glib::Bytes::from_static(png)).upcast()
}

fn icon_button(icon: &str, label: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_valign(gtk::Align::Center);
    name(&button, label);
    button
}

/// As tall as the session picker, with the icon on the right, after the name.
fn corner_button(icon: &str, label: &str) -> gtk::Button {
    let content = row();
    content.append(&gtk::Label::new(Some(label)));
    content.append(&gtk::Image::from_icon_name(icon));
    let button = gtk::Button::builder()
        .child(&content)
        .css_classes(["corner"])
        .focus_on_click(false)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button
}

/// Names a control for screen readers, and in a tooltip when it only shows an icon.
fn name(widget: &impl IsA<gtk::Accessible>, label: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(label)]);
    if let Some(button) = widget.dynamic_cast_ref::<gtk::Button>() {
        button.set_tooltip_text(Some(label));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_shortcuts_move_the_focus() {
        use gdk::{Key, ModifierType as Held};
        let (alt, sup) = (Held::ALT_MASK, Held::SUPER_MASK);
        assert_eq!(direction(Key::Left, alt), Some(DirectionType::Left));
        assert_eq!(direction(Key::j, sup), Some(DirectionType::Down));
        // Caps Lock makes it a capital.
        let caps = sup | Held::LOCK_MASK;
        assert_eq!(direction(Key::K, caps), Some(DirectionType::Up));
        // Letters of a password, and the shortcuts that switch to a text login.
        for (key, held) in [
            (Key::h, Held::empty()),
            (Key::H, Held::SHIFT_MASK),
            (Key::h, alt),
            (Key::Left, Held::empty()),
            (Key::Left, alt | Held::CONTROL_MASK),
        ] {
            assert_eq!(direction(key, held), None);
        }
    }
}
