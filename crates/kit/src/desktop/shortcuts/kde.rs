// SPDX-License-Identifier: GPL-3.0-or-later
//! KDE's shortcuts, `kglobalaccel`: the same that System Settings › Shortcuts
//! shows, where the app's are too and can be changed. What it keeps is what
//! counts: the app only says which ones they are the first time.

use super::{Order, Shortcut, Tell, Told};
use crate::app::AppInfo;
use crate::desktop::bus::{Answer, Bus, Error, Signals, To, Value};
use crate::keys::Keys;
use std::sync::{Arc, Mutex, mpsc};

const NAME: &str = "org.kde.kglobalaccel";
const TO: To = To { name: NAME, path: "/kglobalaccel", interface: "org.kde.KGlobalAccel" };

/// How the keys are set: someone listens; these, not the ones it keeps; and
/// they are the ones it has until they are changed.
const LISTENS: u32 = 2;
const THESE: u32 = 4;
const FIRST: u32 = 8;

pub struct Kde {
    bus: Bus,
    /// The app, for KDE and for people.
    who: [&'static str; 2],
    all: Vec<Shortcut>,
    /// Its ids: what is told of others is not for it.
    ids: Arc<Mutex<Vec<String>>>,
    tell: Tell,
}

/// A list of keys, each with room for the four that KDE can have in a row.
fn list(keys: Option<Keys>) -> Value {
    let one =
        |k: Keys| Value::Struct(vec![Value::List("i".into(), [k.number() as i32, 0, 0, 0].map(Value::I32).into())]);
    Value::List("(ai)".into(), keys.into_iter().map(one).collect())
}
/// The first of them that is known.
fn first(v: Option<&Value>) -> Option<Keys> {
    v?.all().iter().find_map(|k| Keys::from_number(k.all().first()?.all().first()?.int()?.try_into().ok()?))
}

impl Kde {
    /// Nothing if it is not running. (Asking it for something would start it,
    /// and outside KDE nobody would give it the keys.)
    pub fn new(info: &AppInfo, back: mpsc::Sender<Order>, tell: Tell) -> Option<Self> {
        let bus = Bus::session().ok().filter(|b| b.has(NAME))?;
        Self::over(bus, info, back, tell).ok()
    }

    pub(super) fn over(bus: Bus, info: &AppInfo, back: mpsc::Sender<Order>, tell: Tell) -> Result<Self, Error> {
        let (who, ids) = ([info.binary, info.name], Arc::new(Mutex::new(Vec::<String>::new())));
        let mine = |ids: &Arc<Mutex<Vec<String>>>| {
            let ids = ids.clone();
            move |c: &str, id: &str| c == who[0] && ids.lock().is_ok_and(|i| i.iter().any(|i| i == id))
        };
        let (is, say) = (mine(&ids), tell.clone());
        let pressed = Signals { name: "globalShortcutPressed".into(), first: who[0].into(), ..Signals::default() };
        bus.listen(pressed, move |_, m| {
            if is(m.text(0), m.text(1)) {
                say(Told::Pressed(m.text(1).to_owned()));
            }
        })?;
        // They were changed in System Settings.
        let (is, say) = (mine(&ids), tell.clone());
        let changed =
            Signals { name: "yourShortcutsChanged".into(), interface: TO.interface.into(), ..Signals::default() };
        bus.listen(changed, move |_, m| {
            let of = |i: usize| m.body.first().and_then(|a| a.all().get(i)?.text()).unwrap_or_default();
            if is(of(0), of(1)) {
                say(Told::has(of(1), first(m.body.get(1)), None));
            }
        })?;
        let started = Signals {
            from: "org.freedesktop.DBus".into(),
            name: "NameOwnerChanged".into(),
            first: NAME.into(),
            ..Signals::default()
        };
        let back = Mutex::new(back);
        bus.listen(started, move |_, m| {
            if !m.text(2).is_empty() {
                let _ = back.lock().map(|b| b.send(Order::Again));
            }
        })?;
        Ok(Self { bus, who, all: Vec::new(), ids, tell })
    }

    fn call(&self, method: &str, body: Vec<Value>) -> Answer {
        self.bus.call(TO, method, body).inspect_err(|e| eprintln!("{}: shortcuts: {method}: {e}", self.who[0]))
    }
    fn id(&self, s: &Shortcut) -> Value {
        Value::texts([self.who[0], &s.id, self.who[1], &s.text])
    }

    pub fn order(&mut self, order: Order) {
        match order {
            Order::Want(all) => {
                for old in self.all.iter().filter(|o| !all.iter().any(|s| s.id == o.id)) {
                    let _ = self.call("unregister", vec![self.who[0].into(), old.id.as_str().into()]);
                }
                let new: Vec<_> = all.iter().filter(|s| !self.all.contains(s)).cloned().collect();
                self.all = all;
                if let Ok(mut ids) = self.ids.lock() {
                    *ids = self.all.iter().map(|s| s.id.clone()).collect();
                }
                new.iter().for_each(|s| self.add(s));
            }
            Order::Again => self.all.iter().for_each(|s| self.add(s)),
            Order::Keys(id, keys) => {
                let Some(s) = self.all.iter_mut().find(|s| s.id == id) else { return };
                s.keys = keys;
                let s = s.clone();
                self.set(&s, LISTENS | THESE);
            }
            // The one being chosen may be another's.
            Order::Quiet(on) => drop(self.call("blockGlobalShortcuts", vec![on.into()])),
            Order::Choose | Order::End => {}
        }
    }

    fn add(&self, s: &Shortcut) {
        let _ = self.call("doRegister", vec![self.id(s)]);
        let _ = self.call("setShortcutKeys", vec![self.id(s), list(s.first), FIRST.into()]);
        self.set(s, LISTENS);
    }
    /// And says what came of it.
    fn set(&self, s: &Shortcut, how: u32) {
        let Ok(got) = self.call("setShortcutKeys", vec![self.id(s), list(s.keys), how.into()]) else { return };
        let got = first(got.first());
        let other = s.keys.filter(|_| got.is_none()).and_then(|k| self.holder(k));
        (self.tell)(Told::has(&s.id, got, other));
    }
    /// Who has them: "KWin: Overview".
    fn holder(&self, keys: Keys) -> Option<String> {
        let all = self.call("getGlobalShortcutsByKey", vec![(keys.number() as i32).into()]).ok()?;
        let other = all.first()?.all().iter().find(|h| h.all().get(2).and_then(Value::text) != Some(self.who[0]))?;
        let of = |i: usize| other.all().get(i).and_then(Value::text).unwrap_or_default();
        Some(format!("{}: {}", of(3), of(1)))
    }

    /// Nobody listens to them any more; KDE keeps their keys.
    pub fn end(&self) {
        for s in &self.all {
            let _ = self.call("setInactive", vec![self.id(s)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::bus::Interface;
    use std::os::unix::net::UnixStream;

    const WHO: AppInfo = AppInfo { binary: "notes", name: "Notes", ..AppInfo::NONE };

    #[test]
    fn as_kde_wants_them() {
        let (a, b) = UnixStream::pair().unwrap();
        let (kde, app) = (Bus::over(a).unwrap(), Bus::over(b).unwrap());
        let (tx, asked) = mpsc::channel();
        let tx = Mutex::new(tx);
        let log = move |t: String| tx.lock().unwrap().send(t).unwrap();
        let log = Arc::new(log);
        let mut it = Interface::new(TO.interface);
        for name in ["doRegister", "setInactive"] {
            let log = log.clone();
            it = it.method(name, "as", "", move |m| {
                log(format!("{name} {}", m.body[0].all()[1].text().unwrap()));
                Ok(vec![])
            });
        }
        let said = log.clone();
        it = it
            .method("setShortcutKeys", "asa(ai)u", "a(ai)", move |m| {
                let keys = first(m.body.get(1));
                said(format!(
                    "{} {} {}",
                    m.body[0].all()[1].text().unwrap(),
                    keys.map_or("-".into(), |k| k.to_string()),
                    m.int(2)
                ));
                // Someone has that one.
                Ok(vec![list(keys.filter(|k| *k != Keys::read("Meta+W").unwrap()))])
            })
            .method("getGlobalShortcutsByKey", "i", "a(ssssssaiai)", |_| {
                let mut one: Vec<Value> = ["Overview", "Overview", "kwin", "KWin", "", ""].map(Into::into).into();
                one.extend([Value::List("i".into(), vec![]), Value::List("i".into(), vec![])]);
                Ok(vec![Value::List("(ssssssaiai)".into(), vec![Value::Struct(one)])])
            });
        kde.serve_interface(TO.path, it);

        let (tell, told) = mpsc::channel();
        let tell = Mutex::new(tell);
        let mut mine =
            Kde::over(app, &WHO, mpsc::channel().0, Arc::new(move |t| tell.lock().unwrap().send(t).unwrap())).unwrap();
        let ctrl_n = Keys::read("Ctrl+Alt+N");
        let new = Shortcut { id: "new".into(), text: "New note".into(), first: ctrl_n, keys: ctrl_n };
        mine.order(Order::Want(vec![new.clone()]));
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), ["doRegister new", "new Ctrl+Alt+N 8", "new Ctrl+Alt+N 2"]);
        assert_eq!(told.try_recv().unwrap(), Told::has("new", ctrl_n, None));
        // The same ones again are nothing new.
        mine.order(Order::Want(vec![new]));
        assert_eq!(asked.try_iter().count(), 0);

        mine.order(Order::Keys("new".into(), Keys::read("Meta+W")));
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), ["new Meta+W 6"]);
        assert_eq!(told.try_recv().unwrap(), Told::has("new", None, Some("KWin: Overview".into())));

        let press = |c: &str, id: &str| {
            let body = vec![c.into(), id.into(), 5i64.into()];
            kde.signal("/component/notes", "org.kde.kglobalaccel.Component", "globalShortcutPressed", body).unwrap();
        };
        press("others", "new");
        press("notes", "another");
        press("notes", "new");
        let f9 = Keys::read("F9");
        let id = Value::texts(["notes", "new", "Notes", "New note"]);
        kde.signal(TO.path, TO.interface, "yourShortcutsChanged", vec![id, list(f9)]).unwrap();
        assert_eq!(
            [told.recv().unwrap(), told.recv().unwrap()],
            [Told::Pressed("new".into()), Told::has("new", f9, None)]
        );
        mine.end();
        assert_eq!(asked.recv().unwrap(), "setInactive new");
    }
}
