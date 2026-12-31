//! `ReadDirectoryChangesW`: a folder, with all that it has if it is asked for.

use super::{Change, Gathered, Which};
use axiokyn_base::win::{Handle, P, text, wide};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;

/// What is told later, with the event that says so.
#[repr(C)]
struct Later {
    inside: [usize; 2],
    from: u64,
    event: P,
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, safety: P, how: u32, flags: u32, like: P) -> P;
    fn ReadDirectoryChangesW(
        folder: P,
        to: *mut u32,
        size: u32,
        deep: i32,
        what: u32,
        read: *mut u32,
        later: *mut Later,
        call: P,
    ) -> i32;
    fn CreateEventW(safety: P, by_hand: i32, on: i32, name: *const u16) -> P;
    fn SetEvent(event: P) -> i32;
    fn WaitForMultipleObjects(count: u32, all: *const P, every: i32, ms: u32) -> u32;
    fn GetOverlappedResult(file: P, later: *mut Later, read: *mut u32, wait: i32) -> i32;
    fn CancelIoEx(file: P, later: *mut Later) -> i32;
}

/// Names, sizes and when they were written.
const WHAT: u32 = 0x1 | 0x2 | 0x8 | 0x10;
const SIZE: usize = 64 << 10;

pub struct Watch(Arc<Handle>);

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: an event of ours.
        unsafe { SetEvent(self.0.0) };
    }
}

fn event() -> io::Result<Handle> {
    // SAFETY: without a name; it goes back by itself.
    Handle::new(unsafe { CreateEventW(null_mut(), 0, 0, null()) }).ok_or_else(io::Error::last_os_error)
}

impl Watch {
    pub fn new(
        folder: &Path,
        inside: Option<Which>,
        only: Option<OsString>,
        tell: impl Fn(Vec<Change>) + Send + 'static,
    ) -> io::Result<Self> {
        const LIST: u32 = 1;
        /// While it is open, others read, write and delete it.
        const SHARE: u32 = 7;
        const THERE: u32 = 3;
        const FOLDER_LATER: u32 = 0x0200_0000 | 0x4000_0000;
        // SAFETY: a text that ends.
        let it =
            unsafe { CreateFileW(wide(folder).as_ptr(), LIST, SHARE, null_mut(), THERE, FOLDER_LATER, null_mut()) };
        let it = Handle::new(it).ok_or_else(io::Error::last_os_error)?;
        let later = Later { inside: [0; 2], from: 0, event: null_mut() };
        let mut one = Box::new(One {
            came: event()?,
            later,
            bytes: vec![0; SIZE / 4],
            it,
            root: folder.to_owned(),
            inside,
            only,
        });
        one.ask()?;
        let over = Arc::new(event()?);
        let ended = over.clone();
        std::thread::Builder::new().name("watch".into()).spawn(move || one.run(&ended, tell))?;
        Ok(Self(over))
    }
}

/// It does not move while Windows writes in it.
struct One {
    came: Handle,
    later: Later,
    bytes: Vec<u32>,
    it: Handle,
    root: PathBuf,
    inside: Option<Which>,
    only: Option<OsString>,
}

// SAFETY: its pointers are the kernel's, for any thread.
unsafe impl Send for One {}

impl Drop for One {
    fn drop(&mut self) {
        // SAFETY: the memory stays until Windows says that it is done with it.
        unsafe {
            if CancelIoEx(self.it.0, &mut self.later) != 0 {
                GetOverlappedResult(self.it.0, &mut self.later, &mut 0, 1);
            }
        }
    }
}

impl One {
    fn ask(&mut self) -> io::Result<()> {
        self.later = Later { inside: [0; 2], from: 0, event: self.came.0 };
        let (to, size, deep) = (self.bytes.as_mut_ptr(), (self.bytes.len() * 4) as u32, self.inside.is_some().into());
        // SAFETY: the memory is this one's, which does not move, and is waited
        // for before it goes.
        let good =
            unsafe { ReadDirectoryChangesW(self.it.0, to, size, deep, WHAT, null_mut(), &mut self.later, null_mut()) };
        if good == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn run(&mut self, over: &Handle, tell: impl Fn(Vec<Change>)) {
        let mut gathered = Gathered::default();
        loop {
            let time = gathered.time().map_or(u32::MAX, |t| t.as_millis() as u32 + u32::from(!t.is_zero()));
            let all = [over.0, self.came.0];
            // SAFETY: two events that live here.
            match unsafe { WaitForMultipleObjects(2, all.as_ptr(), 0, time) } {
                1 => {
                    let mut size = 0;
                    // SAFETY: it has just been told of.
                    let good = unsafe { GetOverlappedResult(self.it.0, &mut self.later, &mut size, 0) } != 0;
                    if good {
                        self.heard(size as usize, &mut gathered);
                    }
                    if !good || self.ask().is_err() {
                        // The folder is not there any more.
                        if self.only.is_none() {
                            tell(vec![Change::Gone(self.root.clone())]);
                        }
                        return;
                    }
                }
                TIMEOUT => {}
                _ => return,
            }
            gathered.tell(&tell);
        }
    }

    fn heard(&self, size: usize, gathered: &mut Gathered) {
        if size == 0 {
            return gathered.add(self.root.clone(), Change::Look);
        }
        // SAFETY: they are numbers, and no more than there are.
        let bytes = unsafe { std::slice::from_raw_parts(self.bytes.as_ptr().cast(), size.min(self.bytes.len() * 4)) };
        for (what, name) in read(bytes) {
            if self.only.as_ref().is_some_and(|n| !n.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let path = self.root.join(&name);
            // Windows tells of all that is inside.
            let up = path.ancestors().skip(1).take_while(|p| *p != self.root);
            if self.inside.as_ref().is_some_and(|which| !up.into_iter().all(which)) {
                continue;
            }
            match what {
                REMOVED | OLD_NAME => gathered.add(path, Change::Gone),
                // Something changed in it: that is told by itself.
                WRITTEN if path.is_dir() => {}
                _ => gathered.add(path, Change::Here),
            }
        }
    }
}

const TIMEOUT: u32 = 0x102;
const REMOVED: u32 = 2;
const WRITTEN: u32 = 3;
const OLD_NAME: u32 = 4;

/// Where the next one is, what happened, the size of the name in bytes and
/// the name, in twos. (Wine does not put them every four bytes, as Windows.)
fn read(all: &[u8]) -> Vec<(u32, OsString)> {
    let (mut at, mut out) = (0, vec![]);
    let number = |at: usize| Some(u32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?));
    while let (Some(next), Some(what), Some(size)) = (number(at), number(at + 4), number(at + 8)) {
        let name = all[at + 12..].chunks_exact(2).take(size as usize / 2);
        out.push((what, text(&name.map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())));
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_it_says() {
        let one = |next: u32, what: u32, name: &str| {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            [&[next, what, name.len() as u32].map(u32::to_le_bytes).concat()[..], &name].concat()
        };
        // Its place is a number of four bytes, or not.
        for more in [2, 0] {
            let all = [one(14 + more, 3, "a"), vec![0; more as usize], one(0, 2, "ñu")].concat();
            assert_eq!(super::read(&all), [(3, "a".into()), (2, "ñu".into())]);
            assert_eq!(super::read(&all[..15]).len(), 1);
        }
        assert!(super::read(&[]).is_empty());
    }
}
