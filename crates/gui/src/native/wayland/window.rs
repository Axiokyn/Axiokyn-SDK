//! A window: its size and its scale, which are what the desktop says, and
//! when it can be painted.

use super::Wayland;
use super::edges::Edges;
use crate::gpu;
use crate::native::{Attributes, Edge, Event, Held, Id, Size, Stuck, next_id};
use axiokyn_base::wayland::client::Object;
use axiokyn_base::wayland::protocol::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// What it is for the desktop.
enum Role {
    Free {
        top: XdgToplevel,
        xdg: XdgSurface,
        frame: Option<ZxdgToplevelDecorationV1>,
    },
    /// To an edge of the screen.
    Stuck(ZwlrLayerSurfaceV1),
}

pub struct Window {
    pub id: Id,
    pub(super) surface: WlSurface,
    role: Role,
    stuck: Cell<Stuck>,
    viewport: Option<WpViewport>,
    fraction: Option<WpFractionalScaleV1>,
    exported: Option<ZxdgExportedV2>,
    /// What is behind it is blurred.
    effect: Cell<Option<ExtBackgroundEffectSurfaceV1>>,
    /// What the desktop calls it, for other programs.
    called: RefCell<String>,
    transparent: bool,
    edges: Option<Edges>,
    /// It is asked for without the frame of the desktop.
    bare: bool,
    clean: bool,
    /// Whoever uses it may change its size.
    resizable: Cell<bool>,

    scale: Cell<f64>,
    /// The scale it would have in each screen is a whole number, unless the
    /// desktop says another one.
    whole: Cell<Option<i32>>,
    outputs: RefCell<Vec<WlOutput>>,
    /// How it was asked for: its scale is not known until the desktop answers.
    asked: Cell<Option<Attributes>>,
    /// In units, now and when nothing holds it.
    size: Cell<[i32; 2]>,
    free: Cell<[i32; 2]>,
    held: Cell<Held>,
    limits: Cell<[[i32; 2]; 2]>,
    /// There is no room for a larger one.
    room: Cell<[i32; 2]>,
    /// The sizes it left by itself since the desktop last said another. The
    /// desktop repeats the one it knows with each change of state, and that
    /// may be one of these: it is not asking to go back to it.
    before: RefCell<Vec<[i32; 2]>>,

    /// What the desktop is saying, until it ends.
    coming: Cell<Option<([i32; 2], Held)>>,
    ready: Cell<bool>,
    /// The desktop waits for a frame of this size.
    unanswered: Cell<Option<u32>>,
    /// The next frame has another size, or another scale.
    reshaped: Cell<bool>,
    /// The desktop was told of a frame and has not shown it yet.
    showing: Cell<Option<WlCallback>>,
    paint: Cell<bool>,

    pub(super) cursor: Cell<Option<usize>>,
    pub(super) writing: Cell<Option<[f64; 4]>>,
    /// It keeps the connection until the end.
    pub(super) desktop: Rc<Wayland>,
}

impl Role {
    fn free(d: &Wayland, surface: WlSurface, a: &Attributes) -> Self {
        let xdg = d.shell.get_xdg_surface(surface);
        let top = xdg.get_toplevel();
        let frame = d.frames.map(|f| f.get_toplevel_decoration(top));
        if let Some(f) = frame {
            f.set_mode(if a.frame {
                ZxdgToplevelDecorationV1::MODE_SERVER_SIDE
            } else {
                ZxdgToplevelDecorationV1::MODE_CLIENT_SIDE
            });
        }
        top.set_title(&a.title);
        top.set_app_id(&a.id);
        if a.maximized {
            top.set_maximized();
        }
        Self::Free { top, xdg, frame }
    }
}

/// A limit of no limit.
const NONE: i32 = 0;

fn whole(s: [f64; 2]) -> [i32; 2] {
    s.map(|v| v.round().clamp(0.0, i32::MAX as f64) as i32)
}

impl Window {
    pub fn new(desktop: Rc<Wayland>, a: Attributes) -> Rc<Self> {
        let d = &*desktop;
        let surface = d.compositor.create_surface();
        let role = match a.stuck.and(d.layers) {
            Some(l) => Role::Stuck(l.get_layer_surface(surface, None, ZwlrLayerShellV1::LAYER_TOP, &a.id)),
            None => Role::free(d, surface, &a),
        };
        let viewport = d.viewporter.map(|v| v.get_viewport(surface));
        // Without a viewport a part of a pixel cannot be told.
        let fraction = d.fractions.filter(|_| viewport.is_some()).map(|f| f.get_fractional_scale(surface));
        let exported = d.exporter.filter(|_| matches!(role, Role::Free { .. })).map(|e| e.export_toplevel(surface));
        let edges = (a.clean_edges || !a.frame) && matches!(role, Role::Free { .. });
        let edges = edges.then(|| Edges::new(d, surface)).flatten();
        let size = a.size.map_or([800, 600], |s| whole(s.units(1.0)));
        let w = Rc::new(Self {
            id: next_id(),
            surface,
            role,
            stuck: Cell::new(a.stuck.unwrap_or_default()),
            viewport,
            fraction,
            exported,
            effect: Cell::default(),
            called: RefCell::default(),
            transparent: a.transparent,
            edges,
            bare: !a.frame,
            clean: a.clean_edges,
            resizable: Cell::new(a.resizable),
            scale: Cell::new(1.0),
            whole: Cell::default(),
            outputs: RefCell::default(),
            asked: Cell::default(),
            size: Cell::new(size),
            free: Cell::new(size),
            held: Cell::default(),
            limits: Cell::default(),
            room: Cell::default(),
            before: RefCell::default(),
            coming: Cell::default(),
            ready: Cell::default(),
            unanswered: Cell::default(),
            reshaped: Cell::new(true),
            showing: Cell::default(),
            paint: Cell::default(),
            cursor: Cell::new(Some(0)),
            writing: Cell::default(),
            desktop: desktop.clone(),
        });
        w.keep_limits(a.least, a.most, a.resizable);
        w.listen();
        if let Some((s, token)) = desktop.activation.zip(a.token.as_ref()) {
            s.activate(token, surface);
        }
        // The desktop answers with how it wants it.
        w.stick();
        surface.commit();
        w.asked.set(Some(a));
        w
    }

    fn listen(self: &Rc<Self>) {
        fn hears<E>(me: &Weak<Window>, f: impl Fn(&Window, E) + 'static) -> impl Fn(E) + 'static {
            let me = me.clone();
            move |e| {
                if let Some(w) = me.upgrade() {
                    f(&w, e);
                }
            }
        }
        let me = &Rc::downgrade(self);
        self.surface.listen(hears(me, |w, e| match e {
            WlSurfaceEvent::Enter { output: Some(o) } => {
                w.outputs.borrow_mut().push(o);
                w.read_scale();
                // Its screen has another rate, perhaps.
                w.tell(Event::Moved);
            }
            WlSurfaceEvent::Leave { output: Some(o) } => w.left(o),
            WlSurfaceEvent::PreferredBufferScale { factor } => {
                w.whole.set(Some(factor.max(1)));
                w.read_scale();
            }
            _ => {}
        }));
        let (top, xdg) = match self.role {
            Role::Free { top, xdg, .. } => (top, xdg),
            Role::Stuck(l) => {
                l.listen(hears(me, |w, e| match e {
                    ZwlrLayerSurfaceV1Event::Configure { serial, width, height } => {
                        w.coming.set(Some(([width as i32, height as i32], Held::default())));
                        w.configure(serial);
                    }
                    ZwlrLayerSurfaceV1Event::Closed => {
                        w.ready.set(true);
                        w.tell(Event::Gone);
                    }
                }));
                return;
            }
        };
        xdg.listen(hears(me, |w, XdgSurfaceEvent::Configure { serial }| w.configure(serial)));
        top.listen(hears(me, |w, e| match e {
            XdgToplevelEvent::Configure { width, height, states } => {
                let has = |s: u32| states.chunks_exact(4).any(|c| c == s.to_ne_bytes());
                let sides = [
                    XdgToplevel::STATE_TILED_TOP,
                    XdgToplevel::STATE_TILED_BOTTOM,
                    XdgToplevel::STATE_TILED_LEFT,
                    XdgToplevel::STATE_TILED_RIGHT,
                ];
                let held = Held {
                    maximized: has(XdgToplevel::STATE_MAXIMIZED),
                    full: has(XdgToplevel::STATE_FULLSCREEN),
                    sides: sides.map(has),
                };
                w.coming.set(Some(([width, height], held)));
            }
            XdgToplevelEvent::ConfigureBounds { width, height } => w.room.set([width, height]),
            XdgToplevelEvent::Close => w.tell(Event::Close),
            XdgToplevelEvent::WmCapabilities { .. } => {}
        }));
        if let Some(e) = self.exported {
            e.listen(hears(me, |w, ZxdgExportedV2Event::Handle { handle }| *w.called.borrow_mut() = handle));
        }
        if let Some(f) = self.fraction {
            f.listen(hears(me, |w, WpFractionalScaleV1Event::PreferredScale { scale }| {
                w.set_scale(scale as f64 / 120.0);
            }));
        }
    }

    pub(super) fn tell(&self, e: Event) {
        self.desktop.events.push(self.id, e);
    }

    // ---------------------------------------------------- the size and the scale
    pub(super) fn left(&self, o: WlOutput) {
        self.outputs.borrow_mut().retain(|x| *x != o);
        self.read_scale();
    }

    /// Where the desktop has no parts of a pixel: the one it says, or the one
    /// of the finest of the screens the window is on.
    pub(super) fn read_scale(&self) {
        if self.fraction.is_some() || self.surface.0.version() < 3 {
            return;
        }
        let all = self.desktop.outputs.borrow();
        let on = self.outputs.borrow();
        let finest = all.iter().filter(|o| on.contains(&o.it)).map(|o| o.scale.get()).max();
        if let Some(s) = self.whole.get().or(finest) {
            self.set_scale(s as f64);
        }
    }

    fn set_scale(&self, scale: f64) {
        if scale <= 0.0 || self.scale.replace(scale) == scale {
            return;
        }
        self.reshaped.set(true);
        if self.ready.get() {
            self.tell(Event::Scaled(scale));
            self.tell(Event::Resized(self.pixels()));
        }
    }

    pub fn pixels(&self) -> [u32; 2] {
        self.size.get().map(|v| (v as f64 * self.scale.get()).round() as u32)
    }
    pub fn scale(&self) -> f64 {
        self.scale.get()
    }
    pub fn refresh(&self) -> Option<u32> {
        let all = self.desktop.outputs.borrow();
        let on = self.outputs.borrow();
        let rates = all.iter().filter(|o| on.contains(&o.it)).filter_map(|o| u32::try_from(o.refresh.get()).ok());
        rates.filter(|r| *r > 0).max()
    }

    /// The desktop has said how it wants it.
    fn configure(&self, serial: u32) {
        let first = !self.ready.replace(true);
        let old = (self.size.get(), self.held.get());
        let (size, held) = self.coming.take().unwrap_or(old);
        self.held.set(held);
        let fixed = held.is_held();
        if let Some(a) = self.asked.take() {
            if let Some(s) = a.size {
                self.free.set(whole(s.units(self.scale.get())));
            }
            self.keep_limits(a.least, a.most, a.resizable);
        }
        let mut new = self.free.get();
        if !fixed && first {
            let room = self.room.get();
            new = [0, 1].map(|i| if room[i] > 0 { new[i].min(room[i]) } else { new[i] });
        }
        if fixed || !self.before.borrow().contains(&size) {
            self.before.borrow_mut().clear();
            new = [0, 1].map(|i| if size[i] > 0 { size[i] } else { new[i] });
        }
        if !fixed && !self.is_stuck() {
            new = self.within(new);
            self.free.set(new);
        }
        self.size.set(new);
        if fixed != old.1.is_held() {
            // Its edges can no longer be taken, or they can again.
            self.reshaped.set(true);
        }
        if first || new != old.0 || self.unanswered.get().is_some() {
            // It is answered with a frame of that size (said twice before it
            // is painted, too: what there is still has the size before).
            self.unanswered.set(Some(serial));
            self.reshaped.set(true);
        } else {
            self.answer(serial);
            self.unanswered.set(None);
            self.surface.commit();
        }
        if !first && (new, held) != old {
            self.tell(Event::Resized(self.pixels()));
        }
    }

    fn within(&self, s: [i32; 2]) -> [i32; 2] {
        let [least, most] = self.limits.get();
        [0, 1].map(|i| {
            let s = if most[i] == NONE { s[i] } else { s[i].min(most[i]) };
            s.max(least[i]).max(1)
        })
    }

    fn keep_limits(&self, least: Option<Size>, most: Option<Size>, resizable: bool) {
        // Between both, so that one of them does not leave out the other.
        let units = |s: Option<Size>| s.map_or([NONE; 2], |s| s.units(self.scale.get()).map(|v| v.ceil() as i32));
        let (mut least, mut most) = (units(least), units(most));
        most = [0, 1].map(|i| if most[i] == NONE { NONE } else { most[i].max(least[i]) });
        if !resizable {
            let s = self.free.get();
            least = [0, 1].map(|i| if least[i] == NONE { s[i] } else { least[i] });
            most = [0, 1].map(|i| if most[i] == NONE { s[i].max(least[i]) } else { most[i] });
        }
        if self.resizable.replace(resizable) != resizable {
            self.reshaped.set(true);
        }
        if self.limits.replace([least, most]) != [least, most] {
            if let Role::Free { top, .. } = self.role {
                top.set_min_size(least[0], least[1]);
                top.set_max_size(most[0], most[1]);
            }
        }
    }

    pub fn set_limits(&self, least: Option<Size>, most: Option<Size>, resizable: bool) {
        self.keep_limits(least, most, resizable);
        self.surface.commit();
    }

    pub fn ask_size(&self, size: Size) -> Option<[u32; 2]> {
        let mut new = whole(size.units(self.scale.get()));
        if !self.is_stuck() {
            let room = self.room.get();
            new = [0, 1].map(|i| if room[i] > 0 { new[i].min(room[i]) } else { new[i] });
        }
        new = self.within(new);
        self.free.set(new);
        if self.is_stuck() {
            self.stick();
            self.surface.commit();
            let level = self.stuck.get().is_level();
            if self.stuck.get().along {
                new[usize::from(!level)] = self.size.get()[usize::from(!level)];
            }
        }
        if !self.held.get().is_held() && self.size.get() != new {
            let mut before = self.before.borrow_mut();
            before.retain(|s| *s != new);
            before.push(self.size.replace(new));
            self.reshaped.set(true);
        }
        Some(self.pixels())
    }

    // ------------------------------------------------------------ to the desktop
    pub(super) fn is_ready(&self) -> bool {
        self.ready.get()
    }
    pub fn is_maximized(&self) -> bool {
        self.held.get().maximized
    }
    pub fn held(&self) -> Held {
        self.held.get()
    }
    fn top(&self) -> Option<XdgToplevel> {
        match self.role {
            Role::Free { top, .. } => Some(top),
            Role::Stuck(_) => None,
        }
    }
    pub fn known_as(&self) -> String {
        let called = self.called.borrow();
        if called.is_empty() { String::new() } else { format!("wayland:{called}") }
    }
    pub fn is_stuck(&self) -> bool {
        self.top().is_none()
    }
    fn answer(&self, serial: u32) {
        match self.role {
            Role::Free { xdg, .. } => xdg.ack_configure(serial),
            Role::Stuck(l) => l.ack_configure(serial),
        }
    }

    pub fn set_stuck(&self, how: Stuck) {
        if self.stuck.replace(how) != how && self.is_stuck() {
            self.stick();
            self.surface.commit();
        }
    }
    /// Says where it goes and how large it is.
    fn stick(&self) {
        use ZwlrLayerSurfaceV1 as L;
        let Role::Stuck(l) = self.role else { return };
        let (s, mut size) = (self.stuck.get(), self.free.get());
        let (edge, sides) = match (s.is_level(), s.is_first()) {
            (true, true) => (L::ANCHOR_TOP, L::ANCHOR_LEFT | L::ANCHOR_RIGHT),
            (true, false) => (L::ANCHOR_BOTTOM, L::ANCHOR_LEFT | L::ANCHOR_RIGHT),
            (false, true) => (L::ANCHOR_LEFT, L::ANCHOR_TOP | L::ANCHOR_BOTTOM),
            (false, false) => (L::ANCHOR_RIGHT, L::ANCHOR_TOP | L::ANCHOR_BOTTOM),
        };
        let deep = usize::from(s.is_level());
        if s.along {
            // The desktop says it.
            size[1 - deep] = 0;
        }
        l.set_anchor(edge | if s.along { sides } else { 0 });
        l.set_size(size[0] as u32, size[1] as u32);
        // Only the one of its edge counts.
        let gap = s.gap.round() as i32;
        l.set_margin(gap, gap, gap, gap);
        l.set_exclusive_zone(if s.reserves { size[deep] } else { 0 });
        l.set_keyboard_interactivity(match () {
            _ if !s.keys => L::KEYBOARD_INTERACTIVITY_NONE,
            _ if l.0.version() < 4 => L::KEYBOARD_INTERACTIVITY_EXCLUSIVE,
            _ => L::KEYBOARD_INTERACTIVITY_ON_DEMAND,
        });
    }

    pub fn set_title(&self, title: &str) {
        self.top().iter().for_each(|t| t.set_title(title));
    }
    pub fn set_maximized(&self, on: bool) {
        match self.top() {
            Some(t) if on => t.set_maximized(),
            Some(t) => t.unset_maximized(),
            None => {}
        }
    }
    pub fn set_full(&self, on: bool) {
        match self.top() {
            Some(t) if on => t.set_fullscreen(None),
            Some(t) => t.unset_fullscreen(),
            None => {}
        }
    }
    pub fn set_blur(&self, parts: Option<&[[i32; 4]]>) -> bool {
        let Some(effects) = self.desktop.effects else { return false };
        match parts {
            Some(parts) => {
                let e = self.effect.get().unwrap_or_else(|| effects.get_background_effect(self.surface));
                self.effect.set(Some(e));
                let all = self.desktop.compositor.create_region();
                parts.iter().for_each(|[x, y, w, h]| all.add(*x, *y, *w, *h));
                e.set_blur_region(Some(all));
                all.destroy();
            }
            None => self.effect.take().iter().for_each(|e| e.destroy()),
        }
        true
    }
    pub fn set_minimized(&self, on: bool) {
        // It comes back only from the bar of the desktop.
        self.top().iter().filter(|_| on).for_each(|t| t.set_minimized());
    }

    pub fn set_cursor(&self, cursor: Option<usize>) {
        if self.cursor.replace(cursor) != cursor {
            if let Some(s) = self.desktop.seat() {
                s.show_cursor(self);
            }
        }
    }
    pub fn set_writing(&self, at: Option<[f64; 4]>) {
        let old = self.writing.replace(at);
        if old != at {
            if let Some(s) = self.desktop.seat() {
                s.write_in(self, old.is_some());
            }
        }
    }

    /// The mouse, or the finger, is still down.
    pub fn drag(&self) {
        if let Some((top, (seat, serial))) = self.top().zip(self.desktop.seat().and_then(|s| s.pressed())) {
            top.drag(seat, serial);
            self.tell(Event::MouseTaken);
        }
    }
    pub fn show_menu(&self, [x, y]: [f64; 2]) {
        if let Some((top, (seat, serial))) = self.top().zip(self.desktop.seat().and_then(|s| s.pressed())) {
            let [x, y] = [x, y].map(|v| (v / self.scale()).round() as i32);
            top.show_window_menu(seat, serial, x, y);
            self.tell(Event::MouseTaken);
        }
    }
    /// Files go with it, to other programs too.
    pub fn drag_files(&self, all: &[PathBuf]) {
        let seat = self.desktop.seat();
        let going = seat.and_then(|s| Some(s.data.drag_files(&self.desktop, self, s.pressed()?.1, all)));
        self.tell(if going == Some(true) { Event::MouseTaken } else { Event::FilesTaken(false) });
    }
    pub fn drag_edge(&self, e: Edge) {
        use XdgToplevel as T;
        let e = match e {
            Edge::Top => T::RESIZE_EDGE_TOP,
            Edge::Bottom => T::RESIZE_EDGE_BOTTOM,
            Edge::Left => T::RESIZE_EDGE_LEFT,
            Edge::Right => T::RESIZE_EDGE_RIGHT,
            Edge::TopLeft => T::RESIZE_EDGE_TOP_LEFT,
            Edge::TopRight => T::RESIZE_EDGE_TOP_RIGHT,
            Edge::BottomLeft => T::RESIZE_EDGE_BOTTOM_LEFT,
            Edge::BottomRight => T::RESIZE_EDGE_BOTTOM_RIGHT,
        };
        if let Some((top, (seat, serial))) = self.top().zip(self.desktop.seat().and_then(|s| s.pressed())) {
            top.resize(seat, serial, e);
            self.tell(Event::MouseTaken);
        }
    }
    /// It is its own, or a strip around it.
    pub(super) fn has(&self, s: WlSurface) -> bool {
        self.surface == s || self.edges.as_ref().is_some_and(|e| e.place(s).is_some())
    }
    /// Where a place of one of those is in the window, in units.
    pub(super) fn place_of(&self, s: WlSurface, [x, y]: [f64; 2]) -> [f64; 2] {
        let [left, top] = self.edges.as_ref().and_then(|e| e.place(s)).unwrap_or_default();
        [x + left, y + top]
    }
    /// The edge that is there, if it is out of the window.
    pub(super) fn edge_at(&self, at: [f64; 2]) -> Option<Edge> {
        self.edges.as_ref()?.edge(at, self.size.get())
    }

    pub fn raise(&self, token: Option<String>) {
        let Some(a) = self.desktop.activation else { return };
        if let Some(t) = token {
            return a.activate(&t, self.surface);
        }
        // One that nobody gave: the desktop does not bring it to the front,
        // but marks it.
        let asked = a.get_activation_token();
        asked.set_surface(self.surface);
        let surface = Rc::downgrade(&self.desktop);
        let mine = self.surface;
        asked.listen(move |XdgActivationTokenV1Event::Done { token }| {
            // It may have gone meanwhile.
            if surface.upgrade().is_some_and(|d| d.window_of(Some(mine)).is_some()) {
                a.activate(&token, mine);
            }
            asked.destroy();
        });
        asked.commit();
    }

    pub fn let_pass(&self, then: impl FnOnce(Option<String>) + 'static) {
        let (Some(a), Some(seat)) = (self.desktop.activation, self.desktop.seat()) else { return then(None) };
        let asked = a.get_activation_token();
        asked.set_serial(seat.serial.get(), seat.it);
        asked.set_surface(self.surface);
        let then = Cell::new(Some(then));
        asked.listen(move |XdgActivationTokenV1Event::Done { token }| {
            if let Some(f) = then.take() {
                f(Some(token));
            }
            asked.destroy();
        });
        asked.commit();
    }

    pub fn place(&self) -> (gpu::Desktop, gpu::Place) {
        let it = Object::from(self.surface).0.as_ptr();
        (gpu::Desktop::Wayland(self.desktop.display.pointer()), gpu::Place::Wayland(it))
    }

    // --------------------------------------------------------------- the frames
    pub fn ask_paint(&self) {
        self.paint.set(true);
    }
    /// It was asked for, and the desktop took the last one.
    pub(super) fn wants_paint(&self) -> bool {
        self.paint.get() && self.showing.get().is_none()
    }
    pub(super) fn paints(&self) -> bool {
        self.wants_paint() && self.paint.take()
    }

    /// What goes with the next frame is said before it.
    pub fn before_showing(self: &Rc<Self>) {
        if let Some(serial) = self.unanswered.take() {
            self.answer(serial);
        }
        if self.reshaped.replace(false) {
            let [w, h] = self.size.get();
            if let Role::Free { xdg, .. } = self.role {
                xdg.set_window_geometry(0, 0, w, h);
            }
            match self.viewport {
                Some(v) => v.set_destination(w, h),
                None if self.surface.0.version() >= 3 => self.surface.set_buffer_scale(self.scale.get() as i32),
                None => {}
            }
            let taken = self.bare && self.resizable.get() && !self.held.get().is_held();
            self.edges.iter().for_each(|e| e.fit(&self.desktop, [w, h], taken, self.clean));
            if !self.transparent {
                let all = self.desktop.compositor.create_region();
                all.add(0, 0, w, h);
                self.surface.set_opaque_region(Some(all));
                all.destroy();
            }
        }
        self.not_shown();
        let (frame, me) = (self.surface.frame(), Rc::downgrade(self));
        frame.listen(move |_| {
            if let Some(w) = me.upgrade() {
                w.not_shown();
            }
        });
        self.showing.set(Some(frame));
    }
    /// The last one, or there is no way to know.
    pub fn not_shown(&self) {
        if let Some(c) = self.showing.take() {
            c.forget();
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(s) = self.desktop.seat() {
            s.forget(self);
        }
        self.not_shown();
        self.edges.take();
        self.effect.take().iter().for_each(|e| e.destroy());
        self.fraction.iter().for_each(|f| f.destroy());
        self.exported.iter().for_each(|e| e.destroy());
        self.viewport.iter().for_each(|v| v.destroy());
        match self.role {
            Role::Free { top, xdg, frame } => {
                frame.iter().for_each(|f| f.destroy());
                top.destroy();
                xdg.destroy();
            }
            Role::Stuck(l) => l.destroy(),
        }
        self.surface.destroy();
        let _ = self.desktop.display.flush();
    }
}
