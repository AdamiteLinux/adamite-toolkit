//! The lock screen, which adamite-lock.service starts.

use adamite_greeter::{lock, pam, start_gtk, ui};
use gtk::glib;

fn main() {
    if !pam::is_set_up() {
        lock::give_up("without PAM's adamite-lock file, the screen couldn't be unlocked");
    }
    let start = std::thread::spawn(|| ui::prepare_lock(pam::connect));
    if let Err(e) = start_gtk() {
        lock::give_up(&format!("can't open a window: {e}"));
    }
    if !gtk4_session_lock::is_supported() {
        lock::give_up("this desktop doesn't let other programs lock its screen");
    }
    let start = start.join().expect("can't prepare the window");
    let screen = gtk4_session_lock::Instance::new();
    ui::open(start, Some(Box::new(screen)));
    glib::MainLoop::new(None, false).run();
}
