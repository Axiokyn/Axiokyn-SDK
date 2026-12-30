//! The files of this program on their way to another one, with the mouse
//! (XDND): the window under it is told what comes and where, says whether it
//! takes it, and asks for it when it is let go of.

use super::X11;
use super::lib::*;
use super::link::Link;
use super::window::Window;
use crate::native::Event;
use std::cell::RefCell;
use std::ffi::{c_int, c_long, c_uint};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// The oldest version that is still spoken.
const OLDEST: c_long = 3;
/// In `cursor::NAMES`.
const COPIES: usize = 9;
const MOVES: usize = 10;
const LINKS: usize = 8;
const NOWHERE: usize = 11;

/// The window it is over.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    window: Xid,
    /// Who hears for it.
    ear: Xid,
    version: c_long,
}

struct Going {
    from: Weak<Window>,
    /// Where the mouse went that nobody was told of yet, and what is held.
    at: Option<([c_int; 2], c_uint)>,
    over: Option<Place>,
    /// It has not said yet whether it takes them.
    waits: bool,
    takes: bool,
    /// They were let go of there.
    dropped: bool,
    cursor: usize,
}

#[derive(Default)]
pub struct Out(RefCell<Option<Going>>);

impl Out {
    /// The button is down on that window: from here on the mouse takes them.
    pub fn start(&self, d: &X11, w: &Rc<Window>, all: &[PathBuf]) {
        let link = &d.link;
        self.end(d, false);
        let time = d.time.get();
        let taken = d.mouse.pressed().is_some() && !all.is_empty() && d.data.offer_files(d, all) && {
            const WHAT: c_uint = 1 << 3 | 1 << 6;
            const AT_ONCE: c_int = 1;
            let cursor = d.mouse.cursor(link, Some(NOWHERE));
            // SAFETY: only numbers.
            unsafe {
                (link.l.x.ungrab)(link.d, 0);
                let r = (link.l.x.grab)(link.d, w.x, 0, WHAT, AT_ONCE, AT_ONCE, 0, cursor, time);
                // Escape ends it, wherever it is.
                (link.l.x.grab_keys)(link.d, w.x, 0, AT_ONCE, AT_ONCE, time);
                r == 0
            }
        };
        if !taken {
            w.tell(Event::FilesTaken(false));
            return;
        }
        d.mouse.taken();
        w.tell(Event::MouseTaken);
        self.0.replace(Some(Going {
            from: Rc::downgrade(w),
            at: None,
            over: None,
            waits: false,
            takes: false,
            dropped: false,
            cursor: NOWHERE,
        }));
        link.flush();
    }

    /// Whether it was of this.
    pub fn heard(&self, d: &X11, e: &AnyEvent) -> bool {
        let mut going = self.0.borrow_mut();
        let Some(g) = going.as_mut().filter(|g| !g.dropped) else { return false };
        match e.kind() {
            MOTION => {
                let m: MotionEvent = e.of();
                d.time.set(m.time);
                g.at = Some(([m.root_x, m.root_y], m.state));
            }
            BUTTON_RELEASE => {
                let b: KeyEvent = e.of();
                d.time.set(b.time);
                g.at = Some(([b.root_x, b.root_y], b.state));
                g.follow(d);
                g.dropped = true;
                Self::leave_mouse(d);
                // If it has not said it yet, when it does.
                if !g.waits {
                    drop(going);
                    self.drop_there(d);
                }
            }
            KEY_PRESS => {
                const ESCAPE: Xid = 0xff1b;
                let k: KeyEvent = e.of();
                // SAFETY: only numbers.
                if c_uint::from(unsafe { (d.link.l.x.code)(d.link.d, ESCAPE) }) == k.code {
                    g.leave(d);
                    drop(going);
                    self.end(d, false);
                }
            }
            KEY_RELEASE => {}
            _ => return false,
        }
        true
    }

    /// Where the mouse is after all that happened.
    pub fn settle(&self, d: &X11) {
        if let Some(g) = self.0.borrow_mut().as_mut().filter(|g| !g.dropped) {
            g.follow(d);
        }
    }

    /// Whether it was what one of the others said.
    pub fn told(&self, d: &X11, e: &ClientMessage) -> bool {
        let n = &d.link.names;
        let mut going = self.0.borrow_mut();
        let its = |g: &Going| g.over.is_some_and(|o| o.window == e.data[0] as Xid);
        if e.about == n.dnd_status {
            let Some(g) = going.as_mut().filter(|g| its(g)) else { return true };
            (g.waits, g.takes) = (false, e.data[1] & 1 != 0);
            let how = e.data[4] as Xid;
            let cursor = match () {
                _ if !g.takes => NOWHERE,
                _ if how == n.dnd_move => MOVES,
                _ if how == n.dnd_link => LINKS,
                _ => COPIES,
            };
            if g.dropped {
                drop(going);
                self.drop_there(d);
            } else {
                g.show(d, cursor);
                g.follow(d);
            }
        } else if e.about == n.dnd_done {
            if going.as_ref().is_some_and(|g| g.dropped && its(g)) {
                drop(going);
                // (Until the last version it did not say whether it could.)
                self.end(d, e.data[1] & 1 != 0 || e.data[2] == 0);
            }
        } else {
            return false;
        }
        true
    }

    fn drop_there(&self, d: &X11) {
        let mut going = self.0.borrow_mut();
        let Some(g) = &mut *going else { return };
        match (g.over, g.from.upgrade()) {
            (Some(o), Some(w)) if g.takes => {
                d.link.tell(o.ear, o.window, d.link.names.dnd_drop, [w.x as c_long, 0, d.time.get() as c_long, 0, 0]);
                d.link.flush();
            }
            _ => {
                g.leave(d);
                drop(going);
                self.end(d, false);
            }
        }
    }

    fn leave_mouse(d: &X11) {
        // SAFETY: only numbers.
        unsafe {
            (d.link.l.x.ungrab)(d.link.d, 0);
            (d.link.l.x.ungrab_keys)(d.link.d, 0);
        }
        d.link.flush();
    }

    fn end(&self, d: &X11, taken: bool) {
        let Some(g) = self.0.take() else { return };
        if !g.dropped {
            Self::leave_mouse(d);
        }
        if let Some(w) = g.from.upgrade() {
            w.tell(Event::FilesTaken(taken));
        }
    }
}

impl Going {
    /// Whoever is under the mouse now is told of it.
    fn follow(&mut self, d: &X11) {
        let (link, n) = (&d.link, &d.link.names);
        let (Some((at, held)), Some(w)) = (self.at, self.from.upgrade()) else { return };
        let over = under(link, at);
        if over != self.over {
            self.leave(d);
            self.over = over;
            if let Some(o) = over {
                let version = o.version.min(super::data::DRAGS as c_long) << 24;
                link.tell(o.ear, o.window, n.dnd_enter, [w.x as c_long, version, n.files as c_long, 0, 0]);
            }
        }
        if self.waits {
            return;
        }
        self.at = None;
        let Some(o) = over else { return self.show(d, NOWHERE) };
        // As the file managers have it.
        let how = match held & 5 {
            1 => n.dnd_move,
            5 => n.dnd_link,
            _ => n.dnd_copy,
        };
        let at = c_long::from(at[0]) << 16 | c_long::from(at[1] & 0xffff);
        link.tell(o.ear, o.window, n.dnd_at, [w.x as c_long, 0, at, d.time.get() as c_long, how as c_long]);
        link.flush();
        self.waits = true;
    }

    /// The one it was over does not have it any more.
    fn leave(&mut self, d: &X11) {
        if let (Some(o), Some(w)) = (self.over.take(), self.from.upgrade()) {
            d.link.tell(o.ear, o.window, d.link.names.dnd_leave, [w.x as c_long, 0, 0, 0, 0]);
            d.link.flush();
        }
        (self.waits, self.takes) = (false, false);
    }

    fn show(&mut self, d: &X11, cursor: usize) {
        if std::mem::replace(&mut self.cursor, cursor) != cursor {
            const WHAT: c_uint = 1 << 3 | 1 << 6;
            // SAFETY: only numbers.
            unsafe { (d.link.l.x.grab_as)(d.link.d, WHAT, d.mouse.cursor(&d.link, Some(cursor)), d.time.get()) };
            d.link.flush();
        }
    }
}

/// The first window there, from the outermost, that takes things.
fn under(link: &Link, at: [c_int; 2]) -> Option<Place> {
    let mut window = link.root;
    for _ in 0..32 {
        let (mut x, mut y, mut inside) = (0, 0, 0);
        // SAFETY: it writes where it is told.
        let there =
            unsafe { (link.l.x.translate)(link.d, link.root, window, at[0], at[1], &mut x, &mut y, &mut inside) };
        if there == 0 || inside == 0 {
            break;
        }
        window = inside;
        if let Some(p) = place(link, window) {
            return Some(p);
        }
    }
    place(link, link.root)
}

fn place(link: &Link, window: Xid) -> Option<Place> {
    let n = &link.names;
    let word = |w, name| link.read(w, name, false)?.words.first().copied();
    // One that has it for another says so of itself too.
    let ear = word(window, n.dnd_proxy).filter(|p| word(*p, n.dnd_proxy) == Some(*p)).unwrap_or(window);
    let version = word(ear, n.dnd)? as c_long;
    (version >= OLDEST).then_some(Place { window, ear, version })
}
