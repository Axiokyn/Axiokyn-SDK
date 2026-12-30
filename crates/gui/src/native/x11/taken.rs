//! Keys that are heard whatever window is in front.

use super::X11;
use super::lib::*;
use super::link::Link;
use std::cell::RefCell;
use std::ffi::{c_int, c_uint};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

type Heard = Rc<dyn Fn(usize)>;

/// The ones that are taken, and who hears them by their place.
#[derive(Default)]
pub struct Taken(RefCell<Option<(Vec<One>, Heard)>>);

#[derive(Clone, Copy, PartialEq)]
struct One {
    sym: u32,
    held: u32,
    /// The key of the keyboard, 0 if nobody has it.
    code: u8,
}

/// Shift, Ctrl, Alt and the one of the system; the others may be on or not:
/// they are the ones of the locks.
const HELD: u32 = 0x4d;
const LOCKS: [u32; 4] = [0, 2, 0x10, 0x12];

static THERE: AtomicBool = AtomicBool::new(false);
thread_local!(static DESKTOP: RefCell<Weak<X11>> = const { RefCell::new(Weak::new()) });

pub fn there(d: &Weak<X11>) {
    THERE.store(true, Ordering::Relaxed);
    DESKTOP.set(d.clone());
}

/// Whether the windows are on X11, where a program can take keys for itself.
pub fn on_x11() -> bool {
    THERE.load(Ordering::Relaxed)
}

/// These keys, by their number and what is held with them (as X11 has both),
/// are heard by `f` from now on, whatever window is in front, and the ones of
/// before are not. Which of them are: another program may have one. On the
/// thread of the windows.
pub fn take_keys(all: Vec<(u32, u32)>, f: impl Fn(usize) + 'static) -> Vec<bool> {
    let Some(d) = DESKTOP.with_borrow(Weak::upgrade) else { return vec![false; all.len()] };
    let all = all.into_iter().map(|(sym, held)| One { sym, held, code: 0 }).collect();
    d.taken.set(&d.link, all, Rc::new(f))
}

impl One {
    fn take(&mut self, link: &Link) -> bool {
        // SAFETY: only numbers.
        self.code = unsafe { (link.l.x.code)(link.d, self.sym.into()) };
        let good = self.code != 0
            && link.goes_well(|| {
                const AT_ONCE: c_int = 1;
                for lock in LOCKS {
                    let (code, held) = (c_int::from(self.code), (self.held | lock) as c_uint);
                    // SAFETY: as above.
                    unsafe { (link.l.x.take_key)(link.d, code, held, link.root, 0, AT_ONCE, AT_ONCE) };
                }
            });
        if !good {
            // With some of the locks on it may have been free.
            self.leave(link);
        }
        good
    }
    fn leave(&mut self, link: &Link) {
        let code = std::mem::take(&mut self.code);
        for lock in LOCKS.iter().filter(|_| code != 0) {
            // SAFETY: only numbers.
            unsafe { (link.l.x.leave_key)(link.d, code.into(), (self.held | lock) as c_uint, link.root) };
        }
    }
}

impl Taken {
    fn set(&self, link: &Link, mut all: Vec<One>, f: Heard) -> Vec<bool> {
        if let Some((old, _)) = self.0.borrow_mut().as_mut() {
            old.iter_mut().for_each(|o| o.leave(link));
        }
        let got = all.iter_mut().map(|o| o.take(link)).collect();
        link.flush();
        *self.0.borrow_mut() = Some((all, f));
        got
    }

    /// The keys are in other places now.
    pub fn moved(&self, link: &Link) {
        if let Some((all, _)) = self.0.borrow_mut().as_mut() {
            all.iter_mut().for_each(|o| o.leave(link));
            all.iter_mut().for_each(|o| _ = o.take(link));
            link.flush();
        }
    }

    pub fn pressed(&self, k: &KeyEvent) {
        let found = self.0.borrow().as_ref().and_then(|(all, f)| {
            let i = all.iter().position(|o| u32::from(o.code) == k.code && o.held == k.state & HELD)?;
            Some((i, f.clone()))
        });
        if let Some((i, f)) = found {
            f(i);
        }
    }
}
