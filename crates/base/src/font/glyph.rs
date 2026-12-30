//! Letters turned into pixels.

use super::color::Colour;
use super::{Data, Font};
use crate::path::{self, Step, Transform};
use crate::picture::Picture;
use crate::raster::{self, Rule, Style};

/// A letter painted. Where its left is from where the letter starts, and its
/// top from the line letters stand on, in pixels down.
#[derive(Clone, PartialEq, Debug)]
pub struct Drawn {
    pub at: [i32; 2],
    pub width: usize,
    pub height: usize,
    pub pixels: Pixels,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Pixels {
    /// How much of each one the letter covers.
    Mask(Vec<u8>),
    /// Red, green, blue and how opaque, already multiplied by it.
    Colours(Vec<[u8; 4]>),
}

/// How a letter is painted, but for which one it is.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Look<'a> {
    /// In pixels.
    pub size: f32,
    /// How much further it starts, less than a pixel.
    pub away: f32,
    /// How much it leans, in degrees.
    pub lean: f32,
    /// Where in a font with many weights.
    pub place: &'a [i16],
    /// Red, green and blue of the text.
    pub colour: [u8; 3],
}

/// The whole pixels that a place takes. `None` if it is too big, or nothing.
pub(super) fn pixels([x0, y0, x1, y1]: [f32; 4]) -> Option<([i32; 2], [usize; 2])> {
    let (x0, y0, x1, y1) = (x0.floor(), y0.floor(), x1.ceil(), y1.ceil());
    let (w, h) = (x1 - x0, y1 - y0);
    let fits = (1.0..=4096.0).contains(&w) && (1.0..=4096.0).contains(&h) && x0.abs() < 1e6 && y0.abs() < 1e6;
    fits.then_some(([x0 as i32, y0 as i32], [w as usize, h as usize]))
}

impl Font<'_> {
    /// The shape of a glyph in the units of the font, with y going up.
    pub fn outline(&self, glyph: u16, place: &[i16]) -> Option<Vec<Step>> {
        if glyph >= self.glyphs {
            return None;
        }
        match self.table(b"glyf") {
            Some(_) => self.true_type(glyph, place),
            None => self.post_script(glyph, place),
        }
    }

    /// How wide a glyph is at a place of a font with many weights, in `units`.
    pub fn width_at(&self, glyph: u16, place: &[i16]) -> f32 {
        let width = self.width(glyph) as f32;
        if place.is_empty() {
            return width;
        }
        match self.width_change(glyph, place) {
            Some(by) => width + by,
            None if self.table(b"gvar").is_some() => self.width_in_shape(glyph, place).unwrap_or(width),
            None => width,
        }
    }

    /// Paints a glyph. `None` if there is nothing to paint.
    pub fn draw(&self, glyph: u16, look: &Look) -> Option<Drawn> {
        let by = look.size / self.units as f32;
        let lean = look.lean.to_radians().tan();
        let to = Transform([by, 0.0, by * lean, -by, look.away, 0.0]);
        if self.has_colours() {
            let [r, g, b] = look.colour.map(|v| v as f32 / 255.0);
            if let Some((at, [width, height], all)) = self.layers(glyph, look.place, &to, [r, g, b, 1.0]) {
                return Some(Drawn { at, width, height, pixels: Pixels::Colours(bytes(&all)) });
            }
        }
        if self.has_pictures() {
            if let Some(p) = self.picture(glyph, look.size) {
                let by = look.size / p.size;
                let (x, y) = (p.left * by + look.away, -p.top * by);
                let area = [x, y, x + p.png.width as f32 * by, y + p.png.height as f32 * by];
                let (at, [width, height]) = pixels(area)?;
                let from = [x - at[0] as f32, y - at[1] as f32];
                let all = resized(&p.png, by, from, [width, height]);
                return Some(Drawn { at, width, height, pixels: Pixels::Colours(bytes(&all)) });
            }
        }
        let steps: Vec<Step> = self.outline(glyph, look.place)?.iter().map(|s| s.map(|p| to.of(p))).collect();
        let (at, [width, height]) = pixels(path::bounds(&steps)?)?;
        let to = Transform::moved(-at[0] as f32, -at[1] as f32);
        let mask = raster::mask(&steps, Style::Fill(Rule::NonZero), &to, width as u32, height as u32);
        Some(Drawn { at, width, height, pixels: Pixels::Mask(mask) })
    }
}

fn bytes(all: &[Colour]) -> Vec<[u8; 4]> {
    all.iter().map(|c| c.map(|v| (v * 255.0 + 0.5) as u8)).collect()
}

/// A picture made `by` times as big, that starts at `from`: each pixel has what
/// there is under it.
fn resized(png: &Picture, by: f32, from: [f32; 2], [width, height]: [usize; 2]) -> Vec<Colour> {
    /// Which pixels of the picture are under each one, and how much of them.
    fn under(n: usize, long: usize, by: f32, from: f32) -> Vec<Vec<(usize, f32)>> {
        // Bigger than it is, it goes from the middle of a pixel to the next.
        let half = (0.5 / by).max(0.5);
        let one = |i: usize| {
            let middle = (i as f32 + 0.5 - from) / by;
            let (a, b) = (middle - half, middle + half);
            // Out of the picture there is nothing, as at its borders.
            let covered = (i as f32 + 1.0).min(from + long as f32 * by) - (i as f32).max(from);
            let cell = |k: isize| ((k + 1) as f32).min(b) - (k as f32).max(a);
            let all = (a.floor() as isize..b.ceil() as isize).map(|k| (k, cell(k).max(0.0)));
            let all: Vec<_> = all.filter(|c| (0..long as isize).contains(&c.0)).collect();
            let sum: f32 = all.iter().map(|c| c.1).sum();
            let times = if sum > 0.0 { covered.clamp(0.0, 1.0) / sum } else { 0.0 };
            all.into_iter().map(|(k, v)| (k as usize, v * times)).collect()
        };
        (0..n).map(one).collect()
    }
    let long = png.width as usize;
    let across = under(width, long, by, from[0]);
    let down = under(height, png.height as usize, by, from[1]);
    let mut rows: Vec<Vec<Colour>> = vec![Vec::new(); png.height as usize];
    let mut out = Vec::with_capacity(width * height);
    for cells in &down {
        let mut row = vec![[0.0; 4]; width];
        for (y, much) in cells {
            if rows[*y].is_empty() {
                let source = &png.rgba[y * long * 4..(y + 1) * long * 4];
                let pixel = |x: usize| {
                    let c =
                        Data(source).0[x * 4..].first_chunk::<4>().map_or([0.0; 4], |c| c.map(|v| v as f32 / 255.0));
                    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
                };
                let sum = |cells: &Vec<(usize, f32)>| {
                    cells.iter().fold([0.0; 4], |s: Colour, (x, much)| {
                        let c = pixel(*x);
                        std::array::from_fn(|k| s[k] + c[k] * much)
                    })
                };
                rows[*y] = across.iter().map(sum).collect();
            }
            for (o, c) in row.iter_mut().zip(&rows[*y]) {
                (0..4).for_each(|k| o[k] += c[k] * much);
            }
        }
        out.extend(row);
    }
    out
}
