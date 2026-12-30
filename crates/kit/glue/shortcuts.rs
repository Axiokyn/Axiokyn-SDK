// SPDX-License-Identifier: GPL-3.0-or-later
//! The shortcuts that work whatever window is in front ([`Kit::shortcut`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use axiokyn_kit::desktop::shortcuts::{Shortcut, Shortcuts, Told};
use axiokyn_kit::keys::{ALT, CTRL, Keys, META, SHIFT};

use super::frame::KitWindow;
use super::{Kit, On, gui, later, tr, trf};
use crate::Prefs;

struct One {
    it: Shortcut,
    f: On<()>,
    shown: String,
    other: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    all: RefCell<Vec<One>>,
    desktop: RefCell<Option<Shortcuts>>,
    there: Cell<bool>,
    outside: Cell<bool>,
    running: Cell<bool>,
}

impl State {
    pub fn end(&self) {
        drop(self.desktop.take());
    }
}

fn key(id: &str) -> String {
    format!("shortcuts/{id}")
}

impl Kit {
    /// A shortcut of the whole desktop: `f` is called when its keys are
    /// pressed, whatever window is in front. `text` says what it does,
    /// translated; `keys` ("Ctrl+Alt+N", or "" for none) are the ones it has
    /// until the person chooses others, in a `ShortcutRow` of the app's
    /// settings or in the desktop's.
    pub fn shortcut(&self, id: &str, text: String, keys: &str, f: impl Fn(&Kit) + 'static) {
        let first = Keys::read(keys);
        debug_assert!(first.is_some() || keys.is_empty(), "{keys:?} are no keys");
        let settings = self.0.settings.borrow();
        let kept = settings.value(&key(id)).map(|v| v.as_text());
        drop(settings);
        let now = kept.map_or(first, |k| Keys::read(&k));
        let it = Shortcut { id: id.to_owned(), text, first, keys: now };
        let shown = now.map(Keys::shown).unwrap_or_default();
        let new = One { it, f: Rc::new(move |kit, ()| f(kit)), shown, other: None };
        let mut all = self.0.shortcuts.all.borrow_mut();
        all.retain(|o| o.it.id != id);
        all.push(new);
        drop(all);
        if self.0.shortcuts.running.get() {
            self.want_shortcuts();
        }
    }

    pub(super) fn start_shortcuts(&self) {
        self.0.shortcuts.running.set(true);
        self.want_shortcuts();
    }

    fn want_shortcuts(&self) {
        let state = &self.0.shortcuts;
        let all: Vec<_> = state.all.borrow().iter().map(|o| o.it.clone()).collect();
        let mut desktop = state.desktop.borrow_mut();
        match desktop.as_ref() {
            Some(d) => d.want(all),
            None if all.is_empty() => {}
            None => *desktop = Shortcuts::new(all, |told| later(move |kit| kit.shortcut_told(told))),
        }
    }

    fn shortcut_told(&self, told: Told) {
        let state = &self.0.shortcuts;
        match told {
            Told::Pressed(id) => {
                let f = state.all.borrow().iter().find(|o| o.it.id == id).map(|o| o.f.clone());
                if let Some(f) = f {
                    f(self, ());
                }
                return;
            }
            Told::There { any, outside } => {
                state.there.set(any);
                state.outside.set(outside);
            }
            Told::Has { id, keys, shown, other } => {
                let mut all = state.all.borrow_mut();
                let Some(one) = all.iter_mut().find(|o| o.it.id == id) else { return };
                (one.shown, one.other) = (shown, other);
                // Someone changed them in the desktop's settings.
                let changed = !state.outside.get() && one.other.is_none() && one.it.keys != keys;
                if changed {
                    one.it.keys = keys;
                }
                drop(all);
                if changed {
                    self.keep_shortcut(&id, keys);
                }
            }
        }
        self.show_shortcuts();
    }

    fn keep_shortcut(&self, id: &str, keys: Option<Keys>) {
        self.0.settings.borrow_mut().set_text(&key(id), &keys.map(|k| k.to_string()).unwrap_or_default());
        self.save_soon();
    }

    fn show_shortcuts(&self) {
        for frame in self.0.frames.borrow().iter() {
            frame.with(|v| self.fill_shortcuts(&v.prefs));
        }
    }

    pub(super) fn fill_shortcuts(&self, prefs: &Prefs) {
        let state = &self.0.shortcuts;
        // (A picture shows them as if there were.)
        prefs.set_has_shortcuts(state.there.get() || self.0.offscreen);
        prefs.set_shortcuts_outside(state.outside.get());
        prefs.set_shortcuts_revision(prefs.get_shortcuts_revision().wrapping_add(1));
    }

    /// Someone chose other keys for one ("" for none).
    pub fn set_shortcut(&self, id: &str, keys: &str) {
        let keys = Keys::read(keys);
        let state = &self.0.shortcuts;
        {
            let mut all = state.all.borrow_mut();
            let Some(one) = all.iter_mut().find(|o| o.it.id == id) else { return };
            one.it.keys = keys;
            (one.shown, one.other) = (keys.map(Keys::shown).unwrap_or_default(), None);
        }
        self.keep_shortcut(id, keys);
        if let Some(d) = state.desktop.borrow().as_ref() {
            d.set(id, keys);
        }
        self.show_shortcuts();
    }

    pub(super) fn connect_shortcuts<C: KitWindow>(&self, window: &C) {
        /// Asked for again when one of them changes.
        macro_rules! read {
            ($get:expr) => {{
                let (kit, window) = (self.weak(), window.weak());
                move |id: gui::SharedText| -> gui::SharedText {
                    if let Some(w) = window.upgrade() {
                        let _ = w.prefs().get_shortcuts_revision();
                    }
                    let text = kit.upgrade().and_then(|kit| {
                        kit.shortcuts.all.borrow().iter().find(|o| o.it.id == id.as_str()).map($get)
                    });
                    gui::SharedText::from(text.unwrap_or_default().as_str())
                }
            }};
        }
        let prefs = window.prefs();
        prefs.on_shortcut_text(read!(|o: &One| o.it.text.clone()));
        prefs.on_shortcut_keys(read!(|o: &One| o.shown.clone()));
        prefs.on_shortcut_wrong(read!(|o: &One| match &o.other {
            None => String::new(),
            Some(who) if who.is_empty() => tr("Kit", "Another program has those keys."),
            Some(who) => trf("Kit", "Another program has those keys: {0}", &[who]),
        }));
        let f = self.hook(|kit, (id, keys): (gui::SharedText, gui::SharedText)| kit.set_shortcut(&id, &keys));
        prefs.on_set_shortcut(move |id, keys| f((id, keys)));
        let f = self.hook(|kit, on| {
            if let Some(d) = kit.0.shortcuts.desktop.borrow().as_ref() {
                d.quiet(on);
            }
        });
        prefs.on_choosing_keys(f);
        let f = self.hook(|kit, ()| {
            if let Some(d) = kit.0.shortcuts.desktop.borrow().as_ref() {
                d.choose();
            }
        });
        prefs.on_choose_outside(move || f(()));
        prefs.on_typed_keys(|text, control, alt, shift, meta| {
            let held = [(control, CTRL), (alt, ALT), (shift, SHIFT), (meta, META)];
            let held = held.iter().filter(|h| h.0).map(|h| h.1).sum();
            let keys = Keys::typed(&text, held).map(|k| k.to_string()).unwrap_or_default();
            gui::SharedText::from(keys.as_str())
        });
    }
}
