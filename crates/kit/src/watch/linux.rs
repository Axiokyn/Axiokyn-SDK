//! `inotify`: each folder is watched on its own.

use super::{Change, Gathered, Which};
use axiokyn_base::sys;
use std::collections::HashMap;
use std::ffi::{CString, OsStr, OsString, c_char, c_int};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

unsafe extern "C" {
    fn inotify_init1(flags: c_int) -> c_int;
    fn inotify_add_watch(it: c_int, path: *const c_char, what: u32) -> c_int;
    fn inotify_rm_watch(it: c_int, watch: c_int) -> c_int;
}

const CLOEXEC_NONBLOCK: c_int = 0o2004000;
const MODIFY: u32 = 0x2;
const CLOSE_WRITE: u32 = 0x8;
const MOVED_FROM: u32 = 0x40;
const MOVED_TO: u32 = 0x80;
const CREATE: u32 = 0x100;
const DELETE: u32 = 0x200;
const DELETE_SELF: u32 = 0x400;
const MOVE_SELF: u32 = 0x800;
const LOST: u32 = 0x4000;
/// It is not watched any more.
const IGNORED: u32 = 0x8000;
const ONLY_FOLDERS: u32 = 0x0100_0000;
const NO_LINKS: u32 = 0x0200_0000;
const IS_FOLDER: u32 = 0x4000_0000;

pub struct Watch(sys::Waker);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.wake();
    }
}

impl Watch {
    pub fn new(
        folder: &Path,
        inside: Option<Which>,
        only: Option<OsString>,
        tell: impl Fn(Vec<Change>) + Send + 'static,
    ) -> io::Result<Self> {
        // SAFETY: only numbers.
        let file = sys::file(unsafe { inotify_init1(CLOEXEC_NONBLOCK) })?;
        let mut all = All { file, folders: HashMap::new(), root: folder.to_owned(), inside, only };
        // (A link to it will do, not the ones in it.)
        all.add(folder, 0)?;
        let over = sys::Waker::new()?;
        let ended = over.clone();
        std::thread::Builder::new().name("watch".into()).spawn(move || {
            if all.inside.is_some() {
                all.add_in(all.root.clone());
            }
            if let Err(e) = all.run(&ended, tell) {
                eprintln!("watch: {}: {e}", all.root.display());
            }
        })?;
        Ok(Self(over))
    }
}

struct All {
    file: File,
    folders: HashMap<c_int, PathBuf>,
    root: PathBuf,
    inside: Option<Which>,
    only: Option<OsString>,
}

impl All {
    fn add(&mut self, folder: &Path, flags: u32) -> io::Result<()> {
        const ALL: u32 =
            MODIFY | CLOSE_WRITE | MOVED_FROM | MOVED_TO | CREATE | DELETE | DELETE_SELF | MOVE_SELF | ONLY_FOLDERS;
        let path = CString::new(folder.as_os_str().as_bytes())?;
        // SAFETY: a text that ends.
        let watch = unsafe { inotify_add_watch(self.file.as_raw_fd(), path.as_ptr(), ALL | flags) };
        if watch < 0 {
            return Err(io::Error::last_os_error());
        }
        self.folders.insert(watch, folder.to_owned());
        Ok(())
    }

    fn goes_in(&self, folder: &Path) -> bool {
        self.inside.as_ref().is_some_and(|which| which(folder))
    }

    /// The folders of this one, and the ones of them.
    fn add_in(&mut self, folder: PathBuf) {
        let mut left = vec![folder];
        while let Some(folder) = left.pop() {
            // (It may be gone, or be someone else's.)
            for one in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = one.path();
                if !one.file_type().is_ok_and(|t| t.is_dir()) || !self.goes_in(&path) {
                    continue;
                }
                match self.add(&path, NO_LINKS) {
                    Ok(()) => left.push(path),
                    // As many as one can have: the rest will be missed.
                    Err(e) if e.kind() == io::ErrorKind::StorageFull => {
                        return eprintln!("watch: {}: too many folders", path.display());
                    }
                    Err(_) => {}
                }
            }
        }
    }

    /// It was moved or deleted: the ones in it have other names now.
    fn leave(&mut self, folder: &Path) {
        let file = self.file.as_raw_fd();
        self.folders.retain(|watch, path| {
            let gone = path.starts_with(folder);
            if gone {
                // SAFETY: only numbers. (One that was deleted is not there.)
                unsafe { inotify_rm_watch(file, *watch) };
            }
            !gone
        });
    }

    fn run(&mut self, over: &sys::Waker, tell: impl Fn(Vec<Change>)) -> io::Result<()> {
        let mut gathered = Gathered::default();
        let mut bytes = vec![0; 32 << 10];
        loop {
            let got = sys::wait(&[(over.file(), false), (self.file.as_raw_fd(), false)], gathered.time())?;
            if got[0] {
                return Ok(());
            }
            while let Some(n) = self.read(&mut bytes)? {
                self.heard(&bytes[..n], &mut gathered);
                if gathered.time().is_some_and(|t| t.is_zero()) {
                    break;
                }
            }
            gathered.tell(&tell);
        }
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<Option<usize>> {
        match self.file.read(bytes) {
            Ok(n) => Ok(Some(n).filter(|n| *n > 0)),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn heard(&mut self, mut bytes: &[u8], gathered: &mut Gathered) {
        // The watch, what, a number that joins two, and the size of the name.
        while let Some((head, rest)) = bytes.split_at_checked(16) {
            let number = |i: usize| u32::from_ne_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            let Some((name, rest)) = rest.split_at_checked(number(12) as usize) else { return };
            bytes = rest;
            let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
            self.one(number(0) as c_int, number(4), OsStr::from_bytes(&name[..end]), gathered);
        }
    }

    fn one(&mut self, watch: c_int, what: u32, name: &OsStr, gathered: &mut Gathered) {
        if what & LOST != 0 {
            // There may be new folders among what is not known.
            if self.inside.is_some() {
                self.add_in(self.root.clone());
            }
            return gathered.add(self.root.clone(), Change::Look);
        }
        if what & IGNORED != 0 {
            self.folders.remove(&watch);
            return;
        }
        let Some(folder) = self.folders.get(&watch) else { return };
        if name.is_empty() {
            // Itself: the one above tells of the others.
            if *folder == self.root && self.only.is_none() && what & (DELETE_SELF | MOVE_SELF) != 0 {
                gathered.add(self.root.clone(), Change::Gone);
            }
            return;
        }
        if self.only.as_ref().is_some_and(|n| n != name) {
            return;
        }
        let path = folder.join(name);
        let is_folder = self.inside.is_some() && what & IS_FOLDER != 0;
        if what & (MOVED_FROM | DELETE) != 0 {
            if is_folder {
                self.leave(&path);
            }
            return gathered.add(path, Change::Gone);
        }
        let new = is_folder && what & (CREATE | MOVED_TO) != 0;
        if new && self.goes_in(&path) && self.add(&path, NO_LINKS).is_ok() {
            self.add_in(path.clone());
        }
        gathered.add(path, Change::Here);
    }
}
