//! The pieces every Axiokyn app has, painted as the ones of the kit
//! (`crates/kit/ui/controls.ui`): the sizes and the colours are those of
//! [`style`], and what an app adds goes over them.

use crate::anim::{AnimationExt, SpringAnimation, SpringConfig};
use crate::app::{App, AppContext, Context};
use crate::color::{Background, Hsla, Rgba, transparent_black};
use crate::element::{
    AnyElement, AnyView, Div, ElementId, FluentBuilder, InteractiveElement, IntoElement, ParentElement, Render,
    Stateful, StatefulInteractiveElement, Svg, div, svg,
};
use crate::geometry::px;
use crate::style::{FontWeight, Styled};
use crate::{SharedString, Window};
use axiokyn_base::style::{Color, Face, Kind, Press, Style, TitleButton, TitleButtons, size};
use std::rc::Rc;

impl From<Color> for Rgba {
    fn from(c: Color) -> Self {
        let [a, r, g, b] = c.bits().to_be_bytes();
        crate::rgba(u32::from_be_bytes([r, g, b, a]))
    }
}
impl From<Color> for Hsla {
    fn from(c: Color) -> Self {
        Rgba::from(c).into()
    }
}
impl From<Color> for Background {
    fn from(c: Color) -> Self {
        Self::Solid(c.into())
    }
}

/// It goes to its place and stays there, in a sixth of a second.
const QUICK: SpringConfig = SpringConfig::new(900.0, 60.0, 1.0);

fn part(id: &ElementId, name: &str) -> ElementId {
    ElementId::Name(format!("{id:?}-{name}").into())
}

/// A box with that face.
pub fn faced<E: Styled>(e: E, f: &Face) -> E {
    let e = e.bg(f.ground).rounded(px(f.corner)).text_color(f.ink);
    let e = if f.line_width > 0.0 { e.border(px(f.line_width)).border_color(f.line) } else { e };
    if f.opacity < 1.0 { e.opacity(f.opacity) } else { e }
}

/// An icon in the colour of the text around it, when it is not told another.
pub fn icon(file: impl Into<SharedString>, side: f32) -> Svg {
    svg().path(file).size(px(side)).flex_none()
}

/// A button: an icon 6 px before the text, round at its ends. An empty text
/// makes it as wide as it is tall.
pub struct Button {
    id: ElementId,
    label: SharedString,
    lead: Option<AnyElement>,
    kind: Kind,
    small: bool,
    enabled: bool,
    waits: bool,
    full: bool,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: label.into(),
        lead: None,
        kind: Kind::Plain,
        small: false,
        enabled: true,
        waits: false,
        full: false,
    }
}

impl Button {
    /// One of the app's files, before the text.
    pub fn icon(self, file: impl Into<SharedString>) -> Self {
        self.lead(icon(file, size::ICON))
    }
    /// Something else before the text: a wheel that turns.
    pub fn lead(mut self, e: impl IntoElement) -> Self {
        self.lead = Some(e.into_any_element());
        self
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn small(mut self, small: bool) -> Self {
        self.small = small;
        self
    }
    pub fn enabled(mut self, yes: bool) -> Self {
        self.enabled = yes;
        self
    }
    /// It is doing it: it looks the same but does not answer to the mouse.
    pub fn waits(mut self, yes: bool) -> Self {
        self.waits = yes;
        self
    }
    /// As wide as where it is.
    pub fn full_width(mut self) -> Self {
        self.full = true;
        self
    }

    /// Ready for `on_click`.
    pub fn paint(self, s: &Style) -> Stateful<Div> {
        let (h, sides) = s.button_size(self.small);
        let [rest, over, down] =
            [Press::Rest, Press::Over, Press::Down].map(|p| s.button(self.kind, p, self.enabled, h));
        let alone = self.label.is_empty();
        faced(div().id(self.id), &rest)
            .h(px(h))
            .map(|d| if alone { d.w(px(h)) } else { d.px(px(sides - rest.line_width)) })
            .when(self.full, |d| d.w_full())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(size::ICON_GAP))
            .text_size(px(size::TEXT))
            .font_weight(FontWeight(f32::from(size::BUTTON_WEIGHT)))
            .whitespace_nowrap()
            .when(self.enabled && !self.waits, |d| {
                d.cursor_pointer()
                    .hover(move |r| r.bg(over.ground).text_color(over.ink))
                    .active(move |r| r.bg(down.ground).text_color(down.ink))
            })
            .children(self.lead)
            .when(!alone, |d| d.child(self.label))
    }
}

/// An icon alone: a disc under the pointer, the accent when it is active.
pub struct IconButton {
    id: ElementId,
    file: SharedString,
    icon: f32,
    tint: Option<Color>,
    active: bool,
    enabled: bool,
}

pub fn icon_button(id: impl Into<ElementId>, file: impl Into<SharedString>) -> IconButton {
    let (id, file) = (id.into(), file.into());
    IconButton { id, file, icon: size::ICON_ALONE, tint: None, active: false, enabled: true }
}

impl IconButton {
    /// How large the icon is; the button, 16 px more.
    pub fn icon_size(mut self, side: f32) -> Self {
        self.icon = side;
        self
    }
    /// Always in that colour.
    pub fn tint(mut self, c: impl Into<Color>) -> Self {
        self.tint = Some(c.into());
        self
    }
    pub fn active(mut self, yes: bool) -> Self {
        self.active = yes;
        self
    }
    pub fn enabled(mut self, yes: bool) -> Self {
        self.enabled = yes;
        self
    }
    /// Ready for `on_click`.
    pub fn paint(self, s: &Style) -> Stateful<Div> {
        let side = self.icon + size::ICON_ROOM;
        let [rest, over, down] =
            [Press::Rest, Press::Over, Press::Down].map(|p| s.icon_button(self.active, p, self.enabled, side));
        let tint = self.tint.filter(|_| self.enabled);
        faced(div().id(self.id), &rest)
            .size(px(side))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when(self.enabled, |d| {
                d.cursor_pointer()
                    .hover(move |r| r.bg(over.ground).text_color(over.ink))
                    .active(move |r| r.bg(down.ground).text_color(down.ink))
            })
            .child(icon(self.file, self.icon).when_some(tint, |i, c| i.text_color(c)))
    }
}

/// On or off: the knob slides and the colour goes with it.
pub fn switch(id: impl Into<ElementId>, on: bool, enabled: bool, s: &Style) -> Stateful<Div> {
    let id = id.into();
    let slide = part(&id, "slide");
    let [off, lit] = [false, true].map(|on| s.switch(on, enabled));
    let (w, h) = size::SWITCH;
    let way = w - size::KNOB - 2.0 * size::KNOB_GAP;
    let spring = SpringAnimation::new(QUICK).to(if on { 1.0 } else { 0.0 });
    div().id(id).flex_none().when(enabled, |d| d.cursor_pointer()).when(!enabled, |d| d.opacity(off.opacity)).child(
        div().relative().w(px(w)).h(px(h)).rounded(px(off.corner)).with_spring(slide, spring, move |d, v| {
            let v = v.clamp(0.0, 1.0);
            let knob = div().absolute().top(px(size::KNOB_GAP)).left(px(size::KNOB_GAP + way * v));
            d.bg(mix(off.groove, lit.groove, v))
                .child(knob.size(px(size::KNOB)).rounded(px(off.knob_corner)).bg(off.knob))
        }),
    )
}

fn mix(a: Color, b: Color, part: f32) -> Hsla {
    let [a, b] = [a, b].map(Rgba::from);
    let way = |a: f32, b: f32| a + (b - a) * part;
    Rgba { r: way(a.r, b.r), g: way(a.g, b.g), b: way(a.b, b.b), a: way(a.a, b.a) }.into()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tick {
    On,
    /// Some of what it stands for.
    Partly,
    Off,
}

pub fn check_box(id: impl Into<ElementId>, tick: Tick, enabled: bool, s: &Style) -> Stateful<Div> {
    let on = tick != Tick::Off;
    let [rest, over] = [Press::Rest, Press::Over].map(|p| s.check_box(on, p, enabled));
    let mark = if tick == Tick::Partly { "view:minus.svg" } else { "view:check.svg" };
    faced(div().id(id), &rest)
        .size(px(size::CHECK))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .when(enabled, |d| d.cursor_pointer().hover(move |r| r.bg(over.ground).border_color(over.line)))
        .when(on, |d| d.child(icon(mark, size::CHECK_MARK)))
}

/// One of several, for [`segmented`] and [`tabs`].
#[derive(Default)]
pub struct Choice {
    pub text: SharedString,
    pub icon: Option<SharedString>,
    /// How many there are of it, in a badge; none if there are not.
    pub count: usize,
    pub tip: Option<SharedString>,
}

impl Choice {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }
}

fn inside(d: Stateful<Div>, c: Choice, on: bool, sign: Color, s: &Style) -> Stateful<Div> {
    let words = !c.text.is_empty();
    d.flex()
        .items_center()
        .justify_center()
        .gap(px(size::ICON_GAP))
        .text_size(px(size::TEXT))
        .font_weight(FontWeight(if on { 600.0 } else { 400.0 }))
        .whitespace_nowrap()
        .cursor_pointer()
        .children(c.icon.map(|i| icon(i, size::ICON).text_color(sign)))
        .when(words, |d| d.child(c.text))
        .when(c.count > 0, |d| d.child(badge(c.count.to_string(), s.accent, s)))
        .when_some(c.tip, |d, t| d.tooltip(tooltip(t, s)))
}

/// A row of buttons, the chosen one filled with the accent.
pub fn segmented(
    id: &str,
    choices: Vec<Choice>,
    chosen: Option<usize>,
    s: &Style,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let pick = Rc::new(pick);
    div().flex().flex_none().gap(px(size::SEGMENT_GAP)).children(choices.into_iter().enumerate().map(|(i, c)| {
        let on = chosen == Some(i);
        let (rest, over) = (s.segment(on, Press::Rest), s.segment(on, Press::Over));
        let pick = pick.clone();
        let one = faced(div().id(ElementId::Name(format!("{id}-{i}").into())), &rest)
            .flex_none()
            .h(px(size::SEGMENT))
            .px(px(size::SEGMENT_SIDES - rest.line_width))
            .hover(move |r| r.bg(over.ground))
            .on_click(move |_, w, cx| pick(i, w, cx));
        inside(one, c, on, rest.ink, s)
    }))
}

/// The pages of something, in a groove: they share its width.
pub fn tabs(
    id: &str,
    choices: Vec<Choice>,
    chosen: usize,
    s: &Style,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let pick = Rc::new(pick);
    let groove = faced(div(), &s.tabs()).flex().flex_none().h(px(size::TABS)).p(px(3.0)).gap(px(4.0));
    groove.children(choices.into_iter().enumerate().map(|(i, c)| {
        let on = chosen == i;
        let (rest, over) = (s.tab(on, Press::Rest), s.tab(on, Press::Over));
        let pick = pick.clone();
        let one = faced(div().id(ElementId::Name(format!("{id}-{i}").into())), &rest)
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(14.0 - rest.line_width))
            .hover(move |r| r.bg(over.ground))
            .on_click(move |_, w, cx| pick(i, w, cx));
        inside(one, c, on, if on { s.accent } else { s.text_dim }, s)
    }))
}

/// A short word in its tone: a state, how many.
pub fn badge(text: impl Into<SharedString>, tone: Color, s: &Style) -> Div {
    faced(div(), &s.badge(tone))
        .h(px(size::BADGE))
        .px(px(5.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .text_size(px(10.0))
        .font_weight(FontWeight(600.0))
        .whitespace_nowrap()
        .child(text.into())
}

/// What `tooltip` shows: a small card under what it explains.
pub fn tooltip(text: impl Into<SharedString>, s: &Style) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, style) = (text.into(), s.clone());
    move |_, cx| cx.new(|_| Tip(text.clone(), style.clone())).into()
}

struct Tip(SharedString, Style);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let s = &self.1;
        div()
            .max_w(px(368.0 + 16.0))
            .px(px(7.0))
            .py(px(5.0))
            .rounded(px(s.radius_small()))
            .bg(s.surface_hi)
            .border_1()
            .border_color(s.border)
            .text_size(px(size::NOTE))
            .text_color(s.text)
            .child(self.0.clone())
    }
}

/// The card of a menu: its lines go inside, 5 px from its edge.
pub fn menu(s: &Style) -> Div {
    let (face, inner) = s.menu();
    let line = div().absolute().inset_0().rounded(px((face.corner - 1.0).max(0.0))).border_1().border_color(inner);
    faced(div().relative(), &face).p(px(4.0)).flex().flex_col().child(line)
}

/// A line of a menu.
pub struct MenuRow {
    pub text: SharedString,
    pub icon: Option<SharedString>,
    /// Room for an icon although it has none: another one of the menu has.
    pub column: bool,
    pub danger: bool,
    pub checked: bool,
    pub enabled: bool,
}

impl MenuRow {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), icon: None, column: false, danger: false, checked: false, enabled: true }
    }
}

pub fn menu_row(id: impl Into<ElementId>, row: MenuRow, s: &Style) -> Stateful<Div> {
    let face = s.menu_row(false, row.danger, row.enabled);
    let over = s.menu_row(true, row.danger, row.enabled).ground;
    let ink = if row.checked && row.enabled { s.accent } else { face.ink };
    let sign = if row.enabled && !row.danger { s.text_dim } else { face.ink };
    let lead = match (row.checked, row.icon) {
        (true, _) => Some(icon("view:check.svg", size::CHECK_MARK).text_color(s.accent)),
        (_, Some(file)) => Some(icon(file, size::ICON).text_color(sign)),
        _ => None,
    };
    let lead = (row.column || lead.is_some())
        .then(|| div().w(px(size::ICON)).flex().flex_none().items_center().justify_center().children(lead));
    faced(div().id(id), &face)
        .relative()
        .h(px(s.menu_row_height()))
        .px(px(10.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .text_size(px(size::TEXT))
        .text_color(ink)
        .when(row.enabled, |d| d.cursor_pointer().hover(move |r| r.bg(over)))
        .children(lead)
        .child(div().flex_1().min_w_0().truncate().child(row.text))
}

/// Between two groups of lines of a menu.
pub fn menu_line(s: &Style) -> Div {
    div().relative().flex_none().h(px(1.0)).my(px(4.0)).mx(px(8.0)).bg(s.border)
}

/// The name of the row the buttons of the window are in.
const TITLE: &str = "view:title-buttons";

/// The row of the buttons of the window, for [`title_button`].
pub fn title_buttons(way: TitleButtons) -> Div {
    div().group(TITLE).flex().flex_none().gap(px(way.gap()))
}

/// One of the buttons of the window. `corner` is that of the window, for the
/// one that closes it; `unit`, 1 less what the app enlarges its interface by,
/// since the ones of Windows are always as large.
pub fn title_button(
    way: TitleButtons,
    which: TitleButton,
    maximized: bool,
    corner: f32,
    unit: f32,
    w: &Window,
    s: &Style,
) -> Stateful<Div> {
    let faces = [Press::Rest, Press::Over, Press::Down].map(|p| s.title_button(way, which, p, false));
    let [rest, over, down] = faces;
    let mine: SharedString = format!("view:title-{which:?}").into();
    let unit = if way == TitleButtons::Windows { unit } else { 1.0 };
    let name = match which {
        TitleButton::Minimize => "min",
        TitleButton::Maximize if maximized => "restore",
        TitleButton::Maximize => "max",
        TitleButton::Close => "close",
    };
    let sign = match way {
        TitleButtons::Windows => {
            let scale = w.scale_factor() * unit;
            icon(format!("view:sign-{name}@{scale}.svg"), sign_side(scale) * unit)
        }
        TitleButtons::Breeze => icon(format!("view:breeze-{name}.svg"), rest.sign),
        _ => icon(format!("view:win-{name}.svg"), rest.sign),
    };
    let sign = match rest.ink {
        // (seen when the pointer is over any of them)
        None => {
            let ink = s.title_button(way, which, Press::Rest, true).ink.unwrap_or_default();
            sign.text_color(transparent_black()).group_hover(TITLE, move |r| r.text_color(ink))
        }
        Some(ink) => sign
            .text_color(ink)
            .group_hover(mine.clone(), move |r| if let Some(c) = over.ink { r.text_color(c) } else { r }),
    };
    let plate = div()
        .w(px(rest.plate.0 * unit))
        .h(px(rest.plate.1 * unit))
        .flex()
        .items_center()
        .justify_center()
        .bg(rest.ground)
        .group_hover(mine.clone(), move |r| r.bg(over.ground))
        .when_some(rest.line, |d, c| d.border_1().border_color(c))
        .child(sign);
    let plate = match way {
        TitleButtons::Windows => {
            let below = rest.corner * unit;
            let close = which == TitleButton::Close;
            // (a corner of the window past 20 px reaches the one under it)
            let last = if close && corner > 20.0 * unit { 0.0 } else { below };
            plate.rounded_bl(px(below)).rounded_br(px(last)).when(close && corner > 0.0, |d| d.rounded_tr(px(corner)))
        }
        _ => plate.rounded(px(rest.corner)),
    };
    let id = ElementId::Name(mine.clone());
    div()
        .id(id)
        .group(mine.clone())
        .w(px(rest.width * unit))
        .h(px(rest.height * unit))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(plate.id("plate").group_active(mine, move |r| r.bg(down.ground)))
}

/// How large the signs of Windows' way are, in whole points of the screen.
fn sign_side(scale: f32) -> f32 {
    (10.0 * scale).round() / scale
}

/// Those signs: their lines one point of the screen wide (two where they are
/// very small), wherever they are.
pub(crate) fn sign(name: &str) -> Option<String> {
    let (kind, scale) = name.strip_prefix("view:sign-")?.strip_suffix(".svg")?.split_once('@')?;
    let scale: f32 = scale.parse().ok().filter(|s| *s > 0.0)?;
    let side = sign_side(scale) * scale;
    let thin = (0.75 * scale).floor().max(1.0);
    let step = (2.0 * scale).round();
    let half = thin / 2.0;
    let round = 1.5 * scale;
    let rect = |x: f32, y: f32, w: f32| {
        let (x, y, w) = (x + half, y + half, w - thin);
        format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{w}\" rx=\"{}\"/>", (round - half).max(0.0))
    };
    let (thick, what) = match kind {
        "min" => (thin, format!("<path d=\"M0 {}h{side}\"/>", (side / 2.0).round() + half)),
        "max" => (thin, rect(0.0, 0.0, side)),
        // The one behind is only seen over the other and at its right.
        "restore" => {
            let r = (round - half).max(0.0);
            let [left, top, right, low] = [step + half, half, side - half, side - step - half];
            let back = format!(
                "<path d=\"M{left} {step}V{}Q{left} {top} {} {top}H{}Q{right} {top} {right} {}V{}Q{right} {low} {} \
                 {low}H{}\"/>",
                top + r,
                left + r,
                right - r,
                top + r,
                low - r,
                right - r,
                side - step
            );
            (thin, rect(0.0, step, side - step) + &back)
        }
        // A slanted line is spread over more points: thicker, it weighs the same.
        "close" => {
            let (a, b) = (0.03 * side, 0.97 * side);
            (thin * 1.15, format!("<path d=\"M{a} {a}L{b} {b}M{b} {a}L{a} {b}\"/>"))
        }
        _ => return None,
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {side} {side}\" fill=\"none\" stroke=\"#000\" \
         stroke-width=\"{thick}\">{what}</svg>"
    ))
}

/// A group of settings, a dialog.
pub fn card(s: &Style) -> Div {
    faced(div(), &s.card())
}
