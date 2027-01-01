//! The login window, which adamite-greeter-session starts.

use adamite_greeter::{start_gtk, ui};
use gtk::glib;

fn main() {
    let start = std::thread::spawn(ui::prepare);
    // Cage is still starting. adamite-greeter-screen sends the name of the display once it's there.
    let mut display = String::new();
    if let Err(e) = std::io::stdin().read_line(&mut display) {
        eprintln!("can't read the display's name: {e}");
    }
    // SAFETY: since glibc 2.41, other threads can read the environment meanwhile.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", display.trim_end()) };
    if let Err(e) = start_gtk() {
        eprintln!("can't open a window: {e}");
        std::process::exit(1);
    }
    ui::open(start.join().expect("can't prepare the window"), None);
    glib::MainLoop::new(None, false).run();
}
