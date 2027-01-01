//! The battery and network icons. They only show the state, from UPower and NetworkManager.

use gtk::prelude::*;
use gtk::{gio, glib};

const UPOWER: &str = "org.freedesktop.UPower";
const NETWORK: &str = "org.freedesktop.NetworkManager";

/// Builds the icons and keeps them up to date. What the device doesn't have stays hidden.
pub fn new() -> gtk::Box {
    let network = gtk::Image::builder().pixel_size(22).visible(false).build();
    let battery = gtk::Image::builder().pixel_size(22).visible(false).build();
    let percent = gtk::Label::builder()
        .css_classes(["numeric"])
        .visible(false)
        .build();
    let status = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    status.set_margin_end(6);
    status.append(&network);
    status.append(&battery);
    status.append(&percent);
    glib::spawn_future_local(async move {
        loop {
            if let Ok(bus) = gio::bus_get_future(gio::BusType::System).await {
                show(&network, network_state(&bus).await);
                let state = battery_state(&bus).await;
                percent.set_visible(state.is_some());
                show(
                    &battery,
                    state.map(|(level, state)| {
                        percent.set_label(&format!("{level:.0}%"));
                        battery_icon(level, state)
                    }),
                );
            }
            glib::timeout_future_seconds(5).await;
        }
    });
    status
}

/// Shows an icon and the text a screen reader says for it.
fn show(image: &gtk::Image, icon: Option<(String, &str)>) {
    image.set_visible(icon.is_some());
    // Setting the same one again would redraw the whole window.
    if let Some((icon, label)) = icon
        && image.icon_name().as_deref() != Some(&icon)
    {
        image.set_icon_name(Some(&icon));
        image.update_property(&[gtk::accessible::Property::Label(label)]);
    }
}

/// The charge in percent and UPower's number for the state, for all batteries together.
async fn battery_state(bus: &gio::DBusConnection) -> Option<(f64, u32)> {
    let path = "/org/freedesktop/UPower/devices/DisplayDevice";
    let device = "org.freedesktop.UPower.Device";
    if !get(bus, UPOWER, path, device, "IsPresent").await? {
        return None;
    }
    Some((
        get(bus, UPOWER, path, device, "Percentage").await?,
        get(bus, UPOWER, path, device, "State").await?,
    ))
}

fn battery_icon(percent: f64, state: u32) -> (String, &'static str) {
    const CHARGING: u32 = 1;
    const FULL: u32 = 4;
    const WAITING_TO_CHARGE: u32 = 5;
    let level = (percent.clamp(0.0, 100.0) / 10.0).round() * 10.0;
    let (suffix, label) = match state {
        CHARGING | FULL if level == 100.0 => ("-charged", "Battery, charged"),
        CHARGING => ("-charging", "Battery, charging"),
        FULL | WAITING_TO_CHARGE => ("-plugged-in", "Battery, plugged in"),
        _ => ("", "Battery"),
    };
    (format!("battery-level-{level}{suffix}-symbolic"), label)
}

/// A cable, or else the Wi-Fi signal. `None` without NetworkManager, or with neither.
async fn network_state(bus: &gio::DBusConnection) -> Option<(String, &'static str)> {
    const WIFI: u32 = 2;
    let path = "/org/freedesktop/NetworkManager";
    let kind: String = get(bus, NETWORK, path, NETWORK, "PrimaryConnectionType").await?;
    if kind == "802-3-ethernet" {
        return Some(("network-wired-symbolic".to_owned(), "Connected by cable"));
    }
    let devices: Vec<glib::variant::ObjectPath> =
        get(bus, NETWORK, path, NETWORK, "Devices").await?;
    let mut wifi = false;
    for device in devices {
        let kind = "org.freedesktop.NetworkManager.Device";
        if get(bus, NETWORK, device.as_str(), kind, "DeviceType").await != Some(WIFI) {
            continue;
        }
        wifi = true;
        let kind = "org.freedesktop.NetworkManager.Device.Wireless";
        let point: Option<glib::variant::ObjectPath> =
            get(bus, NETWORK, device.as_str(), kind, "ActiveAccessPoint").await;
        // "/" stands for none.
        if let Some(point) = point.filter(|p| p.as_str() != "/") {
            let kind = "org.freedesktop.NetworkManager.AccessPoint";
            let strength = get(bus, NETWORK, point.as_str(), kind, "Strength").await;
            return Some((wifi_icon(strength.unwrap_or(0)), "Wi-Fi, connected"));
        }
    }
    wifi.then(|| {
        (
            "network-wireless-offline-symbolic".to_owned(),
            "Wi-Fi, not connected",
        )
    })
}

/// The same steps as GNOME.
fn wifi_icon(strength: u8) -> String {
    let signal = match strength {
        80.. => "excellent",
        55.. => "good",
        30.. => "ok",
        5.. => "weak",
        _ => "none",
    };
    format!("network-wireless-signal-{signal}-symbolic")
}

/// Whether a finger can be read here. False without fprintd.
pub async fn has_finger_reader() -> bool {
    let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
        return false;
    };
    bus.call_future(
        Some("net.reactivated.Fprint"),
        "/net/reactivated/Fprint/Manager",
        "net.reactivated.Fprint.Manager",
        "GetDefaultDevice",
        None,
        None,
        gio::DBusCallFlags::NONE,
        -1,
    )
    .await
    .is_ok()
}

async fn get<T: glib::variant::FromVariant>(
    bus: &gio::DBusConnection,
    service: &str,
    path: &str,
    interface: &str,
    property: &str,
) -> Option<T> {
    let reply = bus
        .call_future(
            Some(service),
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(interface, property).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
        )
        .await
        .ok()?;
    reply.child_value(0).as_variant()?.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons() {
        let battery = |percent, state| battery_icon(percent, state).0;
        assert_eq!(battery(87.0, 2), "battery-level-90-symbolic");
        assert_eq!(battery(3.0, 1), "battery-level-0-charging-symbolic");
        // There's no "100-charging" in the icon theme.
        assert_eq!(battery(99.0, 1), "battery-level-100-charged-symbolic");
        assert_eq!(battery(80.0, 5), "battery-level-80-plugged-in-symbolic");
        assert_eq!(wifi_icon(79), "network-wireless-signal-good-symbolic");
        assert_eq!(wifi_icon(0), "network-wireless-signal-none-symbolic");
    }
}
