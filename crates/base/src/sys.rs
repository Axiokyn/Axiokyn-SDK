//! What is asked of Linux itself.

use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::fs::File;
use std::io::{Error, Read, Result, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::Duration;

#[repr(C)]
struct Poll {
    file: c_int,
    wanted: i16,
    got: i16,
}
#[repr(C)]
struct Time {
    seconds: c_long,
    nanos: c_long,
}

#[repr(C)]
struct Piece {
    at: *const u8,
    size: usize,
}
#[repr(C)]
struct Parcel {
    name: *const c_void,
    name_size: c_uint,
    pieces: *const Piece,
    count: usize,
    more: *const c_void,
    more_size: usize,
    flags: c_int,
}
/// How the files go.
#[repr(C, align(8))]
struct Files {
    size: usize,
    level: c_int,
    kind: c_int,
    numbers: [c_int; MOST_FILES],
}

unsafe extern "C" {
    fn ppoll(files: *mut Poll, count: c_ulong, time: *const Time, signals: *const c_void) -> c_int;
    fn eventfd(start: c_uint, flags: c_int) -> c_int;
    fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
    fn fcntl(file: c_int, what: c_int, ...) -> c_int;
    fn mmap(at: *mut c_void, size: usize, access: c_int, flags: c_int, file: c_int, from: i64) -> *mut c_void;
    fn munmap(at: *mut c_void, size: usize) -> c_int;
    fn sendmsg(to: c_int, what: *const Parcel, flags: c_int) -> isize;
    fn shmget(key: c_int, size: usize, flags: c_int) -> c_int;
    fn shmat(id: c_int, at: *const c_void, flags: c_int) -> *mut c_void;
    fn shmdt(at: *const c_void) -> c_int;
    fn shmctl(id: c_int, what: c_int, with: *mut c_void) -> c_int;
}

const POLLIN: i16 = 1;
const POLLOUT: i16 = 4;
/// Both what is closed on exec and what does not wait have the same numbers
/// for every kind of file.
const CLOEXEC: c_int = 0o2000000;
const NONBLOCK: c_int = 0o4000;

/// Waits until one of these files can be read, or written where it says so,
/// or the time is over. Which of them.
pub fn wait(files: &[(RawFd, bool)], time: Option<Duration>) -> Result<Vec<bool>> {
    let mut all: Vec<Poll> = files
        .iter()
        .map(|(file, writes)| Poll { file: *file, wanted: if *writes { POLLIN | POLLOUT } else { POLLIN }, got: 0 })
        .collect();
    let time = time.map(|t| Time {
        seconds: c_long::try_from(t.as_secs()).unwrap_or(c_long::MAX),
        nanos: t.subsec_nanos() as c_long,
    });
    let time = time.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: as many as it says, and the time lives until it is over.
    let n = unsafe { ppoll(all.as_mut_ptr(), all.len() as c_ulong, time, std::ptr::null()) };
    if n < 0 {
        let e = Error::last_os_error();
        // A signal: nothing happened yet.
        return if e.kind() == std::io::ErrorKind::Interrupted { Ok(vec![false; files.len()]) } else { Err(e) };
    }
    Ok(all.iter().map(|p| p.got != 0).collect())
}

pub fn file(number: c_int) -> Result<File> {
    if number < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: it has just been made, for whoever asked for it.
    Ok(unsafe { File::from_raw_fd(number) })
}

/// The most files that go at once.
const MOST_FILES: usize = 4;

/// Sends some of these bytes, with files that the other end gets too. How many
/// bytes went; the rest go without them.
pub fn send_files(to: &impl AsRawFd, bytes: &[u8], files: &[RawFd]) -> Result<usize> {
    const SOCKET: c_int = 1;
    const RIGHTS: c_int = 1;
    const NO_SIGNAL: c_int = 0x4000;
    if files.len() > MOST_FILES {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let size = std::mem::offset_of!(Files, numbers) + size_of_val(files);
    let mut all = Files { size, level: SOCKET, kind: RIGHTS, numbers: [0; MOST_FILES] };
    all.numbers[..files.len()].copy_from_slice(files);
    let piece = Piece { at: bytes.as_ptr(), size: bytes.len() };
    let more = (&raw const all).cast();
    let what = Parcel {
        name: std::ptr::null(),
        name_size: 0,
        pieces: &piece,
        count: 1,
        more,
        more_size: size.next_multiple_of(8),
        flags: 0,
    };
    loop {
        // SAFETY: all it points to lives here, and is as long as it says.
        let n = unsafe { sendmsg(to.as_raw_fd(), &what, NO_SIGNAL) };
        if let Ok(n) = usize::try_from(n) {
            return Ok(n);
        }
        let e = Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Wakes the thread that waits, from any other.
#[derive(Clone)]
pub struct Waker(Arc<File>);

impl Waker {
    pub fn new() -> Result<Self> {
        // SAFETY: only numbers.
        Ok(Self(Arc::new(file(unsafe { eventfd(0, CLOEXEC | NONBLOCK) })?)))
    }
    pub fn wake(&self) {
        // Full: it is going to wake up already.
        let _ = (&*self.0).write(&1u64.to_ne_bytes());
    }
    pub fn file(&self) -> RawFd {
        self.0.as_raw_fd()
    }
    /// From here on it can be woken again.
    pub fn awake(&self) {
        let _ = (&*self.0).read(&mut [0; 8]);
    }
}

/// Memory that another program sees too.
pub struct Shared {
    file: File,
    at: *mut u8,
    size: usize,
}

// SAFETY: the place is only its own, wherever it goes.
unsafe impl Send for Shared {}

impl Shared {
    pub fn new(name: &CStr, size: usize) -> Result<Self> {
        const SEALS: c_uint = 2;
        const ADD_SEALS: c_int = 1033;
        // It will not be made smaller: who reads it does not have to fear it.
        const NEVER_SMALLER: c_int = 1 | 2;
        // SAFETY: the name ends in zero.
        let file = file(unsafe { memfd_create(name.as_ptr(), 1 | SEALS) })?;
        file.set_len(size as u64)?;
        // SAFETY: only numbers. Without it things work the same.
        unsafe { fcntl(file.as_raw_fd(), ADD_SEALS, NEVER_SMALLER) };
        const READ_WRITE: c_int = 1 | 2;
        const SHARED: c_int = 1;
        // SAFETY: a new place of that size, in a file that has it.
        let at = unsafe { mmap(null_mut(), size, READ_WRITE, SHARED, file.as_raw_fd(), 0) };
        if at.addr() == usize::MAX {
            return Err(Error::last_os_error());
        }
        Ok(Self { file, at: at.cast(), size })
    }
    pub fn file(&self) -> &File {
        &self.file
    }
    pub fn size(&self) -> usize {
        self.size
    }
    /// The first pixels of it.
    pub fn pixels(&mut self, count: usize) -> &mut [u32] {
        assert!(count * 4 <= self.size);
        // SAFETY: it has them, it starts where a page does, and nobody else
        // here looks at it meanwhile. (The other program only looks at it once
        // it is told, and any bits are a pixel.)
        unsafe { std::slice::from_raw_parts_mut(self.at.cast(), count) }
    }
    /// All of it, for who fills it with something that comes from elsewhere.
    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: as in `pixels`.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.size) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the place `new` got.
        unsafe { munmap(self.at.cast(), self.size) };
    }
}

/// The older kind, that has a number instead of a file.
pub struct Segment {
    pub id: c_int,
    pub at: *mut u8,
    size: usize,
}

impl Segment {
    pub fn new(size: usize) -> Result<Self> {
        const CREATE: c_int = 0o1000;
        // SAFETY: only numbers; a new place of that size.
        let (id, at) = unsafe {
            let id = shmget(0, size, CREATE | 0o600);
            if id < 0 {
                return Err(Error::last_os_error());
            }
            (id, shmat(id, std::ptr::null(), 0))
        };
        let s = Self { id, at: at.cast(), size };
        if at.addr() == usize::MAX {
            let e = Error::last_os_error();
            s.forget();
            std::mem::forget(s);
            return Err(e);
        }
        Ok(s)
    }
    /// It goes away as soon as nobody has it, also if the program breaks.
    pub fn forget(&self) {
        const REMOVE: c_int = 0;
        // SAFETY: only numbers.
        unsafe { shmctl(self.id, REMOVE, null_mut()) };
    }
    /// The first pixels of it.
    pub fn pixels(&mut self, count: usize) -> &mut [u32] {
        assert!(count * 4 <= self.size);
        // SAFETY: as in `Shared`.
        unsafe { std::slice::from_raw_parts_mut(self.at.cast(), count) }
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        // SAFETY: the place `new` got.
        unsafe { shmdt(self.at.cast()) };
    }
}

/// A moment as the clock on the wall says it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Clock {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

/// In the time zone of the computer.
pub fn clock(at: std::time::SystemTime) -> Clock {
    /// The nine numbers every system has first, and what each one has after.
    #[repr(C, align(8))]
    struct Broken([c_int; 9], [u64; 4]);
    unsafe extern "C" {
        fn localtime_r(at: *const i64, to: *mut Broken) -> *mut Broken;
    }
    let seconds = match at.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
    };
    let mut b = Broken([0; 9], [0; 4]);
    // SAFETY: there is more room than it writes.
    unsafe { localtime_r(&seconds, &mut b) };
    let [second, minute, hour, day, month, year, ..] = b.0;
    Clock { year: year + 1900, month: month + 1, day, hour, minute, second }
}

/// A time as it is told to those who count it in milliseconds.
pub fn soon(at: std::time::Instant) -> Duration {
    at.saturating_duration_since(std::time::Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_woken() {
        let w = Waker::new().unwrap();
        let short = Some(Duration::from_millis(1));
        assert_eq!(wait(&[(w.file(), false)], short).unwrap(), [false]);
        let other = w.clone();
        std::thread::spawn(move || other.wake());
        assert_eq!(wait(&[(w.file(), false)], Some(Duration::from_secs(20))).unwrap(), [true]);
        w.awake();
        assert_eq!(wait(&[(w.file(), false)], short).unwrap(), [false]);
    }

    #[test]
    fn the_older_kind_too() {
        let mut m = Segment::new(5000).unwrap();
        m.forget();
        m.pixels(1250)[1249] = 7;
        assert_eq!((m.pixels(1250)[1249], m.pixels(1)[0]), (7, 0));
    }

    #[test]
    fn the_time_of_day() {
        let at = std::time::UNIX_EPOCH + Duration::from_secs(1_767_100_000);
        let c = clock(at);
        // Some time zone from -12 to +14 hours.
        assert_eq!((c.year, c.month, c.minute % 15, c.second), (2025, 12, 6, 40));
        assert!((29..=31).contains(&c.day) && c < clock(at + Duration::from_secs(1)));
        assert_eq!(clock(std::time::UNIX_EPOCH - Duration::from_secs(1)).second, 59);
    }

    #[test]
    fn memory_is_shared() {
        use std::os::unix::fs::FileExt;
        let mut m = Shared::new(c"test", 4096).unwrap();
        m.pixels(1024)[1] = 0x0403_0201;
        let mut back = [0; 4];
        m.file().read_exact_at(&mut back, 4).unwrap();
        assert_eq!(back, 0x0403_0201u32.to_ne_bytes());
        assert!(m.file().set_len(10).is_err());
    }
}
