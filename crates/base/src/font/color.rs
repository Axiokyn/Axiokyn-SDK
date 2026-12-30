//! Letters with colours of their own, like the emoji: drawn with layers and
//! gradients, or as pictures.
//!
//! What a font with many weights would change in them is not looked at.

use super::{Data, Font};
use crate::path::{self, Transform};
use crate::png;
use crate::raster::{self, Rule, Style};

/// Red, green, blue and how opaque, already multiplied by it.
pub(super) type Colour = [f32; 4];

/// How deep the layers of a letter go.
const DEEPEST: u32 = 32;

struct Painter<'a> {
    font: &'a Font<'a>,
    colr: Data<'a>,
    place: &'a [i16],
    /// The one of the text, not multiplied.
    text: Colour,
    width: usize,
    height: usize,
}

/// Where in the picture what is painted is seen: everywhere if `None`.
type Clip<'a> = Option<&'a [f32]>;

impl<'a> Data<'a> {
    fn at24(self, at: usize) -> Option<Self> {
        self.u24(at).filter(|v| *v > 0).and_then(|v| self.from(v as usize))
    }
    /// With 14 bits after the point, and with 16.
    fn part(self, at: usize) -> Option<f32> {
        self.i16(at).map(|v| v as f32 / 16384.0)
    }
    fn fixed(self, at: usize) -> Option<f32> {
        self.u32(at).map(|v| v as i32 as f32 / 65536.0)
    }
}

/// The layers of a letter: a list of glyphs with a colour each, or a drawing.
enum Drawing<'a> {
    Layers { from: usize, many: usize },
    Paint(Data<'a>),
}

impl<'a> Font<'a> {
    fn drawing(&self, colr: Data<'a>, glyph: u16) -> Option<Drawing<'a>> {
        if colr.u16(0)? >= 1 {
            if let Some(list) = colr.at32(14) {
                let n = list.u32(0)? as usize;
                let i = super::first(n, |i| list.u16(4 + i * 6).is_none_or(|g| g >= glyph));
                if let Some(at) = i.map(|i| 4 + i * 6).filter(|at| list.u16(*at) == Some(glyph)) {
                    return Some(Drawing::Paint(list.at32(at + 2)?));
                }
            }
        }
        let list = colr.at32(4)?;
        let i = super::first(colr.u16(2)? as usize, |i| list.u16(i * 6).is_none_or(|g| g >= glyph))?;
        let same = list.u16(i * 6)? == glyph;
        same.then_some(Drawing::Layers { from: list.u16(i * 6 + 2)? as usize, many: list.u16(i * 6 + 4)? as usize })
    }

    /// Whether some of its letters take the colour of the text only in part.
    pub fn has_colours(&self) -> bool {
        self.table(b"COLR").is_some()
    }

    /// Paints a glyph with layers. `to`: from the units of the font to pixels.
    /// Where its left and its top are, how big it is, and its pixels.
    pub(super) fn layers(
        &self,
        glyph: u16,
        place: &[i16],
        to: &Transform,
        text: Colour,
    ) -> Option<([i32; 2], [usize; 2], Vec<Colour>)> {
        let colr = self.table(b"COLR")?;
        let what = self.drawing(colr, glyph)?;
        let mut p = Painter { font: self, colr, place, text, width: 0, height: 0 };
        let mut area: Option<[f32; 4]> = None;
        if let Some([x0, y0, x1, y1]) = p.clip_box(glyph) {
            for c in [[x0, y0], [x1, y0], [x0, y1], [x1, y1]] {
                join(&mut area, to.of(c));
            }
        } else {
            match what {
                Drawing::Layers { from, many } => {
                    (from..from + many).for_each(|i| p.glyph_area(p.layer(i).map_or(0, |l| l.0), to, &mut area));
                }
                Drawing::Paint(d) => p.area(d, to, &mut area, 0),
            }
        }
        let (at, size) = super::glyph::pixels(area?)?;
        (p.width, p.height) = (size[0], size[1]);
        let to = to.then(&Transform::moved(-at[0] as f32, -at[1] as f32));
        let mut out = vec![[0.0; 4]; size[0] * size[1]];
        match what {
            Drawing::Layers { from, many } => {
                for (g, colour) in (from..from + many).map_while(|i| p.layer(i)) {
                    let (Some(mask), Some(c)) = (p.mask(g, &to, None), p.colour(colour, 1.0)) else { continue };
                    p.fill(&mut out, Some(&mask), |_| c);
                }
            }
            Drawing::Paint(d) => p.paint(d, &to, None, &mut out, 0)?,
        }
        Some((at, size, out))
    }
}

fn join(all: &mut Option<[f32; 4]>, [x, y]: [f32; 2]) {
    let [x0, y0, x1, y1] = all.unwrap_or([x, y, x, y]);
    *all = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
}

impl<'a> Painter<'a> {
    /// The box nothing of a glyph gets out of, if the font says it.
    fn clip_box(&self, glyph: u16) -> Option<[f32; 4]> {
        let list = (self.colr.u16(0)? >= 1).then(|| self.colr.at32(22))??;
        let i = super::first(list.u32(1)? as usize, |i| list.u16(5 + i * 7 + 2).is_none_or(|end| end >= glyph))?;
        let b = list.at24(5 + i * 7 + 4).filter(|_| list.u16(5 + i * 7).is_some_and(|g| g <= glyph))?;
        let v = |i: usize| b.i16(1 + i * 2).map(f32::from);
        Some([v(0)?, v(1)?, v(2)?, v(3)?])
    }

    /// The glyph of a layer and its colour.
    fn layer(&self, i: usize) -> Option<(u16, u16)> {
        let list = self.colr.at32(8)?;
        if i >= self.colr.u16(12)? as usize {
            return None;
        }
        Some((list.u16(i * 4)?, list.u16(i * 4 + 2)?))
    }

    /// Not multiplied by how opaque it is.
    fn plain(&self, i: u16, alpha: f32) -> Option<Colour> {
        let [r, g, b, a] = match i {
            0xffff => self.text,
            i => {
                let t = self.font.table(b"CPAL")?;
                let at = (t.u16(12)? as usize + i as usize) * 4;
                if i >= t.u16(2)? {
                    return None;
                }
                let c = t.at32(8)?;
                [2, 1, 0, 3].map(|k| c.u8(at + k).unwrap_or(0) as f32 / 255.0)
            }
        };
        Some([r, g, b, a * alpha])
    }
    fn colour(&self, i: u16, alpha: f32) -> Option<Colour> {
        self.plain(i, alpha).map(full)
    }

    fn mask(&self, glyph: u16, to: &Transform, clip: Clip) -> Option<Vec<f32>> {
        let steps = self.font.outline(glyph, self.place)?;
        let m = raster::mask(&steps, Style::Fill(Rule::NonZero), to, self.width as u32, self.height as u32);
        let whole = m.into_iter().enumerate();
        Some(whole.map(|(i, v)| v as f32 / 255.0 * clip.map_or(1.0, |c| c[i])).collect())
    }

    fn fill(&self, out: &mut [Colour], clip: Clip, at: impl Fn([f32; 2]) -> Colour) {
        for (i, p) in out.iter_mut().enumerate() {
            let by = clip.map_or(1.0, |c| c[i]);
            if by > 0.0 {
                let c = at([(i % self.width) as f32 + 0.5, (i / self.width) as f32 + 0.5]);
                let rest = 1.0 - c[3] * by;
                (0..4).for_each(|k| p[k] = p[k] * rest + c[k] * by);
            }
        }
    }

    fn glyph_area(&self, glyph: u16, to: &Transform, all: &mut Option<[f32; 4]>) {
        let steps = self.font.outline(glyph, self.place).unwrap_or_default();
        let steps: Vec<_> = steps.iter().map(|s| s.map(|p| to.of(p))).collect();
        if let Some([x0, y0, x1, y1]) = path::bounds(&steps) {
            join(all, [x0, y0]);
            join(all, [x1, y1]);
        }
    }

    /// The parts of a paint that only puts another one inside, and how it
    /// moves it.
    fn moved(&self, d: Data<'a>) -> Option<(Data<'a>, Transform)> {
        let kind = d.u8(0)?;
        let word = |i: usize| d.i16(4 + i * 2).map(f32::from);
        let part = |i: usize| d.part(4 + i * 2);
        let around = |t: Transform, i: usize| {
            let (x, y) = (word(i)?, word(i + 1)?);
            Some(Transform::moved(-x, -y).then(&t).then(&Transform::moved(x, y)))
        };
        let skew = || {
            let [x, y] = [part(0)?, part(1)?].map(|a| (a * 180.0).to_radians().tan());
            Some(Transform([1.0, y, -x, 1.0, 0.0, 0.0]))
        };
        let t = match kind {
            12 | 13 => {
                let t = d.at24(4)?;
                let v = |i: usize| t.fixed(i * 4);
                Transform([v(0)?, v(1)?, v(2)?, v(3)?, v(4)?, v(5)?])
            }
            14 | 15 => Transform::moved(word(0)?, word(1)?),
            16 | 17 => Transform::sized(part(0)?, part(1)?),
            18 | 19 => around(Transform::sized(part(0)?, part(1)?), 2)?,
            20 | 21 => Transform::sized(part(0)?, part(0)?),
            22 | 23 => around(Transform::sized(part(0)?, part(0)?), 1)?,
            24 | 25 => Transform::turned(part(0)? * 180.0),
            26 | 27 => around(Transform::turned(part(0)? * 180.0), 1)?,
            28 | 29 => skew()?,
            30 | 31 => around(skew()?, 2)?,
            _ => return None,
        };
        Some((d.at24(1)?, t))
    }

    fn lists(&self, d: Data<'a>) -> impl Iterator<Item = Data<'a>> {
        let list = self.colr.at32(18);
        let (many, from) = (d.u8(1).unwrap_or(0) as usize, d.u32(2).unwrap_or(0) as usize);
        (from..from.saturating_add(many)).filter_map(move |i| {
            let list = list.filter(|l| l.u32(0).is_some_and(|n| i < n as usize))?;
            list.at32(4 + i * 4)
        })
    }

    /// How much of the picture a paint takes.
    fn area(&self, d: Data<'a>, to: &Transform, all: &mut Option<[f32; 4]>, deep: u32) {
        if deep > DEEPEST {
            return;
        }
        match d.u8(0) {
            Some(1) => self.lists(d).for_each(|d| self.area(d, to, all, deep + 1)),
            Some(10) => self.glyph_area(d.u16(4).unwrap_or(0), to, all),
            Some(11) => match d.u16(1).and_then(|g| self.font.drawing(self.colr, g)) {
                Some(Drawing::Paint(d)) => self.area(d, to, all, deep + 1),
                _ => {}
            },
            Some(32) => {
                for d in [d.at24(1), d.at24(5)].into_iter().flatten() {
                    self.area(d, to, all, deep + 1);
                }
            }
            _ => {
                if let Some((d, t)) = self.moved(d) {
                    self.area(d, &t.then(to), all, deep + 1);
                }
            }
        }
    }

    fn paint(&self, d: Data<'a>, to: &Transform, clip: Clip, out: &mut [Colour], deep: u32) -> Option<()> {
        if deep > DEEPEST {
            return None;
        }
        match d.u8(0)? {
            1 => self.lists(d).try_for_each(|d| self.paint(d, to, clip, out, deep + 1))?,
            2 | 3 => {
                let c = self.colour(d.u16(1)?, d.part(3)?)?;
                self.fill(out, clip, |_| c);
            }
            kind @ 4..=9 => {
                if let (Some(g), Some(back)) = (self.gradient(d, kind)?, to.back()) {
                    self.fill(out, clip, |p| g.at(back.of(p)));
                }
            }
            10 => {
                let mask = self.mask(d.u16(4)?, to, clip)?;
                self.paint(d.at24(1)?, to, Some(&mask), out, deep + 1)?;
            }
            11 => {
                if let Drawing::Paint(d) = self.font.drawing(self.colr, d.u16(1)?)? {
                    self.paint(d, to, clip, out, deep + 1)?;
                }
            }
            32 => {
                let layer = |at: usize| {
                    let mut own = vec![[0.0; 4]; out.len()];
                    self.paint(d.at24(at)?, to, None, &mut own, deep + 1)?;
                    Some(own)
                };
                let (over, mut under) = (layer(1)?, layer(5)?);
                let mode = d.u8(4)?;
                under.iter_mut().zip(over).for_each(|(u, o)| *u = blend(mode, o, *u));
                let width = self.width;
                self.fill(out, clip, |[x, y]| under[y as usize * width + x as usize]);
            }
            _ => {
                let (d, t) = self.moved(d)?;
                self.paint(d, &t.then(to), clip, out, deep + 1)?;
            }
        }
        Some(())
    }

    /// `Some(None)`: there is nothing to see.
    fn gradient(&self, d: Data<'a>, kind: u8) -> Option<Option<Gradient>> {
        let line = d.at24(1)?;
        let size = if kind % 2 == 1 { 10 } else { 6 };
        let stop = |i: usize| {
            let at = 3 + i * size;
            Some((line.part(at)?, self.plain(line.u16(at + 2)?, line.part(at + 4)?)?))
        };
        let mut stops = (0..line.u16(1)? as usize).map(stop).collect::<Option<Vec<_>>>()?;
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let v = |i: usize| d.i16(4 + i * 2).map(f32::from);
        let form = match kind {
            4 | 5 => {
                let [x0, y0, x1, y1, x2, y2] = [v(0)?, v(1)?, v(2)?, v(3)?, v(4)?, v(5)?];
                // Across the line from the first point to the third one.
                let ([ax, ay], [bx, by]) = ([x1 - x0, y1 - y0], [y2 - y0, x0 - x2]);
                let long = bx * bx + by * by;
                let part = (ax * bx + ay * by) / long;
                let (x, y) = (bx * part, by * part);
                let square = x * x + y * y;
                if long == 0.0 || square == 0.0 {
                    return Some(None);
                }
                Form::Line { from: [x0, y0], by: [x / square, y / square] }
            }
            6 | 7 => {
                let r = |i: usize| d.u16(4 + i * 2).map(f32::from);
                let (from, to) = ([v(0)?, v(1)?, r(2)?], [v(3)?, v(4)?, r(5)?]);
                Form::Circles { from, by: [to[0] - from[0], to[1] - from[1], to[2] - from[2]] }
            }
            _ => {
                let (from, to) = (d.part(8)? * 180.0 + 180.0, d.part(10)? * 180.0 + 180.0);
                Form::Turn { at: [v(0)?, v(1)?], from, by: to - from }
            }
        };
        let extend = line.u8(0)?;
        let whole = stops.last()?.0 - stops.first()?.0;
        let nothing = extend != 0 && whole == 0.0 || matches!(form, Form::Turn { by: 0.0, .. }) && extend != 0;
        Some((!nothing).then_some(Gradient { form, extend, stops }))
    }
}

fn full([r, g, b, a]: Colour) -> Colour {
    [r * a, g * a, b * a, a]
}

enum Form {
    Line {
        from: [f32; 2],
        by: [f32; 2],
    },
    Circles {
        from: [f32; 3],
        by: [f32; 3],
    },
    /// In degrees, against the clock.
    Turn {
        at: [f32; 2],
        from: f32,
        by: f32,
    },
}

struct Gradient {
    form: Form,
    /// What is after its ends: 0 the same colour, 1 again, 2 and back.
    extend: u8,
    stops: Vec<(f32, Colour)>,
}

impl Gradient {
    fn at(&self, [x, y]: [f32; 2]) -> Colour {
        let t = match self.form {
            Form::Line { from, by } => (x - from[0]) * by[0] + (y - from[1]) * by[1],
            Form::Circles { from, by } => match circles([x, y], from, by) {
                Some(t) => t,
                None => return [0.0; 4],
            },
            Form::Turn { at, from, by } => {
                let angle = crate::maths::angle(x - at[0], y - at[1]).to_degrees().rem_euclid(360.0);
                if by == 0.0 { if angle < from { 0.0 } else { 1.0 } } else { (angle - from) / by }
            }
        };
        let (first, last) = (self.stops[0].0, self.stops[self.stops.len() - 1].0);
        let whole = last - first;
        let t = match self.extend {
            1 => first + (t - first).rem_euclid(whole),
            2 => {
                let t = (t - first).rem_euclid(whole * 2.0);
                first + if t > whole { whole * 2.0 - t } else { t }
            }
            _ => t,
        };
        let i = self.stops.partition_point(|s| s.0 <= t);
        let (a, b) = (self.stops[i.saturating_sub(1)], self.stops[i.min(self.stops.len() - 1)]);
        let part = if b.0 > a.0 { ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
        full(std::array::from_fn(|k| a.1[k] + (b.1[k] - a.1[k]) * part))
    }
}

/// The last of the circles between two that goes through a point.
fn circles([x, y]: [f32; 2], [x0, y0, r0]: [f32; 3], [dx, dy, dr]: [f32; 3]) -> Option<f32> {
    let (px, py) = (x - x0, y - y0);
    let a = dx * dx + dy * dy - dr * dr;
    let b = px * dx + py * dy + r0 * dr;
    let c = px * px + py * py - r0 * r0;
    let good = |t: f32| (t.is_finite() && r0 + t * dr >= 0.0).then_some(t);
    if a.abs() < 1e-6 {
        return good(c / (2.0 * b));
    }
    let root = b * b - a * c;
    if root < 0.0 {
        return None;
    }
    let (t, u) = ((b + root.sqrt()) / a, (b - root.sqrt()) / a);
    good(t.max(u)).or_else(|| good(t.min(u)))
}

/// A layer over another one, with the modes of the format.
fn blend(mode: u8, s: Colour, d: Colour) -> Colour {
    let (sa, da) = (s[3], d[3]);
    let by = |a: f32, b: f32| std::array::from_fn(|k| (s[k] * a + d[k] * b).min(1.0));
    // Of colours that are not multiplied, where both are.
    let mix = |f: &dyn Fn([f32; 3], [f32; 3]) -> [f32; 3]| {
        let plain = |c: Colour| std::array::from_fn(|k| if c[3] > 0.0 { c[k] / c[3] } else { 0.0 });
        let m = f(plain(s), plain(d));
        let one = |k: usize| s[k] * (1.0 - da) + d[k] * (1.0 - sa) + m[k] * sa * da;
        [one(0), one(1), one(2), sa + da - sa * da]
    };
    let each = |f: fn(f32, f32) -> f32| mix(&|s, d| std::array::from_fn(|k| f(s[k], d[k])));
    fn hard(s: f32, d: f32) -> f32 {
        if s <= 0.5 { 2.0 * s * d } else { 1.0 - 2.0 * (1.0 - s) * (1.0 - d) }
    }
    match mode {
        0 => [0.0; 4],
        1 => s,
        2 => d,
        3 => by(1.0, 1.0 - sa),
        4 => by(1.0 - da, 1.0),
        5 => by(da, 0.0),
        6 => by(0.0, sa),
        7 => by(1.0 - da, 0.0),
        8 => by(0.0, 1.0 - sa),
        9 => by(da, 1.0 - sa),
        10 => by(1.0 - da, sa),
        11 => by(1.0 - da, 1.0 - sa),
        12 => by(1.0, 1.0),
        13 => each(|s, d| s + d - s * d),
        14 => each(|s, d| hard(d, s)),
        15 => each(f32::min),
        16 => each(f32::max),
        17 => each(|s, d| {
            if d == 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (d / (1.0 - s)).min(1.0)
            }
        }),
        18 => each(|s, d| {
            if d >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - d) / s).min(1.0)
            }
        }),
        19 => each(hard),
        20 => each(|s, d| {
            let more = if d <= 0.25 { ((16.0 * d - 12.0) * d + 4.0) * d } else { d.sqrt() };
            if s <= 0.5 { d - (1.0 - 2.0 * s) * d * (1.0 - d) } else { d + (2.0 * s - 1.0) * (more - d) }
        }),
        21 => each(|s, d| (s - d).abs()),
        22 => each(|s, d| s + d - 2.0 * s * d),
        23 => each(|s, d| s * d),
        24 => mix(&|s, d| with_light(with_purity(s, purity(d)), light(d))),
        25 => mix(&|s, d| with_light(with_purity(d, purity(s)), light(d))),
        26 => mix(&|s, d| with_light(s, light(d))),
        27 => mix(&|s, d| with_light(d, light(s))),
        _ => s,
    }
}

fn light(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn ends(c: [f32; 3]) -> (f32, f32) {
    (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]))
}
fn purity(c: [f32; 3]) -> f32 {
    let (min, max) = ends(c);
    max - min
}
fn with_light(c: [f32; 3], l: f32) -> [f32; 3] {
    let by = l - light(c);
    let c = c.map(|v| v + by);
    let (l, (min, max)) = (light(c), ends(c));
    let c = if min < 0.0 { c.map(|v| l + (v - l) * l / (l - min)) } else { c };
    if max > 1.0 { c.map(|v| l + (v - l) * (1.0 - l) / (max - l)) } else { c }
}
fn with_purity(c: [f32; 3], s: f32) -> [f32; 3] {
    let (min, max) = ends(c);
    c.map(|v| if max > min { (v - min) * s / (max - min) } else { 0.0 })
}

/// A letter that is a picture of a size.
pub(super) struct Picture {
    pub png: crate::picture::Picture,
    /// The size of the font it is for.
    pub size: f32,
    /// Where its left and its top are at that size, from where the letter is.
    pub left: f32,
    pub top: f32,
}

impl Font<'_> {
    /// Its letters are pictures, at least some of them.
    pub fn has_pictures(&self) -> bool {
        self.table(b"CBDT").is_some() || self.table(b"sbix").is_some()
    }

    /// The best one for a size: the smallest that is not smaller, or the
    /// biggest.
    pub(super) fn picture(&self, glyph: u16, size: f32) -> Option<Picture> {
        self.google_picture(glyph, size).or_else(|| self.apple_picture(glyph, size, 0))
    }

    fn google_picture(&self, glyph: u16, size: f32) -> Option<Picture> {
        let (list, data) = (self.table(b"CBLC")?, self.table(b"CBDT")?);
        let strikes = (0..list.u32(4)? as usize).map(|i| 8 + i * 48);
        let has = strikes.filter(|at| {
            let g = |k: usize| list.u16(at + k).unwrap_or(0);
            (g(40)..=g(42)).contains(&glyph)
        });
        let ranked = has.filter_map(|at| Some((list.u8(at + 45)? as f32, at)));
        let (own, at) = ranked.min_by(|a, b| better(a.0, b.0, size))?;
        let parts = list.at32(at)?;
        let part = (0..list.u32(at + 8)? as usize).map(|i| i * 8).find(|at| {
            let g = |k: usize| parts.u16(at + k);
            matches!((g(0), g(2)), (Some(a), Some(b)) if (a..=b).contains(&glyph))
        })?;
        let (n, t) = ((glyph - parts.u16(part)?) as usize, parts.at32(part + 4)?);
        let (kind, image, base) = (t.u16(0)?, t.u16(2)?, t.u32(4)? as usize);
        let (from, to) = match kind {
            1 => (t.u32(8 + n * 4)? as usize, t.u32(12 + n * 4)? as usize),
            3 => (t.u16(8 + n * 2)? as usize, t.u16(10 + n * 2)? as usize),
            2 => {
                let one = t.u32(8)? as usize;
                (n * one, (n + 1) * one)
            }
            4 => {
                let i = (0..t.u32(8)? as usize).find(|i| t.u16(12 + i * 4) == Some(glyph))?;
                (t.u16(14 + i * 4)? as usize, t.u16(18 + i * 4)? as usize)
            }
            5 => {
                let i = (0..t.u32(20)? as usize).find(|i| t.u16(24 + i * 2) == Some(glyph))?;
                let one = t.u32(8)? as usize;
                (i * one, (i + 1) * one)
            }
            _ => return None,
        };
        let d = Data(data.0.get(base.checked_add(from)?..base.checked_add(to)?)?);
        let near = |d: Data, at: usize| Some((d.u8(at + 2)? as i8 as f32, d.u8(at + 3)? as i8 as f32));
        let ((left, top), png) = match image {
            17 => (near(d, 0)?, d.from(9)?),
            18 => (near(d, 0)?, d.from(12)?),
            19 => (near(t, 12)?, d.from(4)?),
            _ => return None,
        };
        Some(Picture { png: png::read(png.0)?, size: own, left, top })
    }

    fn apple_picture(&self, glyph: u16, size: f32, deep: u32) -> Option<Picture> {
        let t = self.table(b"sbix")?;
        let strikes = (0..t.u32(4)? as usize).filter_map(|i| {
            let s = t.at32(8 + i * 4)?;
            let g = glyph as usize * 4;
            let (from, to) = (s.u32(4 + g)? as usize, s.u32(8 + g)? as usize);
            (to > from + 8).then_some((s.u16(0)? as f32, Data(s.0.get(from..to)?)))
        });
        let (own, d) = strikes.min_by(|a, b| better(a.0, b.0, size))?;
        match d.0.get(4..8)? {
            b"png " => {
                let png = png::read(&d.0[8..])?;
                let (left, bottom) = (d.i16(0)? as f32, d.i16(2)? as f32);
                Some(Picture { left, top: bottom + png.height as f32, png, size: own })
            }
            b"dupe" if deep < 4 => self.apple_picture(d.u16(8)?, size, deep + 1),
            _ => None,
        }
    }
}

fn better(a: f32, b: f32, size: f32) -> std::cmp::Ordering {
    match (a >= size, b >= size) {
        (true, true) => a.total_cmp(&b),
        (false, false) => b.total_cmp(&a),
        (a, b) => b.cmp(&a),
    }
}
