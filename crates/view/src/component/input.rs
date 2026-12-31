//! Fields to write in. What is written belongs to an entity of the app; the
//! one who hears the keys and moves the caret is the engine's `Input`, put
//! between what is painted (`ui/view.ui`).

use super::{Extent, Sizable, Theme, ThemeMode};
use crate::SharedString;
use crate::app::{App, Context, Entity, EventEmitter};
use crate::color::Hsla;
use crate::design;
use crate::element::{
    AnyElement, ElementId, FluentBuilder, InteractiveElement, IntoElement, Kind, Node, ParentElement,
    StatefulInteractiveElement, div, later, svg,
};
use crate::events::FocusHandle;
use crate::geometry::px;
use crate::layout::snap;
use crate::style::{StyleRefinement, Styled, TextStyle};
use crate::window::Window;
use gui::input::{Key, key};
use std::rc::Rc;

pub use crate::events::actions::{Escape, MoveDown, MoveUp};

/// What a field tells whoever listens to its state.
#[derive(Clone, PartialEq, Debug)]
pub enum InputEvent {
    Change,
    /// `secondary`: with Control.
    PressEnter {
        secondary: bool,
        shift: bool,
    },
    Focus,
    Blur,
}

type Validate<S> = Box<dyn Fn(&str, &mut Context<S>) -> bool>;

/// What is written in a field, of one line or of many.
pub struct FieldState<const MANY: bool> {
    id: i32,
    focus: FocusHandle,
    value: SharedString,
    placeholder: SharedString,
    masked: bool,
    /// The fewest lines it has room for, and the most.
    grows: Option<[usize; 2]>,
    validate: Option<Validate<Self>>,
    /// Another one: the engine takes the text from here again.
    version: i32,
    /// Another one than 0: all of it is selected, until something is written.
    chosen: i32,
    /// How many times it was.
    choices: i32,
    /// How tall all of the text is, once the engine knows.
    tall: f32,
}

pub type InputState = FieldState<false>;
pub type TextareaState = FieldState<true>;

impl<const MANY: bool> EventEmitter<InputEvent> for FieldState<MANY> {}

impl<const MANY: bool> FieldState<MANY> {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            id: cx.id() as i32,
            focus: cx.focus_handle(),
            value: SharedString::default(),
            placeholder: SharedString::default(),
            masked: false,
            grows: None,
            validate: None,
            version: 0,
            chosen: 0,
            choices: 0,
            tall: 0.0,
        }
    }
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }
    /// What is written is not seen.
    pub fn masked(mut self, on: bool) -> Self {
        self.masked = on;
        self
    }
    pub fn default_value(mut self, text: impl Into<SharedString>) -> Self {
        self.value = text.into();
        self
    }
    /// What it says no to is not written.
    pub fn validate(mut self, f: impl Fn(&str, &mut Context<Self>) -> bool + 'static) -> Self {
        self.validate = Some(Box::new(f));
        self
    }
    pub fn value(&self) -> SharedString {
        self.value.clone()
    }
    /// Whoever listens is not told, as it is the app who does it.
    pub fn set_value(&mut self, text: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.value = text.into();
        self.version += 1;
        self.chosen = 0;
        cx.notify();
    }
    /// What is written next takes the place of all there is.
    pub fn select_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.choices += 1;
        self.chosen = self.choices;
        cx.notify();
    }
    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        cx.notify();
    }
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    fn typed(&mut self, text: SharedString, cx: &mut Context<Self>) {
        if text == self.value {
            return;
        }
        self.chosen = 0;
        let check = self.validate.take();
        let good = check.as_ref().is_none_or(|f| f(&text, cx));
        self.validate = check;
        if good {
            self.value = text;
            cx.emit(InputEvent::Change);
        } else {
            self.version += 1;
        }
        cx.notify();
    }
}

impl FieldState<true> {
    /// As tall as its text, between so many lines and so many.
    pub fn auto_grow(mut self, least: usize, most: usize) -> Self {
        self.grows = Some([least, most.max(least)]);
        self
    }
}

// ---------------------------------------------------------------- for the window

/// Something the engine says of a field.
pub(crate) enum FieldNews {
    Edited(SharedString),
    /// Return was pressed. Whether it was with Control, and with Shift.
    Accepted([bool; 2]),
    /// How tall all of its text is.
    Tall(f32),
    /// It has the keys, or not any more.
    Keys(bool),
}

/// What the window knows of a field that is being shown.
#[derive(Clone)]
pub(crate) struct Link {
    pub id: i32,
    pub focus: FocusHandle,
    pub enabled: bool,
    pub many: bool,
    /// There is more text than what is seen: the wheel is for it.
    pub can_move: bool,
    pub tell: Rc<dyn Fn(FieldNews, &mut Window, &mut App)>,
}

impl Link {
    /// The key is for what is written, whoever is around.
    pub fn edits(&self, k: &Key) -> bool {
        let m = k.modifiers;
        match k.first {
            key::LEFT | key::RIGHT | key::HOME | key::END | key::BACKSPACE | key::DELETE => true,
            key::UP | key::DOWN | key::PAGE_UP | key::PAGE_DOWN => self.many,
            _ if m.control && !m.alt && !m.meta => {
                matches!(&*k.text.to_lowercase(), "a" | "c" | "v" | "x" | "z" | "y")
            }
            _ => false,
        }
    }
}

/// A field, as the frame has it.
pub(crate) struct FieldSpec {
    pub link: Link,
    text: SharedString,
    version: i32,
    chosen: i32,
    name: SharedString,
    secret: bool,
    marked: Hsla,
    /// How tall all of its text is.
    pub tall: f32,
}

impl FieldSpec {
    /// What the engine is told of it, but for its place. `asked`: not 0 if it
    /// has to take the keys.
    pub fn design(&self, s: &TextStyle, color: Hsla, scale: f32, asked: i32) -> design::Field {
        let family: SharedString =
            if s.features.plain { format!("{}:-calt", s.family).into() } else { s.family.clone() };
        let style = gui::text::Style {
            family: family.clone(),
            weight: s.weight as i32,
            size: s.size,
            spacing: 0.0,
            line: None,
        };
        let line = gui::text::line_for(&style, snap(s.line_height(), scale), scale);
        design::Field {
            id: self.link.id,
            text: self.text.clone(),
            version: self.version,
            focus: asked,
            chosen: self.chosen,
            name: self.name.clone(),
            family,
            size: s.size,
            weight: s.weight as i32,
            line: line.unwrap_or(1.0),
            top: crate::text::lower(&style, scale),
            color: color.into(),
            marked: self.marked.into(),
            marked_text: color.into(),
            many: self.link.many,
            secret: self.secret,
            enabled: self.link.enabled,
            ..design::Field::default()
        }
    }
}

// ---------------------------------------------------------------- the element

/// A field, with its line around it.
pub struct FieldElement<const MANY: bool> {
    state: Entity<FieldState<MANY>>,
    style: StyleRefinement,
    before: Option<AnyElement>,
    after: Option<AnyElement>,
    cleanable: bool,
    disabled: bool,
    extent: Extent,
}

pub type Input = FieldElement<false>;
pub type Textarea = FieldElement<true>;

impl<const MANY: bool> FieldElement<MANY> {
    pub fn new(state: &Entity<FieldState<MANY>>) -> Self {
        Self {
            state: state.clone(),
            style: StyleRefinement::default(),
            before: None,
            after: None,
            cleanable: false,
            disabled: false,
            extent: Extent::Medium,
        }
    }
    /// Something before the text.
    pub fn prefix(mut self, e: impl IntoElement) -> Self {
        self.before = Some(e.into_any_element());
        self
    }
    pub fn suffix(mut self, e: impl IntoElement) -> Self {
        self.after = Some(e.into_any_element());
        self
    }
    /// With a button that takes the text away, when there is some.
    pub fn cleanable(mut self, on: bool) -> Self {
        self.cleanable = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }

    fn build(self, w: &mut Window, cx: &mut App) -> AnyElement {
        let t = Theme::global(cx).clone();
        let c = &t.colors;
        let s = self.state.read(cx);
        let (focus, empty) = (s.focus.clone(), s.value.is_empty());
        let lit = focus.is_focused(w) && !self.disabled;
        let small = self.extent == Extent::Small;
        let (height, side, gap) = if small { (24.0, 8.0, 4.0) } else { (32.0, 10.0, 6.0) };
        let (back, ink) = match (self.disabled, t.mode) {
            (true, _) => (c.input.opacity(0.4), c.muted_foreground),
            (false, ThemeMode::Dark) => (c.input.opacity(0.3), c.foreground),
            (false, ThemeMode::Light) => (c.background, c.foreground),
        };

        let me = self.state.downgrade();
        let tell = move |news: FieldNews, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |s, cx| match news {
                FieldNews::Edited(text) => s.typed(text, cx),
                FieldNews::Accepted([secondary, shift]) => cx.emit(InputEvent::PressEnter { secondary, shift }),
                FieldNews::Keys(on) => cx.emit(if on { InputEvent::Focus } else { InputEvent::Blur }),
                FieldNews::Tall(h) if (s.tall - h).abs() > 0.5 => {
                    s.tall = h;
                    cx.notify();
                }
                FieldNews::Tall(_) => {}
            });
        };
        let link = Link {
            id: s.id,
            focus: focus.clone(),
            enabled: !self.disabled,
            many: MANY,
            can_move: false,
            tell: Rc::new(tell),
        };
        let spec = FieldSpec {
            link,
            text: s.value.clone(),
            version: s.version,
            chosen: s.chosen,
            name: s.placeholder.clone(),
            secret: s.masked,
            marked: c.selection,
            tall: s.tall,
        };

        // The text itself, over what is said while there is none.
        let mut field = Node::new(Kind::Field(Box::new(spec)));
        field.id = Some(ElementId::Integer(s.id as u64));
        field.act();
        field.style = StyleRefinement::default().absolute().inset_0();
        let hint = (empty && !s.placeholder.is_empty()).then(|| {
            let hint = div().w_full().min_w_0().truncate().text_color(c.muted_foreground);
            hint.child(s.placeholder.clone())
        });
        let line = px(LINE);
        let text = div().relative().flex_1().min_w_0().h_full().flex();
        let text = if MANY { text.items_start() } else { text.items_center() };
        let text = text.children(hint).child(AnyElement(field));

        let all = div()
            .id(ElementId::NamedInteger("field".into(), s.id as u64))
            .track_focus(&focus)
            .tab_stop(!self.disabled)
            .cursor_text()
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(gap))
            .line_height(line)
            .text_size(px(14.0))
            .text_color(ink)
            .bg(back)
            .rounded(t.radius)
            .border_1()
            .border_color(if lit { c.ring } else { c.input });
        let all = match MANY {
            false => all.h(px(height)).px(px(side)),
            true => {
                let rows = s.value.matches('\n').count() + 1;
                let text = s.tall.max(rows as f32 * LINE);
                let [least, most] = s.grows.unwrap_or([2, usize::MAX]);
                let text = text.clamp(least as f32 * LINE, most.min(1000) as f32 * LINE);
                all.px(px(side)).py(px(DOWN)).h(px(text + 2.0 * DOWN + 2.0))
            }
        };
        let clean =
            (self.cleanable && !empty && !self.disabled).then(|| clean(&self.state, c.muted_foreground, c.accent));
        let faint = self.disabled;
        let beside = |e: AnyElement| div().flex_none().when(faint, |d| d.opacity(0.5)).child(e);
        // The ring goes around the line, without taking any room.
        let ring = lit.then(|| {
            let ring = div().absolute().inset(px(-1.0 - RING)).border(px(RING));
            ring.rounded(t.radius + px(RING)).border_color(c.ring.opacity(0.5))
        });
        let all = all.relative().refine_style(&self.style).children(self.before.map(beside));
        all.child(text).children(clean).children(self.after.map(beside)).children(ring).into_any_element()
    }
}

/// The height of a line, and what a field of many has above and below them.
const LINE: f32 = 20.0;
const DOWN: f32 = 8.0;
/// How wide the ring of the field with the keyboard is.
const RING: f32 = 3.0;

/// The button that takes the text away.
fn clean<const MANY: bool>(state: &Entity<FieldState<MANY>>, color: Hsla, over: Hsla) -> impl IntoElement {
    let state = state.clone();
    div()
        .id("clean")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(over))
        .on_mouse_down(crate::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, w, cx| {
            state.update(cx, |s, cx| {
                s.set_value("", w, cx);
                s.focus(w, cx);
                cx.emit(InputEvent::Change);
            });
        })
        .child(svg().path("view:clean").size(px(14.0)).text_color(color))
}

impl<const MANY: bool> Styled for FieldElement<MANY> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
impl<const MANY: bool> Sizable for FieldElement<MANY> {
    fn with_extent(mut self, e: Extent) -> Self {
        self.extent = e;
        self
    }
}
impl<const MANY: bool> IntoElement for FieldElement<MANY> {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w, cx| self.build(w, cx))
    }
}
