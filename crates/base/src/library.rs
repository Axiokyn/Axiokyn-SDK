//! The libraries of the system, opened when they are needed.

use std::ffi::{CStr, c_char, c_void};

/// One that is open. It is never closed: drivers do not like it, and what was
/// taken from it is used until the end.
#[derive(Clone, Copy)]
pub struct Library(*mut c_void);

// It is only a name for the system, which can be asked from any thread.
unsafe impl Send for Library {}
unsafe impl Sync for Library {}

#[cfg(unix)]
mod os {
    use super::*;
    use std::ffi::CString;
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const RTLD_NOW: i32 = 2;

    pub fn open(name: &str) -> *mut c_void {
        let Ok(name) = CString::new(name) else { return std::ptr::null_mut() };
        // SAFETY: a name that ends in zero; its start-up code is the system's.
        unsafe { dlopen(name.as_ptr(), RTLD_NOW) }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: the library is open and the name ends in zero.
        unsafe { dlsym(library, name.as_ptr()) }
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    /// Only from the folder of the system: never one left beside the app.
    const SYSTEM32: u32 = 0x800;

    pub fn open(name: &str) -> *mut c_void {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: a name that ends in zero.
        unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), SYSTEM32) }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: the library is open and the name ends in zero.
        unsafe { GetProcAddress(library, name.as_ptr()) }
    }
}

impl Library {
    /// The first of these names there is.
    pub fn open(names: &[&str]) -> Option<Self> {
        names.iter().map(|n| os::open(n)).find(|p| !p.is_null()).map(Self)
    }

    /// Where something of it is.
    pub fn find(&self, name: &CStr) -> Option<*mut c_void> {
        let p = os::find(self.0, name);
        (!p.is_null()).then_some(p)
    }
}

/// Functions with the types they have in C, all found at once: the struct is
/// made by `load`, which needs something that finds a name.
#[macro_export]
#[doc(hidden)]
macro_rules! functions {
    ($(#[$meta:meta])* $vis:vis struct $name:ident { $($(#[$m:meta])* fn $f:ident as $sym:literal ($($a:ty),* $(,)?) $(-> $r:ty)?;)* }) => {
        $(#[$meta])*
        #[allow(non_snake_case)]
        #[derive(Clone, Copy)]
        $vis struct $name { $($(#[$m])* pub $f: unsafe extern "system" fn($($a),*) $(-> $r)?,)* }
        impl $name {
            /// The name of the first one that is not there, if some is not.
            #[allow(clippy::missing_transmute_annotations)]
            $vis fn load(mut find: impl FnMut(&std::ffi::CStr) -> Option<*mut std::ffi::c_void>) -> Result<Self, &'static str> {
                Ok(Self {
                    $($f: {
                        const NAME: &std::ffi::CStr = match std::ffi::CStr::from_bytes_with_nul(concat!($sym, "\0").as_bytes()) {
                            Ok(n) => n,
                            Err(_) => panic!(),
                        };
                        // SAFETY: the function of that name has this type.
                        unsafe { std::mem::transmute(find(NAME).ok_or($sym)?) }
                    },)*
                })
            }
        }
    };
}
