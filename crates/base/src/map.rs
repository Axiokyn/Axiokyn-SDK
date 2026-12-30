//! Files that are read where they are: of a big one only what is used takes
//! memory, and programs that use the same one share it.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

static OPEN: Mutex<Option<HashMap<PathBuf, &'static [u8]>>> = Mutex::new(None);

/// The bytes of a file until the program ends: for the ones that are few and
/// always needed, like fonts. `None` if it is empty or cannot be read.
///
/// If something else cuts the file while it is being used, the program ends:
/// that is why it is not for the files of a person.
pub fn open(path: &Path) -> Option<&'static [u8]> {
    let mut all = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let all = all.get_or_insert_default();
    if let Some(bytes) = all.get(path) {
        return Some(bytes);
    }
    let bytes = new(path)?;
    all.insert(path.into(), bytes);
    Some(bytes)
}

fn new(path: &Path) -> Option<&'static [u8]> {
    let file = File::open(path).ok()?;
    let long = usize::try_from(file.metadata().ok().filter(|m| m.is_file())?.len()).ok()?;
    if long == 0 || long > isize::MAX as usize {
        return None;
    }
    let at = os::map(&file, long)?;
    // SAFETY: that many bytes can be read there, and it is never taken away.
    Some(unsafe { std::slice::from_raw_parts(at, long) })
}

#[cfg(unix)]
mod os {
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn mmap(at: *mut c_void, long: usize, can: i32, flags: i32, file: i32, from: i64) -> *mut c_void;
    }
    const READ: i32 = 1;
    const PRIVATE: i32 = 2;

    pub fn map(file: &File, long: usize) -> Option<*const u8> {
        // SAFETY: a new place, only to read, of a file that is open.
        let at = unsafe { mmap(std::ptr::null_mut(), long, READ, PRIVATE, file.as_raw_fd(), 0) };
        (at as isize != -1).then_some(at as *const u8)
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileMappingW(
            file: *mut c_void,
            safety: *const c_void,
            can: u32,
            high: u32,
            low: u32,
            name: *const u16,
        ) -> *mut c_void;
        fn MapViewOfFile(mapping: *mut c_void, can: u32, high: u32, low: u32, long: usize) -> *mut c_void;
        fn CloseHandle(what: *mut c_void) -> i32;
    }
    const READ_ONLY: u32 = 2;
    const READ: u32 = 4;

    pub fn map(file: &File, long: usize) -> Option<*const u8> {
        // SAFETY: a file that is open, whole and only to read; what is mapped
        // stays without the handle.
        unsafe {
            let null = std::ptr::null_mut();
            let mapping = CreateFileMappingW(file.as_raw_handle() as _, null, READ_ONLY, 0, 0, null as _);
            if mapping.is_null() {
                return None;
            }
            let at = MapViewOfFile(mapping, READ, 0, 0, long);
            CloseHandle(mapping);
            (!at.is_null()).then_some(at as *const u8)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_is_its_bytes() {
        let folder = std::env::temp_dir();
        let path = folder.join(format!("axiokyn-map-{}", std::process::id()));
        assert_eq!(super::open(&path), None);
        std::fs::write(&path, b"four").unwrap();
        let bytes = super::open(&path).unwrap();
        assert_eq!(bytes, b"four");
        std::fs::remove_file(&path).ok();
        assert!(std::ptr::eq(super::open(&path).unwrap(), bytes), "it is only read once");
        assert_eq!(super::open(&folder), None);
    }
}
