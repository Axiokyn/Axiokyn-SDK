//! How an element looks and where it goes: what is not said is left alone.

use crate::color::{Background, Hsla};
use crate::geometry::{Corners, DefiniteLength, Edges, Length, Pixels, Size, auto, px, relative};
use crate::{CursorStyle, SharedString};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Display {
    /// One under the other, each one as wide as all of it.
    #[default]
    Block,
    Flex,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Direction {
    #[default]
    Row,
    Column,
}

/// Where things go along a direction, or across it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
    Between,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    Scroll,
}

/// From 100 to 900.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct FontWeight(pub f32);

impl FontWeight {
    pub const THIN: Self = Self(100.0);
    pub const EXTRA_LIGHT: Self = Self(200.0);
    pub const LIGHT: Self = Self(300.0);
    pub const NORMAL: Self = Self(400.0);
    pub const MEDIUM: Self = Self(500.0);
    pub const SEMIBOLD: Self = Self(600.0);
    pub const BOLD: Self = Self(700.0);
    pub const EXTRA_BOLD: Self = Self(800.0);
    pub const BLACK: Self = Self(900.0);
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}
impl From<f32> for FontWeight {
    fn from(v: f32) -> Self {
        Self(v)
    }
}

/// Letters that become another one when they are together: with them or without.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FontFeatures {
    pub(crate) plain: bool,
}

impl FontFeatures {
    pub const fn disable_ligatures() -> Self {
        Self { plain: true }
    }
}

/// What is left out of a text that does not fit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BoxShadow {
    pub color: Hsla,
    pub offset: [f32; 2],
    pub blur: f32,
    pub spread: f32,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct StyleRefinement {
    pub(crate) display: Option<Display>,
    pub(crate) hidden: Option<bool>,
    pub(crate) absolute: Option<bool>,
    pub(crate) inset: Edges<Option<Length>>,
    pub(crate) overflow: [Option<Overflow>; 2],
    pub(crate) size: [Option<Length>; 2],
    pub(crate) min: [Option<Length>; 2],
    pub(crate) max: [Option<Length>; 2],
    pub(crate) margin: Edges<Option<Length>>,
    pub(crate) padding: Edges<Option<DefiniteLength>>,
    pub(crate) gap: [Option<DefiniteLength>; 2],
    pub(crate) direction: Option<Direction>,
    pub(crate) wrap: Option<bool>,
    pub(crate) basis: Option<Length>,
    pub(crate) grow: Option<f32>,
    pub(crate) shrink: Option<f32>,
    pub(crate) items: Option<Align>,
    pub(crate) own: Option<Align>,
    pub(crate) justify: Option<Align>,
    pub(crate) columns: Option<u16>,

    pub(crate) background: Option<Background>,
    pub(crate) border: Edges<Option<f32>>,
    pub(crate) border_color: Option<Hsla>,
    pub(crate) dashed: Option<bool>,
    pub(crate) radii: Corners<Option<f32>>,
    pub(crate) shadows: Option<Vec<BoxShadow>>,
    pub(crate) opacity: Option<f32>,
    pub(crate) cursor: Option<CursorStyle>,
    pub(crate) text: TextRefinement,
}

/// What the elements inside take too.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct TextRefinement {
    pub(crate) color: Option<Hsla>,
    pub(crate) size: Option<f32>,
    pub(crate) family: Option<SharedString>,
    pub(crate) features: Option<FontFeatures>,
    pub(crate) weight: Option<f32>,
    pub(crate) line: Option<DefiniteLength>,
    pub(crate) underline: Option<bool>,
    pub(crate) struck: Option<bool>,
    pub(crate) one_line: Option<bool>,
    pub(crate) cut: Option<Cut>,
    pub(crate) align: Option<TextAlign>,
    pub(crate) lines: Option<usize>,
}

fn over<T: Clone>(of: &mut Option<T>, with: &Option<T>) {
    if with.is_some() {
        of.clone_from(with);
    }
}

impl StyleRefinement {
    /// Everything `o` says, over this.
    pub(crate) fn refine(&mut self, o: &Self) {
        macro_rules! all { ($($($f:ident).+),* $(,)?) => { $(over(&mut self.$($f).+, &o.$($f).+);)* } }
        all!(display, hidden, absolute, direction, wrap, basis, grow, shrink, items, own, justify, columns);
        all!(background, border_color, dashed, shadows, opacity, cursor);
        all!(inset.top, inset.right, inset.bottom, inset.left);
        all!(margin.top, margin.right, margin.bottom, margin.left);
        all!(padding.top, padding.right, padding.bottom, padding.left);
        all!(border.top, border.right, border.bottom, border.left);
        all!(radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left);
        for i in 0..2 {
            over(&mut self.overflow[i], &o.overflow[i]);
            over(&mut self.size[i], &o.size[i]);
            over(&mut self.min[i], &o.min[i]);
            over(&mut self.max[i], &o.max[i]);
            over(&mut self.gap[i], &o.gap[i]);
        }
        self.text.refine(&o.text);
    }
}

impl TextRefinement {
    pub(crate) fn refine(&mut self, o: &Self) {
        macro_rules! all { ($($f:ident),*) => { $(over(&mut self.$f, &o.$f);)* } }
        all!(color, size, family, features, weight, line, underline, struck, one_line, cut, align, lines);
    }
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// How a text ends up: what its element says, over what those around it say.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct TextStyle {
    pub color: Hsla,
    pub size: f32,
    pub family: SharedString,
    pub features: FontFeatures,
    pub weight: f32,
    pub line: DefiniteLength,
    pub underline: bool,
    pub struck: bool,
    pub one_line: bool,
    pub cut: Option<Cut>,
    pub align: TextAlign,
    pub lines: Option<usize>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color: crate::color::black(),
            size: 16.0,
            family: SharedString::default(),
            features: FontFeatures::default(),
            weight: 400.0,
            line: DefiniteLength::Part(1.618_034),
            underline: false,
            struck: false,
            one_line: false,
            cut: None,
            align: TextAlign::Left,
            lines: None,
        }
    }
}

impl TextStyle {
    pub fn with(&self, r: &TextRefinement) -> Self {
        let mut s = self.clone();
        macro_rules! all { ($($f:ident),*) => { $(if let Some(v) = &r.$f { s.$f.clone_from(v); })* } }
        all!(color, size, family, features, weight, line, underline, struck, one_line, align);
        if r.cut.is_some() {
            s.cut = r.cut;
        }
        if r.lines.is_some() {
            s.lines = r.lines;
        }
        s
    }
    pub fn line_height(&self) -> f32 {
        self.line.of(Some(self.size)).unwrap_or(self.size)
    }
}

macro_rules! lengths {
    ($($name:ident, $auto:ident / $full:ident / $zero:ident: $($field:ident)? $([$at:ident $i:literal])*;)*) => { $(
        fn $name(mut self, v: impl Into<Length>) -> Self {
            let v = v.into();
            $(self.style().$at[$i] = Some(v);)*
            self
        }
        fn $full(self) -> Self {
            self.$name(relative(1.0))
        }
        fn $zero(self) -> Self {
            self.$name(px(0.0))
        }
        fn $auto(self) -> Self {
            self.$name(auto())
        }
    )* };
}

macro_rules! sides {
    ($what:ident($of:ty): $($name:ident $zero:ident [$($side:ident)*];)*) => { $(
        fn $name(mut self, v: impl Into<$of>) -> Self {
            let v = v.into();
            $(self.style().$what.$side = Some(v);)*
            self
        }
        fn $zero(self) -> Self {
            self.$name(px(0.0))
        }
    )* };
}

macro_rules! borders {
    ($($name:ident $one:ident $two:ident [$($side:ident)*];)*) => { $(
        fn $name(mut self, v: impl Into<Pixels>) -> Self {
            let v = v.into().0;
            $(self.style().border.$side = Some(v);)*
            self
        }
        fn $one(self) -> Self {
            self.$name(px(1.0))
        }
        fn $two(self) -> Self {
            self.$name(px(2.0))
        }
    )* };
}

macro_rules! corners {
    ($($name:ident $full:ident [$($corner:ident)*];)*) => { $(
        fn $name(mut self, v: impl Into<Pixels>) -> Self {
            let v = v.into().0;
            $(self.style().radii.$corner = Some(v);)*
            self
        }
        fn $full(self) -> Self {
            self.$name(px(9999.0))
        }
    )* };
}

macro_rules! says {
    ($($(#[$doc:meta])* $name:ident: $($($field:ident).+ = $v:expr),+;)*) => { $(
        $(#[$doc])*
        fn $name(mut self) -> Self {
            $(self.style().$($field).+ = Some($v);)+
            self
        }
    )* };
}

fn shadows(all: &[[f32; 5]]) -> Vec<BoxShadow> {
    let one = |[y, blur, spread, alpha, x]: &[f32; 5]| BoxShadow {
        color: crate::color::black().alpha(*alpha),
        offset: [*x, *y],
        blur: *blur,
        spread: *spread,
    };
    all.iter().map(one).collect()
}

/// Everything that has a look. What is said last counts.
pub trait Styled: Sized {
    fn style(&mut self) -> &mut StyleRefinement;

    lengths! {
        w, w_auto / w_full / w_0: [size 0];
        h, h_auto / h_full / h_0: [size 1];
        size, size_auto / size_full / size_0: [size 0] [size 1];
        min_w, min_w_auto / min_w_full / min_w_0: [min 0];
        min_h, min_h_auto / min_h_full / min_h_0: [min 1];
        min_size, min_size_auto / min_size_full / min_size_0: [min 0] [min 1];
        max_w, max_w_auto / max_w_full / max_w_0: [max 0];
        max_h, max_h_auto / max_h_full / max_h_0: [max 1];
        max_size, max_size_auto / max_size_full / max_size_0: [max 0] [max 1];
    }
    sides! { padding(DefiniteLength):
        p p_0 [top right bottom left];
        px px_0 [left right];
        py py_0 [top bottom];
        pt pt_0 [top];
        pr pr_0 [right];
        pb pb_0 [bottom];
        pl pl_0 [left];
    }
    sides! { margin(Length):
        m m_0 [top right bottom left];
        mx mx_0 [left right];
        my my_0 [top bottom];
        mt mt_0 [top];
        mr mr_0 [right];
        mb mb_0 [bottom];
        ml ml_0 [left];
    }
    sides! { inset(Length):
        inset inset_0 [top right bottom left];
        top top_0 [top];
        right right_0 [right];
        bottom bottom_0 [bottom];
        left left_0 [left];
    }
    borders! {
        border border_1 border_2 [top right bottom left];
        border_t border_t_1 border_t_2 [top];
        border_r border_r_1 border_r_2 [right];
        border_b border_b_1 border_b_2 [bottom];
        border_l border_l_1 border_l_2 [left];
    }
    corners! {
        rounded rounded_full [top_left top_right bottom_right bottom_left];
        rounded_t rounded_t_full [top_left top_right];
        rounded_b rounded_b_full [bottom_right bottom_left];
        rounded_l rounded_l_full [top_left bottom_left];
        rounded_r rounded_r_full [top_right bottom_right];
        rounded_tl rounded_tl_full [top_left];
        rounded_tr rounded_tr_full [top_right];
        rounded_br rounded_br_full [bottom_right];
        rounded_bl rounded_bl_full [bottom_left];
    }
    says! {
        block: display = Display::Block;
        flex: display = Display::Flex;
        grid: display = Display::Grid;
        visible: hidden = false;
        /// It keeps its place, and nothing of it is seen or touched.
        invisible: hidden = true;
        absolute: absolute = true;
        relative: absolute = false;
        flex_row: direction = Direction::Row;
        flex_col: direction = Direction::Column;
        flex_wrap: wrap = true;
        flex_nowrap: wrap = false;
        flex_1: grow = 1.0, shrink = 1.0, basis = relative(0.0).into();
        flex_auto: grow = 1.0, shrink = 1.0, basis = auto();
        flex_none: grow = 0.0, shrink = 0.0;
        flex_grow: grow = 1.0;
        flex_shrink: shrink = 1.0;
        flex_shrink_0: shrink = 0.0;
        items_start: items = Align::Start;
        items_center: items = Align::Center;
        items_end: items = Align::End;
        items_baseline: items = Align::Baseline;
        items_stretch: items = Align::Stretch;
        self_start: own = Align::Start;
        self_center: own = Align::Center;
        self_end: own = Align::End;
        self_stretch: own = Align::Stretch;
        justify_start: justify = Align::Start;
        justify_center: justify = Align::Center;
        justify_end: justify = Align::End;
        justify_between: justify = Align::Between;
        border_dashed: dashed = true;
        cursor_pointer: cursor = CursorStyle::PointingHand;
        cursor_default: cursor = CursorStyle::Arrow;
        cursor_text: cursor = CursorStyle::IBeam;
        underline: text.underline = true;
        line_through: text.struck = true;
        whitespace_nowrap: text.one_line = true;
        whitespace_normal: text.one_line = false;
        text_ellipsis: text.cut = Cut::End;
        text_ellipsis_start: text.cut = Cut::Start;
        text_ellipsis_middle: text.cut = Cut::Middle;
        text_left: text.align = TextAlign::Left;
        text_center: text.align = TextAlign::Center;
        text_right: text.align = TextAlign::Right;
        shadow_none: shadows = Vec::new();
        shadow_xs: shadows = shadows(&[[1.0, 2.0, 0.0, 0.05, 0.0]]);
        shadow_sm: shadows = shadows(&[[1.0, 3.0, 0.0, 0.1, 0.0], [1.0, 2.0, -1.0, 0.1, 0.0]]);
        shadow_md: shadows = shadows(&[[4.0, 6.0, -1.0, 0.1, 0.0], [2.0, 4.0, -2.0, 0.1, 0.0]]);
        shadow_lg: shadows = shadows(&[[10.0, 15.0, -3.0, 0.1, 0.0], [4.0, 6.0, -4.0, 0.1, 0.0]]);
        shadow_xl: shadows = shadows(&[[20.0, 25.0, -5.0, 0.1, 0.0], [8.0, 10.0, -6.0, 0.1, 0.0]]);
        shadow_2xl: shadows = shadows(&[[25.0, 50.0, -12.0, 0.25, 0.0]]);
    }

    /// The fonts here have no slanted letters: it says nothing.
    fn italic(self) -> Self {
        self
    }
    fn overflow_hidden(mut self) -> Self {
        self.style().overflow = [Some(Overflow::Hidden); 2];
        self
    }
    fn overflow_x_hidden(mut self) -> Self {
        self.style().overflow[0] = Some(Overflow::Hidden);
        self
    }
    fn overflow_y_hidden(mut self) -> Self {
        self.style().overflow[1] = Some(Overflow::Hidden);
        self
    }
    /// One line, with a mark where it does not fit.
    fn truncate(self) -> Self {
        self.overflow_hidden().whitespace_nowrap().text_ellipsis()
    }
    fn line_clamp(mut self, lines: usize) -> Self {
        self.style().text.lines = Some(lines);
        self.overflow_hidden()
    }
    fn gap(mut self, v: impl Into<DefiniteLength>) -> Self {
        let v = v.into();
        self.style().gap = [Some(v); 2];
        self
    }
    fn gap_x(mut self, v: impl Into<DefiniteLength>) -> Self {
        self.style().gap[0] = Some(v.into());
        self
    }
    fn gap_y(mut self, v: impl Into<DefiniteLength>) -> Self {
        self.style().gap[1] = Some(v.into());
        self
    }
    fn flex_basis(mut self, v: impl Into<Length>) -> Self {
        self.style().basis = Some(v.into());
        self
    }
    fn grid_cols(mut self, columns: u16) -> Self {
        self.style().columns = Some(columns);
        self
    }
    fn bg(mut self, v: impl Into<Background>) -> Self {
        self.style().background = Some(v.into());
        self
    }
    fn border_color(mut self, v: impl Into<Hsla>) -> Self {
        self.style().border_color = Some(v.into());
        self
    }
    fn border_widths(mut self, v: impl Into<Edges<Pixels>>) -> Self {
        let v = v.into();
        self.style().border =
            Edges { top: Some(v.top.0), right: Some(v.right.0), bottom: Some(v.bottom.0), left: Some(v.left.0) };
        self
    }
    fn corner_radii(mut self, v: impl Into<Corners<Pixels>>) -> Self {
        let v = v.into();
        self.style().radii = Corners {
            top_left: Some(v.top_left.0),
            top_right: Some(v.top_right.0),
            bottom_right: Some(v.bottom_right.0),
            bottom_left: Some(v.bottom_left.0),
        };
        self
    }
    fn shadow(mut self, v: Vec<BoxShadow>) -> Self {
        self.style().shadows = Some(v);
        self
    }
    fn opacity(mut self, v: f32) -> Self {
        self.style().opacity = Some(v);
        self
    }
    fn cursor(mut self, v: CursorStyle) -> Self {
        self.style().cursor = Some(v);
        self
    }
    fn text_color(mut self, v: impl Into<Hsla>) -> Self {
        self.style().text.color = Some(v.into());
        self
    }
    fn text_size(mut self, v: impl Into<Pixels>) -> Self {
        self.style().text.size = Some(v.into().0);
        self
    }
    fn line_height(mut self, v: impl Into<DefiniteLength>) -> Self {
        self.style().text.line = Some(v.into());
        self
    }
    fn font_family(mut self, v: impl Into<SharedString>) -> Self {
        self.style().text.family = Some(v.into());
        self
    }
    fn font_weight(mut self, v: FontWeight) -> Self {
        self.style().text.weight = Some(v.0);
        self
    }
    fn font_features(mut self, v: FontFeatures) -> Self {
        self.style().text.features = Some(v);
        self
    }
    /// Everything `v` says, over what was said.
    fn refine_style(mut self, v: &StyleRefinement) -> Self {
        self.style().refine(v);
        self
    }
}

impl Styled for StyleRefinement {
    fn style(&mut self) -> &mut StyleRefinement {
        self
    }
}

impl From<Size<Pixels>> for StyleRefinement {
    fn from(s: Size<Pixels>) -> Self {
        Self::default().w(s.width).h(s.height)
    }
}
