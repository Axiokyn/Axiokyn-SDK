// SPDX-License-Identifier: GPL-3.0-or-later
//! The tray where there is none yet (Windows): it says so.

use super::tray_menu::{Command, Entry};

pub struct Tray;

impl Tray {
    /// Puts the icon on the panel, when the desktop has one for it.
    pub fn try_start(_entries: Vec<Entry>, _on_command: impl Fn(Command) + Send + Sync + 'static) -> Option<Tray> {
        None
    }

    pub fn in_session() -> bool {
        false
    }

    pub fn set_entries(&self, _entries: Vec<Entry>) {}

    pub fn set_tooltip(&self, _text: &str) {}

    pub fn take_activation_token(&self) -> Option<String> {
        None
    }
}
