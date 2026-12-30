//! What is drawn: shapes, and where they go.

use crate::path::{self, Step};
use crate::raster::{self, Cap, Cover, Join, Rule, Style};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn from_xy(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// One whose sides are in order: it may have no width, but not less.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect([f32; 4]);

impl Rect {
    pub fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Option<Self> {
        let all = [left, top, right, bottom];
        (all.iter().all(|v| v.is_finite()) && left <= right && top <= bottom).then_some(Self(all))
    }
    pub fn from_xywh(x: f32, y: f32, width: f32, height: f32) -> Option<Self> {
        Self::from_ltrb(x, y, x + width, y + height)
    }
    pub fn left(&self) -> f32 {
        self.0[0]
    }
    pub fn top(&self) -> f32 {
        self.0[1]
    }
    pub fn right(&self) -> f32 {
        self.0[2]
    }
    pub fn bottom(&self) -> f32 {
        self.0[3]
    }
    pub fn width(&self) -> f32 {
        self.0[2] - self.0[0]
    }
    pub fn height(&self) -> f32 {
        self.0[3] - self.0[1]
    }
}

/// Moves, sizes and turns.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Transform(pub(super) path::Transform);

impl Transform {
    pub fn identity() -> Self {
        Self::default()
    }
    /// x' = sx x + kx y + tx, y' = ky x + sy y + ty.
    pub fn from_row(sx: f32, ky: f32, kx: f32, sy: f32, tx: f32, ty: f32) -> Self {
        Self(path::Transform([sx, ky, kx, sy, tx, ty]))
    }
    pub fn from_translate(x: f32, y: f32) -> Self {
        Self(path::Transform::moved(x, y))
    }
    pub fn from_scale(x: f32, y: f32) -> Self {
        Self(path::Transform::sized(x, y))
    }
    pub fn from_rotate(degrees: f32) -> Self {
        Self(path::Transform::turned(degrees))
    }
    /// The other one, and then this.
    pub fn pre_concat(self, first: Self) -> Self {
        Self(first.0.then(&self.0))
    }
    /// This one, and then the other.
    pub fn post_concat(self, next: Self) -> Self {
        Self(self.0.then(&next.0))
    }
    pub fn pre_scale(self, x: f32, y: f32) -> Self {
        self.pre_concat(Self::from_scale(x, y))
    }
    pub fn post_scale(self, x: f32, y: f32) -> Self {
        self.post_concat(Self::from_scale(x, y))
    }
    pub fn pre_translate(self, x: f32, y: f32) -> Self {
        self.pre_concat(Self::from_translate(x, y))
    }
    pub fn post_translate(self, x: f32, y: f32) -> Self {
        self.post_concat(Self::from_translate(x, y))
    }
    pub fn invert(&self) -> Option<Self> {
        self.0.back().map(Self)
    }
    /// It leaves what is level and what is upright as it was.
    pub(super) fn is_straight(&self) -> bool {
        self.0.0[1] == 0.0 && self.0.0[2] == 0.0
    }
    /// Whole pixels, and nothing else.
    pub(super) fn only_moves(&self) -> bool {
        let [a, b, c, d, x, y] = self.0.0;
        [a, b, c, d] == [1.0, 0.0, 0.0, 1.0] && x.fract() == 0.0 && y.fract() == 0.0
    }
    pub(super) fn of_rect(&self, r: Rect) -> Rect {
        let [x0, y0, x1, y1] = r.0;
        Rect(path::around([[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| self.0.of(p))))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Path {
    steps: Vec<Step>,
    bounds: Rect,
}

impl Path {
    /// If there is something in it, and it is somewhere.
    fn new(steps: Vec<Step>) -> Option<Self> {
        if points(&steps).any(|p| !p[0].is_finite() || !p[1].is_finite()) {
            return None;
        }
        let first = points(&steps).next()?;
        let [x0, y0, x1, y1] = points(&steps).fold([first[0], first[1], first[0], first[1]], |b, [x, y]| {
            [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
        });
        let bounds = Rect::from_ltrb(x0, y0, x1, y1)?;
        (steps.len() > 1).then_some(Self { steps, bounds })
    }

    /// Around all of its points, the ones that pull from its curves included.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
    pub fn points(&self) -> impl Iterator<Item = Point> {
        points(&self.steps).map(|[x, y]| Point { x, y })
    }
    /// In pieces, as they are in a line of pieces.
    pub fn dash(&self, dash: &StrokeDash) -> Option<Self> {
        Self::new(path::dashed(&self.steps, &dash.pattern, dash.from))
    }

    pub(super) fn covered(&self, style: Style, place: &Transform, within: [i32; 4]) -> Option<Cover> {
        raster::cover(&self.steps, style, &place.0, within)
    }
    pub(super) fn stroked(&self, s: &Stroke, place: &Transform, within: [i32; 4]) -> Option<Cover> {
        let dashed = s.dash.as_ref().map(|d| path::dashed(&self.steps, &d.pattern, d.from));
        let line = raster::Stroke { width: s.width, cap: s.line_cap, join: s.line_join, miter: s.miter_limit };
        raster::cover(dashed.as_ref().unwrap_or(&self.steps), Style::Stroke(line), &place.0, within)
    }
}

fn points(steps: &[Step]) -> impl Iterator<Item = path::Point> {
    steps.iter().flat_map(|s| {
        let (all, n) = match *s {
            Step::Start(p) | Step::Line(p) => ([p; 3], 1),
            Step::Quadratic(a, p) => ([a, p, p], 2),
            Step::Cubic(a, b, p) => ([a, b, p], 3),
            Step::Close => ([[0.0; 2]; 3], 0),
        };
        all.into_iter().take(n)
    })
}

/// Makes a [`Path`] step by step.
#[derive(Clone, Default)]
pub struct PathBuilder(path::Builder);

impl PathBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn from_rect(r: Rect) -> Path {
        let mut b = Self::new();
        b.push_rect(r);
        Path { steps: b.0.build(), bounds: r }
    }
    pub fn from_circle(x: f32, y: f32, radius: f32) -> Option<Path> {
        let mut b = Self::new();
        b.push_circle(x, y, radius);
        b.finish()
    }
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.0.start(x, y);
    }
    pub fn line_to(&mut self, x: f32, y: f32) {
        self.0.line(x, y);
    }
    pub fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quadratic([x1, y1, x, y]);
    }
    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic([x1, y1, x2, y2, x, y]);
    }
    pub fn close(&mut self) {
        self.0.close();
    }
    pub fn push_rect(&mut self, r: Rect) {
        self.0.rect([r.left(), r.top(), r.width(), r.height()], [0.0; 2]);
    }
    pub fn push_circle(&mut self, x: f32, y: f32, radius: f32) {
        if radius > 0.0 {
            self.0.ellipse(x, y, radius, radius);
        }
    }
    pub fn finish(self) -> Option<Path> {
        Path::new(self.0.build())
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum FillRule {
    #[default]
    Winding,
    EvenOdd,
}

impl From<FillRule> for Style {
    fn from(rule: FillRule) -> Self {
        Self::Fill(match rule {
            FillRule::Winding => Rule::NonZero,
            FillRule::EvenOdd => Rule::EvenOdd,
        })
    }
}

pub type LineCap = Cap;
pub type LineJoin = Join;

#[derive(Clone, PartialEq, Debug)]
pub struct Stroke {
    pub width: f32,
    /// How many times its width a corner can stick out.
    pub miter_limit: f32,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub dash: Option<StrokeDash>,
}

impl Default for Stroke {
    fn default() -> Self {
        let s = raster::Stroke::default();
        Self { width: s.width, miter_limit: s.miter, line_cap: s.cap, line_join: s.join, dash: None }
    }
}

/// A piece of line, a gap, another piece…
#[derive(Clone, PartialEq, Debug)]
pub struct StrokeDash {
    pattern: Vec<f32>,
    from: f32,
}

impl StrokeDash {
    /// Two lengths or more, a gap for each piece, that begin at `from`.
    pub fn new(pattern: Vec<f32>, from: f32) -> Option<Self> {
        let good = pattern.iter().all(|v| v.is_finite() && *v >= 0.0) && pattern.iter().sum::<f32>() > 0.0;
        (good && from.is_finite() && pattern.len() >= 2 && pattern.len().is_multiple_of(2))
            .then_some(Self { pattern, from })
    }
}
