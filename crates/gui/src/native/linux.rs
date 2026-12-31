//! The loop, on the desktop there is: Wayland if there is one, or else X11.

use super::wayland::{self, Wayland};
use super::x11::{self, X11};
use super::{Attributes, Edge, Event, Events, Handler, Id, Stuck, Wait, sys};
use crate::draw::Region;
use crate::field::Clipboard;
use crate::gpu;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where windows are made.
#[derive(Clone)]
pub enum Desktop {
    Wayland(Rc<Wayland>),
    X11(Rc<X11>),
}

/// The same thing of one desktop or the other.
macro_rules! either {
    ($one:expr, $kind:ident, $x:ident => $what:expr) => {
        match $one {
            $kind::Wayland($x) => $what,
            $kind::X11($x) => $what,
        }
    };
}

impl Desktop {
    /// Hidden until it is shown.
    pub fn window(&self, a: Attributes) -> Result<Window, String> {
        Ok(match self {
            Self::Wayland(d) => Window::Wayland(d.window(a)?),
            Self::X11(d) => Window::X11(d.window(a)?),
        })
    }
    fn events(&self) -> &Events {
        either!(self, Self, d => &d.events)
    }
    fn wait(&self, waker: &sys::Waker, time: Option<Duration>) -> Result<bool, String> {
        either!(self, Self, d => d.wait(waker, time))
    }
    /// The ones that have to be painted now, once.
    fn to_paint(&self) -> Vec<Id> {
        either!(self, Self, d => d.to_paint())
    }
    fn has_to_paint(&self) -> bool {
        either!(self, Self, d => d.has_to_paint())
    }
}

/// Runs things in the thread of the loop, from any other.
pub struct Caller<T> {
    sent: Arc<Mutex<VecDeque<T>>>,
    waker: sys::Waker,
}

impl<T> Clone for Caller<T> {
    fn clone(&self) -> Self {
        Self { sent: self.sent.clone(), waker: self.waker.clone() }
    }
}

impl<T> Caller<T> {
    /// False if there is nobody left to do it.
    pub fn send(&self, t: T) -> bool {
        // Only the loop has the other one.
        let Ok(mut sent) = self.sent.lock() else { return false };
        sent.push_back(t);
        drop(sent);
        self.waker.wake();
        true
    }
}

pub struct Loop<T> {
    desktop: Desktop,
    caller: Caller<T>,
}

impl<T: Send + 'static> Loop<T> {
    pub fn new() -> Result<Self, String> {
        let named = |n| std::env::var_os(n).is_some_and(|v| !v.is_empty());
        let mut why = None;
        let mut desktop = None;
        if named("WAYLAND_DISPLAY") || named("WAYLAND_SOCKET") {
            match Wayland::new() {
                Ok(d) => desktop = Some(Desktop::Wayland(d)),
                Err(e) => why = Some(e),
            }
        }
        if desktop.is_none() && named("DISPLAY") {
            match X11::new() {
                Ok(d) => desktop = Some(Desktop::X11(d)),
                Err(e) => why = Some(why.map_or(e.clone(), |w| format!("{w}; {e}"))),
            }
        }
        let desktop = desktop
            .ok_or_else(|| why.unwrap_or_else(|| "neither WAYLAND_DISPLAY nor DISPLAY say where it is".into()))?;
        let waker = sys::Waker::new().map_err(|e| e.to_string())?;
        Ok(Self { desktop, caller: Caller { sent: Arc::default(), waker } })
    }

    pub fn is_wayland(&self) -> bool {
        matches!(self.desktop, Desktop::Wayland(_))
    }
    /// For who makes windows whenever it is asked to, and not only at the end
    /// of a turn.
    pub fn desktop(&self) -> Desktop {
        self.desktop.clone()
    }
    pub fn caller(&self) -> Caller<T> {
        self.caller.clone()
    }
    pub fn clipboard(&self) -> Option<Rc<dyn Clipboard>> {
        either!(&self.desktop, Desktop, d => d.clipboard())
    }

    /// Until who hears it says that it is over, or the desktop goes away.
    pub fn run(&mut self, h: &mut impl Handler<T>) -> Result<(), String> {
        let (d, sent) = (&self.desktop, &self.caller.sent);
        loop {
            h.begin();
            while let Some((window, e)) = d.events().next() {
                h.event(window, e);
            }
            // The ones that are sent meanwhile wait for the next turn.
            let tasks = sent.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default();
            tasks.into_iter().for_each(|t| h.task(t));
            if d.events().is_empty() {
                d.to_paint().into_iter().for_each(|w| h.event(w, Event::Paint));
            }
            let time = match h.end(d) {
                Wait::Stop => {
                    if let Desktop::X11(d) = d {
                        d.end();
                    }
                    return Ok(());
                }
                _ if !d.events().is_empty() || d.has_to_paint() => Some(Duration::ZERO),
                Wait::Until(at) => Some(sys::soon(at)),
                Wait::Forever => None,
            };
            if d.wait(&self.caller.waker, time)? {
                self.caller.waker.awake();
            }
        }
    }
}

/// One of the desktop's.
pub enum Window {
    Wayland(Rc<wayland::Window>),
    X11(Rc<x11::Window>),
}

impl Window {
    pub fn id(&self) -> Id {
        either!(self, Self, w => w.id)
    }
    pub fn pixels(&self) -> [u32; 2] {
        either!(self, Self, w => w.pixels())
    }
    pub fn scale(&self) -> f64 {
        either!(self, Self, w => w.scale())
    }
    /// How many times a second the screen it is on is painted, in thousandths.
    pub fn refresh(&self) -> Option<u32> {
        either!(self, Self, w => w.refresh())
    }
    /// Where it is on the desktop, if anyone knows.
    pub fn position(&self) -> Option<[i32; 2]> {
        match self {
            Self::Wayland(_) => None,
            Self::X11(w) => w.position(),
        }
    }
    /// How other programs know it, for a dialog of theirs that goes over it;
    /// empty if the desktop does not say.
    pub fn known_as(&self) -> String {
        either!(self, Self, w => w.known_as())
    }
    pub fn is_maximized(&self) -> bool {
        either!(self, Self, w => w.is_maximized())
    }
    /// Whether it is maximized, on all the screen or on a side of it.
    pub fn held(&self) -> super::Held {
        either!(self, Self, w => w.held())
    }
    /// Nothing if the desktop does not tell.
    pub fn is_minimized(&self) -> Option<bool> {
        match self {
            Self::Wayland(_) => None,
            Self::X11(w) => Some(w.is_minimized()),
        }
    }

    /// (On Wayland it is seen from the first time it is painted.)
    pub fn set_visible(&self, on: bool) {
        if let Self::X11(w) = self {
            w.set_visible(on);
        }
    }
    pub fn set_title(&self, title: &str) {
        either!(self, Self, w => w.set_title(title));
    }
    /// (On Wayland that is only for whoever is in front of the screen.)
    pub fn set_on_top(&self, on: bool) {
        if let Self::X11(w) = self {
            w.set_on_top(on);
        }
    }
    /// It is one of an edge of the screen ([`Attributes::stuck`]). Some
    /// desktops of Wayland have none, and it is one more of the windows.
    pub fn is_stuck(&self) -> bool {
        either!(self, Self, w => w.is_stuck())
    }
    /// It goes to another place, if it is one of those.
    pub fn set_stuck(&self, how: Stuck) {
        either!(self, Self, w => w.set_stuck(how));
    }
    pub fn set_limits(&self, least: Option<super::Size>, most: Option<super::Size>, resizable: bool) {
        either!(self, Self, w => w.set_limits(least, most, resizable));
    }
    /// The size it has from now on, if it is not the desktop who tells it
    /// later.
    pub fn ask_size(&self, size: super::Size) -> Option<[u32; 2]> {
        either!(self, Self, w => w.ask_size(size))
    }
    pub fn set_maximized(&self, on: bool) {
        either!(self, Self, w => w.set_maximized(on));
    }
    /// All the screen for it, or as it was before.
    pub fn set_full(&self, on: bool) {
        either!(self, Self, w => w.set_full(on));
    }
    /// What is behind is seen blurred through these parts of it, in units;
    /// nothing takes it away. It counts from the next frame on. Whether the
    /// desktop does it: only some of Wayland do.
    pub fn set_blur(&self, parts: Option<&[[i32; 4]]>) -> bool {
        match self {
            Self::Wayland(w) => w.set_blur(parts),
            Self::X11(_) => false,
        }
    }
    pub fn set_minimized(&self, on: bool) {
        either!(self, Self, w => w.set_minimized(on));
    }
    /// The icon in the bars of the desktop. (On Wayland it is the one of the
    /// .desktop file.)
    pub fn set_icons(&self, icons: &[super::Icon]) {
        if let Self::X11(w) = self {
            w.set_icons(icons);
        }
    }
    /// By its number in `cursor::NAMES`; nothing hides it.
    pub fn set_cursor(&self, cursor: Option<usize>) {
        either!(self, Self, w => w.set_cursor(cursor));
    }
    /// A text is being written there, in pixels, or nowhere.
    pub fn set_writing(&self, at: Option<[f64; 4]>) {
        either!(self, Self, w => w.set_writing(at));
    }
    /// It goes with the mouse until the button is let go of.
    pub fn drag(&self) {
        either!(self, Self, w => w.drag());
    }
    /// The desktop's own menu for it, at a place of the window in pixels: to
    /// keep it above the others, to take it to another desktop.
    pub fn show_menu(&self, at: [f64; 2]) {
        either!(self, Self, w => w.show_menu(at));
    }
    /// Files go with it, to other programs too: [`Event::FilesTaken`] says
    /// how it ended.
    pub fn drag_files(&self, all: &[PathBuf]) {
        either!(self, Self, w => w.drag_files(all));
    }
    pub fn drag_edge(&self, e: Edge) {
        either!(self, Self, w => w.drag_edge(e));
    }
    /// To the front, with what the desktop gave for it; without it the
    /// desktop may only mark it in its bar.
    pub fn raise(&self, token: Option<String>) {
        either!(self, Self, w => w.raise(token));
    }
    /// What another program needs to bring its window in front of this one,
    /// which the person has just used. None: nobody asks for it here.
    pub fn let_pass(&self, then: impl FnOnce(Option<String>) + 'static) {
        match self {
            Self::Wayland(w) => w.let_pass(then),
            Self::X11(_) => then(None),
        }
    }

    /// [`Event::Paint`] comes when the desktop is ready for it.
    pub fn ask_paint(&self) {
        either!(self, Self, w => w.ask_paint());
    }
    /// Right before what was painted is shown.
    pub fn before_showing(&self) {
        if let Self::Wayland(w) = self {
            w.before_showing();
        }
    }
    /// It could not be, after all.
    pub fn not_shown(&self) {
        if let Self::Wayland(w) = self {
            w.not_shown();
        }
    }

    /// For the graphics card.
    pub fn place(&self) -> (gpu::Desktop, gpu::Place) {
        either!(self, Self, w => w.place())
    }
    /// For the processor.
    pub fn memory(&self) -> Result<Memory, String> {
        Ok(match self {
            Self::Wayland(w) => Memory::Wayland(wayland::Memory::new(w)?),
            Self::X11(w) => Memory::X11(x11::Memory::new(w)?),
        })
    }
}

/// The pixels of a window, painted by the processor.
pub enum Memory {
    Wayland(wayland::Memory),
    X11(x11::Memory),
}

impl Memory {
    /// The next ones to paint, and how many frames ago what they have was
    /// shown: 0 if they have nothing of use.
    pub fn frame(&mut self, size: [u32; 2]) -> Result<(&mut [u32], usize), String> {
        either!(self, Self, m => m.frame(size))
    }
    /// They go to the window; only this changed since the last ones.
    pub fn show(&mut self, changed: &Region) -> Result<(), String> {
        either!(self, Self, m => m.show(changed))
    }
}
