//! What only Windows needs.

use crate::{input, pointer};
use axiokyn_base::win::P;
use std::time::Duration;

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetDoubleClickTime() -> u32;
    fn GetCaretBlinkTime() -> u32;
    fn SystemParametersInfoW(what: u32, word: u32, to: P, tell: u32) -> i32;
}

/// The double click, the caret, and whether things move. Nobody says when
/// they change: they are read again when a window gets the keyboard.
pub fn read_settings() {
    const DOES_NOT_BLINK: u32 = u32::MAX;
    const THINGS_MOVE: u32 = 0x1042;
    let mut moves = 1i32;
    // SAFETY: they only read numbers of the system, and the last one writes
    // one of 32 bits there.
    let (click, blink, read) = unsafe {
        let read = SystemParametersInfoW(THINGS_MOVE, 0, (&raw mut moves).cast(), 0);
        (GetDoubleClickTime(), GetCaretBlinkTime(), read != 0)
    };
    pointer::set_click_time(Duration::from_millis(click as u64));
    input::set_blinking(blink != DOES_NOT_BLINK);
    if blink != 0 && blink != DOES_NOT_BLINK {
        input::set_blink_time(Duration::from_millis(blink as u64));
    }
    let still = read && moves == 0;
    crate::api::windows().iter().for_each(|w| w.set_reduced_motion(still));
}
