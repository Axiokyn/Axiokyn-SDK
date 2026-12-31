//! Large areas of one colour, written once.
//!
//! Most of a window is a few backgrounds one over the other, and writing each
//! of them is most of what painting a large one takes. Here an area of one
//! colour is only noted down, a tile at a time; it is written when something
//! else goes on it, or at the end. The pixels are the same as without this.

use crate::draw::{Canvas, Paint, Pixel, Rect, Rounded, Shape, Sheet, Source, Stencil, Texture, over};

/// The side of a tile.
const SIDE: i32 = 64;
/// Areas with fewer pixels than this are painted straight away.
const LARGE: i64 = 1 << 16;

/// A canvas that writes the backgrounds at the end: see [`Tiles::finish`].
pub struct Tiles<'a> {
    canvas: Canvas<'a>,
    parts: Vec<Part>,
}

/// One of the areas to paint.
struct Part {
    area: Rect,
    across: i32,
    /// The colour that all of a tile has and is not written yet. Without any
    /// tile, everything is written straight away.
    owed: Vec<Option<Pixel>>,
}

impl Part {
    fn new(area: Rect) -> Self {
        let [across, down] = [area.width(), area.height()].map(|v| (v + SIDE - 1) / SIDE);
        let tiles = if area.area() < LARGE { 0 } else { across * down };
        Self { area, across, owed: vec![None; tiles as usize] }
    }

    fn tile(&self, x: i32, y: i32) -> Rect {
        let (x, y) = (self.area.x0 + x * SIDE, self.area.y0 + y * SIDE);
        Rect::new(x, y, (x + SIDE).min(self.area.x1), (y + SIDE).min(self.area.y1))
    }
}

/// What is known of something: all that is inside of this shape, away from its
/// corners, has this colour.
type Flat = Option<(Shape, Pixel)>;

fn flat(paint: &Paint, shape: Shape) -> Flat {
    match paint {
        Paint::Solid(c) => Some((shape, *c)),
        Paint::Gradient(_) => None,
    }
}

impl<'a> Tiles<'a> {
    pub fn new(canvas: Canvas<'a>) -> Self {
        let parts = canvas.region.iter().map(|r| Part::new(*r)).collect();
        Self { canvas, parts }
    }

    /// Writes what is left. Nothing else can be painted after.
    pub fn finish(mut self) {
        for p in &self.parts {
            for (y, row) in p.owed.chunks(p.across.max(1) as usize).enumerate() {
                let mut x = 0;
                for same in row.chunk_by(|a, b| a == b) {
                    let last = x + same.len() - 1;
                    if let Some(c) = same[0] {
                        self.canvas.write(p.tile(x as i32, y as i32).around(&p.tile(last as i32, y as i32)), c);
                    }
                    x = last + 1;
                }
            }
        }
    }

    fn paint(&mut self, area: Rect, clips: &[Shape], what: &impl Source, flat: Flat) {
        let Self { canvas, parts } = self;
        for p in parts {
            let Some(r) = p.area.and(&area) else { continue };
            if p.owed.is_empty() {
                canvas.paint_in(r, clips, what);
                continue;
            }
            let [x0, x1] = [r.x0, r.x1 - 1].map(|x| (x - p.area.x0) / SIDE);
            let [y0, y1] = [r.y0, r.y1 - 1].map(|y| (y - p.area.y0) / SIDE);
            for y in y0..=y1 {
                // The tiles side by side that have to be painted.
                let mut run: Option<Rect> = None;
                for x in x0..=x1 {
                    let tile = p.tile(x, y);
                    let owed = &mut p.owed[(y * p.across + x) as usize];
                    let level = flat.filter(|(shape, _)| {
                        shape.area.contains(&tile)
                            && area.contains(&tile)
                            && !shape.rounds(&tile)
                            && !clips.iter().any(|c| c.rounds(&tile))
                    });
                    let done = match (level.map(|(_, c)| c), *owed) {
                        (Some(c), _) if c >> 24 == 0 => true,
                        (Some(c), _) if c >> 24 == 255 => {
                            *owed = Some(c);
                            true
                        }
                        (Some(c), Some(under)) => {
                            *owed = Some(over(under, c));
                            true
                        }
                        _ => false,
                    };
                    if done {
                        run.take().into_iter().for_each(|r| canvas.paint_in(r, clips, what));
                        continue;
                    }
                    if let Some(c) = owed.take() {
                        canvas.write(tile, c);
                    }
                    let here = Rect::new(tile.x0.max(r.x0), tile.y0.max(r.y0), tile.x1.min(r.x1), tile.y1.min(r.y1));
                    run = Some(run.map_or(here, |r| r.around(&here)));
                }
                run.into_iter().for_each(|r| canvas.paint_in(r, clips, what));
            }
        }
    }
}

impl Sheet for Tiles<'_> {
    fn touches(&self, area: &Rect) -> bool {
        self.canvas.touches(area)
    }
    fn clear(&mut self) {
        for p in &mut self.parts {
            if p.owed.is_empty() {
                self.canvas.write(p.area, 0);
            }
            p.owed.fill(Some(0));
        }
    }
    fn fill(&mut self, area: Rect, clips: &[Shape], paint: &Paint) {
        self.paint(area, clips, paint, flat(paint, Shape { area, radius: [0.0; 4] }));
    }
    fn rounded(&mut self, area: Rect, clips: &[Shape], what: &Rounded) {
        let inside = what.inner.map_or(what.shape, |(shape, _)| shape);
        self.paint(area, clips, what, flat(what.fill, inside));
    }
    fn stencil(&mut self, area: Rect, clips: &[Shape], what: &Stencil) {
        self.paint(area, clips, what, None);
    }
    fn texture(&mut self, area: Rect, clips: &[Shape], what: &Texture) {
        self.paint(area, clips, what, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{Key, Mask, Of, Region, premultiply};
    use crate::image::{Later, PixelRgba, Pixels};
    use crate::noted::Noted;
    use crate::value::{self, Brush, Color};

    /// The same things, one over the other, on a canvas, on tiles and noted
    /// down for other threads.
    #[test]
    fn the_pixels_are_the_same() {
        const W: i32 = 500;
        const H: i32 = 330;
        let mut seed = 11u32;
        let mut next = move |n: i32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as i32 % n
        };
        for turn in 0..60 {
            let mut region = Region::default();
            match turn % 3 {
                0 => region.add(Rect::new(0, 0, W, H)),
                1 => region.add(Rect::new(3 + next(40), 5 + next(20), W - next(50), H - next(20))),
                _ => {
                    region.add(Rect::new(0, 0, 290 + next(20), 300));
                    region.add(Rect::new(330, 10, 400 + next(90), 40 + next(280)));
                }
            }
            let before: Vec<Pixel> = (0..W * H).map(|i| premultiply(Color::from_bits(i as u32 * 7919))).collect();
            let (mut plain, mut tiled, mut shared) = (before.clone(), before.clone(), before);
            let mut canvas = Canvas { pixels: &mut plain, stride: W as usize, top: 0, region: region.areas() };
            let own = Canvas { pixels: &mut tiled, stride: W as usize, top: 0, region: region.areas() };
            let (mut tiles, mut noted) = (Tiles::new(own), Noted::new(region.areas()));
            let mut both = |f: &dyn Fn(&mut dyn Sheet)| {
                f(&mut canvas);
                f(&mut tiles);
                f(&mut noted);
            };
            if turn % 2 == 0 {
                both(&|s| s.clear());
            }
            for _ in 0..25 {
                let (x, y) = (next(W - 20), next(H - 20));
                let (w, h) = (next(60), next(60));
                let whole = Rect::new(x / 2, y / 2, W.min(x + 20 + next(W)), H.min(y + 20 + next(H)));
                let alpha = [255, 255, 0, 120, 7][next(5) as usize];
                let color = Color::argb(alpha, next(256) as u8, next(256) as u8, next(256) as u8);
                let stops = [(0.0, color), (1.0, Color::argb(alpha, 9, 80, 250))];
                let stops = stops.map(|(position, color)| value::Stop { position, color }).into();
                let gradient = value::Gradient { shape: value::Shape::Linear(next(5) as f32 * 45.0), stops };
                let brush = if next(4) == 0 { Brush::Gradient(gradient.into()) } else { Brush::Solid(color) };
                let paint = Paint::new(&brush, 255, &whole.into(), 1.0);
                let round = |next: &mut dyn FnMut(i32) -> i32| [(); 4].map(|_| (next(3) * next(20)) as f32 / 1.5);
                let shape = Shape { area: whole, radius: round(&mut next) };
                let clip = Shape { area: whole.grown(-next(9)), radius: round(&mut next) };
                let clips = if next(3) == 0 { vec![clip] } else { vec![] };
                let Some(area) = clips.first().map_or(Some(whole), |c| c.area.and(&whole)) else { continue };
                match next(6) {
                    0 | 1 => both(&|s| s.fill(area, &clips, &paint)),
                    2 | 3 => {
                        let line = premultiply(Color::argb([255, 60][next(2) as usize], 200, 10, 90));
                        let what = Rounded::new(shape, next(4), line, &paint);
                        both(&|s| s.rounded(area, &clips, &what));
                    }
                    4 => {
                        let size = [w, h].map(|v| v.max(1) as u32);
                        let mut picture = Pixels::new(size[0], size[1]);
                        for (i, p) in picture.pixels_mut().iter_mut().enumerate() {
                            *p = PixelRgba::new(i as u8, 90, 200, (i / 7) as u8);
                        }
                        let (size, to) = (size.map(|v| v as i32), whole);
                        let (key, tint) = (Key::Picture(0), (y % 3 == 0).then_some(color));
                        let later = Later::new(size.map(|v| v as u32), {
                            let picture = picture.clone();
                            || picture
                        });
                        let of = match next(3) {
                            0 => Of::Letter(&key, picture.as_slice()),
                            1 => Of::Picture(&picture),
                            _ => Of::Drawing(&later),
                        };
                        let what = Texture { of, size, premultiplied: false, to, tint, alpha: 200 };
                        both(&|s| s.texture(area, &clips, &what));
                    }
                    _ => {
                        let all = (0..whole.area()).map(|i| [0, 255, (i % 256) as u8][i as usize / 40 % 3]).collect();
                        let mask = Mask::new(move || all);
                        let what = Stencil { key: Key::Curve(0), mask: &mask, area: whole, paint: &paint };
                        both(&|s| s.stencil(area, &clips, &what));
                    }
                }
            }
            tiles.finish();
            noted.paint(&mut shared, W as usize, 1 + turn % 4);
            for other in [&tiled, &shared] {
                let wrong = plain.iter().zip(other).position(|(a, b)| a != b);
                assert_eq!(wrong.map(|i| (i as i32 % W, i as i32 / W, plain[i], other[i])), None, "turn {turn}");
            }
        }
    }
}
