// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings: the rows of prefs.ui read and write them by their key, and
//! so does the app. A key's value until someone changes it is said in
//! `AppInfo::defaults` (the kit's own, in look::DEFAULTS).

use std::time::Duration;

use axiokyn_kit::settings::Value;
use axiokyn_kit::{i18n, look, startup};

use super::frame::{Frame, KitWindow};
use super::{Kit, Question, gui, tr};

impl Kit {
    pub fn flag(&self, key: &str) -> bool {
        self.0.settings.borrow().flag(key, false)
    }

    pub fn text(&self, key: &str) -> String {
        self.0.settings.borrow().text(key, "")
    }

    pub fn int(&self, key: &str) -> i64 {
        self.0.settings.borrow().int(key, 0)
    }

    pub fn number(&self, key: &str) -> f64 {
        self.0.settings.borrow().number(key, 0.0)
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        self.0.settings.borrow().list(key)
    }

    pub fn set_flag(&self, key: &str, value: bool) {
        self.change(key, |s| s.set_flag(key, value));
    }

    pub fn set_text(&self, key: &str, value: &str) {
        self.change(key, |s| s.set_text(key, value));
    }

    pub fn set_int(&self, key: &str, value: i64) {
        self.change(key, |s| s.set_int(key, value));
    }

    pub fn set_number(&self, key: &str, value: f64) {
        self.change(key, |s| s.set_number(key, value));
    }

    pub fn set_list(&self, key: &str, value: &[String]) {
        self.change(key, |s| s.set_list(key, value));
    }

    /// Each time a setting changes, wherever it was changed: its key.
    pub fn on_setting(&self, f: impl Fn(&Kit, &str) + 'static) {
        self.0.on_setting.borrow_mut().push(std::rc::Rc::new(move |kit, key| f(kit, &key)));
    }

    fn change(&self, key: &str, set: impl FnOnce(&mut axiokyn_kit::Settings)) {
        let changed = {
            let mut settings = self.0.settings.borrow_mut();
            let as_text = |v: Option<&Value>| v.map(Value::as_text);
            let before = as_text(settings.value(key));
            set(&mut settings);
            before != as_text(settings.value(key))
        };
        if changed {
            self.changed(&[key.to_owned()]);
        }
    }

    /// These settings are others: every window shows it, the file keeps it
    /// and the app is told.
    fn changed(&self, keys: &[String]) {
        let look = keys.iter().any(|k| k.starts_with("appearance/"));
        for frame in self.0.frames.borrow().iter() {
            if look {
                self.apply_look(frame);
            }
            self.fill_prefs(frame);
        }
        if keys.iter().any(|k| k == "general/closeToTray") {
            self.check_tray();
        }
        self.save_soon();
        for key in keys {
            self.tell(&self.0.on_setting, key);
        }
    }

    /// Written once the changes stop coming: a slider sends many.
    pub(super) fn save_soon(&self) {
        let f = self.hook(|kit, ()| kit.save_now());
        self.0.save_timer.start(gui::Times::Once, Duration::from_millis(300), move || f(()));
    }

    pub(super) fn save_now(&self) {
        // A picture leaves the settings as they were.
        if self.0.offscreen {
            return;
        }
        if let Err(e) = self.0.settings.borrow_mut().save() {
            eprintln!("{}: settings: {e}", self.info().binary);
        }
    }

    /// What a window's `Prefs` says besides the settings themselves.
    pub(super) fn fill_prefs(&self, frame: &Frame) {
        let settings = self.0.settings.borrow();
        let language = i18n::differs_from_loaded(&settings.text("general/language", ""));
        let scale = (look::scale(&settings) - startup::applied_scale()).abs() > 1e-6;
        // The engine asks for the settings again below: not borrowed then.
        drop(settings);
        let text = match (language, scale) {
            (true, true) => tr("Kit", "Restart to see the new language and interface scale."),
            (true, false) => tr("Kit", "Restart to see the new language."),
            (false, true) => tr("Kit", "Restart to see the new interface scale."),
            (false, false) => String::new(),
        };
        let has_tray = self.0.tray.available.get();
        frame.with(|v| {
            v.prefs.set_restart_text(text.into());
            v.prefs.set_has_tray(has_tray);
            v.prefs.set_revision(v.prefs.get_revision().wrapping_add(1));
        });
    }

    pub(super) fn connect_prefs<C: KitWindow>(&self, window: &C) {
        /// What is read here is read again when a setting changes: the engine
        /// keeps a pure callback's result until a property it read changes.
        macro_rules! read {
            ($get:expr) => {{
                let (kit, window) = (self.weak(), window.weak());
                move |key: gui::SharedText| {
                    if let Some(w) = window.upgrade() {
                        let _ = w.prefs().get_revision();
                    }
                    let kit = kit.upgrade().map(Kit);
                    kit.map(|kit| $get(&kit, key.as_str())).unwrap_or_default()
                }
            }};
        }
        let prefs = window.prefs();
        prefs.on_flag(read!(|kit: &Kit, key: &str| kit.flag(key)));
        prefs.on_text(read!(|kit: &Kit, key: &str| gui::SharedText::from(kit.text(key).as_str())));
        prefs.on_number(read!(|kit: &Kit, key: &str| kit.number(key) as f32));
        let f = self.hook(|kit, (key, on): (gui::SharedText, bool)| kit.set_flag(&key, on));
        prefs.on_set_flag(move |key, on| f((key, on)));
        let f = self.hook(|kit, (key, text): (gui::SharedText, gui::SharedText)| kit.set_text(&key, &text));
        prefs.on_set_text(move |key, text| f((key, text)));
        let f = self.hook(|kit, (key, value): (gui::SharedText, f32)| kit.set_number(&key, shortest(value)));
        prefs.on_set_number(move |key, value| f((key, value)));
        let f = self.hook(|kit, ()| kit.ask_to_restore());
        prefs.on_restore_defaults(move || f(()));
        let f = self.hook(|kit, index| kit.pick_skin(index));
        window.appearance().on_pick_skin(f);
        let f = self.hook(|kit, index| kit.invert_skin(index));
        window.appearance().on_invert_skin(f);
    }

    fn ask_to_restore(&self) {
        let question = Question {
            title: tr("Kit", "Restore defaults?"),
            text: tr("Kit", "Every setting goes back to how it was when the app was installed. This cannot be undone."),
            accept: tr("Kit", "Restore"),
            danger: true,
            ..Question::default()
        };
        self.confirm(question, |kit| {
            let keys = kit.0.settings.borrow_mut().restore_defaults();
            if !keys.is_empty() {
                kit.changed(&keys);
            }
        });
    }
}

/// The number the interface shows, not the nearest that fits in 32 bits:
/// 0.1, not 0.10000000149011612.
fn shortest(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(value as f64)
}
