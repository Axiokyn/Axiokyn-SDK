//! The values that objects of Windows give one another: texts, numbers and
//! lists of any kind.

use super::P;
use super::com::Com;
use std::ptr::null_mut;

#[link(name = "oleaut32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SysAllocStringLen(at: *const u16, long: u32) -> P;
    fn SysFreeString(s: P);
    fn SysStringLen(s: P) -> u32;
    fn SafeArrayCreateVector(kind: u16, first: i32, count: u32) -> P;
    fn SafeArrayPutElement(all: P, at: *const i32, what: *const std::ffi::c_void) -> i32;
}

/// A text for whoever gets it, who lets go of it (BSTR).
pub fn text(s: &str) -> P {
    let wide: Vec<u16> = s.encode_utf16().collect();
    // SAFETY: as long as it says.
    unsafe { SysAllocStringLen(wide.as_ptr(), wide.len() as u32) }
}

/// What one of those says.
///
/// # Safety
/// It is one, or null.
pub unsafe fn read_text(s: P) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: as this function's.
    unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(s.cast(), SysStringLen(s) as usize)) }
}

const NOTHING: u16 = 0;
const NUMBER: u16 = 3;
const REAL: u16 = 5;
const TEXT: u16 = 8;
const BOOL: u16 = 11;
const OBJECT: u16 = 13;

/// A value of any kind (VARIANT).
#[repr(C)]
pub struct Any {
    kind: u16,
    rest: [u16; 3],
    what: u64,
    more: u64,
}

impl Any {
    const fn new(kind: u16, what: u64) -> Self {
        Self { kind, rest: [0; 3], what, more: 0 }
    }
    pub const NOTHING: Self = Self::new(NOTHING, 0);
    /// For someone who does not let go of it: this does when it goes.
    pub fn mine(self) -> Mine {
        Mine(self)
    }
    pub fn copy(&self) -> Self {
        Self::new(self.kind, self.what)
    }
}
impl From<i32> for Any {
    fn from(n: i32) -> Self {
        Self::new(NUMBER, n as u32 as u64)
    }
}
impl From<f64> for Any {
    fn from(n: f64) -> Self {
        Self::new(REAL, n.to_bits())
    }
}
impl From<bool> for Any {
    fn from(on: bool) -> Self {
        Self::new(BOOL, if on { 0xffff } else { 0 })
    }
}
impl From<&str> for Any {
    fn from(s: &str) -> Self {
        Self::new(TEXT, text(s) as u64)
    }
}
impl From<Com> for Any {
    fn from(o: Com) -> Self {
        Self::new(OBJECT, o.give() as u64)
    }
}

/// One that is lent.
pub struct Mine(pub Any);
impl Drop for Mine {
    fn drop(&mut self) {
        match self.0.kind {
            // SAFETY: they were made for this one.
            TEXT => unsafe { SysFreeString(self.0.what as P) },
            OBJECT => drop(unsafe { Com::new(self.0.what as P) }),
            _ => {}
        }
    }
}

fn list<T>(kind: u16, all: &[T], put: impl Fn(&T) -> *const std::ffi::c_void) -> P {
    // SAFETY: as many as there are, each of what it says.
    unsafe {
        let out = SafeArrayCreateVector(kind, 0, all.len() as u32);
        if !out.is_null() {
            all.iter().enumerate().for_each(|(i, v)| _ = SafeArrayPutElement(out, &(i as i32), put(v)));
        }
        out
    }
}
/// Lists for whoever gets them, who lets go of them (SAFEARRAY).
pub fn numbers(all: &[i32]) -> P {
    list(NUMBER, all, |v| std::ptr::from_ref(v).cast())
}
pub fn reals(all: &[f64]) -> P {
    list(REAL, all, |v| std::ptr::from_ref(v).cast())
}
pub fn objects(all: &[Com]) -> P {
    // (It counts one more of each.)
    list(OBJECT, all, |v| v.raw())
}

/// For a place that may not be there.
///
/// # Safety
/// A `T` can be written there, or it is null.
pub unsafe fn put<T>(to: *mut T, what: T) -> super::com::Answer {
    if to.is_null() {
        return super::com::BAD_POINTER;
    }
    // SAFETY: as this function's; what was there is not anything yet.
    unsafe { to.write(what) };
    super::com::FINE
}

/// The object in a place, or nothing.
pub fn or_null(o: Option<Com>) -> P {
    o.map_or(null_mut(), Com::give)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_and_values() {
        assert_eq!(std::mem::size_of::<Any>(), 24);
        let Mine(t) = &Any::from("año\0").mine();
        assert_eq!(unsafe { read_text(t.what as P) }, "año\0");
        assert_eq!(unsafe { read_text(null_mut()) }, "");
        assert_eq!((Any::from(true).what, Any::from(-1).what), (0xffff, 0xffff_ffff));
        assert!(!numbers(&[1, 2]).is_null());
    }
}
