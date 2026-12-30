// SPDX-License-Identifier: GPL-3.0-or-later
//! The shortcuts of the portal, for the desktops that have no other way on
//! Wayland (GNOME, Hyprland…). The desktop asks the person, and it is there
//! that they are changed.

use super::{Order, Shortcut, Tell, Told};
use crate::app::AppInfo;
use crate::desktop::bus::{Signals, To, Value};
use crate::desktop::portal::Portal;

pub struct Given {
    portal: Portal,
    session: Option<String>,
    tell: Tell,
}

/// What it says of each one.
fn told(all: Option<&Value>, tell: &Tell) {
    for s in all.map(Value::all).unwrap_or_default() {
        if let [id, about, ..] = s.all()
            && let Some(id) = id.text()
        {
            let shown = about.get("trigger_description").and_then(Value::text).unwrap_or_default().to_owned();
            tell(Told::Has { id: id.to_owned(), keys: None, shown, other: None });
        }
    }
}

fn wanted(all: &[Shortcut]) -> Value {
    let one = |s: &Shortcut| {
        let keys = s.keys.or(s.first).map(|k| ("preferred_trigger", k.for_portal().into()));
        let about = [("description", Value::from(s.text.as_str()))].into_iter().chain(keys);
        Value::Struct(vec![s.id.as_str().into(), Value::map(about)])
    };
    Value::List("(sa{sv})".into(), all.iter().map(one).collect())
}

impl Given {
    pub fn new(info: &AppInfo, tell: Tell) -> Option<Self> {
        let portal = Portal::new("GlobalShortcuts")?;
        // Who it is: a program that is not in a sandbox has to say so before
        // anything else. (Not all know of it yet; those guess.)
        let me = To { interface: "org.freedesktop.host.portal.Registry", ..portal.to() };
        let _ = portal.bus.call(me, "Register", vec![info.id.into(), Value::map([])]);
        let signal = |name: &str| Signals {
            from: portal.owner.clone(),
            interface: portal.interface.clone(),
            name: name.into(),
            ..Signals::default()
        };
        let say = tell.clone();
        portal.bus.listen(signal("Activated"), move |_, m| say(Told::Pressed(m.text(1).to_owned()))).ok()?;
        let say = tell.clone();
        portal.bus.listen(signal("ShortcutsChanged"), move |_, m| told(m.body.get(1), &say)).ok()?;
        Some(Self { portal, session: None, tell })
    }

    pub fn order(&mut self, order: Order) {
        match order {
            Order::Want(all) => {
                // It is only asked once for each session.
                self.close();
                self.session = self.open(&all);
            }
            Order::Choose => {
                if let Some(session) = &self.session {
                    let body = vec![Value::path(session), "".into(), Value::map([])];
                    let _ = self.portal.bus.call(self.portal.to(), "ConfigureShortcuts", body);
                }
            }
            _ => {}
        }
    }

    fn open(&self, all: &[Shortcut]) -> Option<String> {
        let token = Portal::token();
        let made = self.portal.ask("CreateSession", vec![], vec![("session_handle_token", token.as_str().into())])?;
        let session = made.get("session_handle")?.text()?.to_owned();
        let with = vec![Value::path(&session), wanted(all), "".into()];
        let bound = self.portal.ask("BindShortcuts", with, vec![])?;
        told(bound.get("shortcuts"), &self.tell);
        Some(session)
    }

    fn close(&mut self) {
        if let Some(session) = self.session.take() {
            let to = To { path: &session, interface: "org.freedesktop.portal.Session", ..self.portal.to() };
            let _ = self.portal.bus.call(to, "Close", vec![]);
        }
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Keys;
    use std::sync::{Arc, Mutex};

    #[test]
    fn what_goes_and_comes() {
        let one = Shortcut { id: "new".into(), text: "New".into(), first: Keys::read("Ctrl+Alt+N"), keys: None };
        let v = wanted(&[one]);
        assert_eq!(v.signature(), "a(sa{sv})");
        let about = &v.all()[0].all()[1];
        assert_eq!(about.get("preferred_trigger").and_then(Value::text), Some("CTRL+ALT+n"));
        let said = Arc::new(Mutex::new(vec![]));
        let s = said.clone();
        let tell: Tell = Arc::new(move |t| s.lock().unwrap().push(t));
        let about = Value::map([("trigger_description", "Press Super+N".into())]);
        let of = Value::Struct(vec!["new".into(), about]);
        told(Some(&Value::List("(sa{sv})".into(), vec![of])), &tell);
        let shown = "Press Super+N".into();
        assert_eq!(*said.lock().unwrap(), [Told::Has { id: "new".into(), keys: None, shown, other: None }]);
    }
}
