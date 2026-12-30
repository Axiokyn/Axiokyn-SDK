//! What every window of Windows is made with, and one that nobody sees: on a
//! thread of its own, for what the system only tells to a window (the icon in
//! the panel, the shortcuts, the media keys).

use super::{P, program, wide};
use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::JoinHandle;

/// What a message comes with, and what is answered.
pub type Word = usize;
pub type Long = isize;
pub type Proc = unsafe extern "system" fn(P, u32, Word, Long) -> Long;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    call: Proc,
    extra: [i32; 2],
    program: P,
    icon: P,
    cursor: P,
    background: P,
    menu: *const u16,
    name: *const u16,
    small_icon: P,
}
#[repr(C)]
pub struct Message {
    pub window: P,
    pub what: u32,
    pub word: Word,
    pub long: Long,
    pub time: u32,
    pub at: Point,
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegisterClassExW(c: *const Class) -> u16;
    pub fn CreateWindowExW(
        more: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: P,
        menu: P,
        program: P,
        data: P,
    ) -> P;
    pub fn DestroyWindow(w: P) -> i32;
    pub fn DefWindowProcW(w: P, what: u32, word: Word, long: Long) -> Long;
    fn GetMessageW(m: *mut Message, w: P, from: u32, to: u32) -> i32;
    pub fn TranslateMessage(m: *const Message) -> i32;
    pub fn DispatchMessageW(m: *const Message) -> Long;
    pub fn PostMessageW(w: P, what: u32, word: Word, long: Long) -> i32;
    fn PostQuitMessage(answer: i32);
    fn CreateIcon(program: P, w: i32, h: i32, planes: u8, bits: u8, mask: *const u8, colours: *const u8) -> P;
    pub fn DestroyIcon(i: P) -> i32;
}

/// A kind of window, heard by `call`. (Again with the same name, nothing.)
pub fn class(name: &str, call: Proc) {
    const TWO_CLICKS: u32 = 8;
    let name = wide(name);
    // SAFETY: it copies the name, and `call` lives as long as the program.
    unsafe {
        RegisterClassExW(&Class {
            size: size_of::<Class>() as u32,
            style: TWO_CLICKS,
            call,
            extra: [0; 2],
            program: program(),
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            name: name.as_ptr(),
            small_icon: null_mut(),
        });
    }
}

/// A picture as the system wants its icons, for [`DestroyIcon`] in the end;
/// null if it is not one.
pub fn icon(rgba: &[u8], [w, h]: [u32; 2]) -> P {
    if w == 0 || rgba.len() != w as usize * h as usize * 4 {
        return null_mut();
    }
    let colours: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    // (What is seen of it is in the colours: the mask says all.)
    let mask = vec![0u8; (w as usize).div_ceil(16) * 2 * h as usize];
    // SAFETY: as many as a picture that large has.
    unsafe { CreateIcon(program(), w as i32, h as i32, 1, 32, mask.as_ptr(), colours.as_ptr()) }
}

/// Who hears the messages; nothing said, the system does what it always does.
pub type Hears = Rc<dyn Fn(u32, Word, Long) -> Option<Long>>;

thread_local! {
    static HEARS: RefCell<Option<Hears>> = const { RefCell::new(None) };
}

/// The window nobody sees, while it lives.
pub struct Hidden {
    window: usize,
    thread: Option<JoinHandle<()>>,
}

const CLOSE: u32 = 0x8000;
/// The first message that is free for whoever has one.
pub const FREE: u32 = CLOSE + 1;
/// It is about to go.
pub const GONE: u32 = 2;

impl Hidden {
    /// `make` is called in its thread with the window, and says who hears it
    /// from then on: nobody, and there is none. What that one has goes just
    /// before the window.
    pub fn new(make: impl FnOnce(P) -> Option<Hears> + Send + 'static) -> Option<Self> {
        const NAME: &str = "Axiokyn hidden";
        let (tell, told) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new().name("window".into()).spawn(move || {
            class(NAME, hear);
            let name = wide(NAME);
            // Not one of those for messages only: they are not told what is
            // said to all (a new panel).
            // SAFETY: the name ends in zero.
            let window = unsafe {
                CreateWindowExW(0, name.as_ptr(), null(), 0, 0, 0, 0, 0, null_mut(), null_mut(), program(), null_mut())
            };
            let hears = if window.is_null() { None } else { make(window) };
            let there = hears.is_some();
            HEARS.set(hears);
            let _ = tell.send(there.then_some(window as usize));
            if !there {
                // SAFETY: of this thread, or null.
                unsafe { DestroyWindow(window) };
                return;
            }
            // SAFETY: it is written before it is read.
            unsafe {
                let mut m = std::mem::zeroed();
                while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        });
        let thread = Some(thread.ok()?);
        told.recv().ok().flatten().map(|window| Self { window, thread })
    }
    pub fn window(&self) -> P {
        self.window as P
    }
    pub fn post(&self, what: u32, word: Word, long: Long) -> bool {
        // SAFETY: only numbers.
        unsafe { PostMessageW(self.window(), what, word, long) != 0 }
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        self.post(CLOSE, 0, 0);
        // (Unless it is dropped from there.)
        if let Some(t) = self.thread.take().filter(|t| t.thread().id() != std::thread::current().id()) {
            let _ = t.join();
        }
    }
}

unsafe extern "system" fn hear(window: P, what: u32, word: Word, long: Long) -> Long {
    if what == CLOSE {
        // SAFETY: of this thread.
        unsafe { DestroyWindow(window) };
        return 0;
    }
    // A menu open in one of its answers hears others.
    let hears = HEARS.with_borrow(Clone::clone);
    let answer = hears.and_then(|h| h(what, word, long));
    if what == GONE {
        // (Out of the cell first: what goes with it may look there.)
        drop(HEARS.take());
    }
    // SAFETY: only numbers, and what the system gave.
    unsafe {
        if what == GONE {
            PostQuitMessage(0);
        }
        answer.unwrap_or_else(|| DefWindowProcW(window, what, word, long))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_nobody_sees() {
        assert_eq!((size_of::<Class>(), size_of::<Message>()), (80, 48));
        let (tx, rx) = mpsc::channel();
        let hidden = Hidden::new(move |_| {
            Some(Rc::new(move |what, word, long| {
                (what >= FREE || what == GONE).then(|| tx.send((what, word, long)).map_or(1, |()| 0))
            }))
        })
        .unwrap();
        assert!(hidden.post(FREE, 1, -2));
        drop(hidden);
        let all: Vec<_> = rx.iter().filter(|m| m.0 <= FREE + 1).collect();
        assert_eq!(all, [(FREE, 1, -2), (GONE, 0, 0)]);
        assert!(Hidden::new(|_| None).is_none());
    }

    #[test]
    fn a_picture_as_an_icon() {
        let it = icon(&[255; 16 * 16 * 4], [16, 16]);
        assert!(!it.is_null() && unsafe { DestroyIcon(it) } != 0);
        assert!(icon(&[0; 3], [1, 1]).is_null());
    }
}
