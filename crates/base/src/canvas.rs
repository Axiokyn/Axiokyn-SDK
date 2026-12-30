//! A picture in memory to draw on, for an app that paints its interface on
//! its own and does not use the engine: shapes, lines, gradients, other
//! pictures, and masks to cut them.
//!
//! The names are the ones of tiny-skia, which most of those apps draw with:
//! to come from it is to change where they are taken from. What it draws is
//! the same but at the borders, where each pixel has exactly the part of it
//! that is covered.

mod colour;
mod paint;
mod shape;
mod stretch;

pub use colour::{Color, ColorU8, PremultipliedColorU8};
pub use paint::{
    FilterQuality, GradientStop, LinearGradient, Paint, Pattern, PixmapPaint, RadialGradient, Shader, SpreadMode,
};
pub use shape::{FillRule, LineCap, LineJoin, Path, PathBuilder, Point, Rect, Stroke, StrokeDash, Transform};

use crate::picture::{self, Picture};
use crate::png;
use crate::raster::Cover;
use colour::{part, times};
use paint::Source;

/// Its pixels are red, green, blue (multiplied by how opaque they are) and how
/// opaque, one byte each.
#[derive(Clone, PartialEq, Debug)]
pub struct Pixmap {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

/// A [`Pixmap`] to look at.
#[derive(Clone, Copy, Debug)]
pub struct PixmapRef<'a> {
    width: u32,
    height: u32,
    data: &'a [u8],
}

/// A [`Pixmap`] to draw on, or the memory of a window.
#[derive(Debug)]
pub struct PixmapMut<'a> {
    width: u32,
    height: u32,
    data: &'a mut [u8],
}

/// How many bytes one of this size has, if it can be.
fn bytes(width: u32, height: u32) -> Option<usize> {
    let all = u64::from(width) * u64::from(height) * 4;
    (all > 0 && all <= i32::MAX as u64).then_some(all as usize)
}

impl Pixmap {
    /// With nothing in it. There is none without pixels, nor larger than 2 GB.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Some(Self { width, height, data: vec![0; bytes(width, height)?] })
    }

    /// Of pixels that are already multiplied by how opaque they are.
    pub fn from_vec(data: Vec<u8>, width: u32, height: u32) -> Option<Self> {
        (bytes(width, height)? == data.len()).then_some(Self { width, height, data })
    }

    pub fn from_picture(picture: Picture) -> Option<Self> {
        let Picture { width, height, rgba: mut data } = picture;
        for p in data.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] < 255) {
            let a = u32::from(p[3]);
            (0..3).for_each(|i| p[i] = part(u32::from(p[i]) * a) as u8);
        }
        Self::from_vec(data, width, height)
    }

    pub fn to_picture(&self) -> Picture {
        let rgba = self.pixels().iter().flat_map(|p| p.demultiply().0).collect();
        Picture { width: self.width, height: self.height, rgba }
    }

    /// The one of a file, of any kind that [`picture::read`] knows.
    pub fn read(file: &[u8]) -> Option<Self> {
        Self::from_picture(picture::read(file)?)
    }

    /// The file of a PNG with it.
    pub fn png(&self) -> Vec<u8> {
        png::write(self.width, self.height, &self.to_picture().rgba)
    }
    pub fn save_png(&self, to: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        std::fs::write(to, self.png())
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }
    pub fn take(self) -> Vec<u8> {
        self.data
    }
    pub fn pixels(&self) -> &[PremultipliedColorU8] {
        PremultipliedColorU8::all(&self.data)
    }
    pub fn pixels_mut(&mut self) -> &mut [PremultipliedColorU8] {
        PremultipliedColorU8::all_mut(&mut self.data)
    }
    pub fn pixel(&self, x: u32, y: u32) -> Option<PremultipliedColorU8> {
        self.as_ref().pixel(x, y)
    }
    pub fn as_ref(&self) -> PixmapRef<'_> {
        PixmapRef { width: self.width, height: self.height, data: &self.data }
    }
    pub fn as_mut(&mut self) -> PixmapMut<'_> {
        PixmapMut { width: self.width, height: self.height, data: &mut self.data }
    }

    /// Leaves of each pixel the part that a mask of the same size says.
    pub fn apply_mask(&mut self, mask: &Mask) {
        if [self.width, self.height] == [mask.width, mask.height] {
            for (p, m) in self.data.as_chunks_mut::<4>().0.iter_mut().zip(&mask.data) {
                *p = p.map(|v| part(u32::from(v) * u32::from(*m)) as u8);
            }
        }
    }

    // The same as in `PixmapMut`.
    pub fn fill(&mut self, color: Color) {
        self.as_mut().fill(color);
    }
    pub fn fill_rect(&mut self, rect: Rect, paint: &Paint, transform: Transform, mask: Option<&Mask>) {
        self.as_mut().fill_rect(rect, paint, transform, mask);
    }
    pub fn fill_path(&mut self, path: &Path, paint: &Paint, rule: FillRule, place: Transform, mask: Option<&Mask>) {
        self.as_mut().fill_path(path, paint, rule, place, mask);
    }
    pub fn stroke_path(&mut self, path: &Path, paint: &Paint, line: &Stroke, place: Transform, mask: Option<&Mask>) {
        self.as_mut().stroke_path(path, paint, line, place, mask);
    }
    pub fn draw_pixmap(
        &mut self,
        x: i32,
        y: i32,
        pixmap: PixmapRef,
        paint: &PixmapPaint,
        transform: Transform,
        mask: Option<&Mask>,
    ) {
        self.as_mut().draw_pixmap(x, y, pixmap, paint, transform, mask);
    }
}

impl<'a> PixmapRef<'a> {
    pub fn from_bytes(data: &'a [u8], width: u32, height: u32) -> Option<Self> {
        (bytes(width, height)? == data.len()).then_some(Self { width, height, data })
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn data(&self) -> &'a [u8] {
        self.data
    }
    pub fn pixels(&self) -> &'a [PremultipliedColorU8] {
        PremultipliedColorU8::all(self.data)
    }
    pub fn pixel(&self, x: u32, y: u32) -> Option<PremultipliedColorU8> {
        (x < self.width && y < self.height).then(|| self.pixels()[(y as usize * self.width as usize) + x as usize])
    }
}

impl<'a> PixmapMut<'a> {
    pub fn from_bytes(data: &'a mut [u8], width: u32, height: u32) -> Option<Self> {
        (bytes(width, height)? == data.len()).then_some(Self { width, height, data })
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn data_mut(&mut self) -> &mut [u8] {
        self.data
    }
    pub fn pixels_mut(&mut self) -> &mut [PremultipliedColorU8] {
        PremultipliedColorU8::all_mut(self.data)
    }
    pub fn as_ref(&self) -> PixmapRef<'_> {
        PixmapRef { width: self.width, height: self.height, data: self.data }
    }

    /// All of it of a colour, whatever there was.
    pub fn fill(&mut self, color: Color) {
        self.pixels_mut().fill(color.premultiply());
    }

    pub fn fill_rect(&mut self, rect: Rect, paint: &Paint, transform: Transform, mask: Option<&Mask>) {
        if paint.anti_alias || !transform.is_straight() {
            return self.fill_path(&PathBuilder::from_rect(rect), paint, FillRule::Winding, transform, mask);
        }
        let area = whole(transform.of_rect(rect));
        self.put(area, None, paint, &transform, mask);
    }

    /// The inside of a shape. What a gradient or a picture paints with is in
    /// the coordinates of the shape, and goes with it to `transform`.
    pub fn fill_path(&mut self, path: &Path, paint: &Paint, rule: FillRule, transform: Transform, mask: Option<&Mask>) {
        let cover = path.covered(rule.into(), &transform, self.all());
        self.cover(cover, paint, &transform, mask);
    }

    /// A line along a shape.
    pub fn stroke_path(
        &mut self,
        path: &Path,
        paint: &Paint,
        stroke: &Stroke,
        transform: Transform,
        mask: Option<&Mask>,
    ) {
        let cover = path.stroked(stroke, &transform, self.all());
        self.cover(cover, paint, &transform, mask);
    }

    /// Another picture, with its corner at a place that then goes to
    /// `transform`.
    pub fn draw_pixmap(
        &mut self,
        x: i32,
        y: i32,
        pixmap: PixmapRef,
        paint: &PixmapPaint,
        transform: Transform,
        mask: Option<&Mask>,
    ) {
        let (x, y) = (x as f32, y as f32);
        let Some(rect) = Rect::from_xywh(x, y, pixmap.width as f32, pixmap.height as f32) else { return };
        // One that only moves is copied as it is.
        let quality = if transform.only_moves() { FilterQuality::Nearest } else { paint.quality };
        let place = Transform::from_translate(x, y);
        let shader = Pattern::new(pixmap, SpreadMode::Pad, quality, paint.opacity, place);
        self.fill_rect(rect, &Paint { shader, anti_alias: false }, transform, mask);
    }

    fn all(&self) -> [i32; 4] {
        [0, 0, self.width as i32, self.height as i32]
    }

    fn cover(&mut self, cover: Option<Cover>, paint: &Paint, place: &Transform, mask: Option<&Mask>) {
        let Some(Cover { x, y, width, height, mut of }) = cover else { return };
        if !paint.anti_alias {
            sharp(&mut of);
        }
        let area = [x, y, x + width as i32, y + height as i32];
        self.put(area, Some(&of), paint, place, mask);
    }

    /// Paints a place, as much of each pixel as `cover` and the mask say.
    fn put(&mut self, area: [i32; 4], cover: Option<&[u8]>, paint: &Paint, place: &Transform, mask: Option<&Mask>) {
        let [x0, y0, x1, y1] = area;
        let (left, right) = (x0.max(0), x1.min(self.width as i32));
        let (top, bottom) = (y0.max(0), y1.min(self.height as i32));
        if left >= right || top >= bottom {
            return;
        }
        let n = (right - left) as usize;
        let source = &mut paint.shader.placed(place, (left, n), (bottom - top) as usize);
        if matches!(source, Source::Nothing) {
            return;
        }
        let mask = mask.filter(|m| [m.width, m.height] == [self.width, self.height]);
        let mut line = vec![[0u8; 4]; if matches!(source, Source::Plain(_)) { 0 } else { n }];
        let mut both = vec![0u8; if cover.is_some() && mask.is_some() { n } else { 0 }];
        for y in top..bottom {
            let from = y as usize * self.width as usize + left as usize;
            let to = &mut self.data.as_chunks_mut::<4>().0[from..from + n];
            let cover = cover.map(|c| {
                let from = (y - y0) as usize * (x1 - x0) as usize + (left - x0) as usize;
                &c[from..from + n]
            });
            let mask = mask.map(|m| &m.data[from..from + n]);
            let by = match (cover, mask) {
                (Some(c), Some(m)) => {
                    for (b, (c, m)) in both.iter_mut().zip(c.iter().zip(m)) {
                        *b = part(u32::from(*c) * u32::from(*m)) as u8;
                    }
                    Some(&both[..])
                }
                (one, other) => one.or(other),
            };
            // Of the row, only what is seen.
            let (a, b) = match by {
                None => (0, n),
                Some(by) => match by.iter().position(|v| *v > 0) {
                    Some(a) => (a, by.iter().rposition(|v| *v > 0).map_or(n, |b| b + 1)),
                    None => continue,
                },
            };
            let (to, by) = (&mut to[a..b], by.map(|v| &v[a..b]));
            match source {
                Source::Nothing => {}
                Source::Plain(c) => match by {
                    None => to.iter_mut().for_each(|p| over(p, *c)),
                    Some(by) => to.iter_mut().zip(by).for_each(|(p, by)| over_by(p, *c, *by)),
                },
                _ => {
                    let line = &mut line[a..b];
                    source.line(left, a, y, line);
                    match by {
                        None => to.iter_mut().zip(line).for_each(|(p, c)| over(p, *c)),
                        Some(by) => to.iter_mut().zip(line).zip(by).for_each(|((p, c), by)| over_by(p, *c, *by)),
                    }
                }
            }
        }
    }
}

#[inline]
fn over(under: &mut [u8; 4], c: [u8; 4]) {
    match c[3] {
        0 => {}
        255 => *under = c,
        a => {
            let rest = times(*under, 255 - a);
            *under = std::array::from_fn(|i| c[i].saturating_add(rest[i]));
        }
    }
}

#[inline]
fn over_by(under: &mut [u8; 4], c: [u8; 4], by: u8) {
    match by {
        0 => {}
        255 => over(under, c),
        _ => over(under, times(c, by)),
    }
}

/// Each pixel in or out.
fn sharp(cover: &mut [u8]) {
    cover.iter_mut().for_each(|v| *v = if *v >= 128 { 255 } else { 0 });
}

/// The pixels whose middle is in a rectangle.
fn whole(r: Rect) -> [i32; 4] {
    let edge = |v: f32| (v - 0.5).ceil() as i32;
    [edge(r.left()), edge(r.top()), edge(r.right()), edge(r.bottom())]
}

/// How much is seen of each pixel of a picture, from 0 to 255.
#[derive(Clone, PartialEq, Debug)]
pub struct Mask {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Mask {
    /// One that hides all.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Some(Self { width, height, data: vec![0; bytes(width, height)? / 4] })
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Shows the inside of a shape too.
    pub fn fill_path(&mut self, path: &Path, rule: FillRule, anti_alias: bool, transform: Transform) {
        let all = [0, 0, self.width as i32, self.height as i32];
        let Some(mut c) = path.covered(rule.into(), &transform, all) else { return };
        if !anti_alias {
            sharp(&mut c.of);
        }
        let rows = self.data.chunks_exact_mut(self.width as usize).skip(c.y as usize);
        for (row, by) in rows.zip(c.of.chunks_exact(c.width as usize)) {
            for (m, by) in row[c.x as usize..].iter_mut().zip(by) {
                *m = by.saturating_add(part(u32::from(*m) * (255 - u32::from(*by))) as u8);
            }
        }
    }

    /// The one of a shape, or of the line along it, only where it is: its
    /// corner, and it.
    pub fn of_path(path: &Path, stroke: Option<&Stroke>, transform: Transform) -> Option<(i32, i32, Self)> {
        // Far enough for any screen.
        const FAR: i32 = 1 << 15;
        let all = [-FAR, -FAR, FAR, FAR];
        let c = match stroke {
            Some(s) => path.stroked(s, &transform, all),
            None => path.covered(FillRule::Winding.into(), &transform, all),
        }?;
        bytes(c.width, c.height)?;
        Some((c.x, c.y, Self { width: c.width, height: c.height, data: c.of }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color([1.0, 0.0, 0.0, 1.0]);

    fn paint(color: Color) -> Paint<'static> {
        Paint { shader: Shader::SolidColor(color), anti_alias: true }
    }
    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_xywh(x, y, w, h).unwrap()
    }
    fn at(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn sizes() {
        assert!(Pixmap::new(0, 4).is_none() && Pixmap::new(1 << 16, 1 << 16).is_none());
        assert!(Pixmap::from_vec(vec![0; 15], 2, 2).is_none() && Pixmap::from_vec(vec![0; 16], 2, 2).is_some());
        assert!(PixmapMut::from_bytes(&mut [0; 16], 2, 2).is_some() && Mask::new(0, 1).is_none());
        assert_eq!(Pixmap::new(2, 2).unwrap().pixel(2, 0), None);
    }

    #[test]
    fn there_and_back() {
        let mut p = Pixmap::new(2, 1).unwrap();
        p.fill(Color::from_rgba(1.0, 0.5, 0.0, 0.5).unwrap());
        assert_eq!(at(&p, 0, 0), [128, 64, 0, 128]);
        assert_eq!(p.pixels()[1].demultiply(), ColorU8([255, 128, 0, 128]));
        assert_eq!(Pixmap::read(&p.png()), Some(p));
    }

    #[test]
    fn parts_of_a_pixel() {
        let mut p = Pixmap::new(4, 3).unwrap();
        p.fill_rect(rect(0.5, 1.0, 2.0, 1.25), &paint(RED), Transform::identity(), None);
        assert_eq!([0, 1, 2, 3].map(|x| at(&p, x, 1)[3]), [128, 255, 128, 0]);
        assert_eq!([0, 1, 2, 3].map(|x| at(&p, x, 2)[3]), [32, 64, 32, 0]);
        // In or out, by where the middle of the pixel is.
        p.fill(Color::TRANSPARENT);
        let sharp = Paint { anti_alias: false, ..paint(RED) };
        p.fill_rect(rect(0.4, 0.6, 2.2, 1.0), &sharp, Transform::identity(), None);
        assert_eq!([0, 1, 2, 3].map(|x| at(&p, x, 1)[3]), [255, 255, 255, 0]);
        assert_eq!([0, 2].map(|y| at(&p, 1, y)[3]), [0, 0]);
    }

    /// Whatever sticks out of the picture is not drawn, nor moves the rest.
    #[test]
    fn past_the_sides() {
        let draw = |by: f32, size: u32| {
            let mut p = Pixmap::new(size, size).unwrap();
            let place = Transform::from_translate(by, by);
            let circle = PathBuilder::from_circle(5.0, 5.0, 12.0).unwrap();
            let line = Stroke { width: 3.0, line_cap: LineCap::Round, ..Stroke::default() };
            p.fill_path(&circle, &paint(RED.half()), FillRule::Winding, place, None);
            p.stroke_path(&circle, &paint(Color::WHITE), &line, place, None);
            let img = Pixmap::from_vec((0..64 * 4).map(|i| if i % 4 == 3 { 255 } else { i as u8 }).collect(), 8, 8);
            p.draw_pixmap(-3, 2, img.unwrap().as_ref(), &PixmapPaint::default(), place, None);
            p
        };
        let (whole, cut) = (draw(20.0, 50), draw(0.0, 10));
        for (x, y) in (0..100).map(|i| (i % 10, i / 10)) {
            assert_eq!(at(&whole, x + 20, y + 20), at(&cut, x, y), "{x} {y}");
        }
    }

    impl Color {
        fn half(mut self) -> Self {
            self.0[3] /= 2.0;
            self
        }
    }

    #[test]
    fn masks() {
        let mut m = Mask::new(6, 4).unwrap();
        let of = |x, w| PathBuilder::from_rect(rect(x, 0.0, w, 4.0));
        m.fill_path(&of(1.0, 2.5), FillRule::Winding, true, Transform::identity());
        assert_eq!(m.data()[..6], [0, 255, 255, 128, 0, 0]);
        // Another shape on it: the half that is left is half covered.
        m.fill_path(&of(3.5, 1.0), FillRule::Winding, true, Transform::identity());
        assert_eq!(m.data()[..6], [0, 255, 255, 192, 128, 0]);
        let mut p = Pixmap::new(6, 4).unwrap();
        p.fill_path(&of(0.0, 4.0), &paint(RED), FillRule::Winding, Transform::identity(), Some(&m));
        assert_eq!([0, 1, 3, 4].map(|x| at(&p, x, 2)[0]), [0, 255, 192, 0]);
        p.fill(Color::WHITE);
        p.apply_mask(&m);
        assert_eq!([0, 1, 3].map(|x| at(&p, x, 2)), [[0; 4], [255; 4], [192; 4]]);
        let (x, y, own) = Mask::of_path(&of(-2.5, 2.0), None, Transform::from_translate(0.0, 7.0)).unwrap();
        assert_eq!((x, y, own.width(), own.height()), (-3, 7, 3, 4));
        assert_eq!(own.data()[..3], [128, 255, 128]);
        let line = Stroke { width: 2.0, ..Stroke::default() };
        let (x, y, own) = Mask::of_path(&of(3.0, 5.0), Some(&line), Transform::identity()).unwrap();
        assert_eq!((x, y, own.width(), own.height()), (2, -1, 7, 6));
    }

    #[test]
    fn gradients() {
        let stops = |a, b| vec![GradientStop::new(0.0, a), GradientStop::new(1.0, b)];
        let across = |end, mode| {
            let (a, b) = (Point::from_xy(0.0, 0.0), Point::from_xy(end, 0.0));
            LinearGradient::new(a, b, stops(Color::BLACK, Color::WHITE), mode, Transform::identity()).unwrap()
        };
        let row = |shader: Shader, size: u32| {
            let mut p = Pixmap::new(size, size).unwrap();
            let paint = Paint { shader, anti_alias: true };
            p.fill_rect(rect(0.0, 0.0, size as f32, size as f32), &paint, Transform::identity(), None);
            (0..size).map(|x| at(&p, x, 3)[0]).collect::<Vec<_>>()
        };
        assert_eq!(row(across(4.0, SpreadMode::Pad), 8), [32, 96, 159, 223, 255, 255, 255, 255]);
        assert_eq!(row(across(4.0, SpreadMode::Reflect), 8), [32, 96, 159, 223, 223, 159, 96, 32]);
        assert_eq!(row(across(4.0, SpreadMode::Repeat), 8), [32, 96, 159, 223, 32, 96, 159, 223]);
        // With the colours made before, the same.
        let many = row(across(100.0, SpreadMode::Pad), 100);
        assert!(many.iter().enumerate().all(|(x, v)| (f32::from(*v) - (x as f32 + 0.5) * 2.55).abs() <= 1.0));
        // Without length, the last one; round, from its middle out.
        assert_eq!(row(across(0.0, SpreadMode::Pad), 4), [255; 4]);
        let c = Point::from_xy(4.0, 3.5);
        let round =
            RadialGradient::new(c, c, 4.0, stops(Color::WHITE, Color::BLACK), SpreadMode::Pad, Transform::identity());
        assert_eq!(row(round.unwrap(), 8), [32, 96, 159, 223, 223, 159, 96, 32]);
    }

    #[test]
    fn pictures() {
        let img = Pixmap::from_vec([[0, 0, 0, 255], [200, 100, 0, 255]].concat(), 2, 1).unwrap();
        let draw = |quality, opacity, place| {
            let mut p = Pixmap::new(8, 2).unwrap();
            p.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint { opacity, quality }, place, None);
            (0..8).map(|x| at(&p, x, 1)[0]).collect::<Vec<_>>()
        };
        let larger = Transform::from_scale(4.0, 2.0);
        assert_eq!(draw(FilterQuality::Nearest, 1.0, larger), [0, 0, 0, 0, 200, 200, 200, 200]);
        assert_eq!(draw(FilterQuality::Bilinear, 1.0, larger), [0, 0, 25, 75, 125, 175, 200, 200]);
        let soft = draw(FilterQuality::Bicubic, 1.0, larger);
        assert!(soft.is_sorted() && soft[0] < 8 && soft[7] > 192, "{soft:?}");
        assert_eq!(draw(FilterQuality::Nearest, 0.5, larger)[4..], [100; 4]);
        // Only moved, it is a copy.
        assert_eq!(draw(FilterQuality::Bilinear, 1.0, Transform::from_translate(3.0, 1.0))[..6], [0, 0, 0, 0, 200, 0]);
    }

    #[test]
    fn shapes() {
        assert!(PathBuilder::new().finish().is_none());
        let mut b = PathBuilder::new();
        b.move_to(1.0, 2.0);
        assert!(b.clone().finish().is_none());
        b.quad_to(5.0, 9.0, 3.0, 4.0);
        b.close();
        let p = b.finish().unwrap();
        assert_eq!(p.bounds(), Rect::from_ltrb(1.0, 2.0, 5.0, 9.0).unwrap());
        assert_eq!(p.points().last(), Some(Point { x: 3.0, y: 4.0 }));
        let mut b = PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.line_to(f32::NAN, 1.0);
        assert!(b.finish().is_none());
        assert!(StrokeDash::new(vec![1.0], 0.0).is_none() && StrokeDash::new(vec![0.0, 0.0], 0.0).is_none());
        let line = PathBuilder::from_rect(rect(0.0, 0.0, 10.0, 0.0));
        let dashed = line.dash(&StrokeDash::new(vec![2.0, 3.0], 0.0).unwrap()).unwrap();
        assert!(dashed.steps().len() > line.steps().len());
    }

    /// In another order, or with sizes that nobody would ask for: nothing is
    /// drawn where it should not, and nothing fails.
    #[test]
    fn any_place() {
        let mut p = Pixmap::new(9, 7).unwrap();
        let some = [0.0, -0.4, 3.3, 1e9, -1e30, f32::INFINITY, f32::NAN];
        let img = Pixmap::new(3, 3).unwrap();
        let circle = PathBuilder::from_circle(3.0, 3.0, 2.0).unwrap();
        for a in some {
            for b in some {
                for c in some {
                    let place = Transform::from_row(a, c, b, 1.0, b, a);
                    p.fill_path(&circle, &paint(RED), FillRule::EvenOdd, place, None);
                    p.stroke_path(&circle, &paint(RED), &Stroke { width: c, ..Stroke::default() }, place, None);
                    for quality in [FilterQuality::Nearest, FilterQuality::Bilinear, FilterQuality::Bicubic] {
                        p.draw_pixmap(1, -1, img.as_ref(), &PixmapPaint { opacity: a, quality }, place, None);
                    }
                    if let Some(r) = Rect::from_xywh(a, b, c, 2.0) {
                        p.fill_rect(r, &Paint { anti_alias: false, ..paint(RED) }, Transform::from_scale(b, a), None);
                    }
                }
            }
        }
    }
}
