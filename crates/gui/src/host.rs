//! The windows on the desktop (`native`): what happens to them goes in, and
//! what they show goes out, painted by the graphics card (`gpu`) or in
//! memory. Only what changed is painted, and only when the desktop is ready
//! for another frame.

mod access;
#[cfg(target_os = "linux")]
pub mod atspi;
pub mod frames;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(windows)]
mod uia;
#[cfg(windows)]
mod windows;

use crate::api::ScreenError;
use crate::defs::item::window as win;
use crate::draw::{Rect, Region};
use crate::field::{forget_clipboard, set_clipboard};
use crate::gpu::{self, CardError, Kind as Who, Painting};
use crate::input;
use crate::native::{
    self, Attributes, Caller, Desktop, Event as Told, Finger, Handler, Loop, Size, Stuck, Wait, Wheel,
};
use crate::pointer::{self, Event, Kind, Turn};
use crate::screen::{LogicalSize, PhysicalSize, Screen, WindowSize};
use crate::window::Window;
use crate::{graph, paint, timer, tree};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// What is done in the thread of the windows.
pub enum Task {
    Call(Box<dyn FnOnce() + Send>),
    Quit,
    /// A screen reader wants something.
    #[cfg(target_os = "linux")]
    Access(atspi::Wish),
    #[cfg(windows)]
    Access(native::Id, uia::Wish),
}

static CALLER: Mutex<Option<Caller<Task>>> = Mutex::new(None);
thread_local!(static HOST: RefCell<Option<Rc<Host>>> = const { RefCell::new(None) });
thread_local!(static ACTIVATION: RefCell<Option<String>> = const { RefCell::new(None) });

/// There is nobody to do it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LoopError;

impl std::fmt::Display for LoopError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the event loop is not running")
    }
}
impl std::error::Error for LoopError {}

fn send(t: Task) -> Result<(), LoopError> {
    let c = CALLER.lock().map_err(|_| LoopError)?;
    if c.as_ref().is_some_and(|c| c.send(t)) { Ok(()) } else { Err(LoopError) }
}

/// Runs it in the thread of the windows, from any other.
pub fn on_main_thread(f: impl FnOnce() + Send + 'static) -> Result<(), LoopError> {
    send(Task::Call(Box::new(f)))
}

pub fn quit_loop() -> Result<(), LoopError> {
    send(Task::Quit)
}

/// The desktop's activation token the next window made comes with, instead of
/// the one of the environment: the desktop lets it come to the front.
pub fn activate_next_window(token: Option<String>) {
    ACTIVATION.with(|a| *a.borrow_mut() = token);
}

/// Until someone calls [`quit_loop`]; windows may come and go.
pub fn run_loop() -> Result<(), ScreenError> {
    let host = HOST.with(|h| h.borrow().clone()).ok_or("there is no desktop")?;
    let mut events = host.events.borrow_mut().take().ok_or("it is running already")?;
    let mut run = Run { host: host.clone(), over: false, failed: None };
    let end = events.run(&mut run);
    *host.events.borrow_mut() = Some(events);
    end.map_err(|e| ScreenError(format!("the event loop: {e}")))?;
    run.failed.map_or(Ok(()), Err)
}

type Hook = Box<dyn Fn(&mut Attributes)>;

/// Shows the windows made from now on on the desktop.
#[derive(Default)]
pub struct OnDesktop(Option<Hook>, Option<Who>);

impl OnDesktop {
    pub fn new() -> Self {
        Self::default()
    }
    /// How the app wants its windows.
    pub fn with_attributes(mut self, f: impl Fn(&mut Attributes) + 'static) -> Self {
        self.0 = Some(Box::new(f));
        self
    }

    /// Who paints them; without this it is decided for each one
    /// ([`Place::output`]). AXIOKYN_RENDERER=cpu|opengl|vulkan says it above
    /// anyone.
    pub fn with_renderer(mut self, who: Option<Who>) -> Self {
        self.1 = who;
        self
    }

    pub fn select(self) -> Result<(), ScreenError> {
        let events = Loop::<Task>::new().map_err(|e| ScreenError(format!("no desktop: {e}")))?;
        *CALLER.lock().map_err(|_| "no desktop")? = Some(events.caller());
        // Without one, what is copied stays here.
        events.clipboard().into_iter().for_each(set_clipboard);
        access::watch();
        #[cfg(target_os = "linux")]
        portal::watch();
        #[cfg(windows)]
        windows::read_settings();
        let host = Rc::new(Host {
            hook: self.0,
            who: std::env::var("AXIOKYN_RENDERER").ok().and_then(|v| v.parse().ok()).or(self.1),
            wayland: events.is_wayland(),
            places: RefCell::default(),
            moved: RefCell::default(),
            events: RefCell::new(Some(events)),
        });
        HOST.with(|h| *h.borrow_mut() = Some(host.clone()));
        crate::screen::set_screens(move |w| Place::new(&host, w));
        Ok(())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // They use the connection of the event loop.
        self.places().iter().for_each(|p| drop(p.native.borrow_mut().take()));
        gpu::forget();
        forget_clipboard();
    }
}

struct Host {
    hook: Option<Hook>,
    /// Who paints the windows, if someone said.
    who: Option<Who>,
    wayland: bool,
    places: RefCell<Vec<Weak<Place>>>,
    /// The mouse moves many times between two frames: only the last one is
    /// told, before anything else that happens.
    moved: RefCell<Option<(Weak<Place>, [f32; 2])>>,
    /// While it does not run.
    events: RefCell<Option<Loop<Task>>>,
}

impl Host {
    fn places(&self) -> Vec<Rc<Place>> {
        self.places.borrow().iter().filter_map(Weak::upgrade).collect()
    }

    fn tell_move(&self) {
        let m = self.moved.borrow_mut().take();
        if let Some((p, at)) = m {
            if let Some(w) = p.upgrade().and_then(|p| p.window.upgrade()) {
                w.mouse(Event::new(Kind::Move, at));
            }
        }
    }

    fn keep_move(&self, p: &Weak<Place>, at: [f32; 2]) {
        if self.moved.borrow().as_ref().is_some_and(|m| !m.0.ptr_eq(p)) {
            self.tell_move();
        }
        *self.moved.borrow_mut() = Some((p.clone(), at));
    }
}

struct Run {
    host: Rc<Host>,
    over: bool,
    failed: Option<ScreenError>,
}

impl Run {
    /// Those that have to be shown and are not yet.
    fn create(&mut self, d: &Desktop) {
        for p in self.host.places() {
            let waits = p.not_before.get().is_some_and(|t| t > Instant::now());
            if p.shown.get() && !waits && p.native().is_none() {
                p.not_before.set(None);
                if let Err(e) = p.create(d) {
                    self.failed = Some(e);
                    self.over = true;
                }
            }
        }
    }

    fn place(&self, id: native::Id) -> Option<Rc<Place>> {
        self.host.places().into_iter().find(|p| p.native().is_some_and(|n| n.id() == id))
    }
}

impl Handler<Task> for Run {
    fn begin(&mut self) {
        crate::platform::advance_time();
    }

    fn event(&mut self, id: native::Id, e: Told) {
        if frames::telling() {
            eprintln!("window {}: {e:?}", id.0);
        }
        if let Some(p) = self.place(id) {
            p.event(&e);
        }
    }

    fn task(&mut self, t: Task) {
        match t {
            Task::Call(f) => {
                f();
                crate::platform::advance_time();
            }
            Task::Quit => self.over = true,
            #[cfg(target_os = "linux")]
            Task::Access(wish) => access::wish(&self.host.places(), wish),
            #[cfg(windows)]
            Task::Access(id, wish) => {
                if let Some(p) = self.place(id) {
                    uia::wish(&p, wish);
                }
            }
        }
    }

    fn end(&mut self, d: &Desktop) -> Wait {
        self.host.tell_move();
        self.create(d);
        if self.over {
            return Wait::Stop;
        }
        // What has just been done may have changed something.
        tree::settle();
        paint::mark_dirty();
        let places = self.host.places();
        let frames = places.iter().filter_map(|p| p.next_frame());
        let readers =
            places.iter().filter_map(|p| p.access.borrow_mut().as_mut()?.tell(&p.window.upgrade()?, &*p.native()?));
        frames.chain(readers).chain(timer::next()).min().map_or(Wait::Forever, Wait::Until)
    }
}

// ----------------------------------------------------------------- the scale
/// AXIOKYN_SCALE_FACTOR: this scale, whatever the desktop says.
fn fixed_scale() -> Option<f64> {
    static S: OnceLock<Option<f64>> = OnceLock::new();
    *S.get_or_init(|| number("AXIOKYN_SCALE_FACTOR"))
}
/// AXIOKYN_SCALE_FACTOR_MULTIPLIER: so many times the one of the desktop.
fn multiplier() -> f64 {
    static S: OnceLock<f64> = OnceLock::new();
    *S.get_or_init(|| number("AXIOKYN_SCALE_FACTOR_MULTIPLIER").unwrap_or(1.0))
}
fn number(name: &str) -> Option<f64> {
    std::env::var(name).ok()?.parse().ok().filter(|v| *v > 0.0)
}
fn scale(desktop: f64) -> f32 {
    fixed_scale().unwrap_or(desktop * multiplier()) as f32
}

/// A size of the design, as the desktop has to be told.
fn told(s: LogicalSize) -> Size {
    let s = [s.width as f64, s.height as f64];
    match fixed_scale() {
        Some(f) => Size::Pixels(s.map(|v| (v * f).round() as u32)),
        None => Size::Units(s.map(|v| v * multiplier())),
    }
}

/// A whole number of units that is not smaller once in pixels.
fn round_up(v: f32, scale: f32) -> f32 {
    let (v, s) = (v as f64, scale as f64);
    let want = v * s;
    let r = v.ceil().max(((want.ceil() - 0.5) / s).ceil());
    (if (r * s).round() < want { r + 1.0 } else { r }) as f32
}

// ----------------------------------------------------------------- a window
/// What the design says of a window, as the desktop was told.
#[derive(Clone, PartialEq, Default)]
struct Known {
    title: crate::value::SharedText,
    on_top: bool,
    min: Option<LogicalSize>,
    max: Option<LogicalSize>,
}

impl Known {
    fn new(w: &Window) -> Self {
        let Some(t) = w.tree.borrow().clone() else { return Self::default() };
        graph::untracked(|| {
            let [x, y] = [false, true].map(|v| {
                let r = t.room(v);
                (r.least.min(r.most), r.most.max(r.least))
            });
            let limits = x.1 > 0.0 && y.1 > 0.0 && (x.1 < i32::MAX as f32 || y.1 < i32::MAX as f32);
            Self {
                title: t.string(0, win::TITLE),
                on_top: t.flag(0, win::ON_TOP),
                min: (x.0 > 0.0 || y.0 > 0.0).then(|| LogicalSize::new(x.0, y.0)),
                // The desktops do not take larger ones.
                max: limits.then(|| LogicalSize::new(x.1.min(16_777_215.0), y.1.min(16_777_215.0))),
            }
        })
    }

    fn resizable(&self) -> bool {
        self.min.zip(self.max).is_none_or(|(a, b)| a.width < b.width || a.height < b.height)
    }
    fn limits(&self) -> [Option<Size>; 2] {
        let some = |v: f32| if v == 0.0 { 10.0 } else { v };
        [self.min, self.max].map(|s| s.map(|s| told(LogicalSize::new(some(s.width), some(s.height)))))
    }
    /// A window as large as it could be stays so when it can be larger: one
    /// that ends where its content does grows with it.
    fn kept_whole(&self, now: LogicalSize, new: &Self) -> LogicalSize {
        let Some((old, new)) = self.max.zip(new.max) else { return now };
        let one = |v: f32, old: f32, new: f32| if v > old - 1.0 { v.max(new) } else { v };
        LogicalSize::new(one(now.width, old.width, new.width), one(now.height, old.height, new.height))
    }
    /// The size within the limits; the least one wins.
    fn fit(&self, mut s: LogicalSize, scale: f32) -> LogicalSize {
        if let Some(m) = self.max {
            s = LogicalSize::new(s.width.min(m.width), s.height.min(m.height));
        }
        if let Some(m) = self.min {
            let up = |v: f32, m: f32| if (v * scale).round() < m * scale { round_up(m, scale) } else { v };
            s = LogicalSize::new(up(s.width, m.width), up(s.height, m.height));
        }
        s
    }
}

/// A size, within what the design says of a window.
pub(crate) fn fit(w: &Window, s: LogicalSize) -> LogicalSize {
    Known::new(w).fit(s, w.scale())
}

struct Native {
    // In this order: what is painted goes before the window does.
    output: Output,
    window: Rc<native::Window>,
}

/// Where the frames of a window go.
enum Output {
    Memory(native::Memory),
    Card(Painting),
}

impl Output {
    fn card(window: &native::Window, who: Who) -> Result<Self, CardError> {
        let (desktop, place) = window.place();
        Painting::new(who, desktop, place, window.pixels().map(|v| v as i32)).map(Self::Card)
    }
}

/// What stopped a frame.
enum Trouble {
    Memory(String),
    Card(CardError),
}
impl From<CardError> for Trouble {
    fn from(e: CardError) -> Self {
        Self::Card(e)
    }
}

type Listener = Box<dyn FnMut(&Window, &Told) -> AfterApp>;

/// The place of a window on the desktop.
struct Place {
    me: Weak<Place>,
    host: Weak<Host>,
    window: Weak<Window>,
    /// As the app wants it, before anything else.
    first: Attributes,
    native: RefCell<Option<Native>>,
    shown: Cell<bool>,
    /// To an edge of the screen.
    stuck: Cell<Option<Stuck>>,
    /// Whether the desktop puts its bar around it, if it is not as in the
    /// others.
    framed: Cell<Option<bool>>,
    /// What the design would like of one that is stuck to an edge.
    wish: Cell<Option<LogicalSize>>,
    /// The desktop has no place for it until then, perhaps.
    not_before: Cell<Option<Instant>>,
    known: RefCell<Known>,
    /// The size the app asked for, for when it is on the desktop.
    asked: Cell<Option<LogicalSize>>,
    /// The size the desktop was asked for and has not answered yet.
    waiting: Cell<Option<LogicalSize>>,
    maximized: Cell<bool>,
    minimized: Cell<bool>,
    cursor: Cell<u32>,
    listener: RefCell<Option<Listener>>,
    access: RefCell<Option<access::Access>>,
    /// Where the mouse is, in units, and whether a button is down.
    at: Cell<[f32; 2]>,
    pressed: Cell<bool>,
    /// The fingers on it, first the one that counts.
    fingers: RefCell<Vec<(u64, i32)>>,

    /// It has to be painted, even if nothing in it changed.
    wanted: Cell<bool>,
    /// The desktop will say when.
    on_its_way: Cell<bool>,
    /// When it was painted the last time, and whether the desktop will say
    /// when it is ready for another one.
    last: Cell<Option<Instant>>,
    paced: Cell<bool>,
    interval: Cell<Option<Duration>>,
    /// What was painted in the last frames, the newest first.
    painted: RefCell<Vec<Region>>,
}

/// So many frames back a buffer can come from and still be of use.
const FRAMES: usize = 4;

impl Place {
    fn new(host: &Rc<Host>, w: &Rc<Window>) -> Rc<dyn Screen> {
        let mut first = Attributes::default();
        host.hook.iter().for_each(|h| h(&mut first));
        let p = Rc::new_cyclic(|me: &Weak<Self>| Self {
            me: me.clone(),
            host: Rc::downgrade(host),
            window: Rc::downgrade(w),
            first,
            native: RefCell::default(),
            shown: Cell::default(),
            stuck: Cell::default(),
            framed: Cell::default(),
            wish: Cell::default(),
            not_before: Cell::default(),
            known: RefCell::default(),
            asked: Cell::default(),
            waiting: Cell::default(),
            maximized: Cell::default(),
            minimized: Cell::default(),
            cursor: Cell::default(),
            listener: RefCell::default(),
            access: RefCell::default(),
            at: Cell::default(),
            pressed: Cell::default(),
            fingers: RefCell::default(),
            wanted: Cell::default(),
            on_its_way: Cell::default(),
            last: Cell::default(),
            paced: Cell::default(),
            interval: Cell::default(),
            painted: RefCell::default(),
        });
        let mut all = host.places.borrow_mut();
        all.retain(|p| p.strong_count() > 0);
        all.push(Rc::downgrade(&p));
        p
    }

    fn native(&self) -> Option<Rc<native::Window>> {
        self.native.borrow().as_ref().map(|n| n.window.clone())
    }
    fn wanted_cursor(&self) -> Option<usize> {
        Some(self.cursor.get() as usize).filter(|c| *c != 1)
    }
    fn is_wayland(&self) -> bool {
        self.host.upgrade().is_some_and(|h| h.wayland)
    }

    /// The size the design would like.
    fn wants(w: &Window) -> Option<LogicalSize> {
        let t = w.tree.borrow().clone()?;
        graph::untracked(|| {
            let scale = w.scale();
            let width = round_up(t.room(false).size(), scale);
            // The height may depend on the width.
            t.set(0, win::WIDTH, crate::value::Value::Num(width as f64));
            let height = round_up(t.room(true).size(), scale);
            (width > 0.0 && height > 0.0).then(|| LogicalSize::new(width, height))
        })
    }

    /// The same for one that is shown, with the width it has.
    fn wish(w: &Window) -> Option<LogicalSize> {
        let t = w.tree.borrow().clone()?;
        let [width, height] = graph::untracked(|| [false, true].map(|v| round_up(t.room(v).size(), w.scale())));
        (width > 0.0 && height > 0.0).then(|| LogicalSize::new(width, height))
    }

    /// The one the design gives it, for the bars of the desktop.
    fn icon(w: &Window) -> Option<native::Icon> {
        let t = w.tree.borrow().clone()?;
        let source = graph::untracked(|| t.prop(0, win::ICON).map(|n| graph::read(n, |v| v.image())))?;
        let side = (64.0 * w.scale()).round() as u32;
        let (mut pixels, multiplied) = source.pixels([side; 2], 0.0)?;
        if multiplied {
            for p in pixels.pixels_mut() {
                let own = |c: u8| (c as u32 * 255 + p.a as u32 / 2).checked_div(p.a as u32).unwrap_or(0).min(255) as u8;
                (p.r, p.g, p.b) = (own(p.r), own(p.g), own(p.b));
            }
        }
        Some(native::Icon { rgba: pixels.as_bytes().to_vec(), width: pixels.width(), height: pixels.height() })
    }

    fn create(&self, d: &Desktop) -> Result<(), ScreenError> {
        let Some(w) = self.window.upgrade() else { return Ok(()) };
        let known = Known::new(&w);
        let mut a = self.first.clone();
        (a.title, a.on_top, a.resizable) = (known.title.to_string(), known.on_top, known.resizable());
        a.maximized = self.maximized.get();
        a.stuck = self.stuck.get();
        a.frame = self.framed.get().unwrap_or(a.frame);
        [a.least, a.most] = known.limits();
        let size = self.asked.get().map(|s| known.fit(s, w.scale())).or_else(|| Self::wants(&w));
        a.size = size.map(told);
        a.token = first_token();
        let error = |e: String| ScreenError(format!("a window cannot be shown: {e}"));
        let window = Rc::new(d.window(a).map_err(error)?);
        #[cfg(target_os = "linux")]
        let access = access::Access::new();
        #[cfg(windows)]
        let access = access::Access::new(&window);
        *self.access.borrow_mut() = Some(access);
        let output = self.output(&window).map_err(error)?;
        *self.known.borrow_mut() = known;
        self.waiting.set(None);
        self.wish.set(None);
        self.on_its_way.set(false);
        self.last.set(None);
        self.interval.set(None);
        self.pressed.set(false);
        self.fingers.borrow_mut().clear();
        self.painted.borrow_mut().clear();
        *self.native.borrow_mut() = Some(Native { output, window: window.clone() });
        // On Wayland it is the one of the .desktop file.
        if !self.is_wayland() {
            let icon = Self::icon(&w);
            icon.iter().for_each(|i| window.set_icons(std::slice::from_ref(i)));
        }
        window.set_cursor(self.wanted_cursor());
        w.resize(window.pixels().map(|v| v as i32), scale(window.scale()));
        tree::settle();
        // Where the desktop shows a window as it is, it is painted before.
        if !self.is_wayland() {
            self.draw();
        }
        window.set_visible(true);
        self.wanted.set(true);
        Ok(())
    }

    /// Who paints a window. When nobody said, or the card cannot, it is the
    /// processor.
    fn output(&self, window: &native::Window) -> Result<Output, String> {
        let who = self.host.upgrade().and_then(|h| h.who).unwrap_or_default();
        if who != Who::Memory {
            match Output::card(window, who) {
                Ok(o) => return Ok(o),
                Err(e) => eprintln!("the processor paints instead of the card: {e}"),
            }
        }
        window.memory().map(Output::Memory)
    }

    /// Tells the desktop what changed in the design: the title, the limits.
    fn follow(&self, w: &Window, n: &native::Window) {
        // On an edge it is always as large as the design would like.
        if self.stuck.get().is_some() && self.asked.get().is_none() {
            let wish = Self::wish(w);
            if wish.is_some() && self.wish.replace(wish) != wish {
                wish.iter().for_each(|s| self.ask_size(n, *s));
            }
        }
        let t = Known::new(w);
        let old = self.known.borrow().clone();
        if t == old {
            return;
        }
        if t.title != old.title {
            n.set_title(&t.title);
        }
        if t.on_top != old.on_top {
            n.set_on_top(t.on_top);
        }
        let limits = (t.min, t.max) != (old.min, old.max);
        *self.known.borrow_mut() = t.clone();
        if limits {
            let [least, most] = t.limits();
            n.set_limits(least, most, t.resizable());
            let now = self.waiting.get().unwrap_or_else(|| w.size().to_logical(w.scale()));
            let fits = t.fit(old.kept_whole(now, &t), w.scale());
            if fits != now {
                self.ask_size(n, fits);
            }
        }
    }

    fn ask_size(&self, n: &native::Window, size: LogicalSize) {
        match n.ask_size(told(size)) {
            Some([w, h]) => self.resized(w, h),
            None => self.waiting.set(Some(size)),
        }
    }

    fn resized(&self, width: u32, height: u32) {
        let Some(w) = self.window.upgrade().filter(|_| width > 0 && height > 0) else { return };
        self.waiting.set(None);
        w.resize([width as i32, height as i32], w.scale());
        self.wanted.set(true);
    }

    /// The window of the desktop goes; while it is shown, another one comes.
    fn leave(&self) {
        drop(self.access.borrow_mut().take());
        let old = self.native.borrow_mut().take();
        drop(old);
    }
    fn stick(&self, how: Option<Stuck>) {
        let old = self.stuck.replace(how);
        match (self.native(), how) {
            (Some(n), Some(s)) if old.is_some() => n.set_stuck(s),
            // It is a window of another kind.
            (Some(_), _) if old != how => self.leave(),
            _ => {}
        }
    }

    fn read_state(&self) {
        let Some(n) = self.native() else { return };
        if let Some(m) = n.is_minimized() {
            self.minimized.set(m);
        }
        if !self.minimized.get() {
            self.maximized.set(n.is_maximized());
        }
    }

    // ------------------------------------------------------------- the frames
    /// Asks for a frame if one is needed. When it has to be asked again.
    fn next_frame(&self) -> Option<Instant> {
        if let Some(t) = self.not_before.get() {
            return Some(t);
        }
        let (w, n) = (self.window.upgrade()?, self.native()?);
        if !self.shown.get() {
            return None;
        }
        self.follow(&w, &n);
        let moving = graph::is_moving() && n.is_minimized() != Some(true);
        if self.on_its_way.get() || !(self.wanted.get() || moving || w.wants_paint()) {
            return None;
        }
        let now = Instant::now();
        let at = match self.last.get() {
            Some(t) if !self.paced.get() => t + self.interval(&n),
            _ => now,
        };
        if at > now {
            return Some(at);
        }
        self.on_its_way.set(true);
        n.ask_paint();
        None
    }

    /// The time between two frames of the screen it is on.
    fn interval(&self, n: &native::Window) -> Duration {
        self.interval.get().unwrap_or_else(|| {
            let rate = n.refresh().filter(|r| *r > 0);
            let i = Duration::from_micros(1_000_000_000 / rate.unwrap_or(60_000) as u64);
            self.interval.set(Some(i));
            i
        })
    }

    fn draw(&self) {
        self.on_its_way.set(false);
        self.wanted.set(false);
        let Some(w) = self.window.upgrade().filter(|_| self.shown.get()) else { return };
        let start = Instant::now();
        let [width, height] = w.pixels();
        if width < 1 || height < 1 {
            return;
        }
        let region = w.prepare();
        self.last.set(Some(start));
        self.paced.set(false);
        if region.is_empty() {
            return;
        }
        match self.present(&w, region, [width, height], start) {
            Ok(()) => return,
            Err(Trouble::Memory(e)) => eprintln!("a frame could not be shown: {e}"),
            Err(Trouble::Card(e)) => {
                eprintln!("from now on the processor paints, not the card: {e}");
                if let Some(n) = &mut *self.native.borrow_mut() {
                    n.window.not_shown();
                    match n.window.memory() {
                        // The one of the card goes after this one is there.
                        Ok(m) => n.output = Output::Memory(m),
                        Err(e) => eprintln!("nor in memory: {e}"),
                    }
                }
                self.painted.borrow_mut().clear();
            }
        }
        w.repaint();
        self.wanted.set(true);
    }

    fn present(
        &self,
        w: &Rc<Window>,
        mut region: Region,
        [width, height]: [i32; 2],
        start: Instant,
    ) -> Result<(), Trouble> {
        let mut native = self.native.borrow_mut();
        let Some(n) = &mut *native else { return Ok(()) };
        let all = Rect::new(0, 0, width, height);
        let whole = || {
            let mut r = Region::default();
            r.add(all);
            r
        };
        let before;
        let spent;
        let mut age;
        let paint;
        match &mut n.output {
            Output::Memory(memory) => {
                let pixels;
                (pixels, age) = memory.frame([width as u32, height as u32]).map_err(Trouble::Memory)?;
                if frames::always_whole() {
                    (age, region) = (0, whole());
                }
                // The buffer is as the window was `age` frames ago.
                let mut painted = self.painted.borrow_mut();
                paint = if age == 0 || age > painted.len() + 1 {
                    whole()
                } else {
                    let mut r = region.clone();
                    painted.iter().take(age - 1).for_each(|p| r.add_all(p));
                    r.within(&all)
                };
                before = start.elapsed();
                w.paint(pixels, width as usize, &paint);
                spent = start.elapsed();
                frames::dump(&self.known.borrow().title, w.scale(), age, all, || pixels.to_vec(), &region);
                n.window.before_showing();
                memory.show(&region).map_err(Trouble::Memory)?;
                painted.insert(0, region);
                painted.truncate(FRAMES);
            }
            Output::Card(card) => {
                // It keeps what was painted: only what changed since then.
                age = 1;
                if card.resize([all.x1, all.y1])? || frames::always_whole() {
                    (age, region) = (0, whole());
                }
                before = start.elapsed();
                card.paint(w, &region)?;
                spent = start.elapsed();
                if frames::dumping() {
                    let pixels = card.read()?;
                    frames::dump(&self.known.borrow().title, w.scale(), age, all, || pixels, &region);
                }
                n.window.before_showing();
                card.show(&region)?;
                paint = region;
            }
        }
        if let Some(a) = &mut *self.access.borrow_mut() {
            a.painted();
        }
        frames::count(start.elapsed(), [before, spent - before], age, &paint);
        self.paced.set(self.is_wayland());
        Ok(())
    }

    // ------------------------------------------------------------- the events
    fn event(&self, e: &Told) {
        let (Some(w), Some(host)) = (self.window.upgrade(), self.host.upgrade()) else { return };
        // It may be told something new while it listens.
        let listener = self.listener.borrow_mut().take();
        if let Some(mut f) = listener {
            let answer = f(&w, e);
            self.listener.borrow_mut().get_or_insert(f);
            if answer == AfterApp::Stop {
                return;
            }
        }
        let Some(native) = self.native() else { return };
        if let Some(a) = &mut *self.access.borrow_mut() {
            a.window_event(&native, e);
        }
        if !matches!(e, Told::MouseMoved(_)) {
            host.tell_move();
        }
        let unit = |at: [f64; 2]| at.map(|v| (v / w.scale() as f64) as f32);
        match e {
            Told::Paint => {
                #[cfg(windows)]
                if native.was_uncovered() {
                    w.repaint();
                }
                self.draw();
            }
            Told::Resized([width, height]) => {
                self.interval.set(None);
                self.resized(*width, *height);
                self.read_state();
            }
            Told::Moved => self.interval.set(None),
            Told::Scaled(s) => {
                self.interval.set(None);
                w.resize(w.pixels(), scale(*s));
                self.wanted.set(true);
            }
            Told::Uncovered => {
                w.repaint();
                self.wanted.set(true);
                self.read_state();
            }
            Told::Close => w.close_requested(),
            Told::Focused(on) => {
                w.set_active(*on);
                #[cfg(windows)]
                windows::read_settings();
            }
            Told::Key { text, plain, down, repeat } => {
                w.key(text, plain, *down, *repeat);
            }
            Told::Modifiers(m) => input::release_all_but(*m),
            Told::Compose(text, selected) => w.compose(text, *selected),
            Told::Commit(text) => w.commit(text),
            Told::MouseMoved(at) => {
                let at = unit(*at);
                self.at.set(at);
                host.keep_move(&self.me, at);
            }
            // A drag goes on outside.
            Told::MouseLeft => {
                if !self.pressed.get() {
                    w.mouse(Event::new(Kind::Leave, [0.0; 2]));
                }
            }
            Told::MouseTaken => self.let_go(&w),
            Told::Wheel(turned) => {
                let (by, turn) = match *turned {
                    Wheel::Notches(n) => (n.map(|v| v * 60.0), Turn::Notch),
                    Wheel::Begin(by) => (unit(by), Turn::Begin),
                    Wheel::Follow(by) => (unit(by), Turn::Follow),
                    Wheel::End => ([0.0; 2], Turn::End),
                };
                w.mouse(Event::wheel(self.at.get(), by, turn));
            }
            Told::Mouse { down, button } => {
                self.pressed.set(*down);
                let kind = if *down { Kind::Press } else { Kind::Release };
                w.mouse(Event::button(kind, self.at.get(), *button));
            }
            Told::Touch { finger, what, at } => self.touch(&w, *finger, *what, unit(*at)),
            Told::Gone => {
                // There may be another screen for it, now or in a while.
                self.let_go(&w);
                self.leave();
                self.not_before.set(Some(Instant::now() + Duration::from_millis(500)));
            }
            // Only for the app.
            Told::FilesOver(_) | Told::FilesAt(_) | Told::FilesLeft | Told::FilesDropped(_) | Told::FilesTaken(_) => {}
        }
    }

    /// Whoever had the mouse, or the finger, is told that it was let go of
    /// outside, so that it does nothing.
    fn let_go(&self, w: &Rc<Window>) {
        self.pressed.set(false);
        let finger = self.fingers.take().into_iter().map(|f| f.1).find(|n| *n > 0);
        let out = [-1.0; 2];
        w.mouse(Event { finger: finger.unwrap_or_default(), ..Event::button(Kind::Release, out, pointer::LEFT) });
        w.mouse(Event::new(Kind::Leave, [0.0; 2]));
    }

    /// The first finger is the mouse. A second one lets go of what the first
    /// had, until there is none.
    fn touch(&self, w: &Rc<Window>, id: u64, what: Finger, at: [f32; 2]) {
        let tell = |kind, finger| {
            w.mouse(Event { finger, ..Event::button(kind, at, pointer::LEFT) });
        };
        let mut f = self.fingers.borrow_mut();
        let i = f.iter().position(|x| x.0 == id);
        match (what, i) {
            (Finger::Down, None) => {
                let number = (1..).find(|n| f.iter().all(|x| x.1.abs() != *n)).unwrap_or(1);
                // Not the only one: none counts from here on.
                let others = f.iter().map(|x| x.1).find(|n| *n > 0);
                f.iter_mut().for_each(|x| x.1 = -x.1.abs());
                let only = f.is_empty();
                f.push((id, if only { number } else { -number }));
                drop(f);
                if only {
                    tell(Kind::Press, number);
                } else if let Some(n) = others {
                    tell(Kind::Release, n);
                }
            }
            (Finger::Moved, Some(i)) if f[i].1 > 0 => {
                let n = f[i].1;
                drop(f);
                w.mouse(Event { finger: n, ..Event::new(Kind::Move, at) });
            }
            (Finger::Up | Finger::Lost, Some(i)) => {
                let n = f.remove(i).1;
                drop(f);
                if n > 0 {
                    if what == Finger::Up {
                        tell(Kind::Release, n);
                    }
                    w.mouse(Event::new(Kind::Leave, [0.0; 2]));
                }
            }
            _ => {}
        }
    }
}

impl Screen for Place {
    fn show(&self) -> Result<(), ScreenError> {
        self.shown.set(true);
        if let Some(n) = self.native() {
            n.set_visible(true);
            self.wanted.set(true);
        }
        Ok(())
    }

    fn hide(&self) {
        if !self.shown.replace(false) {
            return;
        }
        // Where a window cannot be hidden it goes, and another one comes.
        if self.is_wayland() {
            // As it is now, if it is not the screen that says it.
            if let Some(w) = self.window.upgrade().filter(|_| self.stuck.get().is_none()) {
                if self.asked.get().is_some() && self.native().is_some() {
                    self.asked.set(Some(w.size().to_logical(w.scale())));
                }
            }
            self.leave();
        } else if let Some(n) = self.native() {
            n.set_visible(false);
        }
    }

    fn resize(&self, size: WindowSize) {
        let Some(w) = self.window.upgrade() else { return };
        let scale = w.scale();
        let size = match size {
            WindowSize::Logical(s) => s,
            WindowSize::Physical(s) => s.to_logical(scale),
        };
        self.asked.set(Some(size));
        match self.native() {
            Some(n) => self.ask_size(&n, size),
            None => {
                let PhysicalSize { width, height } = size.to_physical(scale);
                self.resized(width, height);
            }
        }
    }

    fn set_maximized(&self, on: bool) {
        self.maximized.set(on);
        if let Some(n) = self.native() {
            n.set_maximized(on);
        }
    }
    fn is_maximized(&self) -> bool {
        self.maximized.get()
    }
    fn set_minimized(&self, on: bool) {
        self.minimized.set(on);
        if let Some(n) = self.native() {
            n.set_minimized(on);
        }
    }
    fn is_minimized(&self) -> bool {
        self.native().map_or(self.minimized.get(), |n| n.is_minimized() == Some(true))
    }
    fn redraw(&self) {
        self.wanted.set(true);
    }

    fn set_cursor(&self, cursor: u32) {
        let cursor = if cursor < CURSORS { cursor } else { 0 };
        if self.cursor.replace(cursor) != cursor {
            if let Some(n) = self.native() {
                n.set_cursor(self.wanted_cursor());
            }
        }
    }

    fn set_writing(&self, at: Option<[f32; 4]>) {
        if let (Some(n), Some(w)) = (self.native(), self.window.upgrade()) {
            n.set_writing(at.map(|a| a.map(|v| (v * w.scale()) as f64)));
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// So many shapes the mouse has. The second one is none.
const CURSORS: u32 = 29;

/// What the desktop gives to the window that is made now, so that it may come
/// to the front: to that one only.
fn first_token() -> Option<String> {
    let told = ACTIVATION.with(|a| a.borrow_mut().take());
    // Whoever started the program left it there, for the first window.
    let first = |n| std::env::var(n).ok().filter(|t| !t.is_empty());
    static STARTED: OnceLock<()> = OnceLock::new();
    let mine = || first("XDG_ACTIVATION_TOKEN").or_else(|| first("DESKTOP_STARTUP_ID"));
    told.or_else(|| STARTED.set(()).ok().and_then(|()| mine()))
}

// ------------------------------------------------------ what the app reaches
/// Whether an event goes on to the window after the app saw it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AfterApp {
    GoOn,
    Stop,
}

pub trait DesktopWindow {
    /// With the window of the desktop, while there is one.
    fn with_desktop_window<T>(&self, f: impl FnOnce(&native::Window) -> T) -> Option<T>;
    /// Who paints it, and the card if it is one.
    fn painter(&self) -> Option<(Who, String)>;
    /// Hears everything that happens to it, before it does.
    fn on_desktop_event(&self, f: impl FnMut(&Window, &Told) -> AfterApp + 'static);
    /// To an edge of the screen from now on, or no more. It may change while
    /// it is seen.
    fn stick(&self, how: Option<Stuck>);
    /// Whether the desktop puts its bar around this one, the next time it is
    /// shown.
    fn set_framed(&self, on: bool);
}

impl DesktopWindow for Window {
    fn with_desktop_window<T>(&self, f: impl FnOnce(&native::Window) -> T) -> Option<T> {
        let n = self.screen().as_any().downcast_ref::<Place>()?.native()?;
        Some(f(&n))
    }
    fn painter(&self) -> Option<(Who, String)> {
        let place = self.screen().as_any().downcast_ref::<Place>()?;
        let native = place.native.borrow();
        Some(match &native.as_ref()?.output {
            Output::Memory(_) => (Who::Memory, String::new()),
            Output::Card(c) => (c.kind(), c.name()),
        })
    }
    fn on_desktop_event(&self, f: impl FnMut(&Window, &Told) -> AfterApp + 'static) {
        if let Some(p) = self.screen().as_any().downcast_ref::<Place>() {
            *p.listener.borrow_mut() = Some(Box::new(f));
        }
    }
    fn stick(&self, how: Option<Stuck>) {
        if let Some(p) = self.screen().as_any().downcast_ref::<Place>() {
            p.stick(how);
        }
    }
    fn set_framed(&self, on: bool) {
        if let Some(p) = self.screen().as_any().downcast_ref::<Place>() {
            p.framed.set(Some(on));
        }
    }
}
