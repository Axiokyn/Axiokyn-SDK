//! What is asked of Windows by more than one part: its handles, its texts,
//! its errors, its objects ([`com`]), what they say ([`value`]) and what its
//! windows are made with ([`window`]).

pub mod com;
pub mod registry;
pub mod runtime;
pub mod value;
pub mod window;

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};

/// A handle, or an address: a window, a file, a picture…
pub type P = *mut c_void;

/// Text for the system: 16 bits, with a zero at the end.
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    // (A zero inside would end it there.)
    s.as_ref().encode_wide().filter(|c| *c != 0).chain([0]).collect()
}

/// Up to its zero, or all of it.
pub fn text(wide: &[u16]) -> OsString {
    OsString::from_wide(wide.split(|c| *c == 0).next().unwrap_or_default())
}

/// The one that starts there.
///
/// # Safety
/// It ends in a zero, or it is null.
pub unsafe fn text_at(at: *const u16) -> OsString {
    if at.is_null() {
        return OsString::new();
    }
    // SAFETY: as this function's.
    unsafe {
        let long = (0..).take_while(|i| *at.add(*i) != 0).count();
        OsString::from_wide(std::slice::from_raw_parts(at, long))
    }
}

/// What the system says of the last thing that failed.
pub fn error() -> String {
    std::io::Error::last_os_error().to_string()
}

/// The program itself, as the system knows it.
pub fn program() -> P {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> P;
    }
    // SAFETY: nothing is the program.
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

/// A handle of the kernel that is closed when it goes.
#[derive(Debug)]
pub struct Handle(pub P);

// SAFETY: they can be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    /// Nothing if it is not one.
    pub fn new(p: P) -> Option<Self> {
        (!p.is_null() && p as isize != -1).then_some(Self(p))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        #[link(name = "kernel32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn CloseHandle(what: P) -> i32;
        }
        // SAFETY: it is ours.
        unsafe { CloseHandle(self.0) };
    }
}

/// Memory that goes from one program to another.
pub mod shared {
    use super::P;

    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, size: usize) -> P;
        fn GlobalLock(of: P) -> P;
        fn GlobalUnlock(of: P) -> i32;
        fn GlobalSize(of: P) -> usize;
        fn GlobalFree(of: P) -> P;
    }
    const MOVEABLE: u32 = 2;

    /// These bytes, for whoever takes them.
    pub fn new(bytes: &[u8]) -> Option<P> {
        // SAFETY: as large as they are, and locked while they are copied.
        unsafe {
            let of = GlobalAlloc(MOVEABLE, bytes.len().max(1));
            if of.is_null() {
                return None;
            }
            let at = GlobalLock(of).cast::<u8>();
            if at.is_null() {
                free(of);
                return None;
            }
            at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(of);
            Some(of)
        }
    }

    /// Nobody took it.
    ///
    /// # Safety
    /// It is of [`new`], and nobody else has it.
    pub unsafe fn free(of: P) {
        // SAFETY: as this function's.
        unsafe { GlobalFree(of) };
    }

    /// A copy of what there is.
    ///
    /// # Safety
    /// It is one of these, alive.
    pub unsafe fn read(of: P) -> Vec<u8> {
        // SAFETY: as this function's; not further than its size.
        unsafe {
            let at = GlobalLock(of).cast::<u8>();
            if at.is_null() {
                return Vec::new();
            }
            let all = std::slice::from_raw_parts(at, GlobalSize(of)).to_vec();
            GlobalUnlock(of);
            all
        }
    }
}

/// Values of 16 bits, one after another, as bytes.
pub fn bytes(wide: &[u16]) -> Vec<u8> {
    wide.iter().flat_map(|c| c.to_le_bytes()).collect()
}
pub fn from_bytes(bytes: &[u8]) -> Vec<u16> {
    bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_go_and_come() {
        let w = wide("ñ\0😀");
        assert_eq!(w.last(), Some(&0));
        assert_eq!(text(&w), "ñ😀");
        assert_eq!(unsafe { text_at(w.as_ptr()) }, "ñ😀");
        assert_eq!(from_bytes(&bytes(&w)), w);
        let of = shared::new(&bytes(&w)).unwrap();
        assert!(unsafe { shared::read(of) }.starts_with(&bytes(&w)));
        unsafe { shared::free(of) };
    }
}
