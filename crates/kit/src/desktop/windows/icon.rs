// SPDX-License-Identifier: GPL-3.0-or-later
//! An icon in Windows' panel, beside the clock, and what it says: the
//! notifications come from one too.

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use axiokyn_base::win::P;
use axiokyn_base::win::com::Guid;
use axiokyn_base::win::window::{DestroyIcon, FREE, Hidden, Point, Word, icon};

use crate::app::app;

/// NOTIFYICONDATAW.
#[repr(C)]
struct Data {
    size: u32,
    window: P,
    number: u32,
    what: u32,
    message: u32,
    picture: P,
    tip: [u16; 128],
    state: [u32; 2],
    text: [u16; 256],
    version: u32,
    title: [u16; 64],
    how: u32,
    name: Guid,
    large: P,
}

#[link(name = "shell32", kind = "raw-dylib")]
unsafe extern "system" {
    fn Shell_NotifyIconW(what: u32, data: *const Data) -> i32;
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetSystemMetrics(what: i32) -> i32;
}

const ADD: u32 = 0;
const CHANGE: u32 = 1;
const TAKE_AWAY: u32 = 2;
const SET_VERSION: u32 = 4;
// What a `Data` has.
const MESSAGE: u32 = 1;
const PICTURE: u32 = 2;
const TIP: u32 = 4;
const TEXT: u32 = 0x10;
const SHOW_TIP: u32 = 0x80;

/// The message an icon sends to its window; below, what for.
pub const TOLD: u32 = FREE;
pub const CLICKED: u32 = 0x400;
pub const CHOSEN_WITH_KEYS: u32 = 0x401;
pub const MENU: u32 = 0x7b;
const SAYING_HIDDEN: u32 = 0x403;
const SAYING_OVER: u32 = 0x404;
pub const SAYING_CLICKED: u32 = 0x405;

/// Where the pointer was when it was sent.
pub fn place(word: Word) -> Point {
    Point { x: word as i16 as i32, y: (word >> 16) as i16 as i32 }
}

/// Of a text, what fits, never half a letter; the rest stays in zero.
fn fill(to: &mut [u16], text: &str) {
    let mut at = 0;
    for c in text.chars().filter(|c| *c != '\0') {
        if at + c.len_utf16() >= to.len() {
            break;
        }
        at += c.encode_utf16(&mut to[at..]).len();
    }
}

fn data(window: P, what: u32) -> Data {
    const NUMBER: u32 = 1;
    // SAFETY: numbers, and null handles.
    Data { size: size_of::<Data>() as u32, window, number: NUMBER, what, message: TOLD, ..unsafe { zeroed() } }
}

/// Shows a notification from the icon of that window; false if it has none.
/// (Windows shows it as one of its own, and keeps it with the others.)
fn say(window: P, large: P, title: &str, text: &str) -> bool {
    /// The app's picture, large, and not while the person asked for quiet.
    const HOW: u32 = 4 | 0x20 | 0x80;
    let mut d = data(window, TEXT);
    fill(&mut d.title, title);
    // Without a text it would show nothing.
    fill(&mut d.text, if text.is_empty() { " " } else { text });
    (d.how, d.large) = (HOW, large);
    // SAFETY: it is as large as it says, and only read.
    unsafe { Shell_NotifyIconW(CHANGE, &d) != 0 }
}

/// The one the app has in the panel, for what it says.
static TRAY: AtomicUsize = AtomicUsize::new(0);

/// It is there while it lives. Of the thread of its window.
pub struct Icon {
    window: P,
    /// In the panel, and in what it says.
    pictures: [P; 2],
}

impl Icon {
    pub fn new(window: P) -> Icon {
        const LARGE: i32 = 11;
        const SMALL: i32 = 49;
        let picture = |which| {
            // SAFETY: numbers only.
            let size = unsafe { GetSystemMetrics(which) }.clamp(16, 256) as u32;
            let image = app().icon(size).and_then(axiokyn_base::png::read);
            image.map_or(null_mut(), |i| icon(&i.rgba, [i.width, i.height]))
        };
        Icon { window, pictures: [picture(SMALL), picture(LARGE)] }
    }

    /// Puts it in the panel (again, when there is a new one).
    pub fn add(&self, tip: &str) -> bool {
        const FOUR: u32 = 4;
        let mut d = data(self.window, MESSAGE | PICTURE | TIP | SHOW_TIP);
        d.picture = self.pictures[0];
        fill(&mut d.tip, tip);
        // SAFETY: as large as it says, and only read.
        unsafe {
            let there = Shell_NotifyIconW(ADD, &d) != 0;
            if there {
                d.version = FOUR;
                Shell_NotifyIconW(SET_VERSION, &d);
            }
            there
        }
    }

    /// The app says its things from this one.
    pub fn is_the_apps(&self) {
        TRAY.store(self.window as usize, Ordering::Release);
    }

    pub fn set_tip(&self, tip: &str) {
        let mut d = data(self.window, TIP | SHOW_TIP);
        fill(&mut d.tip, tip);
        // SAFETY: as above.
        unsafe { Shell_NotifyIconW(CHANGE, &d) };
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        let _ = TRAY.compare_exchange(self.window as usize, 0, Ordering::AcqRel, Ordering::Relaxed);
        // SAFETY: the pictures are ours, and nobody has them after it goes.
        unsafe {
            Shell_NotifyIconW(TAKE_AWAY, &data(self.window, 0));
            self.pictures.iter().filter(|p| !p.is_null()).for_each(|p| _ = DestroyIcon(*p));
        }
    }
}

/// A notification: from the app's icon, or from one that is there meanwhile
/// (and this waits). Not from the interface's thread.
pub fn notify(title: &str, text: &str) -> Result<(), String> {
    const AT_MOST: Duration = Duration::from_secs(30);
    let tray = TRAY.load(Ordering::Acquire);
    if tray != 0 && say(tray as P, null_mut(), title, text) {
        return Ok(());
    }
    let (over, wait) = mpsc::channel();
    let texts = (title.to_owned(), text.to_owned());
    let window = Hidden::new(move |window| {
        let icon = Icon::new(window);
        if !icon.add(app().name) || !say(window, icon.pictures[1], &texts.0, &texts.1) {
            return None;
        }
        Some(std::rc::Rc::new(move |what, _, long| {
            let _there = &icon;
            (what == TOLD).then(|| {
                if matches!(long as u32 & 0xffff, SAYING_HIDDEN | SAYING_OVER | SAYING_CLICKED) {
                    let _ = over.send(());
                }
                0
            })
        }))
    });
    window.as_ref().ok_or("the panel does not take it")?;
    let _ = wait.recv_timeout(AT_MOST);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_large_as_the_system_says() {
        assert_eq!(size_of::<Data>(), 976);
    }

    #[test]
    fn a_long_text_is_cut_between_letters() {
        let mut to = [0; 5];
        fill(&mut to, "ab\0c😀");
        assert_eq!(String::from_utf16_lossy(&to), "abc\0\0");
        let mut to = [0; 6];
        fill(&mut to, "abc😀d");
        assert_eq!(String::from_utf16_lossy(&to), "abc😀\0");
        assert_eq!(place(0xffff_0005), Point { x: 5, y: -1 });
    }
}
