//! Objects of Windows (COM): the ones the system gives, and the ones it is
//! given. Each is an address whose first word says where its functions are,
//! in the order Microsoft wrote them; the first three are the same in all:
//! ask for another of its faces, one more has it, one less has it.

use super::P;
use std::ffi::c_void;
use std::mem::{size_of, transmute_copy};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering, fence};

/// Zero or more is well; the others are errors.
pub type Answer = i32;
pub const FINE: Answer = 0;
pub const NOT_HERE: Answer = 0x8000_4001_u32 as i32;
pub const NO_FACE: Answer = 0x8000_4002_u32 as i32;
pub const BAD_POINTER: Answer = 0x8000_4003_u32 as i32;
pub const FAILED: Answer = 0x8000_4005_u32 as i32;
pub const BAD_ARGUMENT: Answer = 0x8007_0057_u32 as i32;

/// The name of a kind of object, or of one of its faces.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Guid(u32, u16, u16, [u8; 8]);

impl Guid {
    /// As it is written, without its dashes.
    pub const fn new(n: u128) -> Self {
        Self((n >> 96) as u32, (n >> 80) as u16, (n >> 64) as u16, (n as u64).to_be_bytes())
    }
}

pub const UNKNOWN: Guid = Guid::new(0x00000000_0000_0000_c000_000000000046);

#[link(name = "ole32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: P, how: u32) -> Answer;
    fn CoUninitialize();
    fn CoCreateInstance(kind: *const Guid, outer: P, where_: u32, face: *const Guid, out: *mut P) -> Answer;
    pub fn CoTaskMemFree(at: P);
    fn OleInitialize(reserved: P) -> Answer;
    fn OleUninitialize();
}

/// The objects can be used in this thread, each from it only, while this
/// lives.
pub struct Apartment(bool);

impl Apartment {
    pub fn new() -> Self {
        const ONE_THREAD: u32 = 2;
        const NO_OLD_THINGS: u32 = 4;
        // SAFETY: it only prepares this thread.
        Self(unsafe { CoInitializeEx(null_mut(), ONE_THREAD | NO_OLD_THINGS) } >= 0)
    }
}
impl Default for Apartment {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: once for each time it was prepared.
            unsafe { CoUninitialize() };
        }
    }
}

/// The same for a thread with windows, where things can be dragged too.
pub struct Ole(bool);

impl Ole {
    pub fn new() -> Self {
        // SAFETY: as above.
        Self(unsafe { OleInitialize(null_mut()) } >= 0)
    }
}
impl Default for Ole {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for Ole {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: as above.
            unsafe { OleUninitialize() };
        }
    }
}

/// An object that someone else made, or one of ours as they see it.
#[derive(Debug)]
#[repr(transparent)]
pub struct Com(std::ptr::NonNull<c_void>);

impl Com {
    /// Takes one that is already counted for whoever gets it.
    ///
    /// # Safety
    /// It is an object, or null.
    pub unsafe fn new(at: P) -> Option<Self> {
        std::ptr::NonNull::new(at).map(Self)
    }
    /// One more of an object that is only lent.
    ///
    /// # Safety
    /// It is an object, or null.
    pub unsafe fn lent(at: P) -> Option<Self> {
        // SAFETY: as this function's: it is only counted, and not let go of.
        let it = std::mem::ManuallyDrop::new(unsafe { Self::new(at) }?);
        Some(Self::clone(&it))
    }
    /// A new one of a kind of the system's.
    pub fn create(kind: &Guid, face: &Guid) -> Result<Self, Answer> {
        const HERE: u32 = 1;
        let mut out = null_mut();
        // SAFETY: it writes the object where it is told.
        let r = unsafe { CoCreateInstance(kind, null_mut(), HERE, face, &mut out) };
        unsafe { Self::got(r, out) }
    }

    /// The object, if the answer was good.
    ///
    /// # Safety
    /// As [`Com::new`].
    pub unsafe fn got(answer: Answer, at: P) -> Result<Self, Answer> {
        check(answer)?;
        // SAFETY: as this function's.
        unsafe { Self::new(at) }.ok_or(BAD_POINTER)
    }

    pub fn raw(&self) -> P {
        self.0.as_ptr()
    }
    /// For someone who lets go of it later.
    pub fn give(self) -> P {
        std::mem::ManuallyDrop::new(self).raw()
    }

    /// The function with that number, as `F`. See [`call!`](crate::call).
    ///
    /// # Safety
    /// The object has so many, and that one is an `F`.
    pub unsafe fn function<F: Copy>(&self, number: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        // SAFETY: as this function's.
        unsafe {
            let table = *self.raw().cast::<*const *const c_void>();
            transmute_copy(&*table.add(number))
        }
    }

    pub fn face(&self, face: &Guid) -> Result<Self, Answer> {
        let mut out = null_mut();
        // SAFETY: the first function of every object.
        unsafe {
            let f: unsafe extern "system" fn(P, *const Guid, *mut P) -> Answer = self.function(0);
            let r = f(self.raw(), face, &mut out);
            Self::got(r, out)
        }
    }
}

impl Clone for Com {
    fn clone(&self) -> Self {
        // SAFETY: the second function of every object.
        unsafe {
            let f: unsafe extern "system" fn(P) -> u32 = self.function(1);
            f(self.raw());
        }
        Self(self.0)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: the third one; this was counted.
        unsafe {
            let f: unsafe extern "system" fn(P) -> u32 = self.function(2);
            f(self.raw());
        }
    }
}

pub fn check(answer: Answer) -> Result<(), Answer> {
    if answer < 0 { Err(answer) } else { Ok(()) }
}

/// `call!(object, 7, value: u32, other: P)`: its function number 7 with
/// those. It is as unsafe as what is called, and answers how it went.
#[macro_export]
macro_rules! call {
    ($o:expr, $n:literal $(, $v:expr => $t:ty)* $(,)?) => {{
        let o: &$crate::win::com::Com = &$o;
        let f: unsafe extern "system" fn($crate::win::P $(, $t)*) -> $crate::win::com::Answer = o.function($n);
        f(o.raw() $(, $v)*)
    }};
}

// ------------------------------------------------------------ our own objects
/// The functions of a face. The first three are of [`Object`].
#[repr(transparent)]
pub struct Table<const F: usize>(pub [*const c_void; F]);
// SAFETY: they are functions.
unsafe impl<const F: usize> Sync for Table<F> {}

/// One of ours, with `N` faces. Whoever has the last one lets go of it.
#[repr(C)]
pub struct Object<T: Faces<N>, const N: usize> {
    tables: [*const c_void; N],
    count: AtomicU32,
    pub it: T,
}

/// What it is seen as.
pub trait Faces<const N: usize>: Sized + 'static {
    /// The names of each face (it may answer to those it comes from too) and
    /// its functions, a [`Table`].
    const FACES: [(&'static [Guid], *const c_void); N];
    /// Whether it has it now.
    fn has(&self, _face: usize) -> bool {
        true
    }
}

impl<T: Faces<N>, const N: usize> Object<T, N> {
    /// Its first face.
    pub fn new(it: T) -> Com {
        let tables = T::FACES.map(|f| f.1);
        let at = Box::into_raw(Box::new(Self { tables, count: AtomicU32::new(1), it }));
        // SAFETY: it was made now, and it is counted once.
        unsafe { Com::new(at.cast()) }.unwrap_or_else(|| unreachable!())
    }

    /// The object a function is told of, by the face it is of.
    ///
    /// # Safety
    /// `this` is the face number `I` of one of these, alive.
    pub unsafe fn of<'a, const I: usize>(this: P) -> &'a Self {
        // SAFETY: as this function's: the faces are one after another at its
        // start.
        unsafe { &*this.cast::<*const c_void>().sub(I).cast::<Self>() }
    }

    fn face(&self, face: &Guid) -> Option<P> {
        let i = if *face == UNKNOWN { 0 } else { T::FACES.iter().position(|f| f.0.contains(face))? };
        (i == 0 || self.it.has(i)).then(|| {
            self.count.fetch_add(1, Ordering::Relaxed);
            (&raw const self.tables[i]).cast_mut().cast()
        })
    }

    /// The first three functions of the face number `I`. SAFETY of all: who
    /// calls them has the object.
    pub unsafe extern "system" fn ask<const I: usize>(this: P, face: *const Guid, out: *mut P) -> Answer {
        if face.is_null() || out.is_null() {
            return BAD_POINTER;
        }
        // SAFETY: they are not null.
        unsafe {
            let found = Self::of::<I>(this).face(&*face);
            *out = found.unwrap_or(null_mut());
            if found.is_some() { FINE } else { NO_FACE }
        }
    }
    pub unsafe extern "system" fn more<const I: usize>(this: P) -> u32 {
        unsafe { Self::of::<I>(this) }.count.fetch_add(1, Ordering::Relaxed) + 1
    }
    pub unsafe extern "system" fn less<const I: usize>(this: P) -> u32 {
        let me = unsafe { Self::of::<I>(this) };
        let left = me.count.fetch_sub(1, Ordering::Release) - 1;
        if left == 0 {
            fence(Ordering::Acquire);
            // SAFETY: it was a box, and nobody has it any more.
            drop(unsafe { Box::from_raw(std::ptr::from_ref(me).cast_mut()) });
        }
        left
    }
}

/// `table!(Kind, 2, 1; press, open)`: the functions of the face number 1 of
/// an object of that kind with two faces.
#[macro_export]
macro_rules! table {
    ($kind:ty, $n:literal, $i:literal; $($f:expr),* $(,)?) => {{
        type O = $crate::win::com::Object<$kind, $n>;
        const COUNT: usize = 3 $(+ { let _ = stringify!($f); 1 })*;
        static TABLE: $crate::win::com::Table<COUNT> = $crate::win::com::Table([
            O::ask::<$i> as *const () as *const _,
            O::more::<$i> as *const () as *const _,
            O::less::<$i> as *const () as *const _,
            $($f as *const () as *const _,)*
        ]);
        &raw const TABLE as *const std::ffi::c_void
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    const FIRST: Guid = Guid::new(0x1);
    const SECOND: Guid = Guid::new(0x2);

    struct Thing(Rc<Cell<u32>>);
    impl Faces<2> for Thing {
        const FACES: [(&'static [Guid], *const c_void); 2] =
            [(&[FIRST], crate::table!(Thing, 2, 0; add)), (&[SECOND], crate::table!(Thing, 2, 1; read, add_other))];
    }
    unsafe extern "system" fn add(this: P, n: u32) -> Answer {
        let me = unsafe { Object::<Thing, 2>::of::<0>(this) };
        me.it.0.set(me.it.0.get() + n);
        FINE
    }
    unsafe extern "system" fn read(this: P, out: *mut u32) -> Answer {
        unsafe { *out = Object::<Thing, 2>::of::<1>(this).it.0.get() };
        FINE
    }
    unsafe extern "system" fn add_other(this: P, n: u32) -> Answer {
        unsafe { add(this.cast::<P>().sub(1).cast(), n) }
    }

    #[test]
    fn our_objects() {
        let value = Rc::new(Cell::new(1));
        let first = Object::new(Thing(value.clone()));
        let second = first.face(&SECOND).unwrap();
        assert_eq!(first.face(&Guid::new(3)).unwrap_err(), NO_FACE);
        assert_eq!(second.face(&UNKNOWN).unwrap().raw(), first.raw(), "who it is does not change");
        assert_eq!(second.face(&FIRST).unwrap().raw(), first.raw());
        let mut n = 0;
        unsafe {
            assert_eq!(crate::call!(first, 3, 4 => u32), FINE);
            assert_eq!(crate::call!(second, 4, 5 => u32), FINE);
            assert_eq!(crate::call!(second, 3, &mut n => *mut u32), FINE);
        }
        assert_eq!(n, 10);
        drop(first);
        assert_eq!(Rc::strong_count(&value), 2);
        drop(second);
        assert_eq!(Rc::strong_count(&value), 1, "it went with the last one");
    }

    #[test]
    fn a_name_is_as_written() {
        let g = Guid::new(0x620ce2a5_ab8f_40a9_86cb_de3c75599b58);
        assert_eq!(g, Guid(0x620ce2a5, 0xab8f, 0x40a9, [0x86, 0xcb, 0xde, 0x3c, 0x75, 0x59, 0x9b, 0x58]));
    }
}
