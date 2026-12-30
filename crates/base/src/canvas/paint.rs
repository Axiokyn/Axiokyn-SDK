//! What a shape is painted with.

use super::colour::byte;
use super::stretch::Stretch;
use super::{Color, PixmapRef, Point, Transform};
use crate::gradient::{Gradient, Spread};
use crate::path;

#[derive(Clone, Debug)]
pub struct Paint<'a> {
    pub shader: Shader<'a>,
    /// With soft borders; if not, each pixel is in or out.
    pub anti_alias: bool,
}

impl Default for Paint<'_> {
    fn default() -> Self {
        Self { shader: Shader::SolidColor(Color::BLACK), anti_alias: true }
    }
}

impl Paint<'_> {
    pub fn set_color(&mut self, color: Color) {
        self.shader = Shader::SolidColor(color);
    }
}

#[derive(Clone, Debug)]
pub enum Shader<'a> {
    SolidColor(Color),
    /// What [`LinearGradient::new`] and [`RadialGradient::new`] make.
    Gradient(Colours),
    /// What [`Pattern::new`] makes.
    Pattern(Pattern<'a>),
}

pub type SpreadMode = Spread;

/// A gradient and where it goes, without looking at what is painted with it.
#[derive(Clone, Debug)]
pub struct Colours {
    of: Gradient,
    place: path::Transform,
}

/// A colour and where it is, from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GradientStop(f32, Color);

impl GradientStop {
    pub fn new(at: f32, color: Color) -> Self {
        Self(if at.is_finite() { at.clamp(0.0, 1.0) } else { 0.0 }, color)
    }
}

/// Along a line from a point to another.
pub struct LinearGradient;

impl LinearGradient {
    pub fn new(
        start: Point,
        end: Point,
        stops: Vec<GradientStop>,
        mode: SpreadMode,
        transform: Transform,
    ) -> Option<Shader<'static>> {
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        shader(path::Transform([dx, dy, -dy, dx, start.x, start.y]), None, stops, mode, transform)
    }
}

/// From a point to the edge of a circle that is around it.
pub struct RadialGradient;

impl RadialGradient {
    pub fn new(
        start: Point,
        end: Point,
        radius: f32,
        stops: Vec<GradientStop>,
        mode: SpreadMode,
        transform: Transform,
    ) -> Option<Shader<'static>> {
        if radius.is_nan() || radius <= 0.0 {
            return None;
        }
        let from = [(start.x - end.x) / radius, (start.y - end.y) / radius];
        shader(path::Transform([radius, 0.0, 0.0, radius, end.x, end.y]), Some(from), stops, mode, transform)
    }
}

fn shader(
    unit: path::Transform,
    round: Option<path::Point>,
    stops: Vec<GradientStop>,
    spread: Spread,
    place: Transform,
) -> Option<Shader<'static>> {
    let last = stops.last()?.1;
    let mut stops: Vec<_> = stops.into_iter().map(|s| (s.0, s.1.0)).collect();
    // One that is before the one before it is where that one.
    let mut far = 0.0f32;
    for s in &mut stops {
        far = far.max(s.0);
        s.0 = far;
    }
    // Without length there is only the last colour.
    let place = unit.then(&place.0);
    let Some(back) = place.back().filter(|_| stops.len() > 1) else { return Some(Shader::SolidColor(last)) };
    Some(Shader::Gradient(Colours { of: Gradient { round, back, spread, stops }, place }))
}

/// How the pixels of a picture that is not at its own size are made.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum FilterQuality {
    /// The one that is there.
    #[default]
    Nearest,
    /// Of the four around.
    Bilinear,
    /// Of the sixteen around.
    Bicubic,
}

/// A picture to paint with.
#[derive(Clone, Debug)]
pub struct Pattern<'a> {
    of: PixmapRef<'a>,
    spread: Spread,
    quality: FilterQuality,
    opacity: f32,
    place: Transform,
}

impl<'a> Pattern<'a> {
    pub fn new(
        of: PixmapRef<'a>,
        spread: SpreadMode,
        quality: FilterQuality,
        opacity: f32,
        place: Transform,
    ) -> Shader<'a> {
        Shader::Pattern(Self { of, spread, quality, opacity, place })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PixmapPaint {
    pub opacity: f32,
    pub quality: FilterQuality,
}

impl Default for PixmapPaint {
    fn default() -> Self {
        Self { opacity: 1.0, quality: FilterQuality::Nearest }
    }
}

/// A [`Shader`] in its place, that says the colour of each pixel.
pub(super) enum Source<'a> {
    Nothing,
    Plain([u8; 4]),
    /// With its colours already made, if they are many pixels.
    Gradient(Gradient, Vec<[u8; 4]>),
    Picture(Stretch<'a>),
}

/// In how many a gradient is kept, more than any screen can tell apart.
const COLOURS: usize = 1024;

impl<'a> Shader<'a> {
    /// To paint so many lines of so many pixels from a place on.
    pub(super) fn placed(&self, place: &Transform, across: (i32, usize), lines: usize) -> Source<'a> {
        match self {
            Self::SolidColor(c) if c.0[3] <= 0.0 => Source::Nothing,
            Self::SolidColor(c) => Source::Plain(crate::gradient::full(c.0).map(byte)),
            Self::Gradient(g) => {
                let Some(back) = g.place.then(&place.0).back() else { return Source::Nothing };
                let made = if across.1 * lines > COLOURS * 2 { COLOURS } else { 0 };
                let colours = (0..made).map(|i| g.of.colour(i as f32 / (COLOURS - 1) as f32).map(byte)).collect();
                Source::Gradient(Gradient { back, ..g.of.clone() }, colours)
            }
            Self::Pattern(p) => {
                let opacity = byte(p.opacity.clamp(0.0, 1.0));
                match p.place.0.then(&place.0).back() {
                    Some(back) if opacity > 0 => {
                        Source::Picture(Stretch::new(p.of, p.spread, p.quality, opacity, back, across))
                    }
                    _ => Source::Nothing,
                }
            }
        }
    }
}

impl Source<'_> {
    /// The colours of a line, from one of the pixels on. `left`: where the first
    /// one of the line is.
    pub(super) fn line(&mut self, left: i32, from: usize, y: i32, out: &mut [[u8; 4]]) {
        let middle = |i: usize| [left as f32 + (from + i) as f32 + 0.5, y as f32 + 0.5];
        match self {
            Self::Nothing => out.fill([0; 4]),
            Self::Plain(c) => out.fill(*c),
            Self::Gradient(g, colours) => {
                let at = |i: usize| {
                    let t = g.along(middle(i));
                    let made = colours.get((t * (COLOURS - 1) as f32 + 0.5) as usize);
                    made.copied().unwrap_or_else(|| g.colour(t).map(byte))
                };
                if g.round.is_none() && g.back.0[0] == 0.0 {
                    return out.fill(at(0));
                }
                out.iter_mut().enumerate().for_each(|(i, out)| *out = at(i));
            }
            Self::Picture(p) => p.line(from, y, out),
        }
    }
}
