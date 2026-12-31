//! A Wayland desktop: the connection, and what it has for everyone. What is
//! of one window is in `window`, the mouse, the keyboard and the fingers in
//! `seat`, and what goes from one program to another in `data`.

mod data;
mod edges;
mod memory;
mod seat;
mod window;

pub use memory::Memory;
pub use window::Window;

use super::Events;
use super::{Attributes, Id, sys};
use crate::field::Clipboard;
use axiokyn_base::wayland::client::{Display, Said, no};
use axiokyn_base::wayland::protocol::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// What the desktop has, as it said when it was asked.
#[derive(Default)]
struct Found(RefCell<Vec<(u32, String, u32)>>);

impl Found {
    fn take<T: Said>(&self, registry: WlRegistry) -> Option<T> {
        // SAFETY: the name is a text of the program.
        let name = unsafe { std::ffi::CStr::from_ptr(T::INTERFACE.name) }.to_str().ok()?;
        let all = self.0.borrow();
        let (number, _, version) = all.iter().find(|f| f.1 == name)?;
        Some(registry.bind(*number, (*version).min(T::LAST)))
    }
}

/// A screen.
struct Output {
    number: u32,
    it: WlOutput,
    scale: Cell<i32>,
    /// So many times a second, in thousandths.
    refresh: Cell<i32>,
}

pub struct Wayland {
    me: Weak<Self>,
    pub events: Events,
    registry: WlRegistry,
    compositor: WlCompositor,
    /// Windows in parts, if the desktop is KWin: only it needs them.
    parts: Option<WlSubcompositor>,
    shm: WlShm,
    shell: XdgWmBase,
    viewporter: Option<WpViewporter>,
    fractions: Option<WpFractionalScaleManagerV1>,
    /// Other programs' dialogs go over our windows.
    exporter: Option<ZxdgExporterV2>,
    frames: Option<ZxdgDecorationManagerV1>,
    /// For the ones that go with an edge of the screen.
    layers: Option<ZwlrLayerShellV1>,
    activation: Option<XdgActivationV1>,
    shapes: Option<WpCursorShapeManagerV1>,
    /// What is behind a window, blurred.
    effects: Option<ExtBackgroundEffectManagerV1>,
    texts: Option<ZwpTextInputManagerV3>,
    copies: Option<WlDataDeviceManager>,
    selections: Option<ZwpPrimarySelectionDeviceManagerV1>,
    outputs: RefCell<Vec<Rc<Output>>>,
    windows: RefCell<Vec<Weak<Window>>>,
    /// The first one there is: the mouse, the keyboard.
    seat: RefCell<Option<Rc<seat::Seat>>>,
    /// The last thing: everything else is told through it.
    display: Display,
}

impl Wayland {
    pub fn new() -> Result<Rc<Self>, String> {
        let display = Display::connect()?;
        let registry: WlRegistry = display.object().make(1, &mut [no()], &WL_REGISTRY, 1).into();
        let found = Rc::new(Found::default());
        let me: Rc<RefCell<Weak<Self>>> = Rc::default();
        let (f, m) = (found.clone(), me.clone());
        registry.listen(move |e| {
            // Later only screens and seats matter.
            let me = m.borrow().upgrade();
            match (e, me) {
                (WlRegistryEvent::Global { name, interface, version }, None) => {
                    f.0.borrow_mut().push((name, interface, version));
                }
                (WlRegistryEvent::Global { name, interface, version }, Some(me)) => me.came(name, &interface, version),
                (WlRegistryEvent::GlobalRemove { name }, Some(me)) => me.went(name),
                (WlRegistryEvent::GlobalRemove { name }, None) => f.0.borrow_mut().retain(|x| x.0 != name),
            }
        });
        display.roundtrip()?;
        let lacks = |n: &str| format!("the desktop has no {n}");
        let compositor: WlCompositor = found.take(registry).ok_or_else(|| lacks("wl_compositor"))?;
        let shm: WlShm = found.take(registry).ok_or_else(|| lacks("wl_shm"))?;
        let shell: XdgWmBase = found.take(registry).ok_or_else(|| lacks("xdg_wm_base"))?;
        shell.listen(move |XdgWmBaseEvent::Ping { serial }| shell.pong(serial));
        let kwin = found.0.borrow().iter().any(|f| f.1.starts_with("org_kde_kwin_"));
        let d = Rc::new_cyclic(|w| Self {
            me: w.clone(),
            events: Events::default(),
            registry,
            compositor,
            parts: kwin.then(|| found.take(registry)).flatten(),
            shm,
            shell,
            viewporter: found.take(registry),
            fractions: found.take(registry),
            exporter: found.take(registry),
            frames: found.take(registry),
            layers: found.take(registry),
            activation: found.take(registry),
            shapes: found.take(registry),
            effects: found.take(registry),
            texts: found.take(registry),
            copies: found.take(registry),
            selections: found.take(registry),
            outputs: RefCell::default(),
            windows: RefCell::default(),
            seat: RefCell::default(),
            display,
        });
        *me.borrow_mut() = d.me.clone();
        for (number, name, version) in found.0.take() {
            d.came(number, &name, version);
        }
        // What the screens and the seat are like.
        d.display.roundtrip()?;
        Ok(d)
    }

    fn came(&self, number: u32, name: &str, version: u32) {
        match name {
            "wl_output" => {
                let it: WlOutput = self.registry.bind(number, version.min(WlOutput::LAST));
                let o = Rc::new(Output { number, it, scale: Cell::new(1), refresh: Cell::new(0) });
                let (w, me) = (Rc::downgrade(&o), self.me.clone());
                it.listen(move |e| {
                    let Some(o) = w.upgrade() else { return };
                    match e {
                        WlOutputEvent::Scale { factor } => {
                            o.scale.set(factor.max(1));
                            if let Some(d) = me.upgrade() {
                                d.each_window(|w| w.read_scale());
                            }
                        }
                        WlOutputEvent::Mode { flags, refresh, .. } if flags & WlOutput::MODE_CURRENT != 0 => {
                            o.refresh.set(refresh);
                        }
                        _ => {}
                    }
                });
                self.outputs.borrow_mut().push(o);
            }
            "wl_seat" if self.seat.borrow().is_none() => {
                let it: WlSeat = self.registry.bind(number, version.min(WlSeat::LAST));
                *self.seat.borrow_mut() = Some(seat::Seat::new(self, number, it));
            }
            _ => {}
        }
    }

    fn went(&self, number: u32) {
        let gone = |o: &Rc<Output>| o.number == number;
        let o = self.outputs.borrow().iter().find(|o| gone(o)).cloned();
        if let Some(o) = o {
            self.outputs.borrow_mut().retain(|o| !gone(o));
            self.each_window(|w| w.left(o.it));
            o.it.release();
        }
        if self.seat.borrow().as_ref().is_some_and(|s| s.number == number) {
            let seat = self.seat.borrow_mut().take();
            drop(seat);
        }
    }

    fn windows(&self) -> Vec<Rc<Window>> {
        self.windows.borrow().iter().filter_map(Weak::upgrade).collect()
    }
    fn each_window(&self, f: impl Fn(&Window)) {
        self.windows().iter().for_each(|w| f(w));
    }
    /// The one something happened to. (Others are of the drivers, or gone.)
    fn window_of(&self, s: Option<WlSurface>) -> Option<Rc<Window>> {
        let s = s?;
        self.windows().into_iter().find(|w| w.surface == s)
    }
    /// The one the mouse is on, or whose edge it is on.
    fn window_at(&self, s: WlSurface) -> Option<Rc<Window>> {
        self.windows().into_iter().find(|w| w.has(s))
    }
    fn seat(&self) -> Option<Rc<seat::Seat>> {
        self.seat.borrow().clone()
    }

    pub fn window(&self, a: Attributes) -> Result<Rc<Window>, String> {
        let me = self.me.upgrade().ok_or("there is no desktop")?;
        let w = Window::new(me, a);
        let mut all = self.windows.borrow_mut();
        all.retain(|w| w.strong_count() > 0);
        all.push(Rc::downgrade(&w));
        drop(all);
        // It says how large it is once the desktop has answered.
        self.display.roundtrip()?;
        while !w.is_ready() {
            self.wait_for(&[], None)?;
        }
        Ok(w)
    }

    /// The ones that asked for it and can be painted now, once.
    pub fn to_paint(&self) -> Vec<Id> {
        self.windows().iter().filter(|w| w.paints()).map(|w| w.id).collect()
    }
    pub fn has_to_paint(&self) -> bool {
        self.windows().iter().any(|w| w.wants_paint())
    }

    pub fn clipboard(&self) -> Option<Rc<dyn Clipboard>> {
        self.copies?;
        Some(Rc::new(data::Pocket(self.me.clone())))
    }

    /// Until the desktop says something, or it is woken, or the time is over.
    /// Whether it was woken.
    pub fn wait(&self, waker: &sys::Waker, time: Option<Duration>) -> Result<bool, String> {
        self.wait_for(&[waker.file()], time).map(|woken| woken[0])
    }

    fn wait_for(&self, others: &[i32], time: Option<Duration>) -> Result<Vec<bool>, String> {
        while !self.display.prepare() {
            self.display.dispatch()?;
        }
        let sent = self.display.flush().inspect_err(|_| self.display.leave())?;
        // Something may have been told right now, or is due before.
        let time = if self.events.is_empty() { time } else { Some(Duration::ZERO) };
        let seat = self.seat();
        let due = seat.as_ref().and_then(|s| s.next_repeat()).map(sys::soon);
        let coming = seat.as_ref().and_then(|s| s.data.coming_file());
        let mut files = vec![(self.display.file(), !sent)];
        files.extend(others.iter().map(|f| (*f, false)));
        files.extend(coming.map(|f| (f, false)));
        let got = sys::wait(&files, [time, due].into_iter().flatten().min());
        let got = got.map_err(|e| e.to_string()).inspect_err(|_| self.display.leave())?;
        if got[0] {
            self.display.read()?;
        } else {
            self.display.leave();
        }
        self.display.dispatch()?;
        if let Some(s) = seat {
            // After what has just arrived: it may have been let go of.
            s.repeat();
            if coming.is_some() && got[got.len() - 1] {
                s.data.read_files(self);
            }
        }
        Ok(got[1..=others.len()].to_vec())
    }
}
