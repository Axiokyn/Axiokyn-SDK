// SPDX-License-Identifier: GPL-3.0-or-later
//! The shortcuts of Windows: whoever asks for some keys first has them, and
//! they come to a window, here one that nobody sees.

use super::{Order, Shortcut, Tell, Told};
use crate::keys::{ALT, CTRL, Keys, META, SHIFT};
use axiokyn_base::win::P;
use axiokyn_base::win::window::{FREE, Hidden};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegisterHotKey(w: P, id: i32, held: u32, key: u32) -> i32;
    fn UnregisterHotKey(w: P, id: i32) -> i32;
    fn VkKeyScanW(c: u16) -> i16;
}
const PRESSED: u32 = 0x312;

/// What is held and the key, as Windows has them.
fn of(keys: Keys) -> Option<[u32; 2]> {
    const ONCE: u32 = 0x4000;
    let held = [(ALT, 1), (CTRL, 2), (SHIFT, 4), (META, 8)];
    let held: u32 = held.iter().filter(|h| keys.held() & h.0 != 0).map(|h| h.1).sum();
    match keys.for_windows() {
        Ok(key) => Some([held | ONCE, key.into()]),
        // The key that writes it, and what has to be held for that: 1, 2 and 4
        // are Shift, Ctrl and Alt.
        Err(c) => {
            // SAFETY: a number.
            let k = unsafe { VkKeyScanW(c) } as u16;
            let more = [(1, 4), (2, 2), (4, 1)].iter().filter(|h| (k >> 8) & h.0 != 0).map(|h| h.1);
            (k != u16::MAX).then(|| [more.fold(held, |all, m| all | m) | ONCE, u32::from(k & 0xff)])
        }
    }
}

pub fn run(orders: mpsc::Receiver<Order>, _: mpsc::Sender<Order>, tell: Tell) {
    let mut all: Vec<Shortcut> = Vec::new();
    // The ones that are wanted now, for the thread of the window.
    let wanted = Arc::new(Mutex::new(Vec::<(String, Option<Keys>)>::new()));
    let (list, say) = (wanted.clone(), tell.clone());
    let window = Hidden::new(move |w| {
        let had = RefCell::new(Vec::<String>::new());
        Some(Rc::new(move |what, word, _| match what {
            FREE => {
                // SAFETY: the window is of this thread.
                (0..had.borrow().len()).for_each(|i| _ = unsafe { UnregisterHotKey(w, i as i32) });
                let list = list.lock().map(|l| l.clone()).unwrap_or_default();
                for (i, (id, keys)) in list.iter().enumerate() {
                    let good = keys.is_none_or(|k| {
                        // SAFETY: as above.
                        of(k).is_some_and(|[held, key]| unsafe { RegisterHotKey(w, i as i32, held, key) } != 0)
                    });
                    say(Told::has(id, keys.filter(|_| good), (!good).then(String::new)));
                }
                *had.borrow_mut() = list.into_iter().map(|l| l.0).collect();
                Some(0)
            }
            PRESSED => {
                if let Some(id) = had.borrow().get(word) {
                    say(Told::Pressed(id.clone()));
                }
                Some(0)
            }
            _ => None,
        }))
    });
    tell(Told::There { any: window.is_some(), outside: false });
    let Some(window) = window else { return };
    let mut quiet = false;
    for order in &orders {
        match order {
            Order::Want(new) => all = new,
            Order::Keys(id, keys) => all.iter_mut().filter(|s| s.id == id).for_each(|s| s.keys = keys),
            Order::Quiet(on) => quiet = on,
            Order::Choose => continue,
            Order::End => break,
        }
        if let Ok(mut list) = wanted.lock() {
            *list = if quiet { vec![] } else { all.iter().map(|s| (s.id.clone(), s.keys)).collect() };
        }
        window.post(FREE, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::Shortcuts;
    use super::*;

    #[test]
    fn as_windows_calls_them() {
        let of = |t: &str| of(Keys::read(t).unwrap());
        assert_eq!(of("Ctrl+Alt+N"), Some([0x4003, 0x4e]));
        assert_eq!(of("Meta+Shift+F9"), Some([0x400c, 0x78]));
        assert!(of("Ctrl+,").is_some_and(|k| k[1] == 0xbc));
    }

    #[test]
    fn they_are_given_and_taken() {
        let keys = Keys::read("Ctrl+Alt+Shift+F23");
        let one = |id: &str| vec![Shortcut { id: id.into(), text: String::new(), first: keys, keys }];
        let ask = |id| {
            let (tx, rx) = mpsc::channel();
            (Shortcuts::new(one(id), move |t| _ = tx.send(t)).unwrap(), rx)
        };
        let (_first, told) = ask("a");
        assert_eq!(told.recv().unwrap(), Told::There { any: true, outside: false });
        assert_eq!(told.recv().unwrap(), Told::has("a", keys, None));
        // The same ones, for another.
        let (_second, told) = ask("b");
        assert_eq!(told.iter().nth(1).unwrap(), Told::has("b", None, Some(String::new())));
    }
}
