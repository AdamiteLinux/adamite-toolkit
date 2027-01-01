//! The login window, which is also the lock screen. Each is a program of its own, so that logging in doesn't
//! wait for the libraries that only locking needs.

pub mod greetd;
pub mod lock;
pub mod pam;
pub mod sessions;
pub mod state;
pub mod status;
pub mod ui;
pub mod users;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

/// Starts GTK, with our settings and style.
pub fn start_gtk() -> Result<(), glib::BoolError> {
    // Not an application: that would connect to the session bus, which starts the desktop's services.
    adw::init()?;
    disable_inspector();
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    if let Some(settings) = gtk::Settings::default() {
        // Or coming back to a half-typed password would select it, and the next key replace it.
        settings.set_gtk_entry_select_on_focus(false);
        settings.set_gtk_font_rendering(gtk::FontRendering::Manual);
        settings.set_gtk_xft_hinting(0);
        settings.set_gtk_xft_antialias(1);
    }
    let display = gdk::Display::default().expect("GTK started without a display");
    for (style, priority) in [
        (
            include_str!("adwaita.css"),
            gtk::STYLE_PROVIDER_PRIORITY_THEME,
        ),
        (
            adamite_keyboard::keyboard::STYLE,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        ),
        (
            include_str!("style.css"),
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        ),
    ] {
        let css = gtk::CssProvider::new();
        css.load_from_string(style);
        gtk::style_context_add_provider_for_display(&display, &css, priority);
    }
    Ok(())
}

/// GTK's inspector opens with Ctrl+Shift+D and could read the password field.
fn disable_inspector() {
    const SCHEMA: &str = "org.gtk.gtk4.Settings.Debug";
    let known = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(SCHEMA, true));
    if known.is_some()
        && let Err(e) = gio::Settings::new(SCHEMA).set_boolean("enable-inspector-keybinding", false)
    {
        eprintln!("can't turn off the GTK inspector: {e}");
    }
}
