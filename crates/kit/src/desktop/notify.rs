// SPDX-License-Identifier: GPL-3.0-or-later
//! The desktop's notifications (org.freedesktop.Notifications; on Windows,
//! those of an icon of the panel), for what ends while the window is not in
//! sight. In the window, a message is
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
fn send(title: &str, text: &str) -> Result<(), super::bus::Error> {
    use super::bus::{Bus, To, Value};
    const NAME: &str = "org.freedesktop.Notifications";
    let app = crate::app::app();
    let to = To { name: NAME, path: "/org/freedesktop/Notifications", interface: NAME };
    let body = vec![
        app.name.into(),
        // Not in the place of another.
        0u32.into(),
        app.id.into(),
        title.into(),
        plain(text).into(),
        Value::texts([""; 0]),
        Value::map([("desktop-entry", app.id.into())]),
        // For as long as the desktop wants.
        (-1).into(),
    ];
    Bus::session()?.call(to, "Notify", body).map(|_| ())
}

#[cfg(windows)]
use super::windows::icon::notify as send;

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
