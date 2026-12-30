//! What helps to write in the languages with more letters than keys. What it
//! is writing is shown by whoever has the text, not by the system.

use super::State;
use super::sys::*;
use crate::native::Event;
use std::ptr::null_mut;

pub const START: u32 = 0x10d;
pub const END: u32 = 0x10e;
pub const CHANGE: u32 = 0x10f;
/// It comes to the window: `long` says what it shows by itself.
pub const COMES: u32 = 0x281;
pub const SHOWS_WHAT_IT_WRITES: Long = 0x8000_0000;

/// The parts of what it writes.
const DRAFT: u32 = 8;
const KINDS: u32 = 0x10;
const CARET: u32 = 0x80;
const DONE: u32 = 0x800;

/// The one of a window, while this lives.
struct Context(P, P);

impl Context {
    fn new(window: P) -> Option<Self> {
        // SAFETY: the window is alive.
        let c = unsafe { ImmGetContext(window) };
        (!c.is_null()).then_some(Self(window, c))
    }
    fn bytes(&self, what: u32) -> Vec<u8> {
        // SAFETY: first how many there are; then no more than those.
        unsafe {
            let n = ImmGetCompositionStringW(self.1, what, null_mut(), 0).max(0);
            let mut out = vec![0; n as usize];
            let n = ImmGetCompositionStringW(self.1, what, out.as_mut_ptr().cast(), n as u32).max(0);
            out.truncate(n as usize);
            out
        }
    }
    fn wide(&self, what: u32) -> Vec<u16> {
        axiokyn_base::win::from_bytes(&self.bytes(what))
    }
    /// What it writes, and what is selected of it, in bytes.
    fn draft(&self) -> (String, Option<(usize, usize)>) {
        /// The one being chosen, before and after a choice.
        const CHOSEN: [u8; 2] = [1, 3];
        let (wide, kinds) = (self.wide(DRAFT), self.bytes(KINDS));
        let byte = |i: usize| String::from_utf16_lossy(&wide[..i.min(wide.len())]).len();
        let is = |k: &u8| CHOSEN.contains(k);
        let selected = match (kinds.iter().position(is), kinds.iter().rposition(is)) {
            (Some(a), Some(b)) => (byte(a), byte(b + 1)),
            _ => {
                // SAFETY: it is only a number, where there is no place to
                // write it.
                let at = unsafe { ImmGetCompositionStringW(self.1, CARET, null_mut(), 0) };
                let at = byte(at.max(0) as usize & 0xffff);
                (at, at)
            }
        };
        (String::from_utf16_lossy(&wide), Some(selected))
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: it came from there.
        unsafe { ImmReleaseContext(self.0, self.1) };
    }
}

impl State {
    pub fn ime_changed(&self, long: Long) {
        let Some(c) = Context::new(self.window()) else { return };
        let has = |what: u32| long as u32 & what != 0;
        if has(DONE) {
            self.ime_ended();
            let text = String::from_utf16_lossy(&c.wide(DONE));
            if !text.is_empty() {
                self.tell(Event::Commit(text));
            }
        }
        if has(DRAFT) || long == 0 {
            let (text, at) = c.draft();
            if text.is_empty() {
                return self.ime_ended();
            }
            self.composing.set(true);
            self.tell(Event::Compose(text, at));
        }
    }
    pub fn ime_ended(&self) {
        if self.composing.take() {
            self.tell(Event::Compose(String::new(), None));
        }
    }

    /// Where its list goes: next to the caret, without hiding it.
    pub fn ime_place(&self) {
        const AT_A_POINT: u32 = 2;
        const AWAY_FROM: u32 = 0x80;
        let (Some([x, y, w, h]), Some(c)) = (self.writing.get(), Context::new(self.window())) else { return };
        let at = Point { x: x.round() as i32, y: y.round() as i32 };
        let area = Rect {
            left: at.x,
            top: at.y,
            right: (x + w.max(1.0)).round() as i32,
            bottom: (y + h.max(1.0)).round() as i32,
        };
        // SAFETY: they are read before it answers.
        unsafe {
            ImmSetCompositionWindow(c.1, &Composition { style: AT_A_POINT, at, area });
            ImmSetCandidateWindow(c.1, &Candidates { index: 0, style: AWAY_FROM, at, area });
        }
    }

    /// Whether it may help in this window.
    pub fn ime_allow(&self, on: bool) {
        const NONE_AT_ALL: u32 = 1;
        const THE_ONE_THERE_WAS: u32 = 0x10;
        // SAFETY: the window is alive.
        unsafe { ImmAssociateContextEx(self.window(), null_mut(), if on { THE_ONE_THERE_WAS } else { NONE_AT_ALL }) };
        if !on {
            self.ime_ended();
        }
    }
}
