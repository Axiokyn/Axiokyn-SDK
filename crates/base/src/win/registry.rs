//! What Windows keeps of each person, by its key and its name.

use super::{P, bytes as raw, from_bytes, text as until_zero, wide};
use std::io;
use std::ptr::{null, null_mut};

#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegGetValueW(
        root: P,
        key: *const u16,
        name: *const u16,
        kinds: u32,
        kind: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> i32;
    fn RegSetKeyValueW(root: P, key: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> i32;
    fn RegDeleteKeyValueW(root: P, key: *const u16, name: *const u16) -> i32;
}
/// The part of the registry that is of who uses the computer.
const PERSON: P = 0x8000_0001_u32 as i32 as isize as P;
const TEXT: u32 = 1;
const ANY_TEXT: u32 = 2;
const BYTES: u32 = 8;
const NOT_THERE: i32 = 2;

fn read(key: &str, name: &str, kinds: u32) -> Option<Vec<u8>> {
    let (key, name, mut size) = (wide(key), wide(name), 0);
    // SAFETY: the texts end in zero; first how large it is, and then not
    // more than there is room for.
    unsafe {
        let of = |data, size| RegGetValueW(PERSON, key.as_ptr(), name.as_ptr(), kinds, null_mut(), data, size);
        if of(null_mut(), &mut size) != 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        (of(data.as_mut_ptr(), &mut size) == 0).then(|| {
            data.truncate(size as usize);
            data
        })
    }
}

pub fn text(key: &str, name: &str) -> Option<String> {
    let data = read(key, name, ANY_TEXT)?;
    Some(until_zero(&from_bytes(&data)).to_string_lossy().into_owned())
}
pub fn bytes(key: &str, name: &str) -> Option<Vec<u8>> {
    read(key, name, BYTES)
}

fn done(r: i32) -> io::Result<()> {
    if r == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(r)) }
}

/// The key is made if there is none.
pub fn set_text(key: &str, name: &str, value: &str) -> io::Result<()> {
    let (key, name, value) = (wide(key), wide(name), raw(&wide(value)));
    // SAFETY: the texts end in zero, and as many bytes as it says.
    done(unsafe { RegSetKeyValueW(PERSON, key.as_ptr(), name.as_ptr(), TEXT, value.as_ptr(), value.len() as u32) })
}
/// It is fine if it was not there.
pub fn remove(key: &str, name: &str) -> io::Result<()> {
    let (key, name) = (wide(key), if name.is_empty() { None } else { Some(wide(name)) });
    // SAFETY: the texts end in zero.
    match unsafe { RegDeleteKeyValueW(PERSON, key.as_ptr(), name.as_ref().map_or(null(), |n| n.as_ptr())) } {
        NOT_THERE => Ok(()),
        r => done(r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_there() {
        const KEY: &str = r"Software\Axiokyn\Test";
        let name = format!("ñ {}", std::process::id());
        assert_eq!(text(KEY, &name), None);
        remove(KEY, &name).unwrap();
        set_text(KEY, &name, "\"C:\\a b\" 😀").unwrap();
        assert_eq!(text(KEY, &name).as_deref(), Some("\"C:\\a b\" 😀"));
        assert_eq!(bytes(KEY, &name), None);
        remove(KEY, &name).unwrap();
        assert_eq!(text(KEY, &name), None);
    }
}
