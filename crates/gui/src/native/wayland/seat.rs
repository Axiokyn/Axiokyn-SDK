//! The mouse, the keyboard, the fingers, and the texts that others write in
//! the window (what is put together from several keys, the keyboard on the
//! screen).

use super::data::Data;
use super::edges::shape;
use super::{Wayland, Window};
use crate::input::Modifiers;
use crate::native::xkb::{self, Keyboard};
use crate::native::{Edge, Event, Finger, Wheel, cursor};
use axiokyn_base::wayland::protocol::*;
use std::cell::{Cell, RefCell};
use std::os::unix::fs::FileExt;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// What the wheel did since the last frame of the mouse, first to the sides.
#[derive(Clone, Copy, Default)]
struct Turned {
    by: [f64; 2],
    /// In 120ths of a notch.
    notches: [i32; 2],
    source: Option<u32>,
    stopped: bool,
}

/// A key that is held.
#[derive(Clone, Copy)]
struct Held {
    key: u32,
    next: Instant,
    every: Duration,
}

struct Touching {
    id: i32,
    window: Weak<Window>,
    at: [f64; 2],
}

/// What is being written for the window, until the desktop says it is all.
#[derive(Default)]
struct Draft {
    compose: Option<(String, [i32; 2])>,
    commit: Option<String>,
    /// Something was shown the last time.
    shown: bool,
}

pub struct Seat {
    me: Weak<Self>,
    pub number: u32,
    desktop: Weak<Wayland>,
    pub(super) it: WlSeat,
    pub data: Data,

    pointer: Cell<Option<WlPointer>>,
    shape: Cell<Option<WpCursorShapeDeviceV1>>,
    /// The window the mouse is on, and what it says when it comes.
    over: RefCell<Weak<Window>>,
    /// How many buttons are down on it.
    buttons: Cell<u32>,
    /// What the desktop says the mouse is on, and the window it is of: this
    /// one or a strip around it.
    on: RefCell<Option<(WlSurface, Weak<Window>)>>,
    /// It is out of that window, on its edge.
    beside: Cell<Option<Edge>>,
    entered: Cell<u32>,
    turned: Cell<Turned>,
    /// The fingers are on the touchpad.
    following: Cell<bool>,
    /// The surface of the shape, for the desktops that do not draw it.
    picture: RefCell<Option<Picture>>,

    keyboard: Cell<Option<WlKeyboard>>,
    layout: RefCell<Option<Keyboard>>,
    typing: RefCell<Weak<Window>>,
    /// How many times a second, and how long before the first one.
    rate: Cell<(u32, Duration)>,
    held: Cell<Option<Held>>,
    modifiers: Cell<Modifiers>,

    touch: Cell<Option<WlTouch>>,
    fingers: RefCell<Vec<Touching>>,

    text: Cell<Option<ZwpTextInputV3>>,
    /// The window the texts would go to.
    writing: RefCell<Weak<Window>>,
    draft: RefCell<Draft>,

    /// The last thing that was done, for what needs one.
    pub(super) serial: Cell<u32>,
    /// The last press that has not been let go of.
    press: Cell<Option<u32>>,
}

struct Picture {
    surface: WlSurface,
    viewport: Option<WpViewport>,
    /// Which one, and for which scale.
    shown: Option<(usize, u32)>,
    memory: Option<(crate::native::sys::Shared, WlShmPool, WlBuffer)>,
    point: [i32; 2],
}

impl Seat {
    pub fn new(d: &Wayland, number: u32, it: WlSeat) -> Rc<Self> {
        let s = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            number,
            desktop: d.me.clone(),
            it,
            data: Data::new(d, it),
            pointer: Cell::default(),
            shape: Cell::default(),
            over: RefCell::default(),
            buttons: Cell::default(),
            on: RefCell::default(),
            beside: Cell::default(),
            entered: Cell::default(),
            turned: Cell::default(),
            following: Cell::default(),
            picture: RefCell::default(),
            keyboard: Cell::default(),
            layout: RefCell::default(),
            typing: RefCell::default(),
            rate: Cell::new((25, Duration::from_millis(600))),
            held: Cell::default(),
            modifiers: Cell::default(),
            touch: Cell::default(),
            fingers: RefCell::default(),
            text: Cell::default(),
            writing: RefCell::default(),
            draft: RefCell::default(),
            serial: Cell::default(),
            press: Cell::default(),
        });
        it.listen(s.hears(|s, e| {
            if let WlSeatEvent::Capabilities { capabilities } = e {
                s.has(capabilities);
            }
        }));
        if let Some(t) = d.texts {
            let t = t.get_text_input(it);
            t.listen(s.hears(Self::text_event));
            s.text.set(Some(t));
        }
        s
    }

    fn hears<E>(&self, f: impl Fn(&Self, E) + 'static) -> impl Fn(E) + 'static {
        let me = self.me.clone();
        move |e| {
            if let Some(s) = me.upgrade() {
                f(&s, e);
            }
        }
    }

    /// The mice and the rest come and go.
    fn has(&self, what: u32) {
        let Some(d) = self.desktop.upgrade() else { return };
        let has = |c: u32| what & c != 0;
        match (has(WlSeat::CAPABILITY_POINTER), self.pointer.get()) {
            (true, None) => {
                let p = self.it.get_pointer();
                p.listen(self.hears(Self::mouse_event));
                self.pointer.set(Some(p));
                self.shape.set(d.shapes.map(|s| s.get_pointer(p)));
            }
            (false, Some(p)) => {
                self.left();
                self.shape.take().iter().for_each(|s| s.destroy());
                p.release();
                self.pointer.set(None);
            }
            _ => {}
        }
        match (has(WlSeat::CAPABILITY_KEYBOARD), self.keyboard.get()) {
            (true, None) => {
                let k = self.it.get_keyboard();
                k.listen(self.hears(Self::key_event));
                self.keyboard.set(Some(k));
                let mut layout = self.layout.borrow_mut();
                if layout.is_none() {
                    match Keyboard::new() {
                        Ok(k) => *layout = Some(k),
                        Err(e) => eprintln!("the keyboard cannot be read: {e}"),
                    }
                }
            }
            (false, Some(k)) => {
                self.unfocus();
                k.release();
                self.keyboard.set(None);
            }
            _ => {}
        }
        match (has(WlSeat::CAPABILITY_TOUCH), self.touch.get()) {
            (true, None) => {
                let t = self.it.get_touch();
                t.listen(self.hears(Self::touch_event));
                self.touch.set(Some(t));
            }
            (false, Some(t)) => {
                self.lose_fingers();
                t.release();
                self.touch.set(None);
            }
            _ => {}
        }
    }

    /// A window that goes away.
    pub fn forget(&self, w: &Window) {
        let is = |x: &Weak<Window>| std::ptr::eq(x.as_ptr(), w);
        if is(&self.over.borrow()) {
            self.turned.take();
            self.following.set(false);
        }
        if self.on.borrow().as_ref().is_some_and(|(_, x)| is(x)) {
            self.on.take();
            self.beside.set(None);
            self.buttons.set(0);
        }
        for x in [&self.over, &self.typing, &self.writing] {
            if is(&x.borrow()) {
                x.replace(Weak::new());
            }
        }
        if self.typing.borrow().strong_count() == 0 {
            self.held.set(None);
        }
        self.fingers.borrow_mut().retain(|f| !is(&f.window));
        self.data.forget(w);
    }

    /// The seat and what holds the button that is down, for the desktop to go
    /// on with it.
    pub fn pressed(&self) -> Option<(WlSeat, u32)> {
        Some((self.it, self.press.take()?))
    }

    fn done(&self, serial: u32) {
        self.serial.set(serial);
    }

    // --------------------------------------------------------------- the mouse
    fn over(&self) -> Option<Rc<Window>> {
        self.over.borrow().upgrade()
    }

    fn mouse_event(&self, e: WlPointerEvent) {
        use WlPointerEvent as E;
        let Some(d) = self.desktop.upgrade() else { return };
        let tell = |w: &Window, e| d.events.push(w.id, e);
        // Older desktops do not say when it is all.
        let whole = self.pointer.get().is_some_and(|p| p.0.version() < 5);
        match e {
            E::Enter { serial, surface, surface_x, surface_y } => {
                let Some((on, w)) = surface.and_then(|s| Some((s, d.window_at(s)?))) else { return };
                self.entered.set(serial);
                *self.on.borrow_mut() = Some((on, Rc::downgrade(&w)));
                self.moved(&d, [surface_x, surface_y]);
            }
            E::Leave { .. } => self.left(),
            E::Motion { surface_x, surface_y, .. } => self.moved(&d, [surface_x, surface_y]),
            E::Button { serial, button, state, .. } => {
                let down = state == WlPointer::BUTTON_STATE_PRESSED;
                self.done(serial);
                self.press.set(down.then_some(serial));
                if let Some(edge) = self.beside.get() {
                    let w = self.on.borrow().as_ref().and_then(|(_, w)| w.upgrade());
                    if let (Some(w), true, 0x110) = (w, down, button) {
                        w.drag_edge(edge);
                    }
                    return;
                }
                let button = match button {
                    0x110 => 1,
                    0x111 => 2,
                    0x112 => 3,
                    0x113 | 0x116 => 4,
                    0x114 | 0x115 => 5,
                    _ => 0,
                };
                if let Some(w) = self.over() {
                    let n = self.buttons.get();
                    self.buttons.set(if down { n + 1 } else { n.saturating_sub(1) });
                    tell(&w, Event::Mouse { down, button });
                }
            }
            E::Axis { axis, value, .. } => {
                self.turn(axis, |t, i| t.by[i] += value);
                if whole {
                    self.wheel(&d);
                }
            }
            E::AxisSource { axis_source } => {
                self.turned.set(Turned { source: Some(axis_source), ..self.turned.get() });
            }
            E::AxisStop { .. } => self.turned.set(Turned { stopped: true, ..self.turned.get() }),
            E::AxisDiscrete { axis, discrete } => self.turn(axis, |t, i| t.notches[i] += discrete * 120),
            E::AxisValue120 { axis, value120 } => self.turn(axis, |t, i| t.notches[i] += value120),
            E::Frame => self.wheel(&d),
        }
    }

    fn turn(&self, axis: u32, f: impl Fn(&mut Turned, usize)) {
        let mut t = self.turned.get();
        f(&mut t, usize::from(axis == WlPointer::AXIS_VERTICAL_SCROLL));
        self.turned.set(t);
    }

    /// What the wheel did, once it is known whole.
    fn wheel(&self, d: &Wayland) {
        let t = self.turned.take();
        let Some(w) = self.over() else { return };
        let tell = |e| d.events.push(w.id, Event::Wheel(e));
        // What is seen goes the other way.
        let by = t.by.map(|v| -v * w.scale());
        let wheel = t.source == Some(WlPointer::AXIS_SOURCE_WHEEL);
        if t.notches != [0; 2] {
            tell(Wheel::Notches(t.notches.map(|n| n as f32 / -120.0)));
        } else if wheel && t.by != [0.0; 2] {
            // One that does not count them: they are this long.
            tell(Wheel::Notches(t.by.map(|v| (v / -15.0) as f32)));
        } else if t.by != [0.0; 2] {
            tell(if self.following.replace(true) { Wheel::Follow(by) } else { Wheel::Begin(by) });
        }
        if t.stopped && self.following.replace(false) {
            tell(Wheel::End);
        }
    }

    /// The mouse is at a place of what the desktop says it is on. It counts
    /// where that is in the window: after a change of its size, KWin goes on
    /// saying the same surface until something is pressed, and lets go of,
    /// wherever the mouse is.
    fn moved(&self, d: &Wayland, at: [f64; 2]) {
        let on = self.on.borrow().as_ref().and_then(|(s, w)| Some((*s, w.upgrade()?)));
        let Some((on, w)) = on else { return };
        let at = w.place_of(on, at);
        // What is pressed inside goes with the mouse out of the window.
        let edge = if self.buttons.get() > 0 { None } else { w.edge_at(at) };
        let was = self.beside.replace(edge);
        let known = self.over().is_some();
        if let Some(e) = edge {
            if known {
                *self.over.borrow_mut() = Weak::new();
                d.events.push(w.id, Event::MouseLeft);
            }
            if was != edge {
                self.shape_as(shape(e), w.scale());
            }
            return;
        }
        if !known {
            *self.over.borrow_mut() = Rc::downgrade(&w);
            self.show_cursor(&w);
        }
        d.events.push(w.id, Event::MouseMoved(at.map(|v| v * w.scale())));
    }

    fn left(&self) {
        self.turned.take();
        self.press.set(None);
        self.buttons.set(0);
        self.on.take();
        self.beside.set(None);
        if let (Some(d), Some(w)) = (self.desktop.upgrade(), self.over()) {
            if self.following.replace(false) {
                d.events.push(w.id, Event::Wheel(Wheel::End));
            }
            d.events.push(w.id, Event::MouseLeft);
        }
        *self.over.borrow_mut() = Weak::new();
    }

    /// The one the window wants, if the mouse is on it.
    pub fn show_cursor(&self, w: &Window) {
        let here = std::ptr::eq(self.over.borrow().as_ptr(), w);
        let (Some(p), true) = (self.pointer.get(), here) else { return };
        match w.cursor.get() {
            Some(n) => self.shape_as(n, w.scale()),
            None => p.set_cursor(self.entered.get(), None, 0, 0),
        }
    }

    fn shape_as(&self, n: usize, scale: f64) {
        match (self.shape.get(), self.pointer.get()) {
            (Some(s), _) => s.set_shape(self.entered.get(), cursor::NAMES[n].0),
            (None, Some(p)) => self.draw_cursor(p, n, scale),
            _ => {}
        }
    }

    /// The one of the theme, painted here.
    fn draw_cursor(&self, p: WlPointer, n: usize, scale: f64) {
        let Some(d) = self.desktop.upgrade() else { return };
        let mut picture = self.picture.borrow_mut();
        let c = picture.get_or_insert_with(|| {
            let surface = d.compositor.create_surface();
            let viewport = d.viewporter.map(|v| v.get_viewport(surface));
            Picture { surface, viewport, shown: None, memory: None, point: [0; 2] }
        });
        // Without a viewport it cannot be told that it has more pixels.
        let scale = if c.viewport.is_some() { scale } else { 1.0 };
        let size = (cursor::size() as f64 * scale).round() as u32;
        if c.shown != Some((n, size)) {
            let Some(f) = cursor::find(cursor::NAMES[n].1, size).or_else(|| cursor::find(cursor::NAMES[0].1, size))
            else {
                return;
            };
            let [w, h] = f.size;
            let Ok(mut m) = crate::native::sys::Shared::new(c"a cursor", f.pixels.len() * 4) else { return };
            m.pixels(f.pixels.len()).copy_from_slice(&f.pixels);
            let pool = d.shm.create_pool(std::os::fd::AsFd::as_fd(m.file()), m.size() as i32);
            let b = pool.create_buffer(0, w as i32, h as i32, w as i32 * 4, 0);
            c.surface.attach(Some(b), 0, 0);
            c.surface.damage(0, 0, i32::MAX, i32::MAX);
            if let Some(v) = c.viewport {
                v.set_destination(
                    (w as f64 / scale).round().max(1.0) as i32,
                    (h as f64 / scale).round().max(1.0) as i32,
                );
            }
            c.point = f.point.map(|v| (v as f64 / scale).round() as i32);
            c.surface.commit();
            c.shown = Some((n, size));
            if let Some((_, pool, b)) = c.memory.replace((m, pool, b)) {
                b.destroy();
                pool.destroy();
            }
        }
        p.set_cursor(self.entered.get(), Some(c.surface), c.point[0], c.point[1]);
    }

    // ------------------------------------------------------------ the keyboard
    fn typing(&self) -> Option<Rc<Window>> {
        self.typing.borrow().upgrade()
    }

    fn key_event(&self, e: WlKeyboardEvent) {
        use WlKeyboardEvent as E;
        let Some(d) = self.desktop.upgrade() else { return };
        match e {
            E::Keymap { format, fd, size } => {
                let mut text = vec![0; size as usize];
                let read = std::fs::File::from(fd).read_exact_at(&mut text, 0);
                if let (WlKeyboard::KEYMAP_FORMAT_XKB_V1, Ok(()), Some(k)) =
                    (format, read, &mut *self.layout.borrow_mut())
                {
                    k.set_layout(&text);
                }
                self.held.set(None);
            }
            E::Enter { serial, surface, keys } => {
                let Some(w) = d.window_of(surface) else { return };
                self.done(serial);
                *self.typing.borrow_mut() = Rc::downgrade(&w);
                d.events.push(w.id, Event::Focused(true));
                // Of what was held already only this counts.
                for k in keys.chunks_exact(4).map(|k| u32::from_ne_bytes([k[0], k[1], k[2], k[3]])) {
                    let c = self.layout.borrow_mut().as_mut().and_then(|l| l.key(k + 8, false));
                    if let Some(text) = c.filter(|t| t.chars().all(xkb::is_modifier)) {
                        d.events.push(w.id, Event::Key { plain: text.clone(), text, down: true, repeat: false });
                    }
                }
            }
            E::Leave { serial, .. } => {
                self.done(serial);
                self.unfocus();
            }
            E::Key { serial, key, state, .. } => {
                self.done(serial);
                let (key, down) = (key + 8, state == WlKeyboard::KEY_STATE_PRESSED);
                self.key(&d, key, down, false);
                let goes_on = self.layout.borrow().as_ref().is_some_and(|l| l.repeats(key));
                let (rate, delay) = self.rate.get();
                if down && goes_on && rate > 0 {
                    let every = Duration::from_secs(1) / rate;
                    self.held.set(Some(Held { key, next: Instant::now() + delay, every }));
                } else if !down && self.held.get().is_some_and(|h| h.key == key) {
                    self.held.set(None);
                }
            }
            E::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                let mut layout = self.layout.borrow_mut();
                let Some(l) = &mut *layout else { return };
                l.set_modifiers(mods_depressed, mods_latched, mods_locked, group);
                let m = l.modifiers();
                self.modifiers.set(m);
                if let Some(w) = self.typing() {
                    d.events.push(w.id, Event::Modifiers(m));
                }
            }
            E::RepeatInfo { rate, delay } => {
                self.rate.set((rate.clamp(0, 1000) as u32, Duration::from_millis(delay.max(0) as u64)));
            }
        }
    }

    fn key(&self, d: &Wayland, key: u32, down: bool, repeat: bool) {
        let text = self.layout.borrow_mut().as_mut().and_then(|l| l.key(key, down && !repeat));
        if let (Some(text), Some(w)) = (text, self.typing()) {
            d.events.push(w.id, Event::Key { plain: text.clone(), text, down, repeat });
        }
    }

    fn unfocus(&self) {
        self.held.set(None);
        if let (Some(d), Some(w)) = (self.desktop.upgrade(), self.typing()) {
            d.events.push(w.id, Event::Modifiers(Modifiers::default()));
            d.events.push(w.id, Event::Focused(false));
        }
        *self.typing.borrow_mut() = Weak::new();
    }

    /// When the key that is held has to be told again.
    pub fn next_repeat(&self) -> Option<Instant> {
        self.held.get().map(|h| h.next)
    }
    pub fn repeat(&self) {
        let now = Instant::now();
        let (Some(h), Some(d)) = (self.held.get().filter(|h| h.next <= now), self.desktop.upgrade()) else { return };
        // From now on: the ones there was no time for are not told together.
        self.held.set(Some(Held { next: now + h.every, ..h }));
        self.key(&d, h.key, true, true);
    }

    // ------------------------------------------------------------- the fingers
    fn touch_event(&self, e: WlTouchEvent) {
        use WlTouchEvent as E;
        let Some(d) = self.desktop.upgrade() else { return };
        let tell = |f: &Touching, what| {
            if let Some(w) = f.window.upgrade() {
                let at = f.at.map(|v| v * w.scale());
                d.events.push(w.id, Event::Touch { finger: f.id as u64, what, at });
            }
        };
        let mut all = self.fingers.borrow_mut();
        match e {
            E::Down { serial, surface, id, x, y, .. } => {
                let Some(w) = d.window_of(surface) else { return };
                self.done(serial);
                self.press.set(Some(serial));
                let f = Touching { id, window: Rc::downgrade(&w), at: [x, y] };
                tell(&f, Finger::Down);
                all.push(f);
            }
            E::Up { serial, id, .. } => {
                self.done(serial);
                self.press.set(None);
                if let Some(i) = all.iter().position(|f| f.id == id) {
                    tell(&all.remove(i), Finger::Up);
                }
            }
            E::Motion { id, x, y, .. } => {
                if let Some(f) = all.iter_mut().find(|f| f.id == id) {
                    f.at = [x, y];
                    tell(f, Finger::Moved);
                }
            }
            E::Cancel => {
                drop(all);
                self.lose_fingers();
            }
            _ => {}
        }
    }
    fn lose_fingers(&self) {
        let Some(d) = self.desktop.upgrade() else { return };
        for f in self.fingers.take() {
            if let Some(w) = f.window.upgrade() {
                d.events.push(w.id, Event::Touch { finger: f.id as u64, what: Finger::Lost, at: f.at });
            }
        }
    }

    // --------------------------------------------------------------- the texts
    fn text_event(&self, e: ZwpTextInputV3Event) {
        use ZwpTextInputV3Event as E;
        let (Some(d), Some(t)) = (self.desktop.upgrade(), self.text.get()) else { return };
        match e {
            E::Enter { surface } => {
                let Some(w) = d.window_of(surface) else { return };
                *self.writing.borrow_mut() = Rc::downgrade(&w);
                if w.writing.get().is_some() {
                    self.write_in(&w, false);
                }
            }
            E::Leave { .. } => {
                t.disable();
                t.commit();
                let w = self.writing.take().upgrade();
                if let Some(w) = w.filter(|_| std::mem::take(&mut *self.draft.borrow_mut()).shown) {
                    d.events.push(w.id, Event::Compose(String::new(), None));
                }
            }
            E::PreeditString { text, cursor_begin, cursor_end } => {
                self.draft.borrow_mut().compose = Some((text, [cursor_begin, cursor_end]));
            }
            E::CommitString { text } => self.draft.borrow_mut().commit = Some(text),
            // It is not told what is around, so that nothing of it is deleted.
            E::DeleteSurroundingText { .. } => {}
            E::Done { .. } => {
                let mut draft = self.draft.borrow_mut();
                let (compose, commit) = (draft.compose.take(), draft.commit.take());
                let compose = compose.filter(|c| !c.0.is_empty());
                let was = std::mem::replace(&mut draft.shown, compose.is_some());
                let Some(w) = self.writing.borrow().upgrade() else { return };
                let tell = |e| d.events.push(w.id, e);
                if was && (compose.is_none() || commit.is_some()) {
                    tell(Event::Compose(String::new(), None));
                }
                if let Some(t) = commit.filter(|t| !t.is_empty()) {
                    tell(Event::Commit(t));
                }
                if let Some((text, at)) = compose {
                    let at = at.map(|v| usize::try_from(v).ok().filter(|v| text.is_char_boundary(*v)));
                    tell(Event::Compose(text, at[0].zip(at[1])));
                }
            }
        }
    }

    /// Where the window writes changed. `again`: it was writing already.
    pub fn write_in(&self, w: &Window, again: bool) {
        let here = std::ptr::eq(self.writing.borrow().as_ptr(), w);
        let (Some(t), true) = (self.text.get(), here) else { return };
        match w.writing.get() {
            Some(at) => {
                if !again {
                    t.enable();
                    t.set_content_type(ZwpTextInputV3::CONTENT_HINT_NONE, ZwpTextInputV3::CONTENT_PURPOSE_NORMAL);
                }
                let [x, y, width, height] = at.map(|v| (v / w.scale()).round() as i32);
                t.set_cursor_rectangle(x, y, width.max(1), height.max(1));
            }
            None => t.disable(),
        }
        t.commit();
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.has(0);
        self.text.get().iter().for_each(|t| t.destroy());
        if let Some(c) = self.picture.take() {
            c.viewport.iter().for_each(|v| v.destroy());
            c.surface.destroy();
            if let Some((_, pool, b)) = c.memory {
                b.destroy();
                pool.destroy();
            }
        }
        self.data.end();
        self.it.release();
    }
}
