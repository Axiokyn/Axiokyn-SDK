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
    window.with_desktop_window(|w| {
        #[cfg(target_os = "linux")]
        if let Some((display, surface)) = wayland_handles(w) {
            match token {
                // SAFETY: both come from the window `w`, alive here.
                Some(token) => unsafe { wayland::activate(display, surface, token) },
                // Nothing to show for it: the panel marks the window.
                None => w.request_user_attention(Some(gui::native::winit::window::UserAttentionType::Informational)),
            }
            return;
        }
        w.focus_window();
    });
}

/// The display and the surface of a window on Wayland (None on X11).
#[cfg(target_os = "linux")]
pub(crate) fn wayland_handles(
    w: &gui::native::winit::window::Window,
) -> Option<(*mut std::ffi::c_void, *mut std::ffi::c_void)> {
    use gui::native::winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    let RawDisplayHandle::Wayland(display) = w.display_handle().ok()?.as_raw() else { return None };
    let RawWindowHandle::Wayland(surface) = w.window_handle().ok()?.as_raw() else { return None };
    Some((display.display.as_ptr(), surface.surface.as_ptr()))
}

#[cfg(target_os = "linux")]
mod wayland {
    use std::ffi::c_void;

    use wayland_backend::client::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::protocol::wl_surface::WlSurface;
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::{self, XdgActivationV1};

    struct Nothing;

    impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<XdgActivationV1, ()> for Nothing {
        fn event(
            _: &mut Self,
            _: &XdgActivationV1,
            _: xdg_activation_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    /// # Safety
    /// `display` is the app's live `wl_display`, `surface` a live `wl_surface` of it.
    pub unsafe fn activate(display: *mut c_void, surface: *mut c_void, token: String) {
        // SAFETY: as this function's.
        let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
        // SAFETY: as this function's.
        let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }) else { return };
        let Ok(surface) = WlSurface::from_id(&conn, id) else { return };
        let Ok((globals, queue)) = registry_queue_init::<Nothing>(&conn) else { return };
        // A desktop without the protocol leaves the window where it is.
        if let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ()) {
            activation.activate(token, &surface);
            activation.destroy();
            let _ = conn.flush();
        }
    }
}
