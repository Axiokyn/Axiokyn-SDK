//! The windows of the desktop: how they are asked for, what happens to them
//! and who waits for it, the same way on each desktop: Wayland and X11 on
//! Linux, over the libraries of the system, and Windows.

#[cfg(target_os = "linux")]
mod cursor;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
mod xkb;

pub use crate::host::{AfterApp, DesktopWindow, activate_next_window};
#[cfg(target_os = "linux")]
use axiokyn_base::sys;
#[cfg(target_os = "linux")]
pub use cursor::cursor_named;
#[cfg(target_os = "linux")]
use linux as system;
pub use system::{Caller, Desktop, Loop, Memory, Window};
#[cfg(windows)]
pub use system::{Long, Word, corner, is_active, turn};
#[cfg(windows)]
use windows as system;
#[cfg(target_os = "linux")]
pub use x11::{on_x11, take_keys};

use crate::input::Modifiers;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

/// The name of a window among the others, never used again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Id(pub u64);

/// A size of a window, as whoever asks for it knows it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Size {
    /// In units of the desktop.
    Units([f64; 2]),
    Pixels([u32; 2]),
}

impl Size {
    pub fn units(self, scale: f64) -> [f64; 2] {
        match self {
            Self::Units(s) => s,
            Self::Pixels(s) => s.map(|v| v as f64 / scale),
        }
    }
    pub fn pixels(self, scale: f64) -> [u32; 2] {
        match self {
            Self::Units(s) => s.map(|v| (v * scale).round() as u32),
            Self::Pixels(s) => s,
        }
    }
}

/// A picture of the app, in several sizes.
#[derive(Clone, PartialEq, Debug)]
pub struct Icon {
    /// Red, green, blue and how opaque, of each pixel.
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// How a window is asked for.
#[derive(Clone, PartialEq, Debug)]
pub struct Attributes {
    pub title: String,
    /// The name of the app's .desktop file, where the desktop finds its icon.
    pub id: String,
    /// The one of its program.
    pub binary: String,
    /// What is behind is seen where nothing is painted.
    pub transparent: bool,
    /// The desktop puts a bar with its buttons around it.
    pub frame: bool,
    /// KWin does not leave a line of it behind when it is moved: for the ones
    /// without a shadow (`wayland::edges`). It does nothing elsewhere.
    pub clean_edges: bool,
    pub maximized: bool,
    pub on_top: bool,
    pub resizable: bool,
    pub size: Option<Size>,
    pub least: Option<Size>,
    pub most: Option<Size>,
    /// What the desktop gives to one that may come to the front.
    pub token: Option<String>,
    /// It is not one more of the windows, but goes with an edge of the screen.
    pub stuck: Option<Stuck>,
    /// For the bars of the desktop, where they do not come from the .desktop
    /// file.
    pub icons: Vec<Icon>,
}

impl Default for Attributes {
    fn default() -> Self {
        Self {
            title: String::new(),
            id: String::new(),
            binary: String::new(),
            transparent: true,
            frame: true,
            clean_edges: false,
            maximized: false,
            on_top: false,
            resizable: true,
            size: None,
            least: None,
            most: None,
            token: None,
            stuck: None,
            icons: Vec::new(),
        }
    }
}

/// An edge or a corner of a window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// What the desktop holds a window to, so that its size is not its own.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Held {
    pub maximized: bool,
    /// It has the screen for itself, over the bars of the desktop.
    pub full: bool,
    /// Its top, bottom, left and right are against another window or the end
    /// of the screen: they have no corners nor shadow there.
    pub sides: [bool; 4],
}

impl Held {
    pub fn is_held(&self) -> bool {
        self.maximized || self.full || self.sides.contains(&true)
    }
}

/// How a window is stuck to an edge of the screen, above the others and on
/// every desktop: a bar, a panel, a console that drops down. The screen is
/// the one that is in use when it is shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stuck {
    /// (Of a corner, its top or its bottom.)
    pub edge: Edge,
    /// From one end to the other of it; if not, in its middle.
    pub along: bool,
    /// So many units away from it. Below zero, out of the screen.
    pub gap: f32,
    /// The other windows leave it its place. If not, it stays inside of what
    /// the bars of the desktop leave.
    pub reserves: bool,
    /// It has the keyboard when it is pressed; if not, never.
    pub keys: bool,
}

impl Default for Stuck {
    fn default() -> Self {
        Self { edge: Edge::Top, along: false, gap: 0.0, reserves: false, keys: true }
    }
}

impl Stuck {
    fn is_level(&self) -> bool {
        !matches!(self.edge, Edge::Left | Edge::Right)
    }
    fn is_first(&self) -> bool {
        matches!(self.edge, Edge::Top | Edge::TopLeft | Edge::TopRight | Edge::Left)
    }
    /// Its corner and its size, in pixels, where there is `room`.
    fn place(&self, [from, room]: [[i32; 2]; 2], size: [u32; 2], scale: f64) -> [[i32; 2]; 2] {
        let deep = usize::from(self.is_level());
        let mut size = [0, 1].map(|i| (size[i].min(i32::MAX as u32) as i32).min(room[i]).max(1));
        if self.along {
            size[1 - deep] = room[1 - deep].max(1);
        }
        let gap = (f64::from(self.gap) * scale).round() as i32;
        let mut at = [0, 1].map(|i| from[i] + (room[i] - size[i]) / 2);
        at[deep] = from[deep] + if self.is_first() { gap } else { room[deep] - size[deep] - gap };
        [at, size]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Finger {
    Down,
    Moved,
    Up,
    /// It was not meant for the window.
    Lost,
}

/// How the wheel or the fingers on a touchpad turned.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wheel {
    /// So many notches of a wheel, or part of one.
    Notches([f32; 2]),
    /// The fingers touch it, move so many pixels, and leave it.
    Begin([f64; 2]),
    Follow([f64; 2]),
    End,
}

/// What happens to a window. The places are in pixels from its corner.
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    /// It has to be painted, and the desktop is ready for it.
    Paint,
    /// Its size, in pixels, or what holds it to it ([`Window::held`]).
    Resized([u32; 2]),
    Moved,
    /// So many pixels are a unit from now on. Its size is told after it.
    Scaled(f64),
    /// What was painted may be gone.
    Uncovered,
    /// The desktop asks it to close.
    Close,
    Focused(bool),
    Key {
        /// What it writes, or the letter that stands for it (`input::key`).
        text: String,
        /// What it would write alone.
        plain: String,
        down: bool,
        /// Again, because it is held.
        repeat: bool,
    },
    /// Those that are held; the others are not.
    Modifiers(Modifiers),
    /// What is being written, not yet for good, and what is selected of it.
    Compose(String, Option<(usize, usize)>),
    Commit(String),
    MouseMoved([f64; 2]),
    MouseLeft,
    Mouse {
        down: bool,
        /// Left, right, middle, back and forward from 1 on; 0 is another one.
        button: u32,
    },
    /// The desktop took the mouse to move the window or make it another size:
    /// what was pressed is let go of, without a word.
    MouseTaken,
    Wheel(Wheel),
    Touch {
        finger: u64,
        what: Finger,
        at: [f64; 2],
    },
    /// Files are dragged over it (none if it is not known which), they left,
    /// or they were dropped.
    FilesOver(Vec<PathBuf>),
    /// Where those files are, in pixels: the mouse is not told of meanwhile.
    FilesAt([f64; 2]),
    FilesLeft,
    FilesDropped(Vec<PathBuf>),
    /// The ones of [`Window::drag_files`] were let go of; whether someone
    /// took them.
    FilesTaken(bool),
    /// The screen it was stuck to is not there any more, and it went with it.
    Gone,
}

/// How long the loop waits after a turn, if nothing happens.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wait {
    Forever,
    Until(Instant),
    /// It is over.
    Stop,
}

/// Who hears what the loop has to tell.
pub trait Handler<T> {
    /// A turn begins.
    fn begin(&mut self);
    fn event(&mut self, window: Id, e: Event);
    /// Something that was sent from another thread.
    fn task(&mut self, t: T);
    /// All that happened was told.
    fn end(&mut self, d: &Desktop) -> Wait;
}

/// What happened and was not told yet.
#[derive(Default)]
pub struct Events(RefCell<VecDeque<(Id, Event)>>);

impl Events {
    pub fn push(&self, window: Id, e: Event) {
        self.0.borrow_mut().push_back((window, e));
    }
    pub fn next(&self) -> Option<(Id, Event)> {
        self.0.borrow_mut().pop_front()
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
    /// Nobody has to know what happened to that one.
    #[cfg(windows)]
    pub fn drop_of(&self, window: Id) {
        self.0.borrow_mut().retain(|e| e.0 != window);
    }
}

/// A name for one more window.
fn next_id() -> Id {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    Id(LAST.fetch_add(1, Ordering::Relaxed) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_with_one_side_against_another_is_held() {
        assert!(!Held::default().is_held());
        assert!(Held { sides: [false, false, false, true], ..Held::default() }.is_held());
        assert!(Held { full: true, ..Held::default() }.is_held());
    }

    #[test]
    fn stuck_to_each_edge() {
        let screen = [[1920, 0], [1280, 1000]];
        let to = |edge, along, gap| Stuck { edge, along, gap, ..Stuck::default() }.place(screen, [400, 60], 2.0);
        assert_eq!(to(Edge::Top, false, 0.0), [[2360, 0], [400, 60]]);
        assert_eq!(to(Edge::Top, false, -30.0), [[2360, -60], [400, 60]]);
        assert_eq!(to(Edge::Bottom, false, 8.0), [[2360, 924], [400, 60]]);
        assert_eq!(to(Edge::Bottom, true, 0.0), [[1920, 940], [1280, 60]]);
        assert_eq!(to(Edge::Left, false, 0.0), [[1920, 470], [400, 60]]);
        assert_eq!(to(Edge::Right, true, 4.0), [[2792, 0], [400, 1000]]);
        // One larger than the screen.
        let large = Stuck { edge: Edge::Left, ..Stuck::default() }.place(screen, [5000, 5000], 1.0);
        assert_eq!(large, [[1920, 0], [1280, 1000]]);
    }
}
