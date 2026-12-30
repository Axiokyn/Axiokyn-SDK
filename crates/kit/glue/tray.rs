// SPDX-License-Identifier: GPL-3.0-or-later
//! The icon in the desktop's panel: there when the app puts rows in its menu
//! ([`Kit::tray`]) or when closing leaves the app there (Settings › General ›
//! Close to tray).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use axiokyn_kit::desktop::tray::Tray;
use axiokyn_kit::desktop::tray_menu::{Command, Entry};
use gui::Handle;

use super::{Kit, On, gui, later, tr};

const OPEN: &str = "kit.open";
const QUIT: &str = "kit.quit";

#[derive(Default)]
pub(super) struct State {
    tray: RefCell<Option<Tray>>,
    rows: RefCell<Option<(Vec<Entry>, On<String>)>>,
    tooltip: RefCell<String>,
    /// The desktop shows such icons.
    pub available: Cell<bool>,
    /// A thread is finding out.
    asking: Cell<bool>,
    /// The window is not shown until it is known that there is no icon.
    pub quiet: Cell<bool>,
}

impl State {
    /// Whether there may be an icon soon.
    pub fn is_asking(&self) -> bool {
        self.asking.get()
    }
}

impl Kit {
    /// The icon in the panel, with these rows in its menu (over "Open" and
    /// "Quit", which are the kit's); `picked` is told the id of the one
    /// chosen. Again with other rows to change them.
    pub fn tray(&self, rows: Vec<Entry>, picked: impl Fn(&Kit, &str) + 'static) {
        *self.0.tray.rows.borrow_mut() = Some((rows, Rc::new(move |kit, id: String| picked(kit, &id))));
        if let Some(tray) = self.0.tray.tray.borrow().as_ref() {
            tray.set_entries(self.tray_entries());
            return;
        }
        self.check_tray();
    }

    /// What the icon says when pointed at (the app's name until it is said).
    pub fn tray_tooltip(&self, text: &str) {
        *self.0.tray.tooltip.borrow_mut() = text.to_owned();
        if let Some(tray) = self.0.tray.tray.borrow().as_ref() {
            tray.set_tooltip(text);
        }
    }

    fn tray_entries(&self) -> Vec<Entry> {
        let mut all = self.0.tray.rows.borrow().as_ref().map(|(rows, _)| rows.clone()).unwrap_or_default();
        if !all.is_empty() {
            all.push(Entry::separator());
        }
        all.push(Entry::item(OPEN, tr("Kit", "Open")));
        all.push(Entry::item(QUIT, tr("Kit", "Quit")));
        all
    }

    pub(super) fn closes_to_tray(&self) -> bool {
        self.flag("general/closeToTray") && self.0.tray.tray.borrow().is_some()
    }

    /// Puts the icon there or takes it away, as it is wanted. The desktop is
    /// asked on a thread of its own: it may take its time.
    pub(super) fn check_tray(&self) {
        let state = &self.0.tray;
        if self.0.offscreen {
            return;
        }
        let wanted = self.flag("general/closeToTray") || state.rows.borrow().is_some();
        if !wanted {
            drop(state.tray.take());
        }
        if state.tray.borrow().is_some() || state.asking.replace(true) {
            return;
        }
        let entries = self.tray_entries();
        std::thread::spawn(move || {
            let available = Tray::in_session();
            let command = |c| later(move |kit| kit.tray_command(c));
            let tray = (available && wanted).then(|| Tray::try_start(entries, command)).flatten();
            later(move |kit| kit.tray_ready(available, wanted, tray));
        });
    }

    fn tray_ready(&self, available: bool, wanted: bool, tray: Option<Tray>) {
        let state = &self.0.tray;
        state.asking.set(false);
        if state.available.replace(available) != available {
            for frame in self.0.frames.borrow().iter() {
                self.fill_prefs(frame);
            }
        }
        if let Some(tray) = &tray {
            // What changed meanwhile.
            tray.set_entries(self.tray_entries());
            let tooltip = state.tooltip.borrow();
            if !tooltip.is_empty() {
                tray.set_tooltip(&tooltip);
            }
        }
        if state.quiet.take() && tray.is_none() {
            self.raise();
        }
        *state.tray.borrow_mut() = tray;
        if wanted != (self.flag("general/closeToTray") || state.rows.borrow().is_some()) {
            self.check_tray();
        }
    }

    fn tray_command(&self, command: Command) {
        let window = self.window().window();
        let token = || self.0.tray.tray.borrow().as_ref().and_then(Tray::take_activation_token);
        match command {
            // A click: the window comes, or goes when it was there.
            Command::Activate if window.is_visible() && !window.is_minimized() => {
                self.keep_geometry(&self.frame(0));
                let _ = self.window().hide();
            }
            Command::Activate => self.front(token()),
            Command::Menu(id) if id == OPEN => self.front(token()),
            Command::Menu(id) if id == QUIT => {
                self.quit();
            }
            Command::Menu(id) => {
                let picked = self.0.tray.rows.borrow().as_ref().map(|(_, f)| f.clone());
                if let Some(f) = picked {
                    f(self, id);
                }
            }
        }
    }
}
