// SPDX-License-Identifier: GPL-3.0-or-later
//! The tray icon on Windows: the same as the one of Linux (tray.rs), in the
//! system's own panel and with its own menu.

use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use axiokyn_base::win::window::{Hidden, Point, PostMessageW};
use axiokyn_base::win::{P, wide};

use super::icon::{self, Icon};
use crate::app::app;
use crate::desktop::tray_menu::{Command, Entry};

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn ChangeWindowMessageFilterEx(w: P, what: u32, how: u32, more: P) -> i32;
    fn CreatePopupMenu() -> P;
    fn DestroyMenu(m: P) -> i32;
    fn AppendMenuW(m: P, how: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(m: P, how: u32, x: i32, y: i32, zero: i32, w: P, area: P) -> i32;
    fn SetForegroundWindow(w: P) -> i32;
}

/// The tip changed.
const TIP: u32 = icon::TOLD + 1;

struct State {
    entries: Vec<Entry>,
    tip: String,
}
type Shared = Arc<Mutex<State>>;

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// The icon on the panel, while it lives.
pub struct Tray {
    state: Shared,
    window: Hidden,
}

impl Tray {
    /// Puts the icon on the panel. `on_command` is called on its thread:
    /// hand it to the interface's and return.
    pub fn try_start(entries: Vec<Entry>, on_command: impl Fn(Command) + Send + Sync + 'static) -> Option<Tray> {
        let state = Arc::new(Mutex::new(State { entries, tip: app().name.into() }));
        let its = state.clone();
        let window = Hidden::new(move |window| {
            const ALLOW: u32 = 1;
            // The panel started again (it may have failed): it is not there.
            // SAFETY: the name ends in zero.
            let new_panel = unsafe {
                let m = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                // Also to an app that runs as administrator.
                ChangeWindowMessageFilterEx(window, m, ALLOW, null_mut());
                m
            };
            let there = Icon::new(window);
            // (With no panel yet, it waits for it.)
            there.add(&lock(&its).tip);
            there.is_the_apps();
            Some(Rc::new(move |what, word, long| {
                match what {
                    icon::TOLD => match long as u32 & 0xffff {
                        icon::CLICKED | icon::CHOSEN_WITH_KEYS | icon::SAYING_CLICKED => on_command(Command::Activate),
                        icon::MENU => {
                            let entries = lock(&its).entries.clone();
                            if let Some(id) = menu(window, &entries, icon::place(word)) {
                                on_command(Command::Menu(id));
                            }
                        }
                        _ => {}
                    },
                    TIP => there.set_tip(&lock(&its).tip),
                    m if m == new_panel && m != 0 => _ = there.add(&lock(&its).tip),
                    _ => return None,
                }
                Some(0)
            }))
        })?;
        Some(Tray { state, window })
    }

    /// Windows always has a place for it.
    pub fn in_session() -> bool {
        true
    }

    pub fn set_entries(&self, entries: Vec<Entry>) {
        lock(&self.state).entries = entries;
    }

    pub fn set_tooltip(&self, text: &str) {
        text.clone_into(&mut lock(&self.state).tip);
        self.window.post(TIP, 0, 0);
    }

    /// Only Wayland needs one.
    pub fn take_activation_token(&self) -> Option<String> {
        None
    }
}

/// The menu at that place, until one is picked or it is left.
fn menu(window: P, entries: &[Entry], at: Point) -> Option<String> {
    const OFF: u32 = 1;
    const TICK: u32 = 8;
    const LINE: u32 = 0x800;
    /// With the right button too; it answers with the row, and tells nobody.
    const HOW: u32 = 2 | 0x100 | 0x80;
    // SAFETY: the menu is ours, and each text ends in zero and is copied.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        for (i, e) in entries.iter().enumerate() {
            if e.separator {
                AppendMenuW(menu, LINE, 0, null());
                continue;
            }
            let how = if e.enabled { 0 } else { OFF } | if e.checked == Some(true) { TICK } else { 0 };
            // (One «&» would mark a letter.)
            AppendMenuW(menu, how, i + 1, wide(e.text.replace('&', "&&")).as_ptr());
        }
        // Without this, and what comes after, it would not go when the person
        // clicks somewhere else.
        SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, HOW, at.x, at.y, 0, window, null_mut());
        PostMessageW(window, 0, 0, 0);
        DestroyMenu(menu);
        picked
    };
    entries.get(usize::try_from(picked).ok()?.checked_sub(1)?).map(|e| e.id.clone())
}
