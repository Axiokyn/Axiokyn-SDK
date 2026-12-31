//! What a frame is made of: pieces for the engine, in layers with the fields
//! between them, and what an app can draw by itself in a `canvas`.

use crate::color::{Background, Hsla};
use crate::design::Field;
use crate::geometry::{Bounds, Corners, Edges, Pixels, Point, holds, shared};
use crate::layout::{fit_radii, snap_line};
use crate::picture;
use crate::stage::Seen;
use crate::style::BoxShadow;
use crate::text::Laid;
use gui::paint::{Boxed, Curve, Frame, Look, Picture};
use gui::path::{Builder, Fit, Outline};
use gui::pieces::{Group, Piece, Pieces};
use gui::text::Inks;
use gui::{Brush, Color};
use std::rc::Rc;

/// The fields of a layer are over all of its pieces.
#[derive(Default)]
pub(crate) struct Layer {
    pub pieces: Vec<Piece>,
    pub fields: Vec<Field>,
}

/// Everything is given in the units of the app, and goes out in the window's.
pub(crate) struct Painter {
    pub layers: Vec<Layer>,
    /// Nothing is seen out of here.
    pub clip: [f32; 4],
    pub alpha: f32,
    /// The texts that are seen, when somebody wants to know.
    pub texts: Option<Vec<Seen>>,
    /// How many units of the window there are in one of the app.
    zoom: f32,
    /// Pixels of the screen in a unit of the app.
    scale: f32,
}

fn visible([_, _, w, h]: [f32; 4]) -> bool {
    w > 0.0 && h > 0.0
}

fn clear() -> Brush {
    Brush::Solid(Color::default())
}

impl Painter {
    pub fn new(size: [f32; 2], zoom: f32, scale: f32) -> Self {
        let clip = [0.0, 0.0, size[0], size[1]];
        Self { layers: vec![Layer::default()], clip, alpha: 1.0, texts: None, zoom, scale }
    }

    fn all(&self, v: [f32; 4]) -> [f32; 4] {
        v.map(|v| v * self.zoom)
    }

    /// `solid`: the parts of it where something is painted.
    fn push(&mut self, place: [f32; 4], solid: &[[f32; 4]], look: Look) {
        let seen = shared(place, self.clip);
        if self.alpha <= 0.0 || !visible(seen) {
            return;
        }
        let over = |f: &Field| {
            let cut = [f.cut_left, f.cut_top, f.cut_across, f.cut_down].map(|v| v / self.zoom);
            solid.iter().any(|s| visible(shared(shared(*s, seen), cut)))
        };
        if self.layers.last().is_none_or(|l| l.fields.iter().any(over)) {
            self.layers.push(Layer::default());
        }
        let piece = Piece { place: self.all(place), clip: self.all(self.clip), alpha: self.alpha, look };
        if let Some(l) = self.layers.last_mut() {
            l.pieces.push(piece);
        }
    }

    /// In the units of the app; `cut` too.
    pub fn field(&mut self, place: [f32; 4], mut f: Field) {
        let cut = shared(place, self.clip);
        if !visible(cut) {
            return;
        }
        // (It may say that it goes a bit lower.)
        let place = [place[0], place[1] + f.top, place[2], place[3]];
        [f.left, f.top, f.across, f.down] = self.all(place);
        [f.cut_left, f.cut_top, f.cut_across, f.cut_down] = self.all(cut);
        f.size *= self.zoom;
        if let Some(l) = self.layers.last_mut() {
            l.fields.push(f);
        }
    }

    pub fn fill(&mut self, place: [f32; 4], radii: [f32; 4], with: &Background) {
        if !with.is_transparent() {
            if self.alpha >= 1.0 && with.covers() {
                self.hide_texts(shared(place, self.clip));
            }
            let frame = Frame { border: 0.0, radius: self.all(radii) };
            let look = Boxed { fill: with.brush(), line: Color::default(), frame };
            self.push(place, &[place], Look::Box(Rc::new(look)));
        }
    }

    /// The ones that are all under something are not seen any more.
    fn hide_texts(&mut self, under: [f32; 4]) {
        let under = self.all(under);
        if let Some(texts) = &mut self.texts {
            texts.retain(|t| {
                let seen = shared(t.place, t.clip);
                shared(seen, under) != seen
            });
        }
    }

    /// `widths`: left, right, top and bottom.
    pub fn border(&mut self, place: [f32; 4], radii: [f32; 4], [l, r, t, b]: [f32; 4], color: Hsla, dashed: bool) {
        let [x, y, w, h] = place;
        if color.a <= 0.0 || l.max(r).max(t).max(b) <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let sides = [[x, y, w, t], [x, y + h - b, w, b], [x, y + t, l, h - t - b], [x + w - r, y + t, r, h - t - b]];
        let same = l == r && l == t && l == b;
        if dashed && same {
            let half = l / 2.0;
            let mut p = PathBuilder::stroke(Pixels(l));
            p.round_rect([x + half, y + half, w - l, h - l], radii.map(|r| (r - half).max(0.0)));
            p.dash = [2.0 * l, l];
            return self.path(&p.done(), &color.into());
        }
        if same {
            let frame = Frame { border: l * self.zoom, radius: self.all(radii) };
            let look = Boxed { fill: clear(), line: color.into(), frame };
            return self.push(place, &sides, Look::Box(Rc::new(look)));
        }
        for s in sides {
            self.push(s, &[s], Look::Fill(Brush::Solid(color.into())));
        }
    }

    pub fn shadow(&mut self, [x, y, w, h]: [f32; 4], radii: [f32; 4], s: &BoxShadow) {
        let (w, h) = (w + 2.0 * s.spread, h + 2.0 * s.spread);
        let at = [x + s.offset[0] - s.spread, y + s.offset[1] - s.spread];
        if s.color.a <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if s.blur <= 0.0 {
            return self.fill([at[0], at[1], w, h], radii, &s.color.into());
        }
        let by = self.scale;
        let from = at.map(|v| (v * by).floor());
        let to = [((at[0] + w) * by).ceil(), ((at[1] + h) * by).ceil()];
        let size = [to[0] - from[0], to[1] - from[1]];
        let (image, reach) = picture::shadow(size, radii.map(|r| r * by), s.blur * by);
        let place = [from[0] - reach, from[1] - reach, size[0] + 2.0 * reach, size[1] + 2.0 * reach];
        self.picture(place.map(|v| v / by), image, Some(s.color), Fit::Fill, 0.0);
    }

    pub fn picture(&mut self, place: [f32; 4], image: gui::Image, tint: Option<Hsla>, fit: Fit, turn: f32) {
        if image.dims() != [0; 2] && tint.is_none_or(|t| t.a > 0.0) {
            // A colour with nothing in it is no colour for the engine.
            let tint = tint.map(|t| Color::from(Hsla { a: t.a.max(1.0 / 255.0), ..t })).unwrap_or_default();
            self.push(place, &[place], Look::Picture(Rc::new(Picture { image, tint, fit, turn })));
        }
    }

    pub fn text(
        &mut self,
        at: [f32; 2],
        text: &str,
        laid: &Laid,
        color: Hsla,
        marked: Option<Hsla>,
        behind: Option<Hsla>,
    ) {
        let place = [at[0], at[1], laid.size[0], laid.size[1]];
        if visible(shared(place, self.clip)) && self.alpha > 0.0 {
            let seen = Seen { text: text.to_owned(), place: self.all(place), clip: self.all(self.clip) };
            self.texts.iter_mut().for_each(|t| t.push(seen.clone()));
        }
        let look = Inks {
            text: color.into(),
            selected: marked.unwrap_or(color).into(),
            behind_selected: behind.map(Color::from).unwrap_or_default(),
        };
        self.push(place, &[place], Look::Text(laid.placed.clone(), Rc::new(look)));
    }

    pub fn path(&mut self, p: &Path, with: &Background) {
        let Some([x0, y0, x1, y1]) = p.bounds() else { return };
        let half = p.width.unwrap_or(0.0) / 2.0 + 1.0;
        let from = [x0 - half, y0 - half].map(|v| (v * self.scale).floor() / self.scale);
        let place = [from[0], from[1], x1 + half - from[0], y1 + half - from[1]];
        let to = |[x, y]: [f32; 2]| [(x - from[0]) * self.zoom, (y - from[1]) * self.zoom];
        let mut b = Builder::default();
        for s in &p.steps {
            match *s {
                Step::Start(p) => {
                    let [x, y] = to(p);
                    b.start(x, y);
                }
                Step::Line(p) => {
                    let [x, y] = to(p);
                    b.line(x, y);
                }
                Step::Curve(a, c, p) => {
                    let ([ax, ay], [bx, by], [x, y]) = (to(a), to(c), to(p));
                    b.cubic([ax, ay, bx, by, x, y]);
                }
                Step::Close => b.close(),
            }
        }
        let (fill, stroke) = if p.width.is_some() { (clear(), with.brush()) } else { (with.brush(), clear()) };
        let look = Curve {
            outline: Outline::from(b),
            fit: Fit::Preserve,
            view: [0.0; 4],
            fill,
            stroke,
            width: p.width.unwrap_or(0.0) * self.zoom,
            cap: 0,
            join: 0,
            miter: 4.0,
            dash: p.dash.map(|v| v * self.zoom),
        };
        self.push(place, &[place], Look::Curve(Rc::new(look)));
    }

    pub fn pieces(&mut self, place: [f32; 4], zoom: f32, moving: bool, pieces: Pieces) {
        if !pieces.is_empty() {
            let group = Group { frame: None, zoom: zoom * self.zoom, moving, pieces };
            self.push(place, &[place], Look::Group(Rc::new(group)));
        }
    }

    pub fn quad(&mut self, q: &PaintQuad) {
        let place = q.bounds.sides();
        let r = q.corners;
        let radii = Corners {
            top_left: Some(r.top_left.0),
            top_right: Some(r.top_right.0),
            bottom_right: Some(r.bottom_right.0),
            bottom_left: Some(r.bottom_left.0),
        };
        let radii = fit_radii(&radii, [place[2], place[3]]);
        self.fill(place, radii, &q.background);
        let Edges { top, right, bottom, left } = q.border;
        let widths = [left, right, top, bottom].map(|v| snap_line(v.0, self.scale));
        self.border(place, radii, widths, q.border_color, false);
    }
}

/// Whether the mouse is there, and it is seen.
pub(crate) fn is_at(at: [f32; 2], rect: [f32; 4], clip: [f32; 4]) -> bool {
    holds(rect, at) && holds(clip, at)
}

// ---------------------------------------------------------------- for the app

/// A box, to be painted with `Window::paint_quad`.
#[derive(Clone, PartialEq, Debug)]
pub struct PaintQuad {
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) corners: Corners<Pixels>,
    pub(crate) background: Background,
    pub(crate) border: Edges<Pixels>,
    pub(crate) border_color: Hsla,
}

pub fn fill(bounds: impl Into<Bounds<Pixels>>, with: impl Into<Background>) -> PaintQuad {
    PaintQuad {
        bounds: bounds.into(),
        corners: Corners::all(Pixels(0.0)),
        background: with.into(),
        border: Edges::all(Pixels(0.0)),
        border_color: crate::color::transparent_black(),
    }
}

impl PaintQuad {
    pub fn corner_radii(self, v: impl Into<Corners<Pixels>>) -> Self {
        Self { corners: v.into(), ..self }
    }
    pub fn border_widths(self, v: impl Into<Edges<Pixels>>) -> Self {
        Self { border: v.into(), ..self }
    }
    pub fn border_color(self, v: impl Into<Hsla>) -> Self {
        Self { border_color: v.into(), ..self }
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Start([f32; 2]),
    Line([f32; 2]),
    Curve([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

/// A line, or a shape. For `Window::paint_path`.
#[derive(Clone, Debug)]
pub struct Path {
    steps: Vec<Step>,
    width: Option<f32>,
    dash: [f32; 2],
}

impl Path {
    /// From where to where, with what the curves lean on.
    fn bounds(&self) -> Option<[f32; 4]> {
        let mut all: Option<[f32; 4]> = None;
        let mut add = |[x, y]: [f32; 2]| {
            all = Some(match all {
                None => [x, y, x, y],
                Some([a, b, c, d]) => [a.min(x), b.min(y), c.max(x), d.max(y)],
            });
        };
        for s in &self.steps {
            match *s {
                Step::Start(p) | Step::Line(p) => add(p),
                Step::Curve(a, b, p) => [a, b, p].into_iter().for_each(&mut add),
                Step::Close => {}
            }
        }
        all
    }
}

/// Makes a [`Path`], from one place to the next.
#[derive(Clone, Debug)]
pub struct PathBuilder {
    steps: Vec<Step>,
    width: Option<f32>,
    pub(crate) dash: [f32; 2],
}

/// What makes a quarter of a circle out of a curve.
const ROUND: f32 = 0.552_284_8;

impl PathBuilder {
    pub fn stroke(width: Pixels) -> Self {
        Self { steps: Vec::new(), width: Some(width.0), dash: [0.0; 2] }
    }
    pub fn fill() -> Self {
        Self { steps: Vec::new(), width: None, dash: [0.0; 2] }
    }
    pub fn move_to(&mut self, p: Point<Pixels>) {
        self.steps.push(Step::Start([p.x.0, p.y.0]));
    }
    pub fn line_to(&mut self, p: Point<Pixels>) {
        self.steps.push(Step::Line([p.x.0, p.y.0]));
    }
    pub fn cubic_bezier_to(&mut self, to: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>) {
        let [a, b, to] = [a, b, to].map(|p| [p.x.0, p.y.0]);
        self.steps.push(Step::Curve(a, b, to));
    }
    pub fn close(&mut self) {
        self.steps.push(Step::Close);
    }
    pub(crate) fn round_rect(&mut self, [x, y, w, h]: [f32; 4], [tl, tr, br, bl]: [f32; 4]) {
        let (x1, y1) = (x + w, y + h);
        let k = 1.0 - ROUND;
        self.steps.push(Step::Start([x + tl, y]));
        self.steps.push(Step::Line([x1 - tr, y]));
        self.steps.push(Step::Curve([x1 - tr * k, y], [x1, y + tr * k], [x1, y + tr]));
        self.steps.push(Step::Line([x1, y1 - br]));
        self.steps.push(Step::Curve([x1, y1 - br * k], [x1 - br * k, y1], [x1 - br, y1]));
        self.steps.push(Step::Line([x + bl, y1]));
        self.steps.push(Step::Curve([x + bl * k, y1], [x, y1 - bl * k], [x, y1 - bl]));
        self.steps.push(Step::Line([x, y + tl]));
        self.steps.push(Step::Curve([x, y + tl * k], [x + tl * k, y], [x + tl, y]));
        self.steps.push(Step::Close);
    }
    fn done(self) -> Path {
        Path { steps: self.steps, width: self.width, dash: self.dash }
    }
    /// `Err` if there is nothing in it.
    pub fn build(self) -> Result<Path, crate::Gone> {
        if self.steps.len() > 1 { Ok(self.done()) } else { Err(crate::Gone) }
    }
}
