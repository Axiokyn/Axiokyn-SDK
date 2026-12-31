//! What a view gives back when it is asked what it shows: a tree of elements,
//! made with the functions of this module and thrown away once it is painted.

use crate::app::{App, Context, Entity, EntityId, WeakEntity};
use crate::color::Hsla;
use crate::component::input::FieldSpec;
use crate::events::{
    ClickEvent, DragMoveEvent, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ScrollWheelEvent,
};
use crate::geometry::{Bounds, Edges, Percentage, Pixels, Point, Size, px};
use crate::layout::Flow;
use crate::list::{ListSpec, RowsSpec, ScrollHandle};
use crate::style::{FontWeight, Overflow, StyleRefinement, Styled, TextStyle};
use crate::window::Window;
use crate::{SharedString, picture};
use std::any::{Any, TypeId};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

/// What tells an element from the others around it: what is remembered about it
/// goes from one frame to the next by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ElementId {
    View(EntityId),
    Integer(u64),
    Name(SharedString),
    NamedInteger(SharedString, u64),
}

macro_rules! ids {
    ($($t:ty: |$v:pat_param| $e:expr;)*) => { $(
        impl From<$t> for ElementId {
            fn from($v: $t) -> Self { $e }
        }
    )* };
}
ids! {
    u64: |v| Self::Integer(v);
    usize: |v| Self::Integer(v as u64);
    i32: |v| Self::Integer(v as u64);
    &'static str: |v| Self::Name(v.into());
    String: |v| Self::Name(v.into());
    SharedString: |v| Self::Name(v);
    EntityId: |v| Self::View(v);
    (&'static str, usize): |(name, i)| Self::NamedInteger(name.into(), i as u64);
    (&'static str, u64): |(name, i)| Self::NamedInteger(name.into(), i);
    (&'static str, u32): |(name, i)| Self::NamedInteger(name.into(), i as u64);
    (SharedString, usize): |(name, i)| Self::NamedInteger(name, i as u64);
}

/// The ids from the window down to an element, in one number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
pub(crate) struct Path(pub u64);

impl Path {
    pub fn with(self, id: &ElementId) -> Self {
        let mut h = DefaultHasher::new();
        (self.0, id).hash(&mut h);
        Self(h.finish())
    }
}

pub(crate) type Handler<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;
type MakeView = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;
type Paint = Box<dyn FnOnce(&mut Window, &mut App)>;
type Prepaint = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> Paint>;

/// What an element does with the mouse and the keys.
#[derive(Default)]
pub struct Act {
    pub(crate) hover: Option<Box<StyleRefinement>>,
    pub(crate) active: Option<Box<StyleRefinement>>,
    pub(crate) group: Option<SharedString>,
    pub(crate) group_hover: Vec<(SharedString, StyleRefinement)>,
    pub(crate) group_active: Vec<(SharedString, StyleRefinement)>,
    pub(crate) group_drag: Vec<(SharedString, StyleRefinement)>,
    pub(crate) drag_over: Option<Box<StyleRefinement>>,
    pub(crate) occlude: bool,
    pub(crate) focus: Option<FocusHandle>,
    pub(crate) tab_stop: bool,
    pub(crate) scroll: Option<ScrollHandle>,
    pub(crate) scrolls: bool,

    pub(crate) click: Vec<Handler<ClickEvent>>,
    pub(crate) aux_click: Vec<Handler<ClickEvent>>,
    pub(crate) down: Vec<(Option<MouseButton>, Handler<MouseDownEvent>)>,
    pub(crate) down_out: Vec<Handler<MouseDownEvent>>,
    pub(crate) up: Vec<(MouseButton, Handler<MouseUpEvent>)>,
    pub(crate) up_out: Vec<(MouseButton, Handler<MouseUpEvent>)>,
    pub(crate) moved: Vec<Handler<MouseMoveEvent>>,
    pub(crate) wheel: Vec<Handler<ScrollWheelEvent>>,
    pub(crate) dragged: Vec<Handler<DragMoveEvent>>,
    pub(crate) hovered: Vec<Handler<bool>>,
    pub(crate) key_down: Vec<Handler<KeyDownEvent>>,
    pub(crate) capture: Vec<(TypeId, Handler<dyn Any>)>,
    pub(crate) drop: Vec<Handler<ExternalPaths>>,
    pub(crate) tooltip: Option<MakeView>,
}

impl Act {
    /// Nothing it hears: what is behind it does.
    pub(crate) fn is_deaf(&self) -> bool {
        self.focus.is_none() && self.down.is_empty() && self.click.is_empty() && !self.occlude
    }
}

/// Files that come from another program.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct ExternalPaths(pub(crate) Vec<std::path::PathBuf>);

impl ExternalPaths {
    pub fn paths(&self) -> &[std::path::PathBuf] {
        &self.0
    }
}

pub(crate) enum Kind {
    Box(Vec<AnyElement>),
    Text {
        text: SharedString,
        marks: Vec<(Range<usize>, HighlightStyle)>,
    },
    Svg {
        source: Option<SharedString>,
        how: Transformation,
    },
    Img {
        source: ImageSource,
        fallback: Option<Box<dyn Fn() -> AnyElement>>,
    },
    Canvas(Option<Prepaint>),
    /// A canvas that has its place.
    Painted(Option<Paint>),
    View(AnyView),
    /// It is known only when it is going to be drawn.
    Later(Option<Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>>),
    Rows(Box<RowsSpec>),
    List(Box<ListSpec>),
    Anchored {
        at: Option<Point<Pixels>>,
        by: Point<Pixels>,
        margin: Option<f32>,
        corner: Anchor,
        children: Vec<AnyElement>,
    },
    Deferred {
        child: Option<AnyElement>,
        priority: usize,
    },
    Field(Box<FieldSpec>),
}

pub struct Node {
    pub(crate) style: StyleRefinement,
    pub(crate) id: Option<ElementId>,
    pub(crate) act: Option<Rc<Act>>,
    pub(crate) kind: Kind,
    // From here on, what is found out while it is drawn.
    pub(crate) path: Path,
    pub(crate) text: Rc<TextStyle>,
    pub(crate) flow: Flow,
    /// Out of here nothing of it is seen.
    pub(crate) clip: [f32; 4],
    /// The one it has in `Window::spots`.
    pub(crate) spot: Option<usize>,
    /// It goes over everything else; the highest, on top.
    pub(crate) front: Option<usize>,
}

impl Node {
    pub(crate) fn new(kind: Kind) -> Box<Self> {
        thread_local!(static PLAIN: Rc<TextStyle> = Rc::default());
        Box::new(Self {
            style: StyleRefinement::default(),
            id: None,
            act: None,
            kind,
            path: Path::default(),
            text: PLAIN.with(Rc::clone),
            flow: Flow::default(),
            clip: [0.0; 4],
            spot: None,
            front: None,
        })
    }
    pub(crate) fn act(&mut self) -> &mut Act {
        // Nobody else has it until it is drawn.
        let act = self.act.get_or_insert_default();
        if Rc::get_mut(act).is_none() {
            *act = Rc::default();
        }
        match Rc::get_mut(act) {
            Some(a) => a,
            None => unreachable!("it was made just now"),
        }
    }
    pub(crate) fn overflow(&self) -> [Overflow; 2] {
        self.style.overflow.map(Option::unwrap_or_default)
    }
}

/// Any element at all.
pub struct AnyElement(pub(crate) Box<Node>);

/// Something that is one element.
pub trait Element: IntoElement {
    fn into_node(self) -> Box<Node>;
}

/// Something that can be shown.
pub trait IntoElement: Sized {
    type Element: Element;
    fn into_element(self) -> Self::Element;
    fn into_any_element(self) -> AnyElement {
        AnyElement(self.into_element().into_node())
    }
}

/// An element that is made by code of the app out of some values.
pub trait RenderOnce: 'static {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement;
}

/// What an entity shows.
pub trait Render: 'static + Sized {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement;
}

/// Shows nothing.
pub struct Empty;

impl IntoElement for Empty {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        AnyElement(Node::new(Kind::Box(Vec::new())))
    }
}

impl Element for AnyElement {
    fn into_node(self) -> Box<Node> {
        self.0
    }
}
impl IntoElement for AnyElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

macro_rules! texts {
    ($($t:ty),*) => { $(
        impl IntoElement for $t {
            type Element = AnyElement;
            fn into_element(self) -> AnyElement {
                AnyElement(Node::new(Kind::Text { text: self.into(), marks: Vec::new() }))
            }
        }
    )* };
}
texts!(&'static str, String, SharedString);

/// One of the elements that hold what they are in a node of their own.
macro_rules! elements {
    ($($t:ty),* $(,)?) => { $(
        impl $crate::element::Element for $t {
            fn into_node(self) -> Box<Node> { self.0 }
        }
        impl IntoElement for $t {
            type Element = Self;
            fn into_element(self) -> Self { self }
        }
        impl Styled for $t {
            fn style(&mut self) -> &mut StyleRefinement { &mut self.0.style }
        }
        impl InteractiveElement for $t {
            fn node(&mut self) -> &mut Node { &mut self.0 }
        }
    )* };
}
pub(crate) use elements;

/// A box with things inside.
pub struct Div(pub(crate) Box<Node>);

pub fn div() -> Div {
    Div(Node::new(Kind::Box(Vec::new())))
}

elements!(Div, Svg, Img, Canvas, StyledText);

pub trait ParentElement: Sized {
    fn extend(&mut self, all: impl IntoIterator<Item = AnyElement>);

    fn child(mut self, one: impl IntoElement) -> Self {
        self.extend([one.into_any_element()]);
        self
    }
    fn children(mut self, all: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.extend(all.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl ParentElement for Div {
    fn extend(&mut self, all: impl IntoIterator<Item = AnyElement>) {
        if let Kind::Box(children) = &mut self.0.kind {
            children.extend(all);
        }
    }
}

/// An element with an id: it remembers, so it can be clicked and moved.
pub struct Stateful<E>(pub(crate) E);

impl<E: Element> Element for Stateful<E> {
    fn into_node(self) -> Box<Node> {
        self.0.into_node()
    }
}
impl<E: Element> IntoElement for Stateful<E> {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl<E: Styled> Styled for Stateful<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}
impl<E: InteractiveElement> InteractiveElement for Stateful<E> {
    fn node(&mut self) -> &mut Node {
        self.0.node()
    }
}
impl<E: ParentElement> ParentElement for Stateful<E> {
    fn extend(&mut self, all: impl IntoIterator<Item = AnyElement>) {
        self.0.extend(all);
    }
}

type Refine = StyleRefinement;

/// What anything can do with the mouse and the keys.
pub trait InteractiveElement: Sized {
    #[doc(hidden)]
    fn node(&mut self) -> &mut Node;

    fn id(mut self, id: impl Into<ElementId>) -> Stateful<Self> {
        self.node().id = Some(id.into());
        Stateful(self)
    }
    /// The look it has while the mouse is over it.
    fn hover(mut self, f: impl FnOnce(Refine) -> Refine) -> Self {
        self.node().act().hover = Some(Box::new(f(Refine::default())));
        self
    }
    /// A name for those inside to know when the mouse is over this one.
    fn group(mut self, name: impl Into<SharedString>) -> Self {
        self.node().act().group = Some(name.into());
        self
    }
    fn group_hover(mut self, name: impl Into<SharedString>, f: impl FnOnce(Refine) -> Refine) -> Self {
        self.node().act().group_hover.push((name.into(), f(Refine::default())));
        self
    }
    /// The look while files are held over the group.
    fn group_drag_over<T: 'static>(mut self, name: impl Into<SharedString>, f: impl FnOnce(Refine) -> Refine) -> Self {
        self.node().act().group_drag.push((name.into(), f(Refine::default())));
        self
    }
    fn drag_over<T: 'static>(mut self, f: impl FnOnce(Refine) -> Refine) -> Self {
        self.node().act().drag_over = Some(Box::new(f(Refine::default())));
        self
    }
    fn on_drop(mut self, f: impl Fn(&ExternalPaths, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().drop.push(Rc::new(f));
        self
    }
    /// What is behind does not feel the mouse.
    fn occlude(mut self) -> Self {
        self.node().act().occlude = true;
        self
    }
    /// It has the keys when `handle` does.
    fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.node().act().focus = Some(handle.clone());
        self
    }
    /// Whether the Tab key takes the keys to it.
    fn tab_stop(mut self, on: bool) -> Self {
        self.node().act().tab_stop = on;
        self
    }
    /// Only a name, for those who read the code.
    fn key_context(self, _: &'static str) -> Self {
        self
    }
    fn on_key_down(mut self, f: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().key_down.push(Rc::new(f));
        self
    }
    /// Before the field that has the keys does it.
    fn capture_action<A: 'static>(mut self, f: impl Fn(&A, &mut Window, &mut App) + 'static) -> Self {
        let f = move |a: &dyn Any, w: &mut Window, cx: &mut App| {
            if let Some(a) = a.downcast_ref() {
                f(a, w, cx);
            }
        };
        self.node().act().capture.push((TypeId::of::<A>(), Rc::new(f)));
        self
    }
    fn on_mouse_down(
        mut self,
        button: MouseButton,
        f: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.node().act().down.push((Some(button), Rc::new(f)));
        self
    }
    fn on_any_mouse_down(mut self, f: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().down.push((None, Rc::new(f)));
        self
    }
    /// Pressed anywhere but here.
    fn on_mouse_down_out(mut self, f: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().down_out.push(Rc::new(f));
        self
    }
    fn on_mouse_up(mut self, button: MouseButton, f: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().up.push((button, Rc::new(f)));
        self
    }
    fn on_mouse_up_out(
        mut self,
        button: MouseButton,
        f: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.node().act().up_out.push((button, Rc::new(f)));
        self
    }
    fn on_mouse_move(mut self, f: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().moved.push(Rc::new(f));
        self
    }
    /// The wheel or the touchpad, when nothing in it scrolls with that. Who uses
    /// it says so with `cx.stop_propagation()`: what is around does not get it.
    fn on_scroll_wheel(mut self, f: impl Fn(&ScrollWheelEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().wheel.push(Rc::new(f));
        self
    }
    /// The mouse goes with the button that was pressed here, wherever it is.
    fn on_drag_move(mut self, f: impl Fn(&DragMoveEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().dragged.push(Rc::new(f));
        self
    }
}

/// What an element that remembers can do besides.
pub trait StatefulInteractiveElement: InteractiveElement + Styled {
    /// The look it has while it is pressed.
    fn active(mut self, f: impl FnOnce(Refine) -> Refine) -> Self {
        self.node().act().active = Some(Box::new(f(Refine::default())));
        self
    }
    fn group_active(mut self, name: impl Into<SharedString>, f: impl FnOnce(Refine) -> Refine) -> Self {
        self.node().act().group_active.push((name.into(), f(Refine::default())));
        self
    }
    fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().click.push(Rc::new(f));
        self
    }
    /// With another button of the mouse.
    fn on_aux_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().aux_click.push(Rc::new(f));
        self
    }
    /// The mouse got here, or went.
    fn on_hover(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.node().act().hovered.push(Rc::new(f));
        self
    }
    /// What is said about it when the mouse stays over it.
    fn tooltip(mut self, f: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.node().act().tooltip = Some(Rc::new(f));
        self
    }
    fn overflow_y_scroll(mut self) -> Self {
        self.style().overflow = [Some(Overflow::Visible), Some(Overflow::Scroll)];
        self.node().act().scrolls = true;
        self
    }
    fn overflow_scroll(mut self) -> Self {
        self.style().overflow = [Some(Overflow::Scroll); 2];
        self.node().act().scrolls = true;
        self
    }
    fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        self.node().act().scroll = Some(handle.clone());
        self
    }
}

impl<E: InteractiveElement + Styled> StatefulInteractiveElement for Stateful<E> {}

/// Something that depends on whether.
pub trait FluentBuilder: Sized {
    fn map<U>(self, f: impl FnOnce(Self) -> U) -> U {
        f(self)
    }
    fn when(self, yes: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if yes { f(self) } else { self }
    }
    fn when_else(self, yes: bool, f: impl FnOnce(Self) -> Self, g: impl FnOnce(Self) -> Self) -> Self {
        if yes { f(self) } else { g(self) }
    }
    fn when_some<T>(self, of: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match of {
            Some(v) => f(self, v),
            None => self,
        }
    }
    fn when_none<T>(self, of: &Option<T>, f: impl FnOnce(Self) -> Self) -> Self {
        if of.is_none() { f(self) } else { self }
    }
}
impl<E: IntoElement> FluentBuilder for E {}

/// A picture made of lines, in the colour of the text.
pub struct Svg(pub(crate) Box<Node>);

pub fn svg() -> Svg {
    Svg(Node::new(Kind::Svg { source: None, how: Transformation::default() }))
}

/// How a drawing is not as it was laid, around its middle.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Transformation {
    /// In degrees.
    pub(crate) turn: f32,
    pub(crate) scale: [f32; 2],
}

impl Default for Transformation {
    fn default() -> Self {
        Self { turn: 0.0, scale: [1.0; 2] }
    }
}

impl Transformation {
    pub fn rotate(by: Percentage) -> Self {
        Self { turn: by.0 * 360.0, ..Self::default() }
    }
    pub fn scale(by: Size<f32>) -> Self {
        Self { scale: [by.width, by.height], ..Self::default() }
    }
}

impl Svg {
    /// One of the app's files (see `Application::with_assets`).
    pub fn path(mut self, file: impl Into<SharedString>) -> Self {
        if let Kind::Svg { source, .. } = &mut self.0.kind {
            *source = Some(file.into());
        }
        self
    }
    pub fn with_transformation(mut self, t: Transformation) -> Self {
        if let Kind::Svg { how, .. } = &mut self.0.kind {
            *how = t;
        }
        self
    }
}

/// Where a picture comes from.
#[derive(Clone)]
pub enum ImageSource {
    /// One of the app's files.
    File(SharedString),
    Image(std::sync::Arc<picture::Image>),
}

impl From<std::sync::Arc<picture::Image>> for ImageSource {
    fn from(i: std::sync::Arc<picture::Image>) -> Self {
        Self::Image(i)
    }
}
impl From<SharedString> for ImageSource {
    fn from(file: SharedString) -> Self {
        Self::File(file)
    }
}
impl From<&'static str> for ImageSource {
    fn from(file: &'static str) -> Self {
        Self::File(file.into())
    }
}

pub struct Img(pub(crate) Box<Node>);

pub fn img(source: impl Into<ImageSource>) -> Img {
    Img(Node::new(Kind::Img { source: source.into(), fallback: None }))
}

pub trait StyledImage: Sized {
    /// Instead of a picture that cannot be read.
    fn with_fallback(self, f: impl Fn() -> AnyElement + 'static) -> Self;
}

impl StyledImage for Img {
    fn with_fallback(mut self, f: impl Fn() -> AnyElement + 'static) -> Self {
        if let Kind::Img { fallback, .. } = &mut self.0.kind {
            *fallback = Some(Box::new(f));
        }
        self
    }
}

/// An area that is painted by code: `before` runs when its place is known, and
/// `paint` when everything behind it is painted.
pub struct Canvas(pub(crate) Box<Node>);

pub fn canvas<T: 'static>(
    before: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> T + 'static,
    paint: impl FnOnce(Bounds<Pixels>, T, &mut Window, &mut App) + 'static,
) -> Canvas {
    Canvas(Node::new(Kind::Canvas(Some(Box::new(move |b, w, cx| {
        let t = before(b, w, cx);
        Box::new(move |w, cx| paint(b, t, w, cx))
    })))))
}

/// How a part of a text is told from the rest.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct HighlightStyle {
    pub color: Option<Hsla>,
    pub font_weight: Option<FontWeight>,
    pub background_color: Option<Hsla>,
}

pub struct StyledText(pub(crate) Box<Node>);

impl StyledText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(Node::new(Kind::Text { text: text.into(), marks: Vec::new() }))
    }
    pub fn with_highlights(mut self, all: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>) -> Self {
        if let Kind::Text { marks, .. } = &mut self.0.kind {
            marks.extend(all);
        }
        self
    }
}

/// Which corner of what is shown goes at the place.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Anchor {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Goes to a place of the window, and never out of it.
pub struct Anchored(Box<Node>);

pub fn anchored() -> Anchored {
    let mut n = Node::new(Kind::Anchored {
        at: None,
        by: Point::default(),
        margin: None,
        corner: Anchor::TopLeft,
        children: Vec::new(),
    });
    // It takes no room from the ones beside it.
    n.style = StyleRefinement::default().absolute().flex();
    Anchored(n)
}

impl Anchored {
    /// In the window. Without it, where it would have been.
    pub fn position(mut self, p: Point<Pixels>) -> Self {
        if let Kind::Anchored { at, .. } = &mut self.0.kind {
            *at = Some(p);
        }
        self
    }
    /// That much away from there.
    pub fn offset(mut self, p: Point<Pixels>) -> Self {
        if let Kind::Anchored { by, .. } = &mut self.0.kind {
            *by = p;
        }
        self
    }
    pub fn anchor(mut self, c: Anchor) -> Self {
        if let Kind::Anchored { corner, .. } = &mut self.0.kind {
            *corner = c;
        }
        self
    }
    pub fn snap_to_window(self) -> Self {
        self.snap_to_window_with_margin(px(0.0))
    }
    pub fn snap_to_window_with_margin(mut self, m: impl Into<Edges<Pixels>>) -> Self {
        if let Kind::Anchored { margin, .. } = &mut self.0.kind {
            *margin = Some(m.into().top.0);
        }
        self
    }
}

impl From<Pixels> for Edges<Pixels> {
    fn from(p: Pixels) -> Self {
        Self::all(p)
    }
}

impl ParentElement for Anchored {
    fn extend(&mut self, all: impl IntoIterator<Item = AnyElement>) {
        if let Kind::Anchored { children, .. } = &mut self.0.kind {
            children.extend(all);
        }
    }
}

/// Painted over everything else, whoever it is in.
pub struct Deferred(Box<Node>);

pub fn deferred(child: impl IntoElement) -> Deferred {
    Deferred(Node::new(Kind::Deferred { child: Some(child.into_any_element()), priority: 0 }))
}

impl Deferred {
    /// The highest goes on top.
    pub fn with_priority(mut self, p: usize) -> Self {
        if let Kind::Deferred { priority, .. } = &mut self.0.kind {
            *priority = p;
        }
        self
    }
}

macro_rules! plain_elements {
    ($($t:ty),*) => { $(
        impl Element for $t {
            fn into_node(self) -> Box<Node> { self.0 }
        }
        impl IntoElement for $t {
            type Element = Self;
            fn into_element(self) -> Self { self }
        }
    )* };
}
plain_elements!(Anchored, Deferred);

pub(crate) fn later(f: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> AnyElement {
    AnyElement(Node::new(Kind::Later(Some(Box::new(f)))))
}

/// An entity that shows something, whatever it is.
#[derive(Clone)]
pub struct AnyView {
    id: EntityId,
    kind: TypeId,
    /// It goes on while this one does.
    of: Rc<dyn Any>,
    draw: fn(&dyn Any, &mut Window, &mut App) -> AnyElement,
}

impl AnyView {
    pub fn entity_id(&self) -> EntityId {
        self.id
    }
    /// What the view is of.
    pub fn entity_type(&self) -> TypeId {
        self.kind
    }
    pub(crate) fn draw(&self, w: &mut Window, cx: &mut App) -> AnyElement {
        (self.draw)(&*self.of, w, cx)
    }
    pub fn downcast<V: 'static>(self) -> Result<Entity<V>, Self> {
        self.of.downcast_ref::<Entity<V>>().cloned().ok_or(self)
    }
    pub fn downgrade_as<V: 'static>(&self) -> Option<WeakEntity<V>> {
        self.of.downcast_ref::<Entity<V>>().map(Entity::downgrade)
    }
}

impl PartialEq for AnyView {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

impl<V: Render> From<Entity<V>> for AnyView {
    fn from(e: Entity<V>) -> Self {
        fn draw<V: Render>(of: &dyn Any, w: &mut Window, cx: &mut App) -> AnyElement {
            match of.downcast_ref::<Entity<V>>() {
                Some(e) => e.update(cx, |v, cx| v.render(w, cx).into_any_element()),
                None => Empty.into_any_element(),
            }
        }
        Self { id: e.entity_id(), kind: TypeId::of::<V>(), of: Rc::new(e), draw: draw::<V> }
    }
}

impl IntoElement for AnyView {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        AnyElement(Node::new(Kind::View(self)))
    }
}
impl<V: Render> IntoElement for Entity<V> {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        AnyView::from(self).into_element()
    }
}
