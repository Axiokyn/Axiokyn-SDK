// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows of a tray icon's menu, and what comes back from it: the same on
//! every system.

/// A row of the menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// What [`Command::Menu`] says when it is picked.
    pub id: String,
    pub text: String,
    pub separator: bool,
    /// Has a tick, on or off.
    pub checked: Option<bool>,
    pub enabled: bool,
}

impl Entry {
    pub fn item(id: impl Into<String>, text: impl Into<String>) -> Entry {
        Entry { id: id.into(), text: text.into(), enabled: true, ..Entry::default() }
    }

    pub fn check(id: impl Into<String>, text: impl Into<String>, checked: bool) -> Entry {
        Entry { checked: Some(checked), ..Entry::item(id, text) }
    }

    pub fn separator() -> Entry {
        Entry { separator: true, ..Entry::default() }
    }

    pub fn enabled(mut self, on: bool) -> Entry {
        self.enabled = on;
        self
    }
}

/// What the panel asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A click on the icon.
    Activate,
    /// The row with this id.
    Menu(String),
}
