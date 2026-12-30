// SPDX-License-Identifier: GPL-3.0-or-later
//! Who the app is: the one table an app fills in, which the window, the
//! tray, the settings file and the About page read.

use std::sync::OnceLock;

/// An app's identity. What is left out comes from [`AppInfo::NONE`]:
///
/// ```
/// use axiokyn_kit::AppInfo;
/// static APP: AppInfo = AppInfo {
///     id: "com.axiokyn.Example",
///     name: "Example",
///     binary: "example",
///     version: env!("CARGO_PKG_VERSION"),
///     ..AppInfo::NONE
/// };
/// ```
#[derive(Clone, Copy, Debug)]
pub struct AppInfo {
    /// The reversed domain name: the desktop file's name, the Wayland app_id
    /// (which is what gives the window its icon) and the name on D-Bus.
    pub id: &'static str,
    /// The name people read.
    pub name: &'static str,
    /// The name in the top bar, in two halves: the second in the accent's
    /// colour (("axio", "kyn")). Both empty: `name`, in one.
    pub wordmark: (&'static str, &'static str),
    /// The program's file name, also that of its folders and settings file.
    pub binary: &'static str,
    pub version: &'static str,
    /// One line of what it does, in English (translated with the context
    /// "App").
    pub summary: &'static str,
    /// Shown in About ("" for none).
    pub website: &'static str,
    /// Where the source code is ("" for none).
    pub source: &'static str,
    /// The licence's name ("GPL-3.0-or-later").
    pub license: &'static str,
    /// The icon as PNG files, one per size (16 to 256).
    pub icons: &'static [&'static [u8]],
    /// The settings' values until someone changes them, over the kit's own
    /// ("appearance/skin", "Nord").
    pub defaults: &'static [(&'static str, &'static str)],
    /// Opening it again brings the open window to the front instead of
    /// starting a second one.
    pub one_instance: bool,
    /// Settings › General offers to start it with the session. With an icon in
    /// the panel, it starts there, without its window.
    pub autostart: bool,
    /// KDE does not leave a line under the window when it is moved: its
    /// windows have no shadow, which is what hides it there.
    pub clean_edges: bool,
}

impl AppInfo {
    /// Nothing filled in.
    pub const NONE: AppInfo = AppInfo {
        id: "com.axiokyn.App",
        name: "App",
        wordmark: ("", ""),
        binary: "axiokyn-app",
        version: "0.0.0",
        summary: "",
        website: "",
        source: "",
        license: "",
        icons: &[],
        defaults: &[],
        one_instance: true,
        autostart: false,
        clean_edges: false,
    };

    /// The PNG icon nearest to `size` pixels, the larger of two as near.
    pub fn icon(&self, size: u32) -> Option<&'static [u8]> {
        // A PNG's width: bytes 16 to 20 of the file (IHDR).
        let width = |png: &[u8]| png.get(16..20).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        self.icons.iter().copied().min_by_key(|png| (width(png).abs_diff(size), u32::MAX - width(png)))
    }
}

/// An app's PNG icons, for [`AppInfo::icons`]: those tools/app-icon.py makes
/// in the folder said, which is relative to the file this is written in.
///
/// ```ignore
/// icons: axiokyn_kit::app_icons!("../../packaging/icons/png"),
/// ```
#[macro_export]
macro_rules! app_icons {
    ($folder:literal) => {
        &[
            include_bytes!(concat!($folder, "/16.png")),
            include_bytes!(concat!($folder, "/22.png")),
            include_bytes!(concat!($folder, "/24.png")),
            include_bytes!(concat!($folder, "/32.png")),
            include_bytes!(concat!($folder, "/48.png")),
            include_bytes!(concat!($folder, "/64.png")),
            include_bytes!(concat!($folder, "/128.png")),
            include_bytes!(concat!($folder, "/256.png")),
        ]
    };
}

static APP: OnceLock<&'static AppInfo> = OnceLock::new();

/// Says who the app is, first thing. The second time does nothing.
pub fn set(info: &'static AppInfo) {
    let _ = APP.set(info);
}

/// Who the app is ([`AppInfo::NONE`] when nobody said, as in a test).
pub fn app() -> &'static AppInfo {
    static NONE: AppInfo = AppInfo::NONE;
    APP.get().copied().unwrap_or(&NONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32) -> &'static [u8] {
        let mut bytes = vec![0u8; 24];
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes.leak()
    }

    #[test]
    fn the_nearest_icon() {
        let icons: &'static [&'static [u8]] = vec![png(16), png(32), png(64)].leak();
        let app = AppInfo { icons, ..AppInfo::NONE };
        assert_eq!(app.icon(32), Some(icons[1]));
        assert_eq!(app.icon(48), Some(icons[2]), "between two, the larger");
        assert_eq!(app.icon(256), Some(icons[2]));
        assert_eq!(AppInfo::NONE.icon(32), None);
    }
}
