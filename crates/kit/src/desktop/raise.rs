// SPDX-License-Identifier: GPL-3.0-or-later
//! Bringing a window to the front.
//!
//! X11 and Windows let an app do it. Wayland only with a token of what the
//! person did last (the click on the launcher, on the tray icon), which goes
//! from one program to the other: D-Bus hands it over with the request
//! (instance.rs) and the panel before a click (tray.rs).

use gui::Handle;
use gui::native::DesktopWindow;

/// Shows the window, out of the panel too, and in front of the others.
pub fn raise<C: Handle + 'static>(component: &C, token: Option<String>) {
    let window = component.window();
    // A hidden window is made again: it comes with the token.
    if !window.is_visible() {
        gui::native::activate_next_window(token);
        let _ = component.show();
        return;
    }
    window.set_minimized(false);
    window.with_desktop_window(|w| w.raise(token));
}
