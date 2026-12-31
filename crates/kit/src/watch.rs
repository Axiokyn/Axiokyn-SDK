// SPDX-License-Identifier: GPL-3.0-or-later
//! What changes in a folder of the disk while the app looks at it
//! (watch/linux.rs, watch/windows.rs). What happens together is told
//! together: a file that is being written changes many times.

#[cfg(target_os = "linux")]
#[path = "watch/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "watch/windows.rs"]
mod system;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is new, or it has other contents. A folder is told only when it is
    /// new, and once: what it brought is looked for in it.
    Here(PathBuf),
    /// It is not there any more: deleted, or moved to another place.
    Gone(PathBuf),
    /// So much happened at once in this folder that some of it is not known:
    /// it is to be looked at again.
    Look(PathBuf),
}

impl Change {
    pub fn path(&self) -> &Path {
        let (Self::Here(p) | Self::Gone(p) | Self::Look(p)) = self;
        p
    }
}

/// It is told when nothing else happens for this long...
const QUIET: Duration = Duration::from_millis(100);
/// ...or after this long, if it does not stop.
const MOST: Duration = Duration::from_secs(1);

/// What has not been told yet.
#[derive(Default)]
struct Gathered {
    all: BTreeMap<PathBuf, fn(PathBuf) -> Change>,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Gathered {
    fn add(&mut self, path: PathBuf, how: fn(PathBuf) -> Change) {
        let now = Instant::now();
        self.first.get_or_insert(now);
        self.last = Some(now);
        self.all.insert(path, how);
    }
    /// How long it is until they are told. Nothing: there are none.
    fn time(&self) -> Option<Duration> {
        let at = (self.last? + QUIET).min(self.first? + MOST);
        Some(at.saturating_duration_since(Instant::now()))
    }
    /// They are, if it is time.
    fn tell(&mut self, to: &impl Fn(Vec<Change>)) {
        if self.time().is_some_and(|t| t.is_zero()) {
            to(std::mem::take(self).all.into_iter().map(|(p, how)| how(p)).collect());
        }
    }
}

/// The folders inside that are watched too.
type Which = Box<dyn Fn(&Path) -> bool + Send>;

/// A folder that is being watched, until this goes.
pub struct Watch(#[allow(dead_code)] system::Watch);

impl Watch {
    /// What is in `path`, or that file alone, there already or not; `deep`:
    /// also what its folders have. `tell` is called from another thread.
    pub fn new(path: &Path, deep: bool, tell: impl Fn(Vec<Change>) + Send + 'static) -> io::Result<Self> {
        Self::one(path, deep.then(|| Box::new(|_: &Path| true) as Which), tell)
    }

    /// What is in the folder `path`, and in the ones inside that `which` says
    /// yes to: what a build leaves, or what is too deep, is not looked at.
    pub fn inside(
        path: &Path,
        which: impl Fn(&Path) -> bool + Send + 'static,
        tell: impl Fn(Vec<Change>) + Send + 'static,
    ) -> io::Result<Self> {
        Self::one(path, Some(Box::new(which)), tell)
    }

    fn one(path: &Path, inside: Option<Which>, tell: impl Fn(Vec<Change>) + Send + 'static) -> io::Result<Self> {
        // The folder is watched for a file too: programs save by putting a new
        // one in its place.
        let (folder, only) = match path.is_dir() {
            true => (path, None),
            false => {
                let name = path.file_name().ok_or(io::ErrorKind::NotFound)?;
                let up = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                (up, Some(name.to_owned()))
            }
        };
        system::Watch::new(folder, inside.filter(|_| only.is_none()), only, tell).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("axiokyn-watch-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            fs::create_dir_all(&at).unwrap();
            Self(at)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn watch(path: &Path, deep: bool) -> (Watch, mpsc::Receiver<Vec<Change>>) {
        let (tx, rx) = mpsc::channel();
        (Watch::new(path, deep, move |c| tx.send(c).unwrap()).unwrap(), rx)
    }
    fn next(rx: &mpsc::Receiver<Vec<Change>>) -> Vec<Change> {
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }
    fn nothing(rx: &mpsc::Receiver<Vec<Change>>) {
        assert_eq!(rx.recv_timeout(QUIET * 3), Err(mpsc::RecvTimeoutError::Timeout));
    }

    #[test]
    fn a_folder() {
        use Change::*;
        let folder = Folder::new("one");
        let at = |n: &str| folder.0.join(n);
        fs::create_dir(at("in")).unwrap();
        let (watch, rx) = watch(&folder.0, false);
        fs::write(at("a"), "1").unwrap();
        fs::write(at("a"), "12").unwrap();
        fs::write(at("b"), "1").unwrap();
        assert_eq!(next(&rx), [Here(at("a")), Here(at("b"))]);
        // Not what is in its folders.
        fs::write(at("in").join("c"), "1").unwrap();
        nothing(&rx);
        fs::rename(at("a"), at("d")).unwrap();
        fs::remove_file(at("b")).unwrap();
        assert_eq!(next(&rx), [Gone(at("a")), Gone(at("b")), Here(at("d"))]);
        fs::rename(at("in"), at("out")).unwrap();
        assert_eq!(next(&rx), [Gone(at("in")), Here(at("out"))]);
        drop(watch);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn with_its_folders() {
        use Change::*;
        let folder = Folder::new("deep");
        let at = |n: &str| folder.0.join(n);
        fs::create_dir_all(at("a").join("b")).unwrap();
        let (_watch, rx) = watch(&folder.0, true);
        // The rest of them are found by its thread.
        std::thread::sleep(QUIET);
        let deep = at("a").join("b").join("c");
        fs::write(&deep, "1").unwrap();
        assert_eq!(next(&rx), [Here(deep)]);
        // A new one is watched too, and what is moved follows its name.
        fs::create_dir_all(at("new").join("er")).unwrap();
        assert!(next(&rx).contains(&Here(at("new"))));
        fs::write(at("new").join("er").join("d"), "1").unwrap();
        assert_eq!(next(&rx), [Here(at("new").join("er").join("d"))]);
        fs::rename(at("new"), at("old")).unwrap();
        assert_eq!(next(&rx), [Gone(at("new")), Here(at("old"))]);
        fs::write(at("old").join("er").join("d"), "12").unwrap();
        assert_eq!(next(&rx), [Here(at("old").join("er").join("d"))]);
        fs::remove_dir_all(at("old")).unwrap();
        assert!(next(&rx).contains(&Gone(at("old"))));
    }

    #[test]
    fn with_some_of_its_folders() {
        use Change::*;
        let folder = Folder::new("some");
        let at = |n: &str| folder.0.join(n);
        fs::create_dir_all(at("yes").join("in")).unwrap();
        fs::create_dir_all(at("no").join("in")).unwrap();
        let (tx, rx) = mpsc::channel();
        let which = |p: &Path| !p.ends_with("no");
        let _watch = Watch::inside(&folder.0, which, move |c| tx.send(c).unwrap()).unwrap();
        std::thread::sleep(QUIET);
        fs::write(at("no").join("a"), "1").unwrap();
        fs::write(at("no").join("in").join("a"), "1").unwrap();
        nothing(&rx);
        let new = at("yes").join("in").join("no");
        fs::create_dir(&new).unwrap();
        assert_eq!(next(&rx), [Here(new.clone())]);
        fs::write(new.join("a"), "1").unwrap();
        nothing(&rx);
        fs::write(at("yes").join("in").join("a"), "1").unwrap();
        assert_eq!(next(&rx), [Here(at("yes").join("in").join("a"))]);
    }

    #[test]
    fn one_file() {
        use Change::*;
        let folder = Folder::new("file");
        let (file, other) = (folder.0.join("notes.txt"), folder.0.join("other"));
        let (_watch, rx) = watch(&file, true);
        fs::write(&other, "new").unwrap();
        nothing(&rx);
        fs::rename(&other, &file).unwrap();
        assert_eq!(next(&rx), [Here(file.clone())]);
        fs::remove_file(&file).unwrap();
        assert_eq!(next(&rx), [Gone(file)]);
        assert!(Watch::new(&folder.0.join("no").join("such"), false, |_| {}).is_err());
    }

    #[test]
    fn without_end() {
        let folder = Folder::new("many");
        let (_watch, rx) = watch(&folder.0, false);
        let (from, mut i) = (Instant::now(), 0);
        while rx.try_recv().is_err() {
            assert!(from.elapsed() < MOST * 4, "it waits for them to stop");
            fs::write(folder.0.join(format!("{}", i % 50)), "1").unwrap();
            i += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(from.elapsed() > MOST / 2);
    }
}
