// SPDX-License-Identifier: GPL-3.0-or-later
//! What the app plays, for the desktop's own controls and the keyboard's
//! media keys, and what they ask of it: MPRIS on Linux (media/linux.rs), the
//! system's media controls on Windows (media/windows.rs).

#[cfg(target_os = "linux")]
#[path = "media/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "media/windows.rs"]
mod system;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Stopped,
    Paused,
    Playing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// What is playing, or would be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    pub state: State,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Its place in the album; 0 is not known.
    pub number: u32,
    /// A picture of the disk: a PNG or a JPEG.
    pub picture: Option<PathBuf>,
    pub file: Option<PathBuf>,
    /// Zero: not known, and nobody can move in it.
    pub length: Duration,
    /// Where it is now; the desktop counts on from there by itself.
    pub at: Duration,
    /// Whether there is one after it, and before.
    pub next: bool,
    pub previous: bool,
    pub repeat: Repeat,
    pub shuffle: bool,
    /// From 0 to 1; nothing: it is not for others to change.
    pub volume: Option<f64>,
}

impl Playing {
    fn same_one(&self, o: &Self) -> bool {
        let of = |p: &Self| (p.title.clone(), p.artist.clone(), p.album.clone(), p.file.clone(), p.number, p.length);
        of(self) == of(o)
    }
}

/// What the app is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    /// One or the other.
    Toggle,
    Stop,
    Next,
    Previous,
    /// To this place of what is playing.
    To(Duration),
    Repeat(Repeat),
    Shuffle(bool),
    Volume(f64),
    /// These come with the ones above, and are the kit's: to the front, to
    /// the end, and a file to open.
    Raise,
    Quit,
    Open(PathBuf),
}

type Tell = Arc<dyn Fn(Command) + Send + Sync>;

/// How far what plays may be from where it was thought to be before it is
/// said that it moved.
const NEAR: Duration = Duration::from_millis(1500);

struct Now {
    it: Option<Playing>,
    /// When `at` was true.
    since: Instant,
    /// How many there have been.
    count: u64,
}
type Shared = Arc<Mutex<Now>>;

fn lock(m: &Shared) -> MutexGuard<'_, Now> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Now {
    /// Where it is by now.
    fn at(&self) -> Duration {
        let Some(it) = &self.it else { return Duration::ZERO };
        let on = if it.state == State::Playing { self.since.elapsed() } else { Duration::ZERO };
        let at = it.at + on;
        if it.length.is_zero() { at } else { at.min(it.length) }
    }
    /// Puts what plays now: what there was, and whether it moved in it.
    fn put(&mut self, new: Option<Playing>) -> (Option<Playing>, bool) {
        let at = self.at();
        let same = matches!((&self.it, &new), (Some(a), Some(b)) if a.same_one(b));
        self.count += u64::from(new.is_some() && !same);
        let moved = same && new.as_ref().is_some_and(|n| n.at.abs_diff(at) > NEAR);
        self.since = Instant::now();
        (std::mem::replace(&mut self.it, new), moved)
    }
}

/// The app among the desktop's players, while there is something in it.
pub struct Media {
    now: Shared,
    system: system::Media,
}

impl Media {
    /// `tell` is called from another thread.
    pub fn new(tell: impl Fn(Command) + Send + Sync + 'static) -> Self {
        let now = Arc::new(Mutex::new(Now { it: None, since: Instant::now(), count: 0 }));
        Self { system: system::Media::new(now.clone(), Arc::new(tell)), now }
    }
    /// To be called when something of it changes, and as often as one wants:
    /// only what did is told. Nothing: the app is not a player now.
    pub fn set(&self, new: Option<Playing>) {
        let (old, moved) = lock(&self.now).put(new.clone());
        self.system.changed(old.as_ref(), new.as_ref(), moved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_it_is() {
        let second = Duration::from_secs(1);
        let song = Playing { title: "One".into(), length: second * 100, state: State::Playing, ..Playing::default() };
        let mut now = Now { it: None, since: Instant::now(), count: 0 };
        assert_eq!(now.put(Some(song.clone())), (None, false));
        // Ten seconds go by.
        now.since -= second * 10;
        assert!(now.at().abs_diff(second * 10) < NEAR);
        assert!(!now.put(Some(Playing { at: second * 10, ..song.clone() })).1, "it is where it was thought to be");
        assert!(now.put(Some(Playing { at: second * 60, ..song.clone() })).1);
        now.since -= second * 1000;
        assert_eq!(now.at(), second * 100, "not past its end");
        // Paused, it stays.
        now.put(Some(Playing { state: State::Paused, at: second * 5, ..song.clone() }));
        now.since -= second * 10;
        assert_eq!((now.at(), now.count), (second * 5, 1));
        assert!(!now.put(Some(Playing { title: "Two".into(), ..song })).1, "another one starts anywhere");
        assert_eq!(now.count, 2);
    }
}
