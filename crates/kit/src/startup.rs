// SPDX-License-Identifier: GPL-3.0-or-later
//! What an app does before its first window, in `kit::run`'s order.

use gui::native::Attributes;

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
        unsafe extern "C" {
            fn mallopt(what: i32, value: i32) -> i32;
        }
        const M_MMAP_THRESHOLD: i32 = -3;
        mallopt(M_MMAP_THRESHOLD, 128 * 1024);
    }
}

/// Windows: started from a terminal, its messages go to that console; a
/// window application has none of its own.
fn attach_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        const WHO_STARTED_THIS: u32 = u32::MAX;
        // SAFETY: a number; it says no when that one has none.
        unsafe { AttachConsole(WHO_STARTED_THIS) };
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

/// Who paints the windows (Settings › General), from the next run on.
pub fn renderer(settings: &Settings) -> gui::Renderer {
    settings.text("general/renderer", "").parse().unwrap_or_default()
}

/// How the app's windows are asked for: without the system's frame,
/// see-through (rounded corners), with the app's name and icon.
pub fn window_attributes(a: &mut Attributes, info: &AppInfo) {
    a.title = info.name.into();
    // The desktop file's name, so the panel shows its icon.
    a.id = info.id.into();
    a.binary = info.binary.into();
    a.frame = false;
    a.clean_edges = info.clean_edges;
    // Opaque on Windows, with the system's shadow and rounded corners: the
    // software renderer draws through GDI, which does not carry the
    // see-through corners the Linux build draws itself, so Windows 11 rounds
    // the window and the theme's window radius is 0 there (glue/theme.rs).
    a.transparent = !cfg!(windows);
    #[cfg(windows)]
    {
        // The window's and the taskbar's icon (Windows takes it from the
        // window).
        let icon = |size: u32| {
            let i = axiokyn_base::png::read(info.icon(size)?)?;
            Some(gui::native::Icon { rgba: i.rgba, width: i.width, height: i.height })
        };
        a.icons = [32, 256].into_iter().filter_map(icon).collect();
    }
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
