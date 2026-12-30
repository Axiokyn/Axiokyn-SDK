//! Windows that go with an edge of the screen: bars, that the others leave
//! their place to, and the ones that stay inside of what is left.

use super::State;
use super::sys::*;
use crate::native::Edge;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

/// What the system tells a bar with (one of the app's own numbers).
pub const TOLD: u32 = 0x8007;

const NEW: u32 = 0;
const REMOVE: u32 = 1;
const ASK_PLACE: u32 = 2;
const TAKE_PLACE: u32 = 3;
const ACTIVE: u32 = 6;
const MOVED: u32 = 9;

impl State {
    fn say(&self, what: u32, edge: u32, place: Rect) -> Rect {
        let size = size_of::<Bar>() as u32;
        // SAFETY: it reads that one, and writes a place there.
        unsafe {
            let mut b = Bar { size, window: self.window(), message: TOLD, edge, place, ..zeroed() };
            SHAppBarMessage(what, &mut b);
            b.place
        }
    }

    /// It is seen from now on, or no more.
    pub(super) fn stuck_seen(&self, on: bool) {
        let bar = on && self.stuck.get().is_some_and(|s| s.reserves);
        if self.bar.replace(bar) != bar {
            self.say(if bar { NEW } else { REMOVE }, 0, Rect::default());
        }
        if on {
            self.stick(true);
        }
    }

    /// Goes to its edge, of the screen in use if it is `new` there, as large
    /// as it was asked to be.
    pub(super) fn stick(&self, new: bool) {
        let Some(s) = self.stuck.get() else { return };
        let Some(m) = (if new { screen_in_use() } else { monitor(self.window()).map(|m| m.1) }) else { return };
        let size = self.fit(self.asked.get().pixels(self.scale.get()));
        let within = |r: Rect| s.place([[r.left, r.top], r.size()], size, self.scale.get());
        let mut room = m.work;
        if self.bar.get() {
            let edge = match s.edge {
                Edge::Left => 0,
                Edge::Right => 2,
                Edge::Top | Edge::TopLeft | Edge::TopRight => 1,
                _ => 3,
            };
            // As deep as it is, with what is between it and the edge.
            let deep = |mut r: Rect| {
                let [at, size] = within(r);
                match edge {
                    0 => r.right = at[0] + size[0],
                    1 => r.bottom = at[1] + size[1],
                    2 => r.left = at[0],
                    _ => r.top = at[1],
                }
                r
            };
            // The system moves it away from the bars there are.
            let free = self.say(ASK_PLACE, edge, deep(m.all));
            let mut to = m.all;
            match edge {
                0 => to.left = free.left,
                1 => to.top = free.top,
                2 => to.right = free.right,
                _ => to.bottom = free.bottom,
            }
            room = to;
            self.say(TAKE_PLACE, edge, deep(to));
        }
        let [at, size] = within(room);
        self.put(Some(at), size);
    }

    /// What the system tells of the bars and of the screens.
    pub(super) fn stuck_hears(&self, what: u32, word: usize, long: isize) {
        const POS_CHANGED: u32 = 0x47;
        const ACTIVATE: u32 = 0x6;
        const SETTING: u32 = 0x1a;
        const FREE_PART: usize = 0x2f;
        const SCREENS: u32 = 0x7e;
        const OTHERS_MOVED: usize = 1;
        const FULL_SCREEN: usize = 2;
        let bar = self.bar.get();
        match what {
            POS_CHANGED if bar => _ = self.say(MOVED, 0, Rect::default()),
            ACTIVATE if bar => _ = self.say(ACTIVE, 0, Rect::default()),
            TOLD if word == FULL_SCREEN => self.above(long == 0),
            TOLD if word == OTHERS_MOVED => self.stick(false),
            SETTING if word == FREE_PART && !bar => self.stick(false),
            SCREENS => self.stick(false),
            _ => {}
        }
    }

    /// Of all the others, or under them.
    fn above(&self, on: bool) {
        const WHERE_AND_HOW_LARGE: u32 = 1 | 2 | 0x10;
        let after = if on { -1isize } else { 1 };
        // SAFETY: the window is alive.
        unsafe { SetWindowPos(self.window(), after as P, 0, 0, 0, 0, WHERE_AND_HOW_LARGE) };
    }
}

/// The one the mouse is on.
fn screen_in_use() -> Option<Monitor> {
    const FIRST: u32 = 1;
    // SAFETY: it writes one point, and one screen as large as it says.
    unsafe {
        let mut at = Point { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let mut m = Monitor { size: size_of::<Monitor>() as u32, ..zeroed() };
        let it = MonitorFromPoint(at, FIRST);
        (it != null_mut() && GetMonitorInfoW(it, &mut m) != 0).then_some(m)
    }
}
