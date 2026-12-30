//! What the system tells a window, one message at a time.

use super::keys;
use super::sys::*;
use super::{State, ime, turn};
use crate::native::{Event, Finger, Wheel};
use std::mem::{size_of, zeroed};
use std::rc::Rc;

const COMES_TO_BE: u32 = 0x81;
const USER_DATA: i32 = -21;
/// Not one of the window's; it is the system who asks.
pub const CANCEL: u32 = 0x1f;

/// SAFETY: the system calls it, with one of our windows.
pub unsafe extern "system" fn hear(w: P, what: u32, word: Word, long: Long) -> Long {
    // SAFETY: what is kept with the window is its `State`, from when it comes
    // to be until just before it goes; it lives at least until this is over.
    unsafe {
        if what == COMES_TO_BE {
            let state = (*(long as *const Create)).data;
            (*state.cast::<State>()).window.set(w);
            SetWindowLongPtrW(w, USER_DATA, state as isize);
        }
        let state = GetWindowLongPtrW(w, USER_DATA) as *const State;
        let answer = if state.is_null() {
            None
        } else {
            Rc::increment_strong_count(state);
            Rc::from_raw(state).hear(what, word, long)
        };
        answer.unwrap_or_else(|| DefWindowProcW(w, what, word, long))
    }
}

/// From here on it hears nothing.
pub fn forget(w: P) {
    // SAFETY: only numbers.
    unsafe { SetWindowLongPtrW(w, USER_DATA, 0) };
}

/// The system makes mouse out of the fingers: they are told already.
fn from_finger() -> bool {
    // SAFETY: only a number.
    unsafe { GetMessageExtraInfo() as u32 & 0xffff_ff80 == 0xff51_5780 }
}

impl State {
    /// Nothing if the system has to do what it always does.
    fn hear(&self, what: u32, word: Word, long: Long) -> Option<Long> {
        const MOVED: u32 = 0x3;
        const SIZED: u32 = 0x5;
        const FOCUS: u32 = 0x7;
        const NO_FOCUS: u32 = 0x8;
        const PAINT: u32 = 0xf;
        const CLOSE: u32 = 0x10;
        const ERASE: u32 = 0x14;
        const SESSION_ENDS: u32 = 0x16;
        const CURSOR: u32 = 0x20;
        const LIMITS: u32 = 0x24;
        const OBJECT: u32 = 0x3d;
        const CLIENT_SIZE: u32 = 0x83;
        const FRAME_ACTIVE: u32 = 0x86;
        const FRAME_PRESSED: u32 = 0xa1;
        const COMMAND: u32 = 0x112;
        const MENU_OPENS: u32 = 0x211;
        const MENU_CLOSES: u32 = 0x212;
        const CAPTURE_LOST: u32 = 0x215;
        const MOVING_BEGINS: u32 = 0x231;
        const MOVING_ENDS: u32 = 0x232;
        const TOUCH: u32 = 0x240;
        const SCALE: u32 = 0x2e0;
        const LETTER_OF_IME: u32 = 0x286;
        if self.stuck.get().is_some() {
            self.stuck_hears(what, word, long);
        }
        match what {
            // ---------------------------------------------------- its place
            CLIENT_SIZE if word != 0 && !self.frame => {
                // SAFETY: it comes with where the window will be.
                let r = unsafe { &mut *(long as *mut Rect) };
                self.inside(r);
                return Some(0);
            }
            LIMITS => {
                // SAFETY: it comes with one of these.
                self.limit(unsafe { &mut *(long as *mut MinMax) });
                return Some(0);
            }
            SIZED => {
                const MINIMIZED: Word = 1;
                if word != MINIMIZED {
                    self.sized([low(long) as u16 as u32, high(long) as u16 as u32], false);
                }
                self.go_on();
            }
            MOVED => self.tell(Event::Moved),
            SCALE => {
                self.scale.set((word & 0xffff) as f64 / 96.0);
                self.tell(Event::Scaled(self.scale.get()));
                // SAFETY: it comes with where it should be.
                let r = unsafe { &*(long as *const Rect) };
                if self.stuck.get().is_some() {
                    self.stick(false);
                } else {
                    self.put(Some([r.left, r.top]), r.size());
                }
                self.sized(self.pixels(), true);
                self.go_on();
                return Some(0);
            }
            MOVING_BEGINS | MENU_OPENS => self.system_loop(true),
            MOVING_ENDS | MENU_CLOSES => self.system_loop(false),
            COMMAND => {
                const MENU: Word = 0xf100;
                // Alt alone would open a menu that there is not.
                if word & 0xfff0 == MENU && long != b' ' as Long {
                    return Some(0);
                }
            }
            FRAME_PRESSED => {
                const TITLE: Word = 2;
                if word == TITLE {
                    // Otherwise it stops for half a second, waiting to see
                    // whether it is a double click.
                    self.post(MOUSE_MOVED, 0, long);
                }
            }
            // A window without frame is not painted one.
            FRAME_ACTIVE if !self.frame => {
                // SAFETY: the window is alive.
                return Some(unsafe { DefWindowProcW(self.window(), what, word, -1) });
            }

            // ------------------------------------------------- how it looks
            PAINT => {
                self.uncovered.set(true);
                self.paint.set(true);
                // SAFETY: the window is alive.
                unsafe { ValidateRect(self.window(), std::ptr::null()) };
                self.go_on();
                return Some(0);
            }
            ERASE => return Some(1),
            CURSOR if low(long) == 1 => {
                // SAFETY: it is one of the system's, or none.
                unsafe { SetCursor(self.cursor.get()) };
                return Some(1);
            }

            // -------------------------------------------------- how it ends
            CLOSE => {
                self.tell(Event::Close);
                self.go_on();
                return Some(0);
            }
            SESSION_ENDS if word != 0 => {
                // The program ends when this does.
                self.tell(Event::Close);
                turn();
                return Some(0);
            }

            // ------------------------------------------------- the keyboard
            FOCUS => self.focused(true),
            NO_FOCUS => self.focused(false),
            keys::KEY_DOWN | keys::KEY_UP | keys::SYSTEM_KEY_DOWN | keys::SYSTEM_KEY_UP => {
                return self.key(what, word, long);
            }
            keys::CHAR | LETTER_OF_IME => {
                self.letter(word);
                return Some(0);
            }
            ime::COMES => {
                let long = long & !ime::SHOWS_WHAT_IT_WRITES;
                // SAFETY: the window is alive.
                return Some(unsafe { DefWindowProcW(self.window(), what, word, long) });
            }
            ime::START => {
                self.ime_place();
                return Some(0);
            }
            ime::CHANGE => {
                self.ime_changed(long);
                return Some(0);
            }
            ime::END => self.ime_ended(),

            // ----------------------------------------- the mouse, the fingers
            CAPTURE_LOST => {
                // Something of the system took it.
                if self.buttons.take() != 0 {
                    self.tell(Event::MouseTaken);
                }
            }
            TOUCH => return self.touched(word & 0xffff, long),
            MOUSE_MOVED..=WHEEL_ACROSS | MOUSE_LEFT => return self.mouse(what, word, long),

            OBJECT => return self.object.borrow().as_ref().and_then(|f| f(word, long)),
            _ => {}
        }
        None
    }

    fn mouse(&self, what: u32, word: Word, long: Long) -> Option<Long> {
        const WHEEL: u32 = 0x20a;
        /// Left, right, middle, and the ones with a number; each pressed, let
        /// go of, and twice.
        const FIRST_BUTTON: u32 = 0x201;
        const NUMBERED: u32 = 3;
        if from_finger() {
            return Some(0);
        }
        match what {
            MOUSE_MOVED => {
                let at = [low(long), high(long)];
                if !self.mouse_in.replace(true) {
                    const LEAVES: u32 = 2;
                    let size = size_of::<Track>() as u32;
                    // SAFETY: it only reads it.
                    unsafe { TrackMouseEvent(&mut Track { size, flags: LEAVES, window: self.window(), time: 0 }) };
                }
                if self.mouse_at.replace(Some(at)) != Some(at) {
                    self.tell(Event::MouseMoved(at.map(f64::from)));
                }
            }
            MOUSE_LEFT => {
                self.mouse_in.set(false);
                self.mouse_at.set(None);
                self.tell(Event::MouseLeft);
            }
            WHEEL => self.tell(Event::Wheel(Wheel::Notches([0.0, high(word as Long) as f32 / 120.0]))),
            WHEEL_ACROSS => self.tell(Event::Wheel(Wheel::Notches([-high(word as Long) as f32 / 120.0, 0.0]))),
            _ => {
                let (which, how) = if what < WHEEL {
                    ((what - FIRST_BUTTON) / 3, (what - FIRST_BUTTON) % 3)
                } else {
                    // (The first one of these is the one after the wheel.)
                    (NUMBERED, what - WHEEL - 1)
                };
                let button = if which < NUMBERED { which + 1 } else { NUMBERED + (word >> 16) as u32 & 0xf };
                let (down, bit) = (how != 1, 1 << button);
                let before = self.buttons.get();
                let now = if down { before | bit } else { before & !bit };
                self.buttons.set(now);
                // The mouse is the window's until all are let go of.
                // SAFETY: the window is alive.
                unsafe {
                    match (before, now) {
                        (0, 1..) => _ = SetCapture(self.window()),
                        (1.., 0) => _ = ReleaseCapture(),
                        _ => {}
                    }
                }
                self.tell(Event::Mouse { down, button });
                return Some(Long::from(which == NUMBERED));
            }
        }
        Some(0)
    }

    fn touched(&self, count: usize, all: Long) -> Option<Long> {
        const MOVED: u32 = 1;
        const DOWN: u32 = 2;
        const UP: u32 = 4;
        // SAFETY: it writes no more than there is room for, and what came is
        // let go of.
        let fingers = unsafe {
            let mut fingers = vec![zeroed::<Touch>(); count];
            if GetTouchInputInfo(all, count as u32, fingers.as_mut_ptr(), size_of::<Touch>() as i32) == 0 {
                return None;
            }
            CloseTouchInputHandle(all);
            fingers
        };
        let corner = super::corner(self.window()).unwrap_or_default();
        for f in fingers {
            let what = match f.flags {
                f if f & DOWN != 0 => Finger::Down,
                f if f & UP != 0 => Finger::Up,
                f if f & MOVED != 0 => Finger::Moved,
                _ => continue,
            };
            let at = [f64::from(f.x) / 100.0 - f64::from(corner[0]), f64::from(f.y) / 100.0 - f64::from(corner[1])];
            self.tell(Event::Touch { finger: f.id.into(), what, at });
        }
        Some(0)
    }
}

pub const MOUSE_MOVED: u32 = 0x200;
const WHEEL_ACROSS: u32 = 0x20e;
const MOUSE_LEFT: u32 = 0x2a3;
