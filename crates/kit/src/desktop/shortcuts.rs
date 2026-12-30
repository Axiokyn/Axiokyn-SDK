// SPDX-License-Identifier: GPL-3.0-or-later
//! Shortcuts that work whatever window is in front. Who gives them depends on
//! the desktop: KDE (shortcuts/kde.rs), X11 itself, the portal of the others
//! on Wayland (shortcuts/portal.rs), or Windows (shortcuts/windows.rs).

#[cfg(target_os = "linux")]
mod kde;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(windows)]
mod windows;

use crate::keys::Keys;
use std::sync::Arc;
use std::sync::mpsc;

/// One that the app wants.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    /// What it is told by, always the same.
    pub id: String,
    /// What it does, for whoever reads the desktop's settings.
    pub text: String,
    /// The keys it has until someone changes them.
    pub first: Option<Keys>,
    pub keys: Option<Keys>,
}

/// What the desktop says of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// Whether there are any here, and whether it is the desktop who asks the
    /// person for the keys.
    There {
        any: bool,
        outside: bool,
    },
    Pressed(String),
    /// The keys one has now, as they are read. `other`: they were asked for,
    /// but someone has them ("" if nobody knows who).
    Has {
        id: String,
        keys: Option<Keys>,
        shown: String,
        other: Option<String>,
    },
}

impl Told {
    fn has(id: &str, keys: Option<Keys>, other: Option<String>) -> Self {
        Self::Has { id: id.to_owned(), keys, shown: keys.map(Keys::shown).unwrap_or_default(), other }
    }
}

pub(crate) type Tell = Arc<dyn Fn(Told) + Send + Sync>;

enum Order {
    /// All of them, from now on.
    Want(Vec<Shortcut>),
    /// Someone chose the keys of one.
    Keys(String, Option<Keys>),
    /// While the keys are being chosen, they do nothing.
    Quiet(bool),
    /// The desktop's own window to choose them.
    Choose,
    /// Who gives them has just started.
    #[cfg(target_os = "linux")]
    Again,
    End,
}

/// The app's, while it lives. All of it is done in a thread of its own.
pub struct Shortcuts {
    orders: mpsc::Sender<Order>,
    ended: mpsc::Receiver<()>,
}

impl Shortcuts {
    /// `tell` is called from other threads.
    pub fn new(all: Vec<Shortcut>, tell: impl Fn(Told) + Send + Sync + 'static) -> Option<Self> {
        let (orders, rx) = mpsc::channel();
        let (over, ended) = mpsc::channel();
        let _ = orders.send(Order::Want(all));
        let back = orders.clone();
        let run = move || {
            run(rx, back, Arc::new(tell));
            let _ = over.send(());
        };
        std::thread::Builder::new().name("shortcuts".into()).spawn(run).ok()?;
        Some(Self { orders, ended })
    }
    pub fn want(&self, all: Vec<Shortcut>) {
        let _ = self.orders.send(Order::Want(all));
    }
    pub fn set(&self, id: &str, keys: Option<Keys>) {
        let _ = self.orders.send(Order::Keys(id.to_owned(), keys));
    }
    pub fn quiet(&self, on: bool) {
        let _ = self.orders.send(Order::Quiet(on));
    }
    pub fn choose(&self) {
        let _ = self.orders.send(Order::Choose);
    }
}

impl Drop for Shortcuts {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::End);
        // The desktop may not answer: the app ends all the same.
        let _ = self.ended.recv_timeout(std::time::Duration::from_secs(1));
    }
}

#[cfg(target_os = "linux")]
fn run(orders: mpsc::Receiver<Order>, back: mpsc::Sender<Order>, tell: Tell) {
    if let Some(mut kde) = kde::Kde::new(crate::app::app(), back, tell.clone()) {
        tell(Told::There { any: true, outside: false });
        orders.iter().take_while(|o| !matches!(o, Order::End)).for_each(|o| kde.order(o));
        return kde.end();
    }
    if gui::native::on_x11() {
        tell(Told::There { any: true, outside: false });
        return x11(orders, tell);
    }
    match portal::Given::new(crate::app::app(), tell.clone()) {
        Some(mut given) => {
            tell(Told::There { any: true, outside: true });
            orders.iter().take_while(|o| !matches!(o, Order::End)).for_each(|o| given.order(o));
        }
        None => tell(Told::There { any: false, outside: false }),
    }
}

/// X11 itself: whoever asks for some keys first has them.
#[cfg(target_os = "linux")]
fn x11(orders: mpsc::Receiver<Order>, tell: Tell) {
    let mut all: Vec<Shortcut> = Vec::new();
    let mut quiet = false;
    for order in &orders {
        match order {
            Order::Want(new) => all = new,
            Order::Keys(id, keys) => all.iter_mut().filter(|s| s.id == id).for_each(|s| s.keys = keys),
            Order::Quiet(on) => quiet = on,
            Order::Choose | Order::Again => continue,
            Order::End => break,
        }
        let mine: Vec<_> = all.iter().filter_map(|s| Some((s.id.clone(), s.keys?))).collect();
        let wanted: Vec<_> = if quiet { vec![] } else { mine.iter().map(|(_, k)| (k.sym(), held(*k))).collect() };
        let (pressed, ids) = (tell.clone(), mine.iter().map(|m| m.0.clone()).collect::<Vec<_>>());
        let (tx, got) = mpsc::channel();
        // The connection is of the thread of the windows.
        let asked = gui::on_main_thread(move || {
            let _ = tx.send(gui::native::take_keys(wanted, move |i| {
                if let Some(id) = ids.get(i) {
                    pressed(Told::Pressed(id.clone()));
                }
            }));
        });
        let Some(got) = asked.ok().and_then(|()| got.recv().ok()) else { return };
        if quiet {
            continue;
        }
        for s in &all {
            let i = mine.iter().position(|m| m.0 == s.id);
            let good = i.is_none_or(|i| got.get(i) == Some(&true));
            tell(Told::has(&s.id, s.keys.filter(|_| good), (!good).then(String::new)));
        }
    }
}

/// What is held, as X11 has it.
#[cfg(target_os = "linux")]
fn held(k: Keys) -> u32 {
    use crate::keys::{ALT, CTRL, META, SHIFT};
    [(SHIFT, 1), (CTRL, 4), (ALT, 8), (META, 0x40)].iter().filter(|h| k.held() & h.0 != 0).map(|h| h.1).sum()
}

#[cfg(windows)]
use windows::run;
