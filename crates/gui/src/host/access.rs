//! When a window tells a screen reader how it is (`reader`), and what one
//! asks of it. Nothing is done until there is one.

use super::Place;
#[cfg(target_os = "linux")]
use super::atspi::{self, Wish};
use crate::native::{self, Event};
use crate::reader::{Ask, Seen};
use crate::window::Window;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Things that move are told so many times a second.
const EVERY: Duration = Duration::from_millis(200);

/// What a window told the last time.
pub struct Access {
    #[cfg(target_os = "linux")]
    window: u32,
    /// Something was painted since.
    old: bool,
    last: Option<Instant>,
    active: bool,
    seen: Seen,
    #[cfg(windows)]
    adapter: super::uia::Adapter,
}

/// They are made from here on, as many as windows there are.
pub fn watch() {
    #[cfg(target_os = "linux")]
    atspi::watch(|wish| {
        let _ = super::send(super::Task::Access(wish));
    });
}

impl Access {
    #[cfg(target_os = "linux")]
    pub fn new() -> Self {
        Self { window: number(), old: true, last: None, active: false, seen: Seen::default() }
    }
    /// Before the window is shown.
    #[cfg(windows)]
    pub fn new(n: &native::Window) -> Self {
        let adapter = super::uia::Adapter::new(n);
        Self { old: true, last: None, active: false, seen: Seen::default(), adapter }
    }

    fn is_on(&self) -> bool {
        #[cfg(target_os = "linux")]
        return atspi::is_on();
        #[cfg(windows)]
        return self.adapter.is_on();
    }

    #[cfg_attr(windows, allow(unused_variables))]
    pub fn window_event(&mut self, n: &native::Window, e: &Event) {
        if let Event::Focused(on) = e {
            self.active = *on;
        }
        #[cfg(target_os = "linux")]
        match e {
            Event::Focused(on) => atspi::active(self.window, *on),
            Event::Moved | Event::Resized(_) => self.place(n),
            _ => {}
        }
        #[cfg(windows)]
        if *e == Event::Focused(true) {
            self.adapter.focused();
        }
    }
    /// (On Wayland nobody knows where it is.)
    #[cfg(target_os = "linux")]
    fn place(&self, n: &native::Window) {
        if let Some(at) = n.position() {
            atspi::moved(self.window, at);
        }
    }

    pub fn painted(&mut self) {
        self.old = true;
    }

    /// Tells what changed, if it is time to. When it will be.
    pub fn tell(&mut self, w: &Rc<Window>, n: &native::Window) -> Option<Instant> {
        if !self.old || !self.is_on() {
            return None;
        }
        let (now, at) = (Instant::now(), self.last.map(|t| t + EVERY));
        if at.is_some_and(|at| at > now) {
            return at;
        }
        (self.old, self.last) = (false, Some(now));
        self.seen = Seen::new(w);
        let nodes = std::mem::take(&mut self.seen.nodes);
        #[cfg(target_os = "linux")]
        {
            atspi::tell(self.window, nodes, self.seen.focus);
            atspi::active(self.window, self.active);
            self.place(n);
        }
        #[cfg(windows)]
        {
            let _ = n;
            self.adapter.tell(nodes, self.seen.focus);
        }
        None
    }

    /// Everything again, for one that comes.
    pub fn tell_all(&mut self) {
        (self.old, self.last) = (true, None);
    }
}

#[cfg(target_os = "linux")]
impl Drop for Access {
    fn drop(&mut self) {
        atspi::gone(self.window);
    }
}

#[cfg(target_os = "linux")]
fn number() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(1);
    COUNT.fetch_add(1, Ordering::Relaxed)
}

/// What a reader wants of one of the windows.
#[cfg(target_os = "linux")]
pub fn wish(places: &[Rc<Place>], wish: Wish) {
    for p in places {
        let (window, node, ask) = match &wish {
            Wish::Tell => {
                p.access.borrow_mut().iter_mut().for_each(Access::tell_all);
                continue;
            }
            Wish::Do { window, node, ask } => (*window, *node, ask),
        };
        if p.access.borrow().as_ref().is_some_and(|a| a.window == window) {
            act(p, node, ask.clone());
        }
    }
}

pub fn act(p: &Place, node: u64, ask: Ask) {
    let Some(w) = p.window.upgrade() else { return };
    // What it does may bring here again.
    let Some(seen) = p.access.borrow_mut().as_mut().map(|a| std::mem::take(&mut a.seen)) else { return };
    seen.act(&w, node, ask);
    if let Some(a) = &mut *p.access.borrow_mut() {
        a.seen = seen;
        // Also what moved nothing on the screen.
        a.old = true;
    }
}
