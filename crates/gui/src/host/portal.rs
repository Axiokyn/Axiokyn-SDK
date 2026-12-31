//! What the desktop says about double clicks, carets and dark windows, now and
//! when it changes, asked through the portal so that it also works in a sandbox.

use super::on_main_thread;
use crate::{input, pointer};
use axiokyn_base::bus::{Bus, Error, Signals, To, Value};
use std::sync::OnceLock;
use std::time::Duration;

/// GNOME gives a number and KDE a text.
fn millis(v: &Value) -> Option<Duration> {
    let n = v.int().or_else(|| v.text()?.trim().parse().ok())?;
    u64::try_from(n).ok().filter(|n| *n > 0).map(Duration::from_millis)
}

fn click(v: &Value) {
    if let Some(d) = millis(v) {
        let _ = on_main_thread(move || pointer::set_click_time(d));
    }
}
fn blink_time(v: &Value) {
    // It says how long it takes to go and come back.
    if let Some(d) = millis(v) {
        let _ = on_main_thread(move || input::set_blink_time(d / 2));
    }
}
fn blink(v: &Value) {
    if let Some(on) = v.bool() {
        let _ = on_main_thread(move || input::set_blinking(on));
    }
}

fn scheme(v: &Value) {
    if let Some(n) = v.int().and_then(|n| u32::try_from(n).ok()) {
        let _ = on_main_thread(move || crate::api::set_color_scheme(n));
    }
}

type Setting = (&'static str, &'static str, fn(&Value));
const SETTINGS: [Setting; 5] = [
    ("org.gnome.desktop.interface", "cursor-blink", blink),
    ("org.gnome.desktop.interface", "cursor-blink-time", blink_time),
    ("org.gnome.desktop.peripherals.mouse", "double-click", click),
    ("org.kde.kdeglobals.KDE", "DoubleClickInterval", click),
    ("org.freedesktop.appearance", "color-scheme", scheme),
];

const PORTAL: To = To {
    name: "org.freedesktop.portal.Desktop",
    path: "/org/freedesktop/portal/desktop",
    interface: "org.freedesktop.portal.Settings",
};

fn ask() -> Result<Bus, Error> {
    let bus = Bus::session()?;
    let changes = Signals {
        from: PORTAL.name.into(),
        path: PORTAL.path.into(),
        interface: PORTAL.interface.into(),
        name: "SettingChanged".into(),
        ..Signals::default()
    };
    // Before reading, so that no change is missed.
    bus.listen(changes, |_, m| {
        if let Some(s) = SETTINGS.iter().find(|s| s.0 == m.text(0) && s.1 == m.text(1))
            && let Some(v) = m.body.get(2)
        {
            (s.2)(v);
        }
    })?;
    for (group, key, apply) in SETTINGS {
        let of = || vec![group.into(), key.into()];
        // The old portals only have the second one.
        let v = bus.call(PORTAL, "ReadOne", of()).or_else(|_| bus.call(PORTAL, "Read", of()));
        if let Some(v) = v.ok().and_then(|v| v.into_iter().next()) {
            apply(&v);
        }
    }
    Ok(bus)
}

/// Asks, without waiting for it, and listens until the program ends.
pub fn watch() {
    static BUS: OnceLock<Bus> = OnceLock::new();
    let t = std::thread::Builder::new().name("desktop settings".into());
    // Without a portal things stay as they are.
    let _ = t.spawn(|| ask().map(|bus| BUS.set(bus)));
}
