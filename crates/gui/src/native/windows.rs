//! The loop and the windows on Windows. The system runs loops of its own (a
//! window is moved, a menu is open, files are dragged): the turns go on from
//! inside them.

mod clipboard;
mod files;
mod hear;
mod ime;
mod keys;
mod memory;
mod stuck;
mod sys;

pub use memory::Memory;
pub use sys::{Long, Word};

use super::{Attributes, Edge, Event, Events, Handler, Icon, Id, Size, Stuck, Wait};
use crate::field::Clipboard;
use crate::gpu;
use axiokyn_base::win::com::{Com, Object, Ole};
use axiokyn_base::win::{P, error, program, wide};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::mem::zeroed;
use std::path::PathBuf;
use std::ptr::{NonNull, null, null_mut};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sys::*;

/// Where a window starts on the screen.
pub fn corner(w: P) -> Option<[i32; 2]> {
    let mut p = Point::default();
    // SAFETY: it writes one there.
    (unsafe { ClientToScreen(w, &mut p) } != 0).then_some([p.x, p.y])
}
/// It has the keyboard.
pub fn is_active(w: P) -> bool {
    // SAFETY: only a handle.
    unsafe { GetForegroundWindow() == w }
}

/// Someone sent something from another thread.
const CALL: u32 = 0x8000;
const TIMER: u32 = 0x113;

thread_local! {
    /// The turn of the loop that runs in this thread.
    static TURN: Cell<Option<NonNull<dyn Fn()>>> = const { Cell::new(None) };
}

/// One more turn, from inside a loop of the system. Nothing is done if it
/// was a turn that brought here.
pub fn turn() {
    if let Some(f) = TURN.get() {
        // SAFETY: it is there while the loop runs, which is waiting for this.
        unsafe { f.as_ref()() }
    }
}

/// SAFETY: the system calls it. Its messages are only given to it by the
/// loops of the system: ours keeps them.
unsafe extern "system" fn called(w: P, what: u32, word: Word, long: Long) -> Long {
    if matches!(what, CALL | TIMER) {
        turn();
        return 0;
    }
    // SAFETY: as it came.
    unsafe { DefWindowProcW(w, what, word, long) }
}

struct Sent<T> {
    all: Mutex<VecDeque<T>>,
    /// The loop knows already.
    told: AtomicBool,
    /// Where it is called.
    window: usize,
}

/// Runs things in the thread of the loop, from any other.
pub struct Caller<T>(Arc<Sent<T>>);

impl<T> Clone for Caller<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Caller<T> {
    /// False if there is nobody left to do it.
    pub fn send(&self, t: T) -> bool {
        let Ok(mut all) = self.0.all.lock() else { return false };
        all.push_back(t);
        drop(all);
        if self.0.told.swap(true, Ordering::SeqCst) {
            return true;
        }
        // SAFETY: only numbers.
        unsafe { PostMessageW(self.0.window as P, CALL, 0, 0) != 0 }
    }
    fn take(&self) -> VecDeque<T> {
        self.0.told.store(false, Ordering::SeqCst);
        self.0.all.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default()
    }
}

type Job = Box<dyn FnOnce()>;

/// What there is in the thread of the windows.
pub struct Shared {
    events: Events,
    windows: RefCell<Vec<Weak<State>>>,
    /// Where it is called from other threads.
    call: P,
    /// How many loops of the system this is inside of.
    inside: Cell<u32>,
    wait: Cell<Wait>,
    /// What runs a loop of the system, for when no turn is running.
    jobs: RefCell<Vec<Job>>,
    _ole: Ole,
}

impl Shared {
    fn windows(&self) -> Vec<Rc<State>> {
        self.windows.borrow().iter().filter_map(Weak::upgrade).collect()
    }
    fn is_over(&self) -> bool {
        self.wait.get() == Wait::Stop
    }
    fn has_to_paint(&self) -> bool {
        self.windows().iter().any(|w| w.paint.get())
    }

    fn turn<T>(&self, h: &mut impl Handler<T>, sent: &Caller<T>, d: &Desktop) {
        h.begin();
        while let Some((window, e)) = self.events.next() {
            h.event(window, e);
        }
        // The ones that are sent meanwhile wait for the next turn.
        sent.take().into_iter().for_each(|t| h.task(t));
        if self.events.is_empty() {
            self.windows().into_iter().filter(|w| w.paint.take()).for_each(|w| h.event(w.id, Event::Paint));
        }
        self.wait.set(match h.end(d) {
            Wait::Stop => Wait::Stop,
            _ if !self.events.is_empty() || self.has_to_paint() => Wait::Until(Instant::now()),
            w => w,
        });
    }

    /// The loop of the system that this is inside of has to bring here again.
    fn come_back(&self) {
        // SAFETY: the window is ours.
        unsafe {
            match self.wait.get() {
                Wait::Forever => _ = KillTimer(self.call, 1),
                Wait::Until(at) => {
                    let time = at.saturating_duration_since(Instant::now()).as_millis();
                    SetTimer(self.call, 1, time.min(u32::MAX as u128 / 4) as u32, null_mut());
                }
                Wait::Stop => {
                    self.windows().iter().for_each(|w| w.post(hear::CANCEL, 0, 0));
                }
            }
        }
    }
    fn system_loop(&self, begins: bool) {
        let n = if begins { self.inside.get() + 1 } else { self.inside.get().saturating_sub(1) };
        self.inside.set(n);
        if n > 0 {
            self.come_back();
        } else {
            // SAFETY: the window is ours.
            unsafe { KillTimer(self.call, 1) };
        }
    }

    /// Until something happens, or it is time.
    fn sleep(&self, timer: Option<&Timer>) {
        const FOREVER: u32 = u32::MAX;
        const ANYTHING: u32 = 0x4ff;
        const ALSO_WHAT_WAS_SEEN: u32 = 4;
        let time = match self.wait.get() {
            Wait::Stop => return,
            Wait::Forever => None,
            Wait::Until(at) => match at.saturating_duration_since(Instant::now()) {
                Duration::ZERO => return,
                t => Some(t),
            },
        };
        let timer = timer.filter(|t| time.is_some_and(|time| t.set(time))).map(Timer::handle);
        let ms = match (time, timer) {
            (Some(t), None) => t.as_millis().clamp(1, FOREVER as u128 - 1) as u32,
            _ => FOREVER,
        };
        let (count, all) = timer.as_ref().map_or((0, null()), |t| (1, std::ptr::from_ref(t)));
        // SAFETY: as many handles as it says.
        unsafe { MsgWaitForMultipleObjectsEx(count, all, ms, ANYTHING, ALSO_WHAT_WAS_SEEN) };
    }

    /// Everything the system has to say.
    fn listen(&self) {
        const TAKE: u32 = 1;
        // SAFETY: it writes one there.
        unsafe {
            let mut m: Message = zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, TAKE) != 0 {
                if m.window != self.call || !matches!(m.what, CALL | TIMER) {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: it is ours, of this thread.
        unsafe { DestroyWindow(self.call) };
    }
}

pub struct Loop<T: 'static> {
    shared: Rc<Shared>,
    caller: Caller<T>,
    timer: Option<Timer>,
}

const CLASS: &str = "Axiokyn window";
const CALL_CLASS: &str = "Axiokyn call";

impl<T: Send + 'static> Loop<T> {
    pub fn new() -> Result<Self, String> {
        const EACH_SCREEN: isize = -4;
        const ONLY_MESSAGES: isize = -3;
        class(CLASS, hear::hear);
        class(CALL_CLASS, called);
        // SAFETY: the names end in zero.
        let call = unsafe {
            SetProcessDpiAwarenessContext(EACH_SCREEN);
            let (name, parent) = (wide(CALL_CLASS), ONLY_MESSAGES as P);
            CreateWindowExW(0, name.as_ptr(), null(), 0, 0, 0, 0, 0, parent, null_mut(), program(), null_mut())
        };
        if call.is_null() {
            return Err(error());
        }
        let shared = Shared {
            events: Events::default(),
            windows: RefCell::default(),
            call,
            inside: Cell::new(0),
            wait: Cell::new(Wait::Forever),
            jobs: RefCell::default(),
            _ole: Ole::new(),
        };
        let sent = Sent { all: Mutex::default(), told: AtomicBool::new(false), window: call as usize };
        Ok(Self { shared: Rc::new(shared), caller: Caller(Arc::new(sent)), timer: Timer::new() })
    }
    pub fn is_wayland(&self) -> bool {
        false
    }
    /// For who makes windows whenever it is asked to, and not only at the end
    /// of a turn.
    pub fn desktop(&self) -> Desktop {
        Desktop(self.shared.clone())
    }
    pub fn caller(&self) -> Caller<T> {
        self.caller.clone()
    }
    pub fn clipboard(&self) -> Option<Rc<dyn Clipboard>> {
        Some(Rc::new(clipboard::System))
    }

    /// Until who hears it says that it is over.
    pub fn run(&mut self, h: &mut impl Handler<T>) -> Result<(), String> {
        /// The one there was before comes back.
        struct Before(Option<NonNull<dyn Fn()>>);
        impl Drop for Before {
            fn drop(&mut self) {
                TURN.set(self.0);
            }
        }
        let (s, d, h) = (&self.shared, Desktop(self.shared.clone()), RefCell::new(h));
        let one = || {
            // (It is busy if a turn did something that the system tells of at
            // once: it waits for the next one.)
            let Ok(mut h) = h.try_borrow_mut() else { return };
            s.turn(&mut **h, &self.caller, &d);
            if s.inside.get() > 0 {
                // What has to be painted does not wait for the timer.
                if s.has_to_paint() {
                    s.turn(&mut **h, &self.caller, &d);
                }
                s.come_back();
            }
        };
        let f: NonNull<dyn Fn() + '_> = NonNull::from(&one);
        // SAFETY: only how long it lives is forgotten; `_before` takes it
        // away before it goes.
        let f = unsafe { std::mem::transmute::<NonNull<dyn Fn() + '_>, NonNull<dyn Fn()>>(f) };
        let _before = Before(TURN.replace(Some(f)));
        s.wait.set(Wait::Forever);
        loop {
            one();
            s.jobs.take().into_iter().for_each(|j| j());
            if s.is_over() {
                return Ok(());
            }
            s.sleep(self.timer.as_ref());
            s.listen();
        }
    }
}

/// Where windows are made.
#[derive(Clone)]
pub struct Desktop(Rc<Shared>);

impl Desktop {
    /// Hidden until it is shown.
    pub fn window(&self, a: Attributes) -> Result<Window, String> {
        const IN_THE_BAR: u32 = 0x40000;
        const ON_TOP: u32 = 8;
        const NOT_IN_THE_BAR: u32 = 0x80;
        const WITHOUT_KEYS: u32 = 0x800_0000;
        const ALONE: u32 = 0x8000_0000;
        /// The system chooses.
        const ANYWHERE: i32 = i32::MIN;
        let state = Rc::new_cyclic(|me| State {
            me: me.clone(),
            id: super::next_id(),
            window: Cell::new(null_mut()),
            shared: Rc::downgrade(&self.0),
            frame: a.frame && a.stuck.is_none(),
            stuck: Cell::new(a.stuck),
            bar: Cell::default(),
            asked: Cell::new(a.size.unwrap_or(Size::Units([800.0, 600.0]))),
            scale: Cell::new(1.0),
            told_size: Cell::default(),
            limits: Cell::new([a.least, a.most]),
            maximize: Cell::new(a.maximized),
            before: Cell::default(),
            cursor: Cell::new(null_mut()),
            mouse_in: Cell::default(),
            mouse_at: Cell::default(),
            buttons: Cell::default(),
            keys: keys::Held::default(),
            writing: Cell::default(),
            composing: Cell::default(),
            paint: Cell::default(),
            uncovered: Cell::default(),
            icons: Cell::new([null_mut(); 2]),
            object: RefCell::default(),
        });
        let more = match a.stuck {
            None if a.on_top => IN_THE_BAR | ON_TOP,
            None => IN_THE_BAR,
            Some(s) => NOT_IN_THE_BAR | ON_TOP | if s.keys { 0 } else { WITHOUT_KEYS },
        };
        let (name, title) = (wide(CLASS), wide(&a.title));
        // SAFETY: the names end in zero; what goes with it lives until the
        // window goes, which it does with it.
        let w = unsafe {
            CreateWindowExW(
                more,
                name.as_ptr(),
                title.as_ptr(),
                if a.stuck.is_some() { ALONE } else { style(a.resizable) },
                ANYWHERE,
                ANYWHERE,
                ANYWHERE,
                ANYWHERE,
                null_mut(),
                null_mut(),
                program(),
                Rc::as_ptr(&state).cast_mut().cast(),
            )
        };
        if w.is_null() {
            return Err(error());
        }
        self.0.windows.borrow_mut().retain(|w| w.strong_count() > 0);
        self.0.windows.borrow_mut().push(Rc::downgrade(&state));
        state.begin(&a);
        Ok(Window(state))
    }
}

const TITLE: u32 = 0xc0_0000;
const SIDES: u32 = 0x4_0000;
const MAXIMIZES: u32 = 0x1_0000;

/// Also the ones without a frame have it, so that the system gives them
/// their shadow and moves them as any other.
fn style(resizable: bool) -> u32 {
    const MENU: u32 = 0x8_0000;
    const MINIMIZES: u32 = 0x2_0000;
    const CLIPS: u32 = 0x400_0000;
    TITLE | MENU | MINIMIZES | CLIPS | if resizable { SIDES | MAXIMIZES } else { 0 }
}

// ----------------------------------------------------------------- a window
type ObjectAsked = Box<dyn Fn(Word, Long) -> Option<Long>>;

/// What is known of a window.
pub struct State {
    me: Weak<State>,
    id: Id,
    window: Cell<P>,
    shared: Weak<Shared>,
    /// The system puts one around it.
    frame: bool,
    /// To an edge of the screen; whether the system keeps it a place there,
    /// and as large as it was asked to be.
    stuck: Cell<Option<Stuck>>,
    bar: Cell<bool>,
    asked: Cell<Size>,
    scale: Cell<f64>,
    told_size: Cell<[u32; 2]>,
    limits: Cell<[Option<Size>; 2]>,
    /// When it is shown.
    maximize: Cell<bool>,
    /// How it was, and where, before it took all the screen.
    before: Cell<Option<(u32, Rect)>>,
    cursor: Cell<P>,
    mouse_in: Cell<bool>,
    mouse_at: Cell<Option<[i32; 2]>>,
    buttons: Cell<u32>,
    keys: keys::Held,
    writing: Cell<Option<[f64; 4]>>,
    composing: Cell<bool>,
    /// It has to be painted.
    paint: Cell<bool>,
    uncovered: Cell<bool>,
    icons: Cell<[P; 2]>,
    /// Who answers the screen readers.
    object: RefCell<Option<ObjectAsked>>,
}

const WHERE_IT_IS: u32 = 2;
const AS_LARGE: u32 = 1;
const NOT_ABOVE: u32 = 4;
const NOT_ACTIVE: u32 = 0x10;
const FRAME_CHANGED: u32 = 0x20;

impl State {
    fn window(&self) -> P {
        self.window.get()
    }
    fn tell(&self, e: Event) {
        self.shared.upgrade().iter().for_each(|s| s.events.push(self.id, e.clone()));
    }
    fn post(&self, what: u32, word: Word, long: Long) {
        // SAFETY: the window is alive.
        unsafe { PostMessageW(self.window(), what, word, long) };
    }
    fn system_loop(&self, begins: bool) {
        self.shared.upgrade().iter().for_each(|s| s.system_loop(begins));
    }
    /// What was told now does not wait until a loop of the system ends.
    fn go_on(&self) {
        if self.shared.upgrade().is_some_and(|s| s.inside.get() > 0) {
            turn();
        }
    }
    fn style(&self) -> [u32; 2] {
        // SAFETY: the window is alive.
        unsafe { [GetWindowLongPtrW(self.window(), -16) as u32, GetWindowLongPtrW(self.window(), -20) as u32] }
    }

    fn begin(self: &Rc<Self>, a: &Attributes) {
        let w = self.window();
        // SAFETY: the window is alive, and what is passed is read at once.
        unsafe {
            self.scale.set(f64::from(GetDpiForWindow(w).max(1)) / 96.0);
            if !self.frame {
                const CORNERS: u32 = 33;
                let round = if a.stuck.is_some() { 1u32 } else { 2 };
                // (Windows 10 does not know it.)
                DwmSetWindowAttribute(w, CORNERS, &round, 4);
            }
            if a.transparent {
                // An area that is nowhere: only what is painted counts.
                let region = CreateRectRgn(0, 0, -1, -1);
                DwmEnableBlurBehindWindow(w, &Blur { flags: 1 | 2, on: 1, region, on_maximized: 0 });
                DeleteObject(region);
            }
            RegisterTouchWindow(w, 0);
            let target = files::Target { window: self.me.clone(), good: Cell::default() };
            let target: Com = Object::new(target);
            RegisterDragDrop(w, target.raw());
        }
        self.ime_allow(false);
        self.set_icons(&a.icons);
        let size = a.size.unwrap_or(Size::Units([800.0, 600.0])).pixels(self.scale.get());
        let outer = self.outer(self.fit(size));
        self.put(None, outer);
        self.stick(true);
        // The place was chosen for another size.
        let mut r = Rect::default();
        // SAFETY: it writes one there.
        unsafe { GetWindowRect(w, &mut r) };
        if let Some((_, m)) = monitor(w).filter(|_| a.stuck.is_none()) {
            let least = [m.work.left, m.work.top];
            let most = [m.work.right - outer[0], m.work.bottom - outer[1]];
            let [now, to] = [[r.left, r.top], std::array::from_fn(|i| [r.left, r.top][i].min(most[i]).max(least[i]))];
            if now != to {
                self.put(Some(to), outer);
            }
        }
        // Whoever made it asks for it.
        self.told_size.set(self.pixels());
        self.shared.upgrade().iter().for_each(|s| s.events.drop_of(self.id));
    }

    fn pixels(&self) -> [u32; 2] {
        let mut r = Rect::default();
        // SAFETY: it writes one there.
        unsafe { GetClientRect(self.window(), &mut r) };
        r.size().map(|v| v.max(0) as u32)
    }
    fn is_maximized(&self) -> bool {
        // SAFETY: the window is alive.
        self.maximize.get() || unsafe { IsZoomed(self.window()) } != 0
    }
    fn is_minimized(&self) -> bool {
        // SAFETY: the window is alive.
        unsafe { IsIconic(self.window()) != 0 }
    }

    /// With its frame.
    fn outer(&self, size: [u32; 2]) -> [i32; 2] {
        let size = size.map(|v| v.min(i32::MAX as u32 / 2) as i32);
        if !self.frame {
            return size;
        }
        let [style, more] = self.style();
        let mut r = Rect { left: 0, top: 0, right: size[0], bottom: size[1] };
        // SAFETY: it changes that one.
        unsafe { AdjustWindowRectExForDpi(&mut r, style, 0, more, (self.scale.get() * 96.0).round() as u32) };
        r.size()
    }
    fn fit(&self, size: [u32; 2]) -> [u32; 2] {
        let [least, most] = self.limits.get().map(|l| l.map(|l| l.pixels(self.scale.get())));
        std::array::from_fn(|i| {
            let v = most.map_or(size[i], |m| size[i].min(m[i]));
            least.map_or(v, |m| v.max(m[i])).max(1)
        })
    }
    fn put(&self, at: Option<[i32; 2]>, size: [i32; 2]) {
        let [x, y] = at.unwrap_or_default();
        let how = NOT_ABOVE | NOT_ACTIVE | if at.is_none() { WHERE_IT_IS } else { 0 };
        // SAFETY: the window is alive.
        unsafe { SetWindowPos(self.window(), null_mut(), x, y, size[0], size[1], how) };
    }

    fn sized(&self, size: [u32; 2], anyway: bool) {
        if self.told_size.replace(size) != size || anyway {
            self.tell(Event::Resized(size));
        }
    }
    fn set_full(&self, on: bool) {
        const ALONE: u32 = 0x8000_0000;
        let w = self.window();
        let (style, to) = match (on, self.before.get()) {
            (true, None) => {
                let Some((_, m)) = monitor(w).filter(|_| self.stuck.get().is_none()) else { return };
                let (style, mut r) = (self.style()[0], Rect::default());
                // SAFETY: it writes one there.
                unsafe { GetWindowRect(w, &mut r) };
                self.before.set(Some((style, r)));
                (style & !(TITLE | SIDES) | ALONE, m.all)
            }
            (false, Some(before)) => {
                self.before.set(None);
                before
            }
            _ => return,
        };
        let ([x, y], [width, height]) = ([to.left, to.top], to.size());
        // SAFETY: the window is alive.
        unsafe {
            SetWindowLongPtrW(w, -16, style as isize);
            SetWindowPos(w, null_mut(), x, y, width, height, NOT_ABOVE | FRAME_CHANGED);
        }
        self.sized(self.pixels(), true);
    }
    /// The part of a window without frame that is its own: all of it.
    fn inside(&self, r: &mut Rect) {
        if self.stuck.get().is_some() || self.before.get().is_some() {
            return;
        }
        // SAFETY: the window is alive.
        if unsafe { IsZoomed(self.window()) } == 0 {
            // It would have no shadow if it were exactly the same.
            r.top += 1;
            r.bottom += 1;
            return;
        }
        // A maximized one goes further than the screen on every side.
        if let Some((_, m)) = monitor(self.window()) {
            *r = m.work;
            // The bars that hide need an edge to come from.
            let [left, top, right, bottom] = hidden_bars(&m).map(i32::from);
            (r.left, r.top, r.right, r.bottom) = (r.left + left, r.top + top, r.right - right, r.bottom - bottom);
        }
    }
    fn limit(&self, to: &mut MinMax) {
        if self.stuck.get().is_some() || self.before.get().is_some() {
            return;
        }
        let [least, most] = self.limits.get().map(|l| l.map(|l| self.outer(l.pixels(self.scale.get()))));
        for (at, limit) in [(&mut to.least, least), (&mut to.most, most)] {
            if let Some([x, y]) = limit {
                *at = Point { x, y };
            }
        }
    }

    fn set_icons(&self, icons: &[Icon]) {
        const SET: u32 = 0x80;
        let make = |i: Option<&Icon>| i.map_or(null_mut(), |i| icon(&i.rgba, [i.width, i.height]));
        let new = [make(icons.iter().min_by_key(|i| i.width)), make(icons.iter().max_by_key(|i| i.width))];
        if new.iter().any(|i| i.is_null()) {
            return;
        }
        // SAFETY: the window is alive, and it has the new ones before the old
        // ones go.
        unsafe {
            new.iter().enumerate().for_each(|(i, icon)| _ = SendMessageW(self.window(), SET, i, *icon as Long));
            self.icons.replace(new).iter().filter(|i| !i.is_null()).for_each(|i| _ = DestroyIcon(*i));
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        let w = self.window();
        if w.is_null() {
            return;
        }
        if self.bar.get() {
            self.stuck_seen(false);
        }
        hear::forget(w);
        // SAFETY: it is ours, and nobody hears it any more.
        unsafe {
            RevokeDragDrop(w);
            DestroyWindow(w);
            self.icons.get().iter().filter(|i| !i.is_null()).for_each(|i| _ = DestroyIcon(*i));
        }
    }
}

pub struct Window(Rc<State>);

impl Window {
    pub fn id(&self) -> Id {
        self.0.id
    }
    pub fn pixels(&self) -> [u32; 2] {
        self.0.pixels()
    }
    pub fn scale(&self) -> f64 {
        self.0.scale.get()
    }
    /// How many times a second the screen it is on is painted, in thousandths.
    pub fn refresh(&self) -> Option<u32> {
        frequency(&monitor(self.handle())?.1).map(|f| f * 1000)
    }
    /// Where it is on the desktop, if anyone knows.
    pub fn position(&self) -> Option<[i32; 2]> {
        corner(self.handle())
    }
    pub fn is_maximized(&self) -> bool {
        self.0.is_maximized()
    }
    /// Whether it is maximized or on all the screen.
    pub fn held(&self) -> super::Held {
        super::Held { maximized: self.is_maximized(), full: self.0.before.get().is_some(), sides: [false; 4] }
    }
    /// Nothing if the desktop does not tell.
    pub fn is_minimized(&self) -> Option<bool> {
        Some(self.0.is_minimized())
    }

    fn show(&self, how: i32) {
        // SAFETY: the window is alive.
        unsafe { ShowWindow(self.handle(), how) };
    }
    pub fn set_visible(&self, on: bool) {
        const HIDE: i32 = 0;
        const MAXIMIZE: i32 = 3;
        const SHOW: i32 = 5;
        const SHOW_WITHOUT_KEYS: i32 = 8;
        let stuck = self.0.stuck.get();
        if stuck.is_some() {
            self.0.stuck_seen(on);
        }
        self.show(match on {
            false => HIDE,
            true if stuck.is_some_and(|s| !s.keys) => SHOW_WITHOUT_KEYS,
            true if self.0.maximize.take() => MAXIMIZE,
            true => SHOW,
        });
    }
    pub fn set_title(&self, title: &str) {
        // SAFETY: it ends in zero.
        unsafe { SetWindowTextW(self.handle(), wide(title).as_ptr()) };
    }
    pub fn set_on_top(&self, on: bool) {
        let after = if on { -1isize } else { -2 };
        let how = WHERE_IT_IS | AS_LARGE | NOT_ACTIVE;
        // SAFETY: the window is alive.
        unsafe { SetWindowPos(self.handle(), after as P, 0, 0, 0, 0, how) };
    }
    /// It is one of an edge of the screen ([`Attributes::stuck`]).
    pub fn is_stuck(&self) -> bool {
        self.0.stuck.get().is_some()
    }
    /// It goes to another place, if it is one of those.
    pub fn set_stuck(&self, how: Stuck) {
        if self.is_stuck() && self.0.stuck.replace(Some(how)) != Some(how) {
            // SAFETY: the window is alive.
            if how.reserves != self.0.bar.get() && unsafe { IsWindowVisible(self.handle()) } != 0 {
                self.0.stuck_seen(true);
            }
            self.0.stick(false);
        }
    }
    pub fn set_limits(&self, least: Option<Size>, most: Option<Size>, resizable: bool) {
        self.0.limits.set([least, most]);
        if self.is_stuck() {
            return self.0.stick(false);
        }
        let size = self.pixels();
        let [old, _] = self.0.style();
        let new = old & !(SIDES | MAXIMIZES) | style(resizable) & (SIDES | MAXIMIZES);
        if new != old {
            let how = WHERE_IT_IS | AS_LARGE | NOT_ABOVE | NOT_ACTIVE | FRAME_CHANGED;
            // SAFETY: the window is alive.
            unsafe {
                SetWindowLongPtrW(self.handle(), -16, new as isize);
                SetWindowPos(self.handle(), null_mut(), 0, 0, 0, 0, how);
            }
        }
        if !self.0.is_maximized() && !self.0.is_minimized() {
            let outer = self.0.outer(self.0.fit(size));
            self.0.put(None, outer);
        }
    }
    /// The size it has from now on, if it is not the desktop who tells it
    /// later.
    pub fn ask_size(&self, s: Size) -> Option<[u32; 2]> {
        if self.is_stuck() {
            let old = self.pixels();
            self.0.asked.set(s);
            self.0.stick(false);
            return Some(old).filter(|o| *o == self.pixels());
        }
        if self.0.is_maximized() {
            self.set_maximized(false);
        }
        let size = self.0.fit(s.pixels(self.scale()));
        if size == self.pixels() {
            return Some(size);
        }
        self.0.put(None, self.0.outer(size));
        None
    }
    pub fn set_maximized(&self, on: bool) {
        const MAXIMIZE: i32 = 3;
        const RESTORE: i32 = 9;
        // SAFETY: the window is alive.
        if unsafe { IsWindowVisible(self.handle()) } == 0 {
            self.0.maximize.set(on);
        } else if on != self.0.is_maximized() {
            self.show(if on { MAXIMIZE } else { RESTORE });
        }
    }
    /// All the screen for it, or as it was before.
    pub fn set_full(&self, on: bool) {
        self.0.set_full(on);
    }
    /// What is behind is not blurred here, only on some desktops of Wayland.
    pub fn set_blur(&self, _parts: Option<&[[i32; 4]]>) -> bool {
        false
    }
    pub fn set_minimized(&self, on: bool) {
        const MINIMIZE: i32 = 6;
        const RESTORE: i32 = 9;
        if on != self.0.is_minimized() {
            self.show(if on { MINIMIZE } else { RESTORE });
        }
    }
    /// The smallest one is for its corner, and the largest for the taskbar.
    pub fn set_icons(&self, icons: &[Icon]) {
        self.0.set_icons(icons);
    }
    /// By its number in the design; nothing hides it.
    pub fn set_cursor(&self, cursor: Option<usize>) {
        let of = |c: usize| CURSORS.get(c).copied().unwrap_or(ARROW);
        // SAFETY: the system has all of these.
        let c = cursor.map_or(null_mut(), |c| unsafe { LoadCursorW(null_mut(), of(c) as usize as *const u16) });
        if self.0.cursor.replace(c) != c && self.0.mouse_in.get() {
            // SAFETY: it is one of the system's, or none.
            unsafe { SetCursor(c) };
        }
    }
    /// A text is being written there, in pixels, or nowhere.
    pub fn set_writing(&self, at: Option<[f64; 4]>) {
        if self.0.writing.replace(at).is_some() != at.is_some() {
            self.0.ime_allow(at.is_some());
        }
        self.0.ime_place();
    }

    /// It goes with the mouse until the button is let go of.
    pub fn drag(&self) {
        const TITLE: Word = 2;
        self.drag_by(TITLE);
    }
    /// The desktop's own menu for it, at a place of the window in pixels.
    pub fn show_menu(&self, [x, y]: [f64; 2]) {
        const SHOW_THE_MENU: u32 = 0x313;
        let Some([left, top]) = self.position() else { return };
        self.0.buttons.set(0);
        self.0.tell(Event::MouseTaken);
        // SAFETY: only numbers.
        unsafe { ReleaseCapture() };
        let [x, y] = [left + x as i32, top + y as i32];
        self.0.post(SHOW_THE_MENU, 0, (y << 16 | x & 0xffff) as Long);
    }
    pub fn drag_edge(&self, e: Edge) {
        self.drag_by(match e {
            Edge::Left => 10,
            Edge::Right => 11,
            Edge::Top => 12,
            Edge::TopLeft => 13,
            Edge::TopRight => 14,
            Edge::Bottom => 15,
            Edge::BottomLeft => 16,
            Edge::BottomRight => 17,
        });
    }
    /// As if it had been pressed there.
    fn drag_by(&self, part: Word) {
        const PRESSED: u32 = 0xa1;
        self.0.buttons.set(0);
        self.0.tell(Event::MouseTaken);
        // SAFETY: only numbers.
        let at = unsafe {
            ReleaseCapture();
            GetMessagePos()
        };
        self.0.post(PRESSED, part, at as i32 as Long);
    }
    /// The files go with the mouse, to other programs too:
    /// [`Event::FilesTaken`] says how it ended.
    pub fn drag_files(&self, all: &[PathBuf]) {
        let Some(s) = self.0.shared.upgrade() else { return };
        self.0.buttons.set(0);
        self.0.tell(Event::MouseTaken);
        // SAFETY: only that.
        unsafe { ReleaseCapture() };
        let (state, all) = (self.0.clone(), all.to_vec());
        s.jobs.borrow_mut().push(Box::new(move || {
            state.system_loop(true);
            let taken = files::drag(&state, state.shared.clone(), &all);
            state.system_loop(false);
            state.tell(Event::FilesTaken(taken));
        }));
    }

    /// What another program needs to come in front of this one: nothing.
    pub fn let_pass(&self, then: impl FnOnce(Option<String>) + 'static) {
        then(None);
    }

    /// To the front.
    pub fn raise(&self, _token: Option<String>) {
        if self.0.is_minimized() {
            self.set_minimized(false);
        }
        // SAFETY: only numbers, and as many keys as it says.
        unsafe {
            // Or the dialog that is over it, and does not let it be used.
            let front = GetLastActivePopup(self.handle());
            if GetForegroundWindow() == front {
                return;
            }
            // The system only lets the one who was used last do it: Alt is
            // pressed and let go of.
            const ALT: u16 = 0xa4;
            let kind = 1;
            let key = |flags| KeyInput { kind, key: ALT, scan: 0x38, flags, time: 0, extra: 0, rest: [0; 2] };
            SendInput(2, [key(1), key(1 | 2)].as_ptr(), size_of::<KeyInput>() as i32);
            SetForegroundWindow(front);
        }
    }

    /// [`Event::Paint`] comes when the desktop is ready for it.
    pub fn ask_paint(&self) {
        self.0.paint.set(true);
    }
    /// Right before what was painted is shown.
    pub fn before_showing(&self) {}
    /// It could not be, after all.
    pub fn not_shown(&self) {}
    /// The system dropped part of what it showed, which the age of the
    /// pictures does not tell.
    pub fn was_uncovered(&self) -> bool {
        self.0.uncovered.take()
    }

    pub fn handle(&self) -> P {
        self.0.window()
    }
    /// How the system's dialogs know it, to go over it.
    pub fn known_as(&self) -> String {
        (self.handle() as usize).to_string()
    }
    /// Who answers when a screen reader asks for what there is in it.
    pub fn on_object(&self, f: impl Fn(Word, Long) -> Option<Long> + 'static) {
        *self.0.object.borrow_mut() = Some(Box::new(f));
    }
    /// For the graphics card.
    pub fn place(&self) -> (gpu::Desktop, gpu::Place) {
        (gpu::Desktop::Windows, gpu::Place::Windows(self.handle(), program()))
    }
    /// For the processor.
    pub fn memory(&self) -> Result<Memory, String> {
        Memory::new(self.0.clone())
    }
}

const ARROW: u16 = 32512;
/// Those of the system, as the design numbers them.
const CURSORS: [u16; 29] = {
    const TEXT: u16 = 32513;
    const WAIT: u16 = 32514;
    const CROSS: u16 = 32515;
    const NWSE: u16 = 32642;
    const NESW: u16 = 32643;
    const EW: u16 = 32644;
    const NS: u16 = 32645;
    const ALL: u16 = 32646;
    const NO: u16 = 32648;
    const HAND: u16 = 32649;
    const PROGRESS: u16 = 32650;
    const HELP: u16 = 32651;
    [
        ARROW, // The second one is none: it is not seen.
        ARROW, HELP, HAND, PROGRESS, WAIT, CROSS, TEXT, ARROW, ARROW, ALL, NO, NO, ALL, ALL, EW, NS, NS, EW, NS, EW,
        NESW, NWSE, NWSE, NESW, EW, NS, NESW, NWSE,
    ]
};
