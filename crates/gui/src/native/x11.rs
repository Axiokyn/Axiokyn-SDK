//! An X11 desktop: the connection and what is heard through it. What is of
//! one window is in `window`, the mouse and the fingers in `mouse`, the
//! keyboard in `keys`, and what goes from one program to another in `data`.

mod data;
mod drag;
mod keys;
mod lib;
mod link;
mod memory;
mod mouse;
mod taken;
mod window;

pub use memory::Memory;
pub use taken::{on_x11, take_keys};
pub use window::Window;

use super::Events;
use super::{Attributes, Event, Id, sys};
use crate::field::Clipboard;
use lib::*;
use link::{Link, Value};
use std::cell::{Cell, RefCell};
use std::ffi::{c_int, c_ulong};
use std::ptr::null_mut;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How the windows keep their colours.
struct Visual {
    it: P,
    id: c_ulong,
    depth: c_int,
    colormap: Xid,
}

impl Visual {
    fn find(link: &Link) -> Result<Self, String> {
        /// Red, green and blue, each with its bits.
        const PLAIN: c_int = 4;
        // The first one also has how opaque each pixel is.
        for depth in [32, 24] {
            let mut v = VisualInfo {
                visual: null_mut(),
                id: 0,
                screen: 0,
                depth: 0,
                class: 0,
                masks: [0; 3],
                colors: 0,
                bits: 0,
            };
            // SAFETY: it writes where it is told.
            let there = unsafe { (link.l.x.visual)(link.d, link.screen, depth, PLAIN, &mut v) } != 0;
            if there && v.masks == [0xff_0000, 0xff00, 0xff] {
                const NONE: c_int = 0;
                // SAFETY: the visual is alive as long as the connection.
                let colormap = unsafe { (link.l.x.colormap)(link.d, link.root, v.visual, NONE) };
                return Ok(Self { it: v.visual, id: v.id, depth, colormap });
            }
        }
        Err("the X11 desktop does not have millions of colours".into())
    }
}

pub struct X11 {
    me: Weak<Self>,
    pub events: Events,
    link: Link,
    visual: Visual,
    /// It can read the memory of this program, until it is known that not.
    shares: Cell<bool>,
    scale: Cell<f64>,
    /// When the last thing happened, for the desktop.
    time: Cell<Time>,
    /// The number of what the screens tell.
    screens: Option<c_int>,
    windows: RefCell<Vec<Weak<Window>>>,
    mouse: mouse::Mouse,
    keys: keys::Keys,
    data: data::Data,
    taken: taken::Taken,
    out: drag::Out,
}

impl X11 {
    pub fn new() -> Result<Rc<Self>, String> {
        let link = Link::new()?;
        let visual = Visual::find(&link)?;
        // SAFETY: only numbers.
        unsafe { (link.l.x.listen)(link.d, link.root, PROPERTY_MASK) };
        let shares = link.l.shm.is_some_and(|s| unsafe { (s.is)(link.d) } != 0);
        let screens = link.l.screens.and_then(|s| {
            const CHANGES: c_int = 1;
            let (mut event, mut error) = (0, 0);
            // SAFETY: it writes where it is told.
            unsafe {
                if (s.is)(link.d, &mut event, &mut error) == 0 {
                    return None;
                }
                (s.listen)(link.d, link.root, CHANGES);
            }
            Some(event)
        });
        let (mouse, keys, data) = (mouse::Mouse::new(&link), keys::Keys::new(&link)?, data::Data::new(&link));
        let new = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            events: Events::default(),
            scale: Cell::new(read_scale(&link)),
            time: Cell::default(),
            windows: RefCell::default(),
            shares: Cell::new(shares),
            link,
            visual,
            screens,
            mouse,
            keys,
            data,
            taken: taken::Taken::default(),
            out: drag::Out::default(),
        });
        taken::there(&new.me);
        Ok(new)
    }

    pub fn window(&self, a: Attributes) -> Result<Rc<Window>, String> {
        let me = self.me.upgrade().ok_or("there is no desktop")?;
        let w = Window::new(&me, a);
        let mut all = self.windows.borrow_mut();
        all.retain(|w| w.strong_count() > 0);
        all.push(Rc::downgrade(&w));
        Ok(w)
    }
    fn windows(&self) -> Vec<Rc<Window>> {
        self.windows.borrow().iter().filter_map(Weak::upgrade).collect()
    }
    fn window_of(&self, x: Xid) -> Option<Rc<Window>> {
        self.windows().into_iter().find(|w| w.x == x)
    }

    /// The ones that asked for it, once.
    pub fn to_paint(&self) -> Vec<Id> {
        self.windows().iter().filter(|w| w.paints()).map(|w| w.id).collect()
    }
    pub fn has_to_paint(&self) -> bool {
        self.windows().iter().any(|w| w.wants_paint())
    }
    pub fn clipboard(&self) -> Option<Rc<dyn Clipboard>> {
        Some(Rc::new(data::Pocket(self.me.clone())))
    }
    pub fn end(&self) {
        self.data.hand_over(self);
    }

    /// Until the desktop says something, or it is woken, or the time is over.
    /// Whether it was woken.
    pub fn wait(&self, waker: &sys::Waker, time: Option<Duration>) -> Result<bool, String> {
        // SAFETY: the connection is open.
        let (more, file) = unsafe { ((self.link.l.x.pending)(self.link.d) > 0, (self.link.l.x.file)(self.link.d)) };
        // The library, or a driver, may have read more than one thing.
        let time = if more { Some(Duration::ZERO) } else { time };
        let got = sys::wait(&[(file, false), (waker.file(), false)], time).map_err(|e| e.to_string())?;
        let mut e = AnyEvent::new();
        // SAFETY: there is one, and it is written where it is told.
        while unsafe { (self.link.l.x.pending)(self.link.d) } > 0 {
            unsafe { (self.link.l.x.next)(self.link.d, &mut e) };
            if !self.keys.filter(&self.link, &mut e) {
                self.heard(&mut e);
            }
        }
        self.out.settle(self);
        self.windows().iter().for_each(|w| w.settle());
        Ok(got[1])
    }

    fn heard(&self, e: &mut AnyEvent) {
        if self.out.heard(self, e) {
            return;
        }
        let Some(w) = self.window_of(e.window()) else { return self.heard_else(e) };
        let point = |x: c_int, y: c_int| [x, y].map(f64::from);
        match e.kind() {
            KEY_PRESS | KEY_RELEASE => self.keys.key(self, &w, e),
            FOCUS_IN | FOCUS_OUT => {
                let f: FocusEvent = e.of();
                // Someone took the keyboard for a moment, or it is only
                // because the mouse is there.
                const WHILE_TAKEN: [c_int; 2] = [1, 2];
                const NOT_ITS_OWN: [c_int; 2] = [2, 5];
                if !WHILE_TAKEN.contains(&f.mode) && !NOT_ITS_OWN.contains(&f.detail) {
                    self.keys.focused(self, &w, f.kind == FOCUS_IN);
                }
            }
            EXPOSE => {
                if e.of::<ExposeEvent>().count == 0 {
                    self.events.push(w.id, Event::Uncovered);
                }
            }
            CONFIGURE => w.configured(&e.of()),
            PROPERTY => {
                let p: PropertyEvent = e.of();
                self.time.set(p.time);
                if p.atom == self.link.names.state {
                    w.read_state();
                } else {
                    self.data.property(self, &p);
                }
            }
            CLIENT_MESSAGE => self.told(&w, &e.of()),
            SELECTION_NOTIFY => self.data.notified(self, &e.of()),
            // Without the extension of the mouse.
            BUTTON_PRESS | BUTTON_RELEASE => {
                let b: KeyEvent = e.of();
                self.time.set(b.time);
                let (at, root) = (point(b.x, b.y), [b.root_x, b.root_y]);
                self.mouse.button(self, &w, b.code as c_int, b.kind == BUTTON_PRESS, at, root, b.state);
            }
            MOTION => {
                let m: MotionEvent = e.of();
                self.time.set(m.time);
                self.mouse.moved(self, &w, point(m.x, m.y));
            }
            ENTER => {
                let c: CrossingEvent = e.of();
                self.mouse.entered(self, &w, point(c.x, c.y), c.state);
            }
            LEAVE => self.events.push(w.id, Event::MouseLeft),
            _ => {}
        }
    }

    /// What is not of a window of the app.
    fn heard_else(&self, e: &mut AnyEvent) {
        let x = &self.link.l.x;
        match e.kind() {
            GENERIC => {
                let mut c: Cookie = e.of();
                // SAFETY: what is taken apart is let go of; it has what it
                // says.
                unsafe {
                    if Some(c.extension) == self.mouse.extension() && (x.data)(self.link.d, &mut c) != 0 {
                        self.mouse.event(self, c.what, c.data);
                        (x.end_data)(self.link.d, &mut c);
                    }
                }
            }
            MAPPING => {
                // SAFETY: it is of that kind.
                unsafe { (x.mapping)(e) };
                self.taken.moved(&self.link);
            }
            KEY_PRESS => {
                let k: KeyEvent = e.of();
                self.time.set(k.time);
                self.taken.pressed(&k);
            }
            PROPERTY => {
                let p: PropertyEvent = e.of();
                if (p.window, p.atom) == (self.link.root, self.link.names.resources) {
                    self.read_scale();
                } else if (p.window, p.atom) == (self.link.root, self.link.names.room) {
                    self.windows().iter().for_each(|w| _ = w.stick());
                } else {
                    self.data.property(self, &p);
                }
            }
            SELECTION_REQUEST => self.data.requested(self, &e.of()),
            SELECTION_CLEAR => self.data.cleared(self, &e.of()),
            // The screens are others, perhaps with another rate.
            k if Some(k) == self.screens => {
                for w in self.windows() {
                    self.events.push(w.id, Event::Moved);
                    w.stick();
                }
            }
            _ => {}
        }
    }

    fn told(&self, w: &Rc<Window>, m: &ClientMessage) {
        let n = &self.link.names;
        if m.about == n.protocols {
            match m.data[0] as Xid {
                a if a == n.close => self.events.push(w.id, Event::Close),
                // It asks whether the program still answers.
                a if a == n.ping => {
                    self.link.ask(self.link.root, n.protocols, m.data);
                    self.link.flush();
                }
                _ => {}
            }
        } else if !self.out.told(self, m) {
            self.data.dragged(self, w, m);
        }
    }

    /// The person did something there: whoever has the windows wants to know
    /// when.
    fn used(&self, w: &Window) {
        let n = &self.link.names;
        self.link.set(w.x, n.user_time, n.cardinal, Value::Words(&[self.time.get()]));
    }

    fn read_scale(&self) {
        let new = read_scale(&self.link);
        let old = self.scale.replace(new);
        if old != new {
            self.windows().iter().for_each(|w| w.scaled(old, new));
        }
    }

    /// Where each screen is and how large, and how many times a second it is
    /// painted, in thousandths.
    fn all_screens(&self) -> Vec<([[c_int; 2]; 2], Option<u32>)> {
        let Some(s) = self.link.l.screens.filter(|_| self.screens.is_some()) else { return Vec::new() };
        // SAFETY: it says how many there are of each thing, and what it gives
        // is let go of.
        unsafe {
            let all = (s.resources)(self.link.d, self.link.root);
            let Some(r) = all.as_ref() else { return Vec::new() };
            let many = |n: c_int| usize::try_from(n).unwrap_or_default();
            let modes = if r.modes.is_null() { &[] } else { std::slice::from_raw_parts(r.modes, many(r.mode_count)) };
            let crtcs = if r.crtcs.is_null() { &[] } else { std::slice::from_raw_parts(r.crtcs, many(r.crtc_count)) };
            let mut screens = Vec::new();
            for c in crtcs {
                let it = (s.crtc)(self.link.d, all, *c);
                let Some(c) = it.as_ref() else { continue };
                // One without a mode shows nothing.
                if let Some(m) = modes.iter().find(|m| m.id == c.mode) {
                    screens.push(([c.at, c.size.map(|v| v as c_int)], rate(m)));
                }
                (s.end_crtc)(it);
            }
            (s.end_resources)(all);
            screens
        }
    }
    /// Of the screen that has that place, or if none does, the fastest one.
    fn refresh(&self, at: [c_int; 2]) -> Option<u32> {
        let all = self.all_screens();
        all.into_iter().filter_map(|(s, r)| Some((has(s, at), r?))).max().map(|r| r.1)
    }
    /// The one the mouse is on.
    fn screen_in_use(&self) -> Option<[[c_int; 2]; 2]> {
        let ([mut a, mut b], mut at, mut inside, mut held) = ([0; 2], [0; 2], [0; 2], 0);
        let ([x, y], [u, v], link) = (&mut at, &mut inside, &self.link);
        // SAFETY: it writes where it is told.
        unsafe { (link.l.x.pointer)(link.d, link.root, &mut a, &mut b, x, y, u, v, &mut held) };
        let all = self.all_screens();
        all.iter().find(|s| has(s.0, at)).or(all.first()).map(|s| s.0)
    }
}

fn has([from, size]: [[c_int; 2]; 2], at: [c_int; 2]) -> bool {
    (0..2).all(|i| (0..size[i]).contains(&(at[i] - from[i])))
}

fn rate(m: &Mode) -> Option<u32> {
    const INTERLACED: c_ulong = 1 << 4;
    const TWICE: c_ulong = 1 << 5;
    let mut lines = f64::from(m.height_total);
    if m.flags & TWICE != 0 {
        lines *= 2.0;
    }
    if m.flags & INTERLACED != 0 {
        lines /= 2.0;
    }
    let dots = f64::from(m.width_total) * lines;
    (dots > 0.0).then(|| (m.clock as f64 * 1000.0 / dots).round() as u32).filter(|r| *r > 0)
}

/// How many pixels a unit is, as the desktop tells it to everyone.
fn read_scale(link: &Link) -> f64 {
    let p = link.read(link.root, link.names.resources, false);
    let text = p.map(|p| String::from_utf8_lossy(&p.bytes).into_owned()).unwrap_or_default();
    scale_in(&text)
}
fn scale_in(resources: &str) -> f64 {
    let value = resources.lines().find_map(|l| l.strip_prefix("Xft.dpi")?.trim_start().strip_prefix(':'));
    let dpi = value.and_then(|v| v.trim().parse::<f64>().ok()).filter(|d| (48.0..=960.0).contains(d));
    dpi.unwrap_or(96.0) / 96.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_read() {
        assert_eq!(scale_in("Xcursor.size:\t24\nXft.dpi:\t144\n"), 1.5);
        assert_eq!(scale_in("Xft.dpi : 120"), 1.25);
        for t in ["", "Xft.dpi: many", "Xft.dpi: 0", "*Xft.dpi"] {
            assert_eq!(scale_in(t), 1.0, "{t}");
        }
    }

    #[test]
    fn a_screen_has_a_rate() {
        let m = Mode {
            id: 1,
            size: [1920, 1080],
            clock: 148_500_000,
            across: [0; 2],
            width_total: 2200,
            skew: 0,
            down: [0; 2],
            height_total: 1125,
            name: std::ptr::null(),
            name_length: 0,
            flags: 0,
        };
        assert_eq!(rate(&m), Some(60_000));
        assert_eq!(rate(&Mode { flags: 1 << 4, ..m }), Some(120_000));
        assert_eq!(rate(&Mode { width_total: 0, ..m }), None);
    }
}
