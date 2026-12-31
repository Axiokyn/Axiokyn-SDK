//! Files that are dragged over a window, and from one to other programs.

use super::sys::*;
use super::{Shared, State};
use crate::native::Event;
use axiokyn_base::win::com::{Answer, BAD_POINTER, Com, FINE, Faces, Guid, Object};
use axiokyn_base::win::{text, wide};
use axiokyn_base::{call, table};
use std::ffi::c_void;
use std::mem::zeroed;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::rc::Weak;

const DROP_TARGET: Guid = Guid::new(0x00000122_0000_0000_c000_000000000046);
const DROP_SOURCE: Guid = Guid::new(0x00000121_0000_0000_c000_000000000046);
const DATA: Guid = Guid::new(0x0000010e_0000_0000_c000_000000000046);

const COPY: u32 = 1;
const MOVE: u32 = 2;
const LINK: u32 = 4;

#[link(name = "shell32", kind = "raw-dylib")]
unsafe extern "system" {
    fn DragQueryFileW(files: P, i: u32, to: *mut u16, long: u32) -> u32;
    fn SHParseDisplayName(name: *const u16, how: P, out: *mut P, ask: u32, told: *mut u32) -> Answer;
    fn SHCreateDataObject(folder: P, count: u32, all: *const P, inner: P, face: *const Guid, out: *mut P) -> Answer;
    fn SHDoDragDrop(w: P, data: P, source: P, can: u32, did: *mut u32) -> Answer;
    fn ILFree(it: P);
}

/// How a thing is asked for.
#[repr(C)]
struct Format {
    kind: u16,
    device: P,
    aspect: u32,
    index: i32,
    how: u32,
}
/// How it comes.
#[repr(C)]
pub struct Medium {
    how: u32,
    what: P,
    owner: P,
}

/// The files in what is dragged.
///
/// # Safety
/// It is an IDataObject, or null.
unsafe fn files(data: P) -> Vec<PathBuf> {
    const FILES: u16 = 15;
    const CONTENT: u32 = 1;
    const IN_MEMORY: u32 = 1;
    const HOW_MANY: u32 = u32::MAX;
    // SAFETY: as this function's; what comes is let go of after reading it.
    unsafe {
        let Some(data) = Com::lent(data) else { return Vec::new() };
        let format = Format { kind: FILES, device: null_mut(), aspect: CONTENT, index: -1, how: IN_MEMORY };
        let mut m: Medium = zeroed();
        if call!(data, 3, &format => *const Format, &mut m => *mut Medium) != FINE {
            return Vec::new();
        }
        let all = (0..DragQueryFileW(m.what, HOW_MANY, null_mut(), 0))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(m.what, i, null_mut(), 0) as usize + 1];
                DragQueryFileW(m.what, i, name.as_mut_ptr(), name.len() as u32);
                PathBuf::from(text(&name))
            })
            .collect();
        ReleaseStgMedium(&mut m);
        all
    }
}

/// Who is told of what is dragged over a window.
pub struct Target {
    pub window: Weak<State>,
    /// There are files in it.
    pub good: std::cell::Cell<bool>,
}

impl Faces<1> for Target {
    const FACES: [(&'static [Guid], *const c_void); 1] =
        [(&[DROP_TARGET], table!(Target, 1, 0; enter, over, leave, drop_))];
}

impl Target {
    /// What will be done with them.
    ///
    /// # Safety
    /// `effect` is what the source allows, or null.
    unsafe fn answer(&self, effect: *mut u32) -> Answer {
        if effect.is_null() {
            return BAD_POINTER;
        }
        // SAFETY: as this function's.
        unsafe {
            let can = *effect;
            let first = [COPY, LINK, MOVE].into_iter().find(|e| can & e != 0).unwrap_or(0);
            *effect = if self.good.get() { first } else { 0 };
        }
        FINE
    }
    /// Where they are; `at` is of the whole screen.
    fn told_at(&self, at: Point) {
        if let Some(from) = self.window.upgrade().filter(|_| self.good.get()).and_then(|w| super::corner(w.window())) {
            self.tell(Event::FilesAt([at.x - from[0], at.y - from[1]].map(f64::from)));
        }
    }
    fn tell(&self, e: Event) {
        self.window.upgrade().iter().for_each(|w| w.tell(e.clone()));
    }
}

/// SAFETY of the four: the system calls them with one of ours and with what
/// Microsoft wrote.
unsafe extern "system" fn enter(this: P, data: P, _keys: u32, at: Point, effect: *mut u32) -> Answer {
    unsafe {
        let me = &Object::<Target, 1>::of::<0>(this).it;
        let files = files(data);
        me.good.set(!files.is_empty());
        if me.good.get() {
            me.tell(Event::FilesOver(files));
            me.told_at(at);
        }
        me.answer(effect)
    }
}
unsafe extern "system" fn over(this: P, _keys: u32, at: Point, effect: *mut u32) -> Answer {
    unsafe {
        let me = &Object::<Target, 1>::of::<0>(this).it;
        me.told_at(at);
        me.answer(effect)
    }
}
unsafe extern "system" fn leave(this: P) -> Answer {
    let me = unsafe { &Object::<Target, 1>::of::<0>(this).it };
    if me.good.take() {
        me.tell(Event::FilesLeft);
    }
    FINE
}
unsafe extern "system" fn drop_(this: P, data: P, _keys: u32, _at: Point, effect: *mut u32) -> Answer {
    unsafe {
        let me = &Object::<Target, 1>::of::<0>(this).it;
        let done = me.answer(effect);
        if me.good.take() {
            me.tell(Event::FilesDropped(files(data)));
        }
        done
    }
}

// ------------------------------------------------------------- to the others
/// Who says when what is dragged is dropped.
struct Source {
    shared: Weak<Shared>,
}

impl Faces<1> for Source {
    const FACES: [(&'static [Guid], *const c_void); 1] = [(&[DROP_SOURCE], table!(Source, 1, 0; goes_on, looks))];
}

unsafe extern "system" fn goes_on(this: P, escape: i32, keys: u32) -> Answer {
    const DROP: Answer = 0x0004_0100;
    const CANCEL: Answer = 0x0004_0101;
    const LEFT: u32 = 1;
    let me = unsafe { &Object::<Source, 1>::of::<0>(this).it };
    let over = me.shared.upgrade().is_none_or(|s| s.is_over());
    match (escape != 0 || over, keys & LEFT != 0) {
        (true, _) => CANCEL,
        (_, true) => FINE,
        _ => DROP,
    }
}
unsafe extern "system" fn looks(_this: P, _effect: u32) -> Answer {
    /// As the system draws it.
    const USUAL: Answer = 0x0004_0102;
    USUAL
}

/// They go with the mouse to where they are dropped, in this program or
/// another one; until then the loop of the system runs. What was done with
/// them: they may have been moved.
pub fn drag(window: &State, shared: Weak<Shared>, all: &[PathBuf]) -> bool {
    let mut items = Vec::new();
    let mut did = 0;
    // SAFETY: the names end in zero, what is made is let go of, and it all
    // lives until it ends.
    unsafe {
        for p in all {
            let mut it = null_mut();
            if SHParseDisplayName(wide(p).as_ptr(), null_mut(), &mut it, 0, null_mut()) >= 0 && !it.is_null() {
                items.push(it);
            }
        }
        let mut data = null_mut();
        let many = items.len() as u32;
        let r = SHCreateDataObject(null_mut(), many, items.as_ptr(), null_mut(), &DATA, &mut data);
        if let (Ok(data), true) = (Com::got(r, data), many > 0) {
            let source = Object::new(Source { shared });
            SHDoDragDrop(window.window(), data.raw(), source.raw(), COPY | MOVE | LINK, &mut did);
        }
        items.into_iter().for_each(|i| ILFree(i));
    }
    did != 0
}
