// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's part of the desktop: the tray, one instance only, links and
//! folders opened outside, notifications, files the portals hand over.
//! On Linux through D-Bus, on Windows with what it has for each (windows/).

#[cfg(target_os = "linux")]
pub use axiokyn_base::bus;
pub mod autostart;
pub mod instance;
pub mod media;
pub mod notify;
pub mod open;
pub mod portal;
pub mod raise;
pub mod shortcuts;
#[cfg(target_os = "linux")]
pub mod tray;
pub mod tray_menu;
#[cfg(windows)]
mod windows;
pub use axiokyn_base::url;
#[cfg(windows)]
pub use windows::tray;
