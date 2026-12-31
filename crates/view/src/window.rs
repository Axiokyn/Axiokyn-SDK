//! A window: what it shows, what is remembered from one frame to the next, and
//! who hears the mouse and the keys.

use crate::app::{App, AppContext, WindowAppearance, WindowId};
use crate::component::input::{FieldNews, Link};
use crate::design::{self, ViewWindow};
use crate::element::{Act, AnyView, ElementId, ExternalPaths, Path};
use crate::events::{
    ClickEvent, DispatchPhase, DragMoveEvent, FocusHandle, FocusId, KeyDownEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollWheelEvent, actions,
};
use crate::frame::{Front, Spot, Wheel};
use crate::geometry::{Bounds, Pixels, Point, Size, point, px, size};
use crate::list;
use crate::paint::{PaintQuad, Painter, is_at};
use crate::platform::WindowBounds;
use crate::stage::Seen;
use crate::{CursorStyle, color::Background};
use gui::input::key;
use gui::pieces::Piece;
use gui::pointer::{self, Turn};
use gui::{Handle, Model, RowList};
use std::any::{Any, TypeId};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The mouse has to be still this long for something to be said about what is
/// under it.
const TIP: Duration = Duration::from_millis(500);
/// Two presses are one after the other within this time and this far.
const TWICE: Duration = Duration::from_millis(500);
const NEAR: f32 = 10.0;
/// How far a step of the wheel goes, for the engine.
const STEP: f32 = 60.0;

type OnMouse = Rc<dyn Fn(&dyn Any, DispatchPhase, &mut Window, &mut App)>;

/// What is said about something, and where.
pub(crate) struct Tip {
    path: Path,
    pub at: [f32; 2],
    pub shown: Option<AnyView>,
    /// Something was pressed: it says no more until the mouse leaves.
    hushed: bool,
}

struct Kept {
    frame: u32,
    value: Box<dyn Any>,
}

pub struct Window {
    id: WindowId,
    pub(crate) ui: ViewWindow,
    layers: Rc<RowList<design::Layer>>,
    fields: Vec<Rc<RowList<design::Field>>>,
    /// What each layer is made of now.
    painted: Vec<Vec<Piece>>,
    wants_texts: bool,
    root: Option<AnyView>,
    pub(crate) over: bool,
    dirty: Cell<bool>,
    /// It has to be drawn again after this one, as something moves.
    pub(crate) again: bool,
    pub(crate) zoom: f32,
    /// In the units of the app.
    pub(crate) size: [f32; 2],
    /// Pixels of the screen in one of those.
    pub(crate) scale: f32,
    pub(crate) start: Instant,

    kept: HashMap<(Path, TypeId), Kept>,
    pub(crate) frame: u32,
    /// Who is being made now.
    pub(crate) path: Path,
    pub(crate) painter: Painter,
    pub(crate) spots: Vec<Spot>,
    pub(crate) front: Vec<Front>,
    on_mouse: Vec<(TypeId, OnMouse)>,

    pub(crate) mouse: Option<[f32; 2]>,
    pub(crate) modifiers: Modifiers,
    held: Option<MouseButton>,
    /// The spots under the mouse, the one on top first.
    hot: Vec<usize>,
    hovered: HashSet<Path>,
    /// Where the button went down, the innermost first.
    downs: Vec<(Path, MouseDownEvent)>,
    last_down: Option<(Instant, [f32; 2], MouseButton, usize)>,
    /// The engine has the mouse until the button is let go.
    in_field: bool,
    /// The mouse was over a field.
    on_field: bool,
    cursor: Option<u32>,
    pub(crate) tip: Option<Tip>,
    pub(crate) dropping: Option<ExternalPaths>,
    /// The last thing that was used is the keyboard.
    by_keys: bool,

    focus: Option<FocusId>,
    focused_times: i32,
    /// Who was told that it has the keys.
    told_focus: Option<FocusId>,
    pub(crate) links: Vec<Link>,

    wheel_step: f32,
    pub(crate) active: bool,
    pub(crate) appearance: WindowAppearance,
    pub(crate) resizable: bool,
    restored: Option<Bounds<Pixels>>,
    should_close: Option<Box<dyn FnMut(&mut Window, &mut App) -> bool>>,
}

/// Something `Window::on_mouse_event` can hear.
pub trait MouseEvent: 'static {}
impl MouseEvent for MouseDownEvent {}
impl MouseEvent for MouseUpEvent {}
impl MouseEvent for MouseMoveEvent {}

impl Window {
    pub(crate) fn new(id: WindowId, ui: ViewWindow) -> Self {
        let layers = Rc::new(RowList::default());
        ui.set_layers(gui::AnyRows::from(layers.clone() as Rc<dyn Model<Data = design::Layer>>));
        Self {
            id,
            layers,
            fields: Vec::new(),
            painted: Vec::new(),
            wants_texts: false,
            root: None,
            over: false,
            dirty: Cell::new(true),
            again: false,
            zoom: 1.0,
            size: [0.0; 2],
            scale: 1.0,
            start: gui::timer::now(),
            kept: HashMap::new(),
            frame: 0,
            path: Path::default(),
            painter: Painter::new([0.0; 2], 1.0, 1.0),
            spots: Vec::new(),
            front: Vec::new(),
            on_mouse: Vec::new(),
            mouse: None,
            modifiers: Modifiers::default(),
            held: None,
            hot: Vec::new(),
            hovered: HashSet::new(),
            downs: Vec::new(),
            last_down: None,
            in_field: false,
            on_field: false,
            cursor: None,
            tip: None,
            dropping: None,
            by_keys: false,
            focus: None,
            focused_times: 0,
            told_focus: None,
            links: Vec::new(),
            wheel_step: STEP,
            active: false,
            appearance: WindowAppearance::default(),
            resizable: true,
            restored: None,
            should_close: None,
            ui,
        }
    }

    pub fn id(&self) -> WindowId {
        self.id
    }
    pub(crate) fn set_root(&mut self, v: AnyView) {
        self.root = Some(v);
        self.dirty();
    }
    pub fn root(&self) -> Option<AnyView> {
        self.root.clone()
    }

    // ------------------------------------------------------------ frames

    /// What it shows is not what it should.
    pub(crate) fn dirty(&self) {
        self.dirty.set(true);
        self.ui.window().ask_frame();
    }
    pub fn refresh(&mut self) {
        self.dirty();
    }
    /// It is drawn again with the next frame of the screen.
    pub fn request_animation_frame(&mut self) {
        self.again = true;
        self.dirty();
    }

    /// The window is about to be painted.
    pub(crate) fn prepare(&mut self, cx: &mut App) {
        let w = self.ui.window();
        let zoom = self.zoom;
        let now = (w.logical_size().map(|v| v / zoom), w.scale() * zoom);
        if self.dirty.get() || now != (self.size, self.scale) {
            self.redraw(cx);
        }
    }

    pub(crate) fn redraw(&mut self, cx: &mut App) {
        if self.over {
            return;
        }
        let mut before = Vec::new();
        // The first thing a view does may be to say how large everything is.
        for _ in 0..3 {
            let zoom = self.zoom;
            let w = self.ui.window();
            self.size = w.logical_size().map(|v| v / zoom);
            self.scale = w.scale() * zoom;
            self.dirty.set(false);
            self.again = false;
            self.frame = self.frame.wrapping_add(1);
            self.on_mouse.clear();
            before.append(&mut self.links);
            self.painter = Painter::new(self.size, zoom, self.scale);
            self.painter.texts = self.wants_texts.then(Vec::new);
            let done = match self.root.clone() {
                Some(root) => self.draw(root, cx),
                None => true,
            };
            if done {
                break;
            }
        }
        let now = self.frame;
        self.kept.retain(|_, k| k.frame == now);
        self.commit();
        self.tell_focus(&before, cx);
        self.point(cx);
        if self.again {
            self.dirty();
        }
    }

    /// Gives the engine what is not as it was.
    fn commit(&mut self) {
        let layers = std::mem::take(&mut self.painter.layers);
        let size = self.ui.window().logical_size().map(|v| v.ceil().max(1.0) as u32);
        let count = layers.len();
        for (i, l) in layers.into_iter().enumerate() {
            let fields = l.fields;
            if i == self.fields.len() {
                let rows = Rc::new(RowList::from(fields));
                let scene = gui::Image::from_pieces(size, l.pieces.clone().into());
                self.layers.push(design::Layer { scene, fields: (rows.clone() as Rc<dyn Model<Data = _>>).into() });
                self.fields.push(rows);
                self.painted.push(l.pieces);
                continue;
            }
            let row = self.layers.row_at(i).filter(|r| r.scene.dims() != size || self.painted[i] != l.pieces);
            if let Some(mut row) = row {
                row.scene = gui::Image::from_pieces(size, l.pieces.clone().into());
                self.painted[i] = l.pieces;
                self.layers.put_row(i, row);
            }
            // The ones that stay are the same rows, so they do not lose what
            // is being written.
            let rows = &self.fields[i];
            for (k, f) in fields.iter().enumerate() {
                while rows.row_at(k).is_some_and(|r| r.id != f.id && !fields[k..].iter().any(|f| f.id == r.id)) {
                    rows.remove(k);
                }
                match rows.row_at(k) {
                    Some(r) if r.id == f.id => {
                        if r != *f {
                            rows.put_row(k, f.clone());
                        }
                    }
                    _ => rows.insert(k, f.clone()),
                }
            }
            while rows.row_count() > fields.len() {
                rows.remove(rows.row_count() - 1);
            }
        }
        while self.fields.len() > count {
            self.layers.remove(self.fields.len() - 1);
            self.fields.pop();
            self.painted.pop();
        }
        self.let_go();
    }

    /// The texts that are seen, the ones on top the last.
    pub(crate) fn texts(&mut self, cx: &mut App) -> Vec<Seen> {
        self.wants_texts = true;
        self.redraw(cx);
        self.wants_texts = false;
        self.painter.texts.take().unwrap_or_default()
    }

    /// The keys are not for a field any more: the engine has to know.
    fn let_go(&self) {
        let ours = self.focus.is_some_and(|f| self.links.iter().any(|l| l.focus.id() == f));
        if !ours {
            let w = self.ui.rc();
            if let Some(i) = w.focused() {
                w.set_focus(&i, false, gui::input::Reason::Program);
            }
        }
    }

    /// The field that got the keys and the one that lost them hear it.
    fn tell_focus(&mut self, before: &[Link], cx: &mut App) {
        let now = self.focus.filter(|_| self.active);
        let old = std::mem::replace(&mut self.told_focus, now);
        if old == now {
            return;
        }
        for (who, on) in [(old, false), (now, true)] {
            let link = self.links.iter().chain(before).find(|l| Some(l.focus.id()) == who);
            if let Some(tell) = link.map(|l| l.tell.clone()) {
                tell(FieldNews::Keys(on), self, cx);
            }
        }
    }

    // ------------------------------------------------------------ what stays

    /// What an element left for the next frame, if it did.
    pub(crate) fn recall<S: 'static>(&mut self, id: &ElementId) -> Option<S> {
        let kept = self.kept.remove(&(self.path.with(id), TypeId::of::<S>()))?;
        kept.value.downcast().ok().map(|s| *s)
    }
    pub(crate) fn remember<S: 'static>(&mut self, id: &ElementId, s: S) {
        let kept = Kept { frame: self.frame, value: Box::new(s) };
        self.kept.insert((self.path.with(id), TypeId::of::<S>()), kept);
    }
    /// Something of an element that goes on while it is shown.
    pub(crate) fn state<S: Default + Clone + 'static>(&mut self, path: Path) -> S {
        let frame = self.frame;
        let new = || Kept { frame, value: Box::new(S::default()) };
        let kept = self.kept.entry((path, TypeId::of::<S>())).or_insert_with(new);
        kept.frame = frame;
        kept.value.downcast_ref::<S>().cloned().unwrap_or_default()
    }

    // ------------------------------------------------------------ the mouse

    /// The spots under the mouse, now that everything is in its place.
    pub(crate) fn hit(&mut self) {
        for i in std::mem::take(&mut self.hot) {
            if let Some(s) = self.spots.get_mut(i) {
                s.hot = false;
            }
        }
        self.hot = self.under();
        for i in &self.hot {
            self.spots[*i].hot = !self.by_keys;
        }
    }
    fn under(&self) -> Vec<usize> {
        let mut hot = Vec::new();
        let Some(at) = self.mouse else { return hot };
        for (i, s) in self.spots.iter().enumerate().rev() {
            if is_at(at, s.rect, s.clip) {
                hot.push(i);
                if s.act.occlude {
                    break;
                }
            }
        }
        hot
    }

    /// The spots under the mouse that can hear it, the innermost first.
    fn heard(&self) -> Vec<(Path, Rc<Act>, [f32; 4])> {
        let alive = self.hot.iter().filter_map(|i| self.spots.get(*i)).filter(|s| s.alive);
        alive.map(|s| (s.path, s.act.clone(), s.rect)).collect()
    }
    /// The ones in the whole window, the last one painted first.
    fn all(&self) -> Vec<(Path, Rc<Act>, bool, [f32; 4])> {
        let alive = self.spots.iter().enumerate().rev().filter(|(_, s)| s.alive);
        alive.map(|(i, s)| (s.path, s.act.clone(), self.hot.contains(&i), s.rect)).collect()
    }

    /// The shape of the arrow, once it is known what is under it.
    pub(crate) fn point(&mut self, _: &mut App) {
        if self.in_field || self.held.is_some() {
            return;
        }
        let top = self.hot.iter().filter_map(|i| self.spots.get(*i)).filter(|s| s.alive);
        let shape = top.filter_map(|s| s.cursor).next().unwrap_or_default();
        let shape = match shape {
            CursorStyle::Arrow => 0,
            CursorStyle::PointingHand => 3,
            CursorStyle::Crosshair => 6,
            CursorStyle::IBeam => 7,
            CursorStyle::OperationNotAllowed => 12,
            CursorStyle::OpenHand => 13,
            CursorStyle::ClosedHand => 14,
            CursorStyle::ResizeColumn => 15,
            CursorStyle::ResizeRow => 16,
            CursorStyle::ResizeLeftRight => 25,
            CursorStyle::ResizeUpDown => 26,
            CursorStyle::ResizeUpRightDownLeft => 27,
            CursorStyle::ResizeUpLeftDownRight => 28,
        };
        if self.mouse.is_some() && self.cursor != Some(shape) {
            self.cursor = Some(shape);
            self.ui.window().screen().set_cursor(shape);
        }
    }

    /// The field on top of everything where the mouse is.
    fn field_here(&self) -> Option<&Link> {
        let top = self.hot.iter().filter_map(|i| self.spots.get(*i)).find(|s| s.alive && !s.act.is_deaf())?;
        let id = top.field?;
        self.links.iter().find(|l| l.id == id && l.enabled)
    }

    fn tell<E: 'static>(&mut self, e: &E, phase: DispatchPhase, cx: &mut App) {
        let all: Vec<_> = self.on_mouse.iter().filter(|h| h.0 == TypeId::of::<E>()).map(|h| h.1.clone()).collect();
        let all: Box<dyn Iterator<Item = OnMouse>> =
            if phase.bubble() { Box::new(all.into_iter().rev()) } else { Box::new(all.into_iter()) };
        for h in all {
            if cx.stopped {
                return;
            }
            h(e, phase, self, cx);
        }
    }
    /// Until the next frame, everything the mouse does goes to `f` too.
    pub fn on_mouse_event<E: MouseEvent>(&mut self, f: impl Fn(&E, DispatchPhase, &mut Window, &mut App) + 'static) {
        let f = move |e: &dyn Any, phase: DispatchPhase, w: &mut Window, cx: &mut App| {
            if let Some(e) = e.downcast_ref() {
                f(e, phase, w, cx);
            }
        };
        self.on_mouse.push((TypeId::of::<E>(), Rc::new(f)));
    }

    /// The mouse did something. `true` if it is not for a field.
    pub(crate) fn mouse(&mut self, e: &pointer::Event, cx: &mut App) -> bool {
        let m = gui::input::modifiers();
        self.modifiers =
            Modifiers { control: m.control, alt: m.alt, shift: m.shift, platform: m.meta, function: false };
        cx.stopped = false;
        if e.kind != pointer::Kind::Leave {
            self.mouse = Some(e.at.map(|v| v / self.zoom));
        }
        if std::mem::take(&mut self.by_keys) && !self.hot.is_empty() {
            self.dirty();
        }
        match e.kind {
            pointer::Kind::Leave => {
                if self.in_field {
                    return false;
                }
                self.mouse = None;
                self.moved(cx);
                self.cursor = None;
                true
            }
            pointer::Kind::Move => self.mouse_moved(cx),
            pointer::Kind::Press => {
                self.up_to_date(cx);
                self.pressed(e, cx)
            }
            pointer::Kind::Release => {
                self.up_to_date(cx);
                self.released(e, cx)
            }
            pointer::Kind::Wheel(turn) => self.wheel(e, turn, cx),
        }
    }

    fn up_to_date(&mut self, cx: &mut App) {
        if self.dirty.get() {
            self.redraw(cx);
        }
        self.moved(cx);
    }

    /// Something else may be under the mouse.
    fn moved(&mut self, cx: &mut App) {
        let old: Vec<Path> = self.hot.iter().filter_map(|i| self.spots.get(*i)).map(|s| s.path).collect();
        self.hit();
        let now: Vec<Path> = self.hot.iter().filter_map(|i| self.spots.get(*i)).map(|s| s.path).collect();
        if old != now {
            let other = |s: &&Spot| (s.act.hover.is_some() || s.act.group.is_some()) && old.contains(&s.path) != s.hot;
            if self.spots.iter().any(|s| other(&s)) {
                self.dirty();
            }
        }
        self.tell_hovered(cx);
        self.watch_tip(cx);
        self.point(cx);
    }

    /// Those who asked for it know whether the mouse is over them.
    fn tell_hovered(&mut self, cx: &mut App) {
        if self.held.is_some() {
            return;
        }
        let all: Vec<_> = self.all().into_iter().filter(|(_, act, ..)| !act.hovered.is_empty()).collect();
        let mut hovered = HashSet::new();
        for (path, act, hot, _) in all {
            if hot {
                hovered.insert(path);
            }
            if hot != self.hovered.contains(&path) {
                act.hovered.iter().for_each(|f| f(&hot, self, cx));
            }
        }
        self.hovered = hovered;
    }

    fn watch_tip(&mut self, cx: &mut App) {
        let top = self.heard().into_iter().find(|(_, act, _)| act.tooltip.is_some()).map(|(path, ..)| path);
        if self.tip.as_ref().map(|t| t.path) == top {
            return;
        }
        if self.tip.take().is_some_and(|t| t.shown.is_some()) {
            self.dirty();
        }
        let Some(path) = top else { return };
        let hushed = self.held.is_some();
        self.tip = Some(Tip { path, at: self.mouse.unwrap_or_default(), shown: None, hushed });
        if hushed {
            return;
        }
        let (id, app) = (self.id, cx.me.clone());
        gui::Timer::once(TIP, move || {
            let Some(app) = app.upgrade() else { return };
            let Ok(mut cx) = app.try_borrow_mut() else { return };
            cx.update_window(id, |w, cx| w.show_tip(path, cx));
        });
    }
    fn show_tip(&mut self, path: Path, cx: &mut App) {
        if self.tip.as_ref().is_none_or(|t| t.path != path || t.shown.is_some() || t.hushed) {
            return;
        }
        let make = self.heard().into_iter().find(|h| h.0 == path).and_then(|h| h.1.tooltip.clone());
        let view = make.map(|f| f(self, cx));
        let at = self.mouse;
        if let (Some(t), Some(at)) = (&mut self.tip, at) {
            (t.at, t.shown) = (at, view);
            self.dirty();
        }
    }
    fn hide_tip(&mut self) {
        if let Some(t) = &mut self.tip {
            t.hushed = true;
            if t.shown.take().is_some() {
                self.dirty();
            }
        }
    }

    /// The mouse is over the one with those ids.
    pub(crate) fn is_hot(&self, path: Path) -> bool {
        self.hot.iter().filter_map(|i| self.spots.get(*i)).any(|s| s.path == path && s.hot)
    }
    /// The button went down over it, and is still down.
    pub(crate) fn is_down(&self, path: Path) -> bool {
        self.downs.iter().any(|d| d.0 == path)
    }
    pub(crate) fn pressed_button(&self) -> Option<MouseButton> {
        self.held
    }

    fn at(&self) -> Point<Pixels> {
        let [x, y] = self.mouse.unwrap_or([-1.0; 2]);
        point(px(x), px(y))
    }

    fn mouse_moved(&mut self, cx: &mut App) -> bool {
        if self.in_field {
            return false;
        }
        self.moved(cx);
        let e = MouseMoveEvent { position: self.at(), pressed_button: self.held, modifiers: self.modifiers };
        self.tell(&e, DispatchPhase::Capture, cx);
        if self.held.is_some() && !self.downs.is_empty() {
            let downs: Vec<Path> = self.downs.iter().map(|d| d.0).collect();
            for (path, act, _, rect) in self.all() {
                if !act.dragged.is_empty() && downs.contains(&path) {
                    let e = DragMoveEvent { event: e, bounds: Bounds::of(rect) };
                    act.dragged.iter().for_each(|f| f(&e, self, cx));
                }
            }
        }
        for (_, act, _) in self.heard() {
            for f in &act.moved {
                f(&e, self, cx);
            }
            if cx.stopped {
                break;
            }
        }
        self.tell(&e, DispatchPhase::Bubble, cx);
        let here = self.held.is_none() && self.field_here().is_some();
        if std::mem::replace(&mut self.on_field, here) || here {
            // The engine puts its own arrow; and once more when it is not over
            // a field any more, for it to know.
            self.cursor = None;
            return false;
        }
        true
    }

    fn pressed(&mut self, e: &pointer::Event, cx: &mut App) -> bool {
        self.hide_tip();
        let button = button_of(e.button);
        let at = self.mouse.unwrap_or_default();
        let now = gui::timer::now();
        let clicks = match self.last_down {
            Some((when, [x, y], b, n))
                if b == button
                    && now.saturating_duration_since(when) <= TWICE
                    && axiokyn_base::maths::hypot(x - at[0], y - at[1]) <= NEAR =>
            {
                n + 1
            }
            _ => 1,
        };
        self.last_down = Some((now, at, button, clicks));
        self.held = Some(button);
        let e = MouseDownEvent { button, position: self.at(), modifiers: self.modifiers, click_count: clicks };
        self.tell(&e, DispatchPhase::Capture, cx);
        for (_, act, hot, _) in self.all() {
            if !hot && !cx.stopped {
                act.down_out.iter().for_each(|f| f(&e, self, cx));
            }
        }
        self.downs.clear();
        let mut focus = None;
        for (path, act, _) in self.heard() {
            if cx.stopped {
                break;
            }
            focus = focus.or_else(|| act.focus.clone());
            for (b, f) in &act.down {
                if b.is_none_or(|b| b == button) {
                    f(&e, self, cx);
                }
            }
            self.downs.push((path, e));
            if act.active.is_some() || act.group.is_some() {
                self.dirty();
            }
        }
        self.tell(&e, DispatchPhase::Bubble, cx);
        if self.over {
            return true;
        }
        let field = self.field_here().map(|l| l.focus.clone());
        match (&field, focus) {
            (Some(f), _) => {
                if self.focus != Some(f.id()) {
                    self.focus = Some(f.id());
                    self.dirty();
                }
                self.in_field = true;
            }
            (None, Some(f)) if self.focus != Some(f.id()) => self.focus(&f, cx),
            _ => {}
        }
        field.is_none()
    }

    fn released(&mut self, e: &pointer::Event, cx: &mut App) -> bool {
        let button = button_of(e.button);
        let was = std::mem::take(&mut self.in_field);
        self.held = None;
        let count = self.last_down.map_or(1, |l| l.3);
        let e = MouseUpEvent { button, position: self.at(), modifiers: self.modifiers, click_count: count };
        self.tell(&e, DispatchPhase::Capture, cx);
        for (_, act, hot, _) in self.all() {
            if !hot && !cx.stopped {
                act.up_out.iter().filter(|(b, _)| *b == button).for_each(|(_, f)| f(&e, self, cx));
            }
        }
        let downs = std::mem::take(&mut self.downs);
        if self
            .spots
            .iter()
            .any(|s| (s.act.active.is_some() || s.act.group.is_some()) && downs.iter().any(|d| d.0 == s.path))
        {
            self.dirty();
        }
        for (path, act, _) in self.heard() {
            if cx.stopped {
                break;
            }
            act.up.iter().filter(|(b, _)| *b == button).for_each(|(_, f)| f(&e, self, cx));
            let Some((_, down)) = downs.iter().find(|d| d.0 == path && d.1.button == button) else { continue };
            let click = ClickEvent { down: *down, up: e };
            let all = if button == MouseButton::Left { &act.click } else { &act.aux_click };
            all.iter().for_each(|f| f(&click, self, cx));
        }
        self.tell(&e, DispatchPhase::Bubble, cx);
        self.moved(cx);
        !was
    }

    fn wheel(&mut self, e: &pointer::Event, turn: Turn, cx: &mut App) -> bool {
        let step = if turn == Turn::Notch { self.wheel_step / STEP } else { 1.0 };
        let mut by = e.by.map(|v| v / self.zoom * step);
        // One way at a time.
        if by[0].abs() > by[1].abs() {
            by[1] = 0.0
        } else {
            by[0] = 0.0
        }
        self.moved(cx);
        if by == [0.0; 2] {
            return true;
        }
        self.hide_tip();
        if let Some(l) = self.field_here()
            && l.can_move
        {
            return false;
        }
        let now = gui::timer::clock();
        let [x, y] = e.by.map(|v| px(v / self.zoom * step));
        let whole = ScrollWheelEvent {
            position: self.at(),
            delta: crate::geometry::point(x, y),
            notch: turn == Turn::Notch,
            modifiers: self.modifiers,
        };
        for i in self.hot.clone() {
            let took = match self.spots.get(i).and_then(|s| s.wheel.as_ref()) {
                Some(Wheel::Box(handle, axes)) => {
                    let by = match axes {
                        [false, true] => [0.0, by[0] + by[1]],
                        [true, false] => [by[0] + by[1], 0.0],
                        _ => by,
                    };
                    let mut s = handle.0.borrow_mut();
                    s.can_move(by) && {
                        if turn == Turn::Notch && !cx.reduce_motion {
                            list::push(&mut s.glide, by, now);
                        } else {
                            s.glide = None;
                            s.offset = [s.offset[0] + by[0], s.offset[1] + by[1]];
                            s.clamp();
                        }
                        true
                    }
                }
                Some(Wheel::List(state)) => {
                    let by = by[0] + by[1];
                    let mut s = state.0.borrow_mut();
                    s.can_move(by) && {
                        if turn == Turn::Notch && !cx.reduce_motion {
                            list::push(&mut s.glide, [0.0, by], now);
                        } else {
                            s.glide = None;
                            s.scroll_by(-by);
                        }
                        true
                    }
                }
                None => false,
            };
            if took {
                self.dirty();
                break;
            }
            if let Some(act) = self.spots.get(i).map(|s| s.act.clone()) {
                act.wheel.iter().for_each(|f| f(&whole, self, cx));
            }
            if cx.stopped {
                break;
            }
        }
        true
    }

    /// Files are held over the window, or are not any more.
    pub(crate) fn set_dropping(&mut self, files: Option<ExternalPaths>) {
        if self.dropping != files {
            self.dropping = files;
            self.dirty();
        }
    }
    pub(crate) fn dropped(&mut self, files: ExternalPaths, cx: &mut App) {
        self.set_dropping(None);
        cx.stopped = false;
        for (_, act, ..) in self.all() {
            if !act.drop.is_empty() && !cx.stopped {
                act.drop.iter().for_each(|f| f(&files, self, cx));
                cx.stopped = true;
            }
        }
        cx.stopped = false;
    }

    // ------------------------------------------------------------ the keys

    pub fn focus(&mut self, h: &FocusHandle, _: &mut App) {
        self.focus = Some(h.id());
        self.focused_times += 1;
        self.dirty();
    }
    pub fn focused(&self) -> Option<FocusId> {
        self.focus
    }
    pub fn blur(&mut self) {
        self.focus = None;
        self.dirty();
    }
    /// What a field is told for it to take the keys, 0 if it does not have to.
    pub(crate) fn asked_focus(&self, h: &FocusHandle) -> i32 {
        if self.focus == Some(h.id()) { self.focused_times.max(1) } else { 0 }
    }
    /// The engine gave the keys to a field, or took them.
    pub(crate) fn field_has_keys(&mut self, id: i32, on: bool) {
        let Some(l) = self.links.iter().find(|l| l.id == id) else { return };
        let id = l.focus.id();
        if on && self.focus != Some(id) {
            self.focus = Some(id);
            self.dirty();
        }
    }

    /// The engine has news of one of its fields.
    pub(crate) fn field_news(&mut self, id: i32, news: FieldNews, cx: &mut App) {
        let tell = self.links.iter().find(|l| l.id == id).map(|l| l.tell.clone());
        if let Some(tell) = tell {
            tell(news, self, cx);
        }
    }

    /// The ones around whoever has the keys, the innermost first.
    fn keyed(&self) -> Vec<Rc<Act>> {
        let has = |s: &Spot| s.act.focus.as_ref().is_some_and(|f| Some(f.id()) == self.focus);
        let at = self.spots.iter().position(has);
        let mut at = at.or_else(|| self.spots.iter().position(|s| !s.act.key_down.is_empty()));
        let mut all = Vec::new();
        while let Some(s) = at.and_then(|i| self.spots.get(i)) {
            all.push(s.act.clone());
            at = s.parent;
        }
        all
    }

    /// A key was pressed. `true` if it is not for a field.
    pub(crate) fn key(&mut self, k: &gui::input::Key, cx: &mut App) -> bool {
        let m = k.modifiers;
        self.modifiers =
            Modifiers { control: m.control, alt: m.alt, shift: m.shift, platform: m.meta, function: false };
        let Some(stroke) = keystroke(k, self.modifiers) else { return false };
        self.up_to_date(cx);
        cx.stopped = false;
        if !std::mem::replace(&mut self.by_keys, true) && !self.hot.is_empty() {
            self.dirty();
        }
        self.hide_tip();
        let link = self.focus.and_then(|f| self.links.iter().find(|l| l.focus.id() == f && l.enabled)).cloned();
        let plain = !(m.control || m.alt || m.meta || m.shift);
        if let Some(l) = &link {
            if plain {
                let took = match k.first {
                    key::UP => self.capture(&actions::MoveUp, cx),
                    key::DOWN => self.capture(&actions::MoveDown, cx),
                    key::ESCAPE => self.capture(&actions::Escape, cx),
                    _ => false,
                };
                if took {
                    return true;
                }
            }
            if k.first == key::RETURN {
                let secondary = m.control;
                if l.many && !secondary {
                    return false;
                }
                self.key_down(stroke, k.repeat, cx);
                (l.tell)(FieldNews::Accepted([secondary, m.shift]), self, cx);
                return true;
            }
            if !l.many && matches!(k.first, key::UP | key::DOWN) {
                return true;
            }
            if l.edits(k) {
                return false;
            }
        }
        let took = self.key_down(stroke, k.repeat, cx);
        let tab = matches!(k.first, key::TAB | key::BACKTAB) && !(m.control || m.alt || m.meta);
        if !took && tab {
            return self.next_stop(k.first == key::BACKTAB || m.shift, cx);
        }
        took || link.is_none()
    }

    /// Takes the keys to the next one that is a stop of Tab, or the one before.
    fn next_stop(&mut self, back: bool, cx: &mut App) -> bool {
        let now = self.spots.iter().position(|s| s.act.focus.as_ref().is_some_and(|f| Some(f.id()) == self.focus));
        let stops: Vec<usize> = (0..self.spots.len()).filter(|i| self.is_stop(*i)).collect();
        let next = match back {
            true => stops.iter().rev().find(|i| now.is_some_and(|n| **i < n)).or(stops.last()),
            false => stops.iter().find(|i| now.is_none_or(|n| **i > n)).or(stops.first()),
        };
        let Some(h) = next.and_then(|i| self.spots[*i].act.focus.clone()) else { return false };
        self.focus(&h, cx);
        true
    }

    /// Whether Tab stops there: not if something else is over it, as a dialog.
    fn is_stop(&self, i: usize) -> bool {
        let s = &self.spots[i];
        if !s.act.tab_stop || s.act.focus.is_none() || !s.alive {
            return false;
        }
        let middle = [s.rect[0] + s.rect[2] / 2.0, s.rect[1] + s.rect[3] / 2.0];
        let is_in = |mut at: usize| loop {
            match self.spots[at].parent {
                Some(p) if p == i => break true,
                Some(p) => at = p,
                None => break false,
            }
        };
        !(i + 1..self.spots.len()).any(|o| {
            let over = &self.spots[o];
            over.act.occlude && over.alive && is_at(middle, over.rect, over.clip) && !is_in(o)
        })
    }

    fn key_down(&mut self, keystroke: Keystroke, is_held: bool, cx: &mut App) -> bool {
        let e = KeyDownEvent { keystroke, is_held };
        for act in self.keyed() {
            act.key_down.iter().for_each(|f| f(&e, self, cx));
            if cx.stopped {
                return true;
            }
        }
        false
    }

    /// Those around a field hear what it is about to do, the outermost first.
    /// Whether one of them did it instead.
    fn capture<A: 'static>(&mut self, a: &A, cx: &mut App) -> bool {
        for act in self.keyed().into_iter().rev() {
            for (_, f) in act.capture.iter().filter(|c| c.0 == TypeId::of::<A>()) {
                f(a, self, cx);
            }
            if cx.stopped {
                return true;
            }
        }
        false
    }

    // ------------------------------------------------------------ for a canvas

    pub fn paint_quad(&mut self, q: PaintQuad) {
        self.painter.quad(&q);
    }
    pub fn paint_path(&mut self, p: crate::Path, with: impl Into<Background>) {
        self.painter.path(&p, &with.into());
    }

    /// Pieces the app laid out by itself, for the engine, from the corner of
    /// `bounds` and `zoom` times as large. They are painted at the scale of the
    /// screen, and nothing of them is seen out of `bounds`.
    pub fn paint_pieces(&mut self, bounds: Bounds<Pixels>, zoom: f32, pieces: gui::pieces::Pieces) {
        self.painter.pieces(bounds.sides(), zoom, false, pieces);
    }
    /// The same while `zoom` changes at every frame: its letters and its large
    /// drawings are painted less often, with less care. When it gets to its
    /// size, [`Window::paint_pieces`] paints them well.
    pub fn paint_moving_pieces(&mut self, bounds: Bounds<Pixels>, zoom: f32, pieces: gui::pieces::Pieces) {
        self.painter.pieces(bounds.sides(), zoom, true, pieces);
    }

    // ------------------------------------------------------------ the window

    /// In the units of the app.
    pub fn viewport_size(&self) -> Size<Pixels> {
        size(px(self.size[0]), px(self.size[1]))
    }
    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds::of([0.0, 0.0, self.size[0], self.size[1]])
    }
    /// How many pixels of the screen there are in a unit.
    pub fn scale_factor(&self) -> f32 {
        self.scale
    }
    pub fn mouse_position(&self) -> Point<Pixels> {
        self.at()
    }
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }
    pub fn ui_zoom(&self) -> f32 {
        self.zoom
    }
    /// Everything of the app larger or smaller, from this frame on.
    pub fn set_ui_zoom(&mut self, zoom: f32, _: &mut App) {
        let zoom = zoom.clamp(0.25, 4.0);
        if self.zoom != zoom {
            // The mouse is still where it is.
            self.mouse = self.mouse.map(|m| m.map(|v| v * self.zoom / zoom));
            self.zoom = zoom;
            self.dirty();
        }
    }
    /// How far a step of the wheel goes.
    pub fn set_wheel_step(&mut self, far: Pixels) {
        self.wheel_step = far.0;
    }
    pub fn is_window_active(&self) -> bool {
        self.active
    }
    pub fn appearance(&self) -> WindowAppearance {
        self.appearance
    }
    pub fn is_maximized(&self) -> bool {
        self.ui.window().is_maximized()
    }
    /// Its edges can be dragged.
    pub fn is_resizable(&self) -> bool {
        self.resizable
    }
    pub fn window_bounds(&self) -> WindowBounds {
        let [w, h] = self.ui.window().logical_size();
        let now = Bounds::of([0.0, 0.0, w, h]);
        match self.is_maximized() {
            true => WindowBounds::Maximized(self.restored.unwrap_or(now)),
            false => WindowBounds::Windowed(now),
        }
    }
    /// The size it has when it is not maximized.
    pub(crate) fn note_bounds(&mut self) {
        if let WindowBounds::Windowed(b) = self.window_bounds() {
            self.restored = Some(b);
        }
    }
    pub(crate) fn set_restored(&mut self, b: Bounds<Pixels>) {
        self.restored = Some(b);
    }
    /// As large as the screen, or as it was.
    pub fn zoom_window(&mut self) {
        let w = self.ui.rc().clone();
        self.later(move || w.set_maximized(!w.is_maximized()));
    }
    pub fn minimize_window(&mut self) {
        let ui = self.ui.another();
        self.later(move || kit::window_drag::minimize(&ui));
    }
    /// It goes with the mouse until the button is let go.
    pub fn start_window_move(&mut self) {
        self.held = None;
        self.downs.clear();
        let ui = self.ui.another();
        self.later(move || {
            kit::window_drag::start_move(&ui);
        });
    }
    /// The same with one of its edges: `n`, `se`…
    pub(crate) fn start_window_resize(&mut self, edge: &'static str) {
        self.held = None;
        self.downs.clear();
        let ui = self.ui.another();
        self.later(move || kit::window_drag::start_resize(&ui, edge));
    }
    /// The one the desktop shows for a window.
    pub fn show_window_menu(&mut self, at: Point<Pixels>) {
        let (ui, z) = (self.ui.another(), self.zoom);
        self.later(move || kit::window_drag::show_menu(&ui, at.x.0 * z, at.y.0 * z));
    }
    /// The desktop puts its bar with its buttons around it, instead of the app
    /// its own. Said where it is made, before it is shown.
    pub fn set_framed(&mut self, on: bool) {
        use gui::host::DesktopWindow as _;
        self.ui.window().set_framed(on);
    }
    pub fn set_window_title(&mut self, name: &str) {
        self.ui.set_name(name.into());
    }
    /// It goes away, and nothing of it is left.
    pub fn remove_window(&mut self) {
        self.over = true;
    }
    pub fn activate_window(&mut self) {
        let w = self.ui.rc().clone();
        self.later(move || {
            let _ = w.show();
        });
    }
    /// `f` is asked when someone wants to close it: `false` keeps it open.
    pub fn on_window_should_close(&mut self, _: &App, f: impl FnMut(&mut Window, &mut App) -> bool + 'static) {
        self.should_close = Some(Box::new(f));
    }
    pub(crate) fn wants_close(&mut self, cx: &mut App) {
        let mut f = self.should_close.take();
        let yes = f.as_mut().is_none_or(|f| f(self, cx));
        self.should_close = f;
        self.over |= yes;
    }
    /// What it was is taken away: called once it is out of the app.
    pub(crate) fn shut(self, cx: &mut App) {
        let ui = self.ui.another();
        cx.later(move || {
            let _ = ui.hide();
        });
    }

    /// When nobody has the app, as the desktop may answer at once.
    fn later(&self, f: impl FnOnce() + 'static) {
        crate::task::after(f);
    }
    /// When what is being done now is over.
    pub fn defer(&self, cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
        let id = self.id;
        cx.defer(move |cx| {
            cx.update_window(id, f);
        });
    }
}

fn button_of(b: u32) -> MouseButton {
    match b {
        pointer::LEFT => MouseButton::Left,
        2 => MouseButton::Right,
        pointer::MIDDLE => MouseButton::Middle,
        _ => MouseButton::Other,
    }
}

/// `None`: one of the keys that change others, by itself.
fn keystroke(k: &gui::input::Key, modifiers: Modifiers) -> Option<Keystroke> {
    let name = match k.first {
        key::BACKSPACE => "backspace",
        key::TAB | key::BACKTAB => "tab",
        key::RETURN => "enter",
        key::ESCAPE => "escape",
        key::DELETE => "delete",
        key::UP => "up",
        key::DOWN => "down",
        key::LEFT => "left",
        key::RIGHT => "right",
        key::INSERT => "insert",
        key::HOME => "home",
        key::END => "end",
        key::PAGE_UP => "pageup",
        key::PAGE_DOWN => "pagedown",
        ' ' => "space",
        key::SHIFT..=key::META_R | key::SCROLL_LOCK..=key::STOP | '\0' => return None,
        _ => "",
    };
    let writes = !k.first.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&k.first);
    let key = match (name, k.first) {
        ("", c @ key::F1..='\u{f726}') => format!("f{}", c as u32 - key::F1 as u32 + 1),
        ("", _) => k.text.to_lowercase(),
        (n, _) => n.to_owned(),
    };
    let written = writes && !modifiers.control && !modifiers.alt && !modifiers.platform;
    Some(Keystroke { modifiers, key, key_char: written.then(|| k.text.to_string()) })
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Window({})", self.id.0)
    }
}

impl App {
    /// The window, from anywhere but itself. `None` if it is not there.
    pub fn with_window<R>(&mut self, id: WindowId, f: impl FnOnce(&mut Window, &mut App) -> R) -> Option<R> {
        self.with_app(|cx| cx.update_window(id, f)).flatten()
    }
}
