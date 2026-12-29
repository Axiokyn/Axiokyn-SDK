// SPDX-License-Identifier: GPL-3.0-or-later
//! What an app does before its first window, in `kit::run`'s order.

use gui::native::winit::window::WindowAttributes;

use crate::app::AppInfo;
use crate::settings::Settings;

const SCALE: &str = "AXIOKYN_SCALE_FACTOR_MULTIPLIER";

/// First thing in `main`, before any thread is started.
pub fn begin(info: &'static AppInfo) {
    keep_freed_memory_out();
    crate::app::set(info);
    crate::panic_guard::install();
    attach_console();
}

/// glibc serves blocks of 128 KB or more with their own mmap, given back
/// when freed, but raises that threshold each time one is freed (up to
/// 32 MB): from then on, the big pictures a thread decodes come from its
/// arena, which keeps the memory after they are freed. Setting it fixes it.
fn keep_freed_memory_out() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only changes the allocator's settings; called before
    // any thread is started.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
    }
}

/// Windows: started from a terminal, its messages go to that console; a
/// window application has none of its own.
fn attach_console() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: no arguments to get wrong; fails harmlessly without a parent console.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

/// The interface's scale (Settings › General) on top of the screen's, for the
/// windows made from now on. Before any other thread starts.
pub fn set_scale(settings: &Settings) {
    if std::env::var_os("AXIOKYN_SCALE_FACTOR").is_some() {
        return;
    }
    let scale = crate::look::scale(settings);
    // Set or taken away, never left alone: a restart inherits this run's
    // environment, and back at 100 % the new run would keep the old one.
    // SAFETY: before any other thread starts.
    unsafe {
        if (scale - 1.0).abs() > 1e-6 {
            std::env::set_var(SCALE, format!("{scale}"));
        } else {
            std::env::remove_var(SCALE);
        }
    }
}

/// The interface's scale this run started with.
pub fn applied_scale() -> f64 {
    std::env::var(SCALE).ok().and_then(|v| v.parse().ok()).unwrap_or(1.0)
}

/// How the app's windows are asked for: without the system's frame,
/// see-through (rounded corners), with the app's name and icon.
pub fn window_attributes(attributes: WindowAttributes, info: &AppInfo) -> WindowAttributes {
    let attributes = attributes.with_transparent(true).with_decorations(false).with_title(info.name);
    identity(attributes, info)
}

/// The desktop file's name (Wayland's app_id), so the panel shows its icon.
#[cfg(target_os = "linux")]
fn identity(attributes: WindowAttributes, info: &AppInfo) -> WindowAttributes {
    use gui::native::winit::platform::wayland::WindowAttributesExtWayland;
    attributes.with_name(info.id, info.binary)
}

/// The window's and the taskbar's icon (Windows takes it from the window).
/// Opaque, with the system's shadow and rounded corners: the software
/// renderer draws through GDI, which does not carry the see-through corners
/// the Linux build draws itself, so Windows 11 rounds the window and the
/// theme's window radius is 0 there (glue/theme.rs).
#[cfg(windows)]
fn identity(attributes: WindowAttributes, info: &AppInfo) -> WindowAttributes {
    use gui::native::winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
    let icon = |size: u32| {
        let png = info.icon(size)?;
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
        let (w, h) = image.dimensions();
        gui::native::winit::window::Icon::from_rgba(image.into_raw(), w, h).ok()
    };
    attributes
        .with_transparent(false)
        .with_undecorated_shadow(true)
        .with_corner_preference(CornerPreference::Round)
        .with_window_icon(icon(32))
        .with_taskbar_icon(icon(256))
}

/// This program again, without its arguments: files would open once more, and
/// an `--action=` would be done twice. From an AppImage, the AppImage: its
/// mounted copy goes away with this process.
pub fn start_again() {
    let program = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).or_else(|| std::env::current_exe().ok());
    let Some(program) = program else { return };
    if let Err(e) = std::process::Command::new(&program).spawn() {
        eprintln!("{}: could not start again: {e}", crate::app::app().binary);
    }
}
