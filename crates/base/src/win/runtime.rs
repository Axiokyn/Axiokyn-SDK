//! The newer half of Windows, the one its own apps are written with: the same
//! objects ([`Com`]), found by a name, whose functions begin at the sixth.

use super::P;
use super::com::{Answer, Com, Guid, check};
use std::ptr::null_mut;

/// It can be used from any thread, and says so.
pub const ANY_THREAD: Guid = Guid::new(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);

#[link(name = "combase", kind = "raw-dylib")]
unsafe extern "system" {
    fn RoGetActivationFactory(name: P, face: *const Guid, out: *mut P) -> Answer;
    fn RoActivateInstance(name: P, out: *mut P) -> Answer;
    fn WindowsCreateString(text: *const u16, long: u32, out: *mut P) -> Answer;
    fn WindowsDeleteString(text: P) -> Answer;
}

/// A text as these take it.
pub struct Text(P);

impl Text {
    pub fn new(s: &str) -> Self {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut out = null_mut();
        // SAFETY: as many as it says. (One that is empty is null.)
        unsafe { WindowsCreateString(wide.as_ptr(), wide.len() as u32, &mut out) };
        Self(out)
    }
    pub fn raw(&self) -> P {
        self.0
    }
}
impl Drop for Text {
    fn drop(&mut self) {
        // SAFETY: it is ours.
        unsafe { WindowsDeleteString(self.0) };
    }
}

/// What makes the objects of a kind, or does what they do without one. In a
/// thread with an [`Apartment`](super::com::Apartment).
pub fn factory(name: &str, face: &Guid) -> Result<Com, Answer> {
    let (name, mut out) = (Text::new(name), null_mut());
    // SAFETY: it writes the object where it is told.
    unsafe {
        let r = RoGetActivationFactory(name.raw(), face, &mut out);
        Com::got(r, out)
    }
}

/// A new one, by its face.
pub fn create(name: &str, face: &Guid) -> Result<Com, Answer> {
    let (name, mut out) = (Text::new(name), null_mut());
    // SAFETY: as above.
    unsafe {
        check(RoActivateInstance(name.raw(), &mut out))?;
        Com::got(0, out)?.face(face)
    }
}
