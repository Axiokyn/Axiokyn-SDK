//! A window: what it says of itself, and how whoever has the windows wants
//! it.

use super::X11;
use super::lib::*;
use super::link::Value;
use crate::gpu;
use crate::native::{Attributes, Edge, Event, Held, Icon, Id, Size, Stuck, next_id};
use std::cell::Cell;
use std::ffi::{c_int, c_long, c_uint, c_ulong};
use std::path::PathBuf;
use std::rc::Rc;

/// The sizes it may have.
#[derive(Clone, Copy, Default)]
struct Limits {
    least: Option<Size>,
    most: Option<Size>,
    resizable: bool,
}

pub struct Window {
    pub id: Id,
    pub(super) x: Xid,
    pub(super) desktop: Rc<X11>,
    transparent: bool,
    /// What it was started with, until it is seen.
    token: Cell<Option<String>>,
    seen: Cell<bool>,
    size: Cell<[u32; 2]>,
    /// The one it was asked to have the last time.
    asked: Cell<[u32; 2]>,
    /// From the corner of the desktop, if it is known.
    position: Cell<Option<[i32; 2]>>,
    limits: Cell<Limits>,
    maximized: Cell<bool>,
    full: Cell<bool>,
    hidden: Cell<bool>,
    above: Cell<bool>,
    /// To an edge of a screen, and which one.
    stuck: Cell<Option<Stuck>>,
    screen: Cell<Option<[[c_int; 2]; 2]>>,
    /// What it was told of it is not told yet.
    changed: Cell<bool>,
    moved: Cell<bool>,
    paint: Cell<bool>,
    cursor: Cell<Option<usize>>,
}

/// Who asks for something, for whoever has the windows.
const FROM_AN_APP: c_long = 1;

impl Window {
    pub(super) fn new(desktop: &Rc<X11>, a: Attributes) -> Rc<Self> {
        let (link, v, n) = (&desktop.link, &desktop.visual, &desktop.link.names);
        let scale = desktop.scale.get();
        let mut size = a.size.unwrap_or(Size::Units([800.0, 600.0])).pixels(scale);
        // Not larger than what the bars leave of the desktop.
        if let Some(p) = link.read(link.root, n.room, false).filter(|p| p.words.len() >= 4) {
            let least = a.least.map_or([1; 2], |s| s.pixels(scale));
            size = [0, 1].map(|i| size[i].min((p.words[2 + i] as u32).max(least[i])));
        }
        size = size.map(|v| v.clamp(1, 32767));
        // What it has not painted stays as it was, and what it did does not
        // move while it changes its size.
        const BACK: c_ulong = 1;
        const BORDER: c_ulong = 1 << 3;
        const STAY: c_ulong = 1 << 4;
        const EVENTS: c_ulong = 1 << 11;
        const COLORS: c_ulong = 1 << 13;
        let mouse = if desktop.mouse.is_whole() { 0 } else { POINTER_MASK };
        let how = WindowAttributes {
            bit_gravity: 1,
            colormap: v.colormap,
            events: KEY_MASK | EXPOSURE_MASK | STRUCTURE_MASK | FOCUS_MASK | PROPERTY_MASK | mouse,
            ..WindowAttributes::default()
        };
        let mask = BACK | BORDER | STAY | EVENTS | COLORS;
        // SAFETY: what it reads is alive.
        let x =
            unsafe { (link.l.x.window)(link.d, link.root, 0, 0, size[0], size[1], 0, v.depth, 1, v.it, mask, &how) };
        let w = Rc::new(Self {
            id: next_id(),
            x,
            desktop: desktop.clone(),
            transparent: a.transparent,
            token: Cell::new(a.token.clone()),
            seen: Cell::default(),
            size: Cell::new(size),
            asked: Cell::new(size),
            position: Cell::default(),
            limits: Cell::new(Limits { least: a.least, most: a.most, resizable: a.resizable }),
            maximized: Cell::new(a.maximized),
            full: Cell::default(),
            hidden: Cell::default(),
            above: Cell::new(a.on_top || a.stuck.is_some()),
            stuck: Cell::new(a.stuck),
            screen: Cell::default(),
            changed: Cell::default(),
            moved: Cell::default(),
            paint: Cell::default(),
            cursor: Cell::new(Some(0)),
        });
        desktop.mouse.listen(link, x);
        w.set_title(&a.title);
        w.set_icons(&a.icons);
        w.introduce(&a);
        w.stick();
        w.tell_limits();
        w.tell_opaque();
        w.show_cursor();
        w
    }

    /// What does not change.
    fn introduce(&self, a: &Attributes) {
        let (link, n) = (&self.desktop.link, &self.desktop.link.names);
        let words = |property, kind, v: &[c_ulong]| link.set(self.x, property, kind, Value::Words(v));
        let bytes = |property, kind, v: &[u8]| link.set(self.x, property, kind, Value::Bytes(v));
        words(n.protocols, n.atom, &[n.close, n.ping]);
        // One without the keyboard would be a window that does not answer.
        let keys = a.stuck.is_none_or(|s| s.keys);
        words(n.kind, n.atom, &[if keys { n.normal } else { n.dock }]);
        if a.stuck.is_some() {
            const ALL_OF_THEM: c_ulong = 0xffff_ffff;
            words(n.desktop, n.cardinal, &[ALL_OF_THEM]);
        }
        words(n.dnd, n.atom, &[super::data::DRAGS]);
        words(n.process, n.cardinal, &[c_ulong::from(std::process::id())]);
        // Its number only means something with the name of the machine.
        if let Ok(name) = std::fs::read("/proc/sys/kernel/hostname") {
            bytes(n.machine, n.string, name.trim_ascii());
        }
        let class = [a.binary.as_bytes(), a.id.as_bytes()].map(|b| b.split(|c| *c == 0).next().unwrap_or_default());
        bytes(n.class, n.string, &[class[0], b"\0", class[1], b"\0"].concat());
        // Whether it wants the keyboard, and that it is seen as it is.
        words(n.hints, n.hints, &[1 | 2, c_ulong::from(keys), 1, 0, 0, 0, 0, 0, 0]);
        if !a.frame || a.stuck.is_some() {
            const DECORATIONS: c_ulong = 2;
            words(n.frame, n.frame, &[DECORATIONS, 0, 0, 0, 0]);
        }
        let mut time = self.desktop.time.get();
        if let Some(t) = &a.token {
            bytes(n.start, n.utf8, t.as_bytes());
            time = time_of(t).unwrap_or(time);
        }
        if time != 0 {
            words(n.user_time, n.cardinal, &[time]);
        }
    }

    pub(super) fn tell(&self, e: Event) {
        self.desktop.events.push(self.id, e);
    }

    // ---------------------------------------------------- the size and the place
    pub(super) fn configured(&self, e: &ConfigureEvent) {
        let size = [e.width, e.height].map(|v| v.max(1) as u32);
        if self.size.replace(size) != size {
            self.changed.set(true);
        }
        // Of the desktop only if it was told by whoever has the windows; if
        // not it is of the frame it was put in.
        let at = (e.sent != 0).then_some([e.x, e.y]);
        if at.is_none() || self.position.get() != at {
            self.moved.set(true);
        }
        self.position.set(at);
    }

    /// Whoever has the windows says how it is.
    pub(super) fn read_state(&self) {
        // It forgets it when the window is not shown.
        if !self.seen.get() {
            return;
        }
        let (link, n) = (&self.desktop.link, &self.desktop.link.names);
        let all = link.read(self.x, n.state, false).map(|p| p.words).unwrap_or_default();
        let has = |a: &Xid| all.contains(a);
        let new = [[n.across, n.down].iter().all(has), has(&n.hidden), has(&n.full)];
        self.above.set(has(&n.above));
        if [self.maximized.replace(new[0]), self.hidden.replace(new[1]), self.full.replace(new[2])] != new {
            self.changed.set(true);
        }
    }

    /// All that came is known: only how it ended is told.
    pub(super) fn settle(&self) {
        if self.moved.take() {
            self.tell(Event::Moved);
        }
        if self.changed.take() {
            self.tell_opaque();
            self.tell(Event::Resized(self.size.get()));
        }
    }

    /// The desktop has another scale from now on.
    pub(super) fn scaled(&self, old: f64, new: f64) {
        self.tell(Event::Scaled(new));
        self.tell(Event::Resized(self.size.get()));
        self.tell_limits();
        if !self.held().is_held() {
            // As large as it was, for whoever looks at it.
            self.ask_size(Size::Units(self.size.get().map(|v| v as f64 / old)));
        }
    }

    pub fn pixels(&self) -> [u32; 2] {
        self.size.get()
    }
    pub fn scale(&self) -> f64 {
        self.desktop.scale.get()
    }
    pub fn position(&self) -> Option<[i32; 2]> {
        if self.position.get().is_none() {
            let (link, mut at, mut child) = (&self.desktop.link, [0; 2], 0);
            let [x, y] = &mut at;
            // SAFETY: the window is alive, and it writes where it is told.
            let here = unsafe { (link.l.x.translate)(link.d, self.x, link.root, 0, 0, x, y, &mut child) };
            self.position.set((here != 0).then_some(at));
        }
        self.position.get()
    }
    /// The one of the screen where its middle is.
    pub fn refresh(&self) -> Option<u32> {
        let (at, size) = (self.position()?, self.size.get());
        self.desktop.refresh([0, 1].map(|i| at[i] + size[i] as i32 / 2))
    }

    fn tell_limits(&self) {
        let (link, n, scale) = (&self.desktop.link, &self.desktop.link.names, self.scale());
        let Limits { least, most, resizable } = self.limits.get();
        let [mut least, mut most] = [least, most].map(|s| s.map(|s| s.pixels(scale)));
        if !resizable {
            least = least.or(Some(self.asked.get()));
            most = most.or(least);
        }
        // Between both, so that one of them does not leave out the other.
        if let (Some(a), Some(b)) = (least, most) {
            most = Some([0, 1].map(|i| b[i].max(a[i])));
        }
        const LEAST: c_ulong = 1 << 4;
        const MOST: c_ulong = 1 << 5;
        const GRAVITY: c_ulong = 1 << 9;
        /// It knows where it goes.
        const PLACE: c_ulong = 1 | 1 << 2;
        let mut all = [0; 18];
        for (flag, at, s) in [(LEAST, 5, least), (MOST, 7, most)] {
            if let Some(s) = s {
                all[0] |= flag;
                (all[at], all[at + 1]) = (c_ulong::from(s[0]), c_ulong::from(s[1]));
            }
        }
        all[0] |= GRAVITY | if self.stuck.get().is_some() { PLACE } else { 0 };
        all[17] = 1;
        link.set(self.x, n.limits, n.limits_kind, Value::Words(&all));
    }
    pub fn set_limits(&self, least: Option<Size>, most: Option<Size>, resizable: bool) {
        self.limits.set(Limits { least, most, resizable });
        self.tell_limits();
    }

    /// Whoever has the windows may give it another one: it is told later.
    pub fn ask_size(&self, size: Size) -> Option<[u32; 2]> {
        let size = size.pixels(self.scale()).map(|v| v.clamp(1, 32767));
        self.asked.set(size);
        if !self.limits.get().resizable {
            self.tell_limits();
        }
        let link = &self.desktop.link;
        if let Some(size) = self.stick() {
            return (size == self.size.get()).then_some(size);
        }
        // SAFETY: the window is alive.
        unsafe { (link.l.x.resize)(link.d, self.x, size[0], size[1]) };
        (size == self.size.get()).then_some(size)
    }

    pub fn known_as(&self) -> String {
        format!("x11:{:x}", self.x)
    }
    pub fn is_stuck(&self) -> bool {
        self.stuck.get().is_some()
    }
    pub fn set_stuck(&self, how: Stuck) {
        if self.is_stuck() && self.stuck.replace(Some(how)) != Some(how) {
            self.stick();
        }
    }
    /// Goes to its edge, as large as it was asked to be. The size it has
    /// there.
    pub(super) fn stick(&self) -> Option<[u32; 2]> {
        let (s, d) = (self.stuck.get()?, &self.desktop);
        let (link, n, all) = (&d.link, &d.link.names, d.all_screens());
        // The one it is on, while it is there.
        let screen = self.screen.get().filter(|s| all.iter().any(|a| a.0 == *s)).or_else(|| d.screen_in_use())?;
        self.screen.set(Some(screen));
        let mut room = screen;
        if !s.reserves
            && let Some(p) = link.read(link.root, n.room, false).filter(|p| p.words.len() >= 4)
        {
            let free = [0, 1, 2, 3].map(|i| p.words[i] as c_int);
            for i in 0..2 {
                let from = screen[0][i].max(free[i]);
                let to = (screen[0][i] + screen[1][i]).min(free[i] + free[i + 2]);
                if to > from {
                    (room[0][i], room[1][i]) = (from, to - from);
                }
            }
        }
        let [at, size] = s.place(room, self.asked.get(), self.scale());
        let size = size.map(|v| v as u32);
        // SAFETY: the window is alive.
        unsafe { (link.l.x.place)(link.d, self.x, at[0], at[1], size[0], size[1]) };
        if !self.seen.get() {
            self.size.set(size);
        }
        // How much of the whole desktop is not for the others, from the left,
        // the right, the top or the bottom, and from where to where.
        let mut strut = [0; 12];
        if s.reserves {
            let end = |i: usize| all.iter().map(|a| a.0[0][i] + a.0[1][i]).max().unwrap_or_default();
            let deep = usize::from(s.is_level());
            let side = 2 * deep + usize::from(!s.is_first());
            strut[side] = if s.is_first() { at[deep] + size[deep] as c_int } else { end(deep) - at[deep] };
            (strut[4 + 2 * side], strut[5 + 2 * side]) = (at[1 - deep], at[1 - deep] + size[1 - deep] as c_int - 1);
        }
        let strut = strut.map(|v| v.max(0) as c_ulong);
        link.set(self.x, n.strut_part, n.cardinal, Value::Words(&strut));
        link.set(self.x, n.strut, n.cardinal, Value::Words(&strut[..4]));
        link.flush();
        Some(size)
    }

    /// Nothing is seen through it, although it could be.
    fn tell_opaque(&self) {
        if !self.transparent {
            let (link, n, [w, h]) = (&self.desktop.link, &self.desktop.link.names, self.size.get());
            link.set(self.x, n.opaque, n.cardinal, Value::Words(&[0, 0, w, h].map(c_ulong::from)));
        }
    }

    // ------------------------------------------------------------ to the desktop
    pub fn set_visible(&self, on: bool) {
        if self.seen.get() == on {
            return;
        }
        if on {
            self.stick();
        }
        self.seen.set(on);
        let (link, n) = (&self.desktop.link, &self.desktop.link.names);
        // SAFETY: the window is alive.
        unsafe {
            if on {
                let mut all = Vec::new();
                if self.maximized.get() {
                    all.extend([n.across, n.down]);
                }
                all.extend(self.full.get().then_some(n.full));
                all.extend(self.above.get().then_some(n.above));
                if self.is_stuck() {
                    all.extend([n.sticky, n.not_in_the_bar, n.not_in_the_pager]);
                }
                link.set(self.x, n.state, n.atom, Value::Words(&all));
                (link.l.x.map)(link.d, self.x);
                if let Some(t) = self.token.take() {
                    link.started(self.x, &t);
                }
            } else {
                // The next time it may be in another one.
                self.screen.set(None);
                (link.l.x.withdraw)(link.d, self.x, link.screen);
            }
        }
        link.flush();
    }

    pub fn is_maximized(&self) -> bool {
        self.maximized.get()
    }
    pub fn held(&self) -> Held {
        Held { maximized: self.maximized.get(), full: self.full.get(), sides: [false; 4] }
    }
    pub fn is_minimized(&self) -> bool {
        self.hidden.get()
    }

    /// While it is seen, whoever has the windows does it.
    fn ask_state(&self, on: bool, what: [Xid; 2]) {
        let n = &self.desktop.link.names;
        let [a, b] = what.map(|v| v as c_long);
        self.desktop.link.ask(self.x, n.state, [c_long::from(on), a, b, FROM_AN_APP, 0]);
    }
    pub fn set_maximized(&self, on: bool) {
        let n = &self.desktop.link.names;
        if self.seen.get() {
            self.ask_state(on, [n.across, n.down]);
        } else {
            self.maximized.set(on);
        }
    }
    pub fn set_full(&self, on: bool) {
        if self.seen.get() {
            self.ask_state(on, [self.desktop.link.names.full, 0]);
        } else {
            self.full.set(on);
        }
    }
    pub fn set_on_top(&self, on: bool) {
        if self.seen.get() {
            self.ask_state(on, [self.desktop.link.names.above, 0]);
        } else {
            self.above.set(on);
        }
    }
    pub fn set_minimized(&self, on: bool) {
        let link = &self.desktop.link;
        if on == self.hidden.get() || !self.seen.get() {
            return;
        }
        // SAFETY: the window is alive.
        unsafe {
            if on {
                (link.l.x.iconify)(link.d, self.x, link.screen);
            } else {
                (link.l.x.map)(link.d, self.x);
            }
        }
    }

    pub fn set_title(&self, title: &str) {
        let (link, n) = (&self.desktop.link, &self.desktop.link.names);
        link.set(self.x, n.long_name, n.utf8, Value::Bytes(title.as_bytes()));
        // For the ones that only know the older one.
        match super::data::latin(title) {
            Some(b) => link.set(self.x, n.name, n.string, Value::Bytes(&b)),
            None => link.set(self.x, n.name, n.utf8, Value::Bytes(title.as_bytes())),
        }
    }

    pub fn set_icons(&self, icons: &[Icon]) {
        let (link, n) = (&self.desktop.link, &self.desktop.link.names);
        let mut all = Vec::new();
        for i in icons {
            all.extend([i.width, i.height].map(c_ulong::from));
            all.extend(i.rgba.chunks_exact(4).map(|c| c_ulong::from(u32::from_be_bytes([c[3], c[0], c[1], c[2]]))));
        }
        if !all.is_empty() {
            link.set(self.x, n.icon, n.cardinal, Value::Words(&all));
        }
    }

    pub fn set_cursor(&self, cursor: Option<usize>) {
        if self.cursor.replace(cursor) != cursor {
            self.show_cursor();
        }
    }
    fn show_cursor(&self) {
        let link = &self.desktop.link;
        // SAFETY: both are alive.
        unsafe { (link.l.x.cursor)(link.d, self.x, self.desktop.mouse.cursor(link, self.cursor.get())) };
    }
    pub fn set_writing(&self, at: Option<[f64; 4]>) {
        self.desktop.keys.write_in(&self.desktop, self, at);
    }

    pub fn drag(&self) {
        const MOVE: c_long = 8;
        if !self.is_stuck() {
            self.give_mouse(MOVE);
        }
    }
    pub fn show_menu(&self, [x, y]: [f64; 2]) {
        let (link, menu) = (&self.desktop.link, self.desktop.link.names.menu);
        let Some([left, top]) = self.position().filter(|_| link.supports(menu)) else { return };
        self.desktop.mouse.taken();
        // SAFETY: only numbers. The menu cannot have the mouse while it is held.
        unsafe { (link.l.x.ungrab)(link.d, 0) };
        link.ask(self.x, menu, [0, c_long::from(left) + x as c_long, c_long::from(top) + y as c_long, 0, 0]);
        link.flush();
        self.tell(Event::MouseTaken);
    }
    pub fn drag_files(self: &Rc<Self>, all: &[PathBuf]) {
        self.desktop.out.start(&self.desktop, self, all);
    }
    pub fn drag_edge(&self, e: Edge) {
        self.give_mouse(match e {
            Edge::TopLeft => 0,
            Edge::Top => 1,
            Edge::TopRight => 2,
            Edge::Right => 3,
            Edge::BottomRight => 4,
            Edge::Bottom => 5,
            Edge::BottomLeft => 6,
            Edge::Left => 7,
        });
    }
    /// The button is still down: whoever has the windows goes on with it.
    fn give_mouse(&self, way: c_long) {
        let (d, link) = (&self.desktop, &self.desktop.link);
        let Some(([x, y], button)) = d.mouse.pressed() else { return };
        if !link.supports(link.names.drag) {
            return;
        }
        d.mouse.taken();
        // SAFETY: only numbers. Nobody else can have it while it is held.
        unsafe { (link.l.x.ungrab)(link.d, 0) };
        link.ask(self.x, link.names.drag, [c_long::from(x), c_long::from(y), way, c_long::from(button), FROM_AN_APP]);
        link.flush();
        self.tell(Event::MouseTaken);
    }

    pub fn raise(&self, token: Option<String>) {
        let (link, n) = (&self.desktop.link, &self.desktop.link.names);
        let time = token.as_deref().and_then(time_of).unwrap_or_else(|| self.desktop.data.now(&self.desktop));
        if link.supports(n.front) {
            link.ask(self.x, n.front, [FROM_AN_APP, time as c_long, 0, 0, 0]);
        } else if self.seen.get() {
            const TO_ITS_PARENT: c_int = 2;
            // SAFETY: the window is alive.
            unsafe {
                (link.l.x.raise)(link.d, self.x);
                (link.l.x.focus)(link.d, self.x, TO_ITS_PARENT, time);
            }
        }
        if let Some(t) = token {
            link.started(self.x, &t);
        }
        link.flush();
    }

    // --------------------------------------------------------------- the frames
    pub fn ask_paint(&self) {
        self.paint.set(true);
    }
    pub(super) fn wants_paint(&self) -> bool {
        self.paint.get()
    }
    pub(super) fn paints(&self) -> bool {
        self.paint.take()
    }

    pub fn place(&self) -> (gpu::Desktop, gpu::Place) {
        let d = &self.desktop;
        (gpu::Desktop::X11(d.link.d), gpu::Place::X11(self.x, d.visual.id as c_uint))
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let (d, link) = (&self.desktop, &self.desktop.link);
        d.keys.forget(d, self);
        d.mouse.forget(self);
        d.data.forget(self);
        // SAFETY: nobody uses it from here on.
        unsafe { (link.l.x.end_window)(link.d, self.x) };
        link.flush();
    }
}

/// When the person did what a program was started with, as its name says.
fn time_of(token: &str) -> Option<Time> {
    let digits = token.rsplit_once("_TIME")?.1;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse::<u32>().ok().filter(|t| *t != 0).map(Time::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_says_when() {
        assert_eq!(time_of("kwin-1234-host-xterm-1_TIME987654"), Some(987_654));
        assert_eq!(time_of("a_TIME12;b"), Some(12));
        for t in ["a_TIME0", "a_TIME", "nothing", "a_TIME99999999999"] {
            assert_eq!(time_of(t), None, "{t}");
        }
    }
}
