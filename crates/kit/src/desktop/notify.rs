// SPDX-License-Identifier: GPL-3.0-or-later
//! The desktop's notifications (org.freedesktop.Notifications), for what
//! ends while the window is not in sight. In the window, a message is
//! `Kit::message`.

/// Shows one, on a thread of its own; nothing when the desktop has none.
/// `text` is shown as written, never as markup.
pub fn show(title: &str, text: &str) {
    let (title, text) = (title.to_owned(), text.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = send(&title, &text) {
            eprintln!("{}: notification: {e}", crate::app::app().binary);
        }
    });
}

#[cfg(target_os = "linux")]
fn send(title: &str, text: &str) -> zbus::Result<()> {
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::zvariant::Value;
    let app = crate::app::app();
    let conn = super::bus::Bus::Session.connect(Duration::from_secs(5))?;
    let hints: HashMap<&str, Value> = HashMap::from([("desktop-entry", Value::from(app.id))]);
    let actions: Vec<&str> = Vec::new();
    conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(app.name, 0u32, app.id, title, plain(text), actions, hints, -1i32),
    )?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn send(_title: &str, _text: &str) -> Result<(), &'static str> {
    Err("not on this system yet")
}

/// The body allows some markup: what is not meant as such is escaped.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn markup_is_shown_as_text() {
        assert_eq!(super::plain("a <b>&</b>"), "a &lt;b&gt;&amp;&lt;/b&gt;");
    }
}
