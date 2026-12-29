// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's part of the desktop: the tray, one instance only, links and
//! folders opened outside, notifications, files the portals hand over.
//! On Linux through D-Bus. On Windows the tray, the single instance and the
//! notifications are not there yet: each says so and the app goes on
//! without it.

#[cfg(target_os = "linux")]
pub mod bus;
pub mod instance;
pub mod notify;
pub mod open;
pub mod portal;
pub mod raise;
#[cfg_attr(not(target_os = "linux"), path = "no_tray.rs")]
pub mod tray;
pub mod tray_menu;
pub mod url;
