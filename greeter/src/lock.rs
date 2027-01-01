//! Holds the screen locked. The desktop does the locking: if this crashes, the screen stays locked.

use std::os::unix::net::UnixDatagram;

use gtk::{gdk, glib};
use gtk4_session_lock::Instance;

use crate::ui::{Lock, say_locked};

/// Ends this so that adamite-lock.service doesn't start it again.
pub fn give_up(why: &str) -> ! {
    eprintln!("not locking the screen: {why}");
    std::process::exit(3);
}

impl Lock for Instance {
    fn lock(&self, window_for: Box<dyn Fn(&gdk::Monitor) -> adw::Window>) {
        self.connect_failed(|_| give_up("the desktop refused, or it's already locked"));
        self.connect_locked(|_| {
            glib::spawn_future_local(async {
                // First, so that whoever waits for the service can ask logind right away.
                say_locked(true).await;
                tell_systemd();
            });
        });
        self.connect_monitor(move |lock, monitor| {
            lock.assign_window_to_monitor(&window_for(monitor), monitor);
        });
        Instance::lock(self);
    }

    fn unlock(&self) {
        Instance::unlock(self);
    }
}

/// Says that the screen is locked, which adamite-lock.service waits for.
fn tell_systemd() {
    let Some(socket) = std::env::var_os("NOTIFY_SOCKET") else {
        return;
    };
    let sent = UnixDatagram::unbound().and_then(|s| s.send_to(b"READY=1", socket));
    if let Err(e) = sent {
        eprintln!("can't tell systemd that the screen is locked: {e}");
    }
}
