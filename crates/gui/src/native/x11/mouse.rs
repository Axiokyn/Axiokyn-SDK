//! The mouse, the wheel and the fingers. With XInput 2 the wheel can turn
//! less than a notch; without it there are only buttons.

use super::X11;
use super::lib::*;
use super::link::Link;
use super::window::Window;
use crate::input::Modifiers;
use crate::native::{Event, Finger, Wheel, cursor};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_int, c_uint, c_ulong};
use std::rc::{Rc, Weak};

/// Everything there is; of the ones that move the mouse, only the last ones.
const ALL_DEVICES: c_int = 0;
const ALL_MICE: c_int = 1;

/// A wheel of a mouse: it says how much it turned since ever.
struct Turning {
    number: c_int,
    down: bool,
    /// So much is a notch.
    notch: f64,
    last: f64,
}

struct Touching {
    id: c_int,
    window: Weak<Window>,
    at: [f64; 2],
}

pub struct Mouse {
    /// The number of the extension, if there is one that is new enough.
    extension: Option<c_int>,
    wheels: RefCell<HashMap<c_int, Vec<Turning>>>,
    /// Where it was told to be.
    at: Cell<[f64; 2]>,
    /// The button that is down, and where on the desktop it was pressed.
    press: Cell<Option<([c_int; 2], c_int)>>,
    fingers: RefCell<Vec<Touching>>,
    shapes: RefCell<HashMap<Option<usize>, Xid>>,
}

/// The modifiers that are held, as they are told with everything.
pub fn modifiers(state: c_uint) -> Modifiers {
    let has = |bit: c_uint| state & bit != 0;
    Modifiers { shift: has(1), control: has(4), alt: has(8), meta: has(64) }
}

impl Mouse {
    pub fn new(link: &Link) -> Self {
        let (mut number, mut event, mut error) = (0, 0, 0);
        // SAFETY: it writes where it is told, and the names end in zero.
        let extension = link.l.input.filter(|i| unsafe {
            let there = (link.l.x.extension)(link.d, c"XInputExtension".as_ptr(), &mut number, &mut event, &mut error);
            // The fingers came with 2.2.
            let (mut major, mut minor) = (2, 2);
            there != 0 && (i.version)(link.d, &mut major, &mut minor) == 0 && (major, minor) >= (2, 2)
        });
        let m = Self {
            extension: extension.map(|_| number),
            wheels: RefCell::default(),
            at: Cell::new([-1.0; 2]),
            press: Cell::default(),
            fingers: RefCell::default(),
            shapes: RefCell::default(),
        };
        m.select(link, link.root, ALL_DEVICES, &[xi::CHANGED, xi::HIERARCHY]);
        m.read_wheels(link);
        m
    }

    /// Whether it does not need the plain events.
    pub fn is_whole(&self) -> bool {
        self.extension.is_some()
    }
    pub fn extension(&self) -> Option<c_int> {
        self.extension
    }

    pub fn listen(&self, link: &Link, window: Xid) {
        use xi::*;
        let all = [PRESS, RELEASE, MOTION, ENTER, LEAVE, TOUCH_BEGIN, TOUCH_UPDATE, TOUCH_END];
        self.select(link, window, ALL_MICE, &all);
    }
    fn select(&self, link: &Link, window: Xid, device: c_int, what: &[c_int]) {
        let (Some(i), true) = (link.l.input, self.is_whole()) else { return };
        let mut bits = [0u8; 4];
        what.iter().for_each(|w| bits[*w as usize / 8] |= 1 << (w % 8));
        let mask = Mask { device, length: bits.len() as c_int, mask: bits.as_ptr() };
        // SAFETY: the bits are alive meanwhile.
        unsafe { (i.listen)(link.d, window, &mask, 1) };
    }

    /// Which wheels there are, and how much each one has turned by now.
    fn read_wheels(&self, link: &Link) {
        let (Some(i), true) = (link.l.input, self.is_whole()) else { return };
        let mut all = self.wheels.borrow_mut();
        all.clear();
        let mut count = 0;
        // SAFETY: it says how many there are of each thing, and each class
        // has the type its first number says.
        unsafe {
            let devices = (i.devices)(link.d, ALL_DEVICES, &mut count);
            if devices.is_null() {
                return;
            }
            for d in std::slice::from_raw_parts(devices, count.max(0) as usize) {
                if d.count <= 0 || d.classes.is_null() {
                    continue;
                }
                let classes = std::slice::from_raw_parts(d.classes, d.count as usize);
                let value = |number| {
                    let v = classes.iter().filter(|c| (***c).kind == VALUATOR).map(|c| &*c.cast::<ValuatorClass>());
                    v.into_iter().find(|v| v.number == number).map_or(0.0, |v| v.value)
                };
                let wheels = classes.iter().filter(|c| (***c).kind == SCROLL).map(|c| &*c.cast::<ScrollClass>());
                let wheels: Vec<_> = wheels
                    .filter(|w| w.increment != 0.0)
                    .map(|w| Turning { number: w.number, down: w.way == 1, notch: w.increment, last: value(w.number) })
                    .collect();
                if !wheels.is_empty() {
                    all.insert(d.id, wheels);
                }
            }
            (i.end_devices)(devices);
        }
    }

    pub fn forget(&self, w: &Window) {
        self.fingers.borrow_mut().retain(|f| !std::ptr::eq(f.window.as_ptr(), w));
    }
    pub fn pressed(&self) -> Option<([c_int; 2], c_int)> {
        self.press.get()
    }
    /// It is of whoever has the windows until it is let go of.
    pub fn taken(&self) {
        self.press.set(None);
        self.fingers.borrow_mut().clear();
    }

    // -------------------------------------------------------------- the events
    /// One of the extension, already taken apart.
    ///
    /// # Safety
    /// What it has is what `what` says.
    pub unsafe fn event(&self, d: &X11, what: c_int, data: P) {
        match what {
            // SAFETY: as this function's. (It is a shorter one, but it begins
            // the same way.)
            xi::CHANGED => {
                const ANOTHER_ONE_MOVES: c_int = 1;
                if unsafe { (&raw const (*data.cast::<DeviceEvent>()).detail).read() } != ANOTHER_ONE_MOVES {
                    self.read_wheels(&d.link);
                }
            }
            xi::HIERARCHY => self.read_wheels(&d.link),
            // SAFETY: as this function's.
            xi::ENTER | xi::LEAVE => {
                let e = unsafe { &*data.cast::<CrossingEvent2>() };
                let Some(w) = d.window_of(e.window) else { return };
                d.time.set(e.time);
                if what == xi::ENTER {
                    // They turned over other windows too.
                    self.read_wheels(&d.link);
                    self.entered(d, &w, e.at, e.modifiers[3] as c_uint);
                } else {
                    d.events.push(w.id, Event::MouseLeft);
                }
            }
            xi::PRESS | xi::RELEASE | xi::MOTION | xi::TOUCH_BEGIN | xi::TOUCH_UPDATE | xi::TOUCH_END => {
                // SAFETY: as this function's.
                let e = unsafe { &*data.cast::<DeviceEvent>() };
                let Some(w) = d.window_of(e.window) else { return };
                d.time.set(e.time);
                match what {
                    // Made up from a wheel or a finger, which are told apart.
                    xi::PRESS | xi::RELEASE if e.flags & xi::EMULATED != 0 => {}
                    xi::PRESS | xi::RELEASE => {
                        let root = e.root_at.map(|v| v.floor() as c_int);
                        self.button(d, &w, e.detail, what == xi::PRESS, e.at, root, e.modifiers[3] as c_uint);
                    }
                    xi::MOTION => {
                        self.turned(d, &w, e);
                        if e.flags & xi::EMULATED == 0 {
                            self.moved(d, &w, e.at);
                        }
                    }
                    _ => self.touched(d, &w, what, e),
                }
            }
            _ => {}
        }
    }

    pub fn entered(&self, d: &X11, w: &Window, at: [f64; 2], state: c_uint) {
        d.events.push(w.id, Event::Modifiers(modifiers(state)));
        self.at.set([-1.0; 2]);
        self.moved(d, w, at);
    }
    pub fn moved(&self, d: &X11, w: &Window, at: [f64; 2]) {
        if self.at.replace(at) != at {
            d.events.push(w.id, Event::MouseMoved(at));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn button(
        &self,
        d: &X11,
        w: &Window,
        button: c_int,
        down: bool,
        at: [f64; 2],
        root: [c_int; 2],
        state: c_uint,
    ) {
        let notch = match button {
            4 => Some([0.0, 1.0]),
            5 => Some([0.0, -1.0]),
            6 => Some([1.0, 0.0]),
            7 => Some([-1.0, 0.0]),
            _ => None,
        };
        self.moved(d, w, at);
        if let Some(n) = notch {
            if down {
                d.events.push(w.id, Event::Wheel(Wheel::Notches(n)));
            }
            return;
        }
        if down {
            d.events.push(w.id, Event::Modifiers(modifiers(state)));
            d.used(w);
        }
        self.press.set(down.then_some((root, button)));
        let button = match button {
            1 => 1,
            2 => 3,
            3 => 2,
            8 => 4,
            9 => 5,
            _ => 0,
        };
        d.events.push(w.id, Event::Mouse { down, button });
        // It was told that it left while it was down, when that is not heard.
        let size = w.pixels();
        if !down && !(0..2).all(|i| (0.0..size[i] as f64).contains(&at[i])) {
            d.events.push(w.id, Event::MouseLeft);
        }
    }

    fn turned(&self, d: &X11, w: &Window, e: &DeviceEvent) {
        let mut wheels = self.wheels.borrow_mut();
        let Some(wheels) = wheels.get_mut(&e.source) else { return };
        let mut by = [0.0; 2];
        let mut value = e.values;
        for n in 0..e.valuators.length.max(0) * 8 {
            // SAFETY: so many bytes, and a value for each bit that is set.
            let v = unsafe {
                if *e.valuators.mask.add(n as usize / 8) & 1 << (n % 8) == 0 {
                    continue;
                }
                let v = *value;
                value = value.add(1);
                v
            };
            if let Some(t) = wheels.iter_mut().find(|t| t.number == n) {
                let turned = (v - std::mem::replace(&mut t.last, v)) / t.notch;
                // What is seen goes the other way.
                by[usize::from(t.down)] -= turned as f32;
            }
        }
        if by != [0.0; 2] {
            d.events.push(w.id, Event::Wheel(Wheel::Notches(by)));
        }
    }

    fn touched(&self, d: &X11, w: &Rc<Window>, what: c_int, e: &DeviceEvent) {
        let mut all = self.fingers.borrow_mut();
        let i = all.iter().position(|f| f.id == e.detail);
        let told = match (what, i) {
            (xi::TOUCH_BEGIN, None) => {
                all.push(Touching { id: e.detail, window: Rc::downgrade(w), at: e.at });
                self.press.set(Some((e.root_at.map(|v| v.floor() as c_int), 1)));
                d.used(w);
                Finger::Down
            }
            (xi::TOUCH_UPDATE, Some(i)) if all[i].at != e.at => {
                all[i].at = e.at;
                Finger::Moved
            }
            (xi::TOUCH_END, Some(i)) => {
                all.remove(i);
                self.press.set(None);
                Finger::Up
            }
            _ => return,
        };
        d.events.push(w.id, Event::Touch { finger: e.detail as u32 as u64, what: told, at: e.at });
    }

    // -------------------------------------------------------------- its shapes
    /// The one of the user's theme; without it, one of the plain ones.
    pub fn cursor(&self, link: &Link, n: Option<usize>) -> Xid {
        *self.shapes.borrow_mut().entry(n).or_insert_with(|| match n {
            Some(n) => {
                let load = |name: &str| {
                    let (c, name) = (link.l.cursors?, CString::new(name).ok()?);
                    // SAFETY: the name ends in zero.
                    Some(unsafe { (c.load)(link.d, name.as_ptr()) }).filter(|c| *c != 0)
                };
                let named = cursor::NAMES[n].1.iter().find_map(|n| load(n));
                // SAFETY: only numbers.
                named.unwrap_or_else(|| unsafe { (link.l.x.font_cursor)(link.d, PLAIN[n]) })
            }
            // SAFETY: a byte for a row of eight.
            None => unsafe {
                let nothing = (link.l.x.bitmap)(link.d, link.root, [0].as_ptr(), 1, 1);
                let black = Color::default();
                let c = (link.l.x.pixmap_cursor)(link.d, nothing, nothing, &black, &black, 0, 0);
                (link.l.x.end_pixmap)(link.d, nothing);
                c
            },
        })
    }
}

/// The ones every X11 desktop has, in the order of `cursor::NAMES`.
const PLAIN: [c_uint; cursor::NAMES.len()] = [
    68, 68, 92, 60, 150, 150, 34, 152, 60, 60, 52, 0, 0, 60, 52, 108, 116, 138, 96, 16, 70, 136, 134, 14, 12, 108, 116,
    136, 134,
];

const _: () = assert!(size_of::<c_ulong>() == 8, "the types are the ones of 64 bits");
