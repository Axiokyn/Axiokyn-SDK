//! Shapes made of lines and curves, in the place of their element.

use axiokyn_base::path::{self, Transform};
pub use axiokyn_base::path::{Step, dashed};
pub use axiokyn_base::raster::{Cap, Join, Rule, Stroke, Style};
use std::rc::Rc;

#[derive(Clone, Default)]
pub struct Outline(Rc<Vec<Step>>);

impl PartialEq for Outline {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0) || self.0 == o.0
    }
}

pub use axiokyn_base::path::Builder;

impl From<Builder> for Outline {
    fn from(b: Builder) -> Self {
        Self(Rc::new(b.build()))
    }
}

/// How a shape fills the space of its element (`ImageFit`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Fill,
    Contain,
    Cover,
    Preserve,
}

impl Outline {
    /// Written as in an SVG file; with a mistake, nothing is drawn.
    pub fn parse(text: &str) -> Self {
        match path::parse(text) {
            (steps, true) => Self(Rc::new(steps)),
            _ => Self::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The outline in pixels. `size`: the element; `view`: the part of the
    /// drawing that fills it, or a size of 0 for all of it. When it is fitted
    /// there is still half a line to add to every place.
    pub fn steps(
        &self,
        fit: Fit,
        size: [f32; 2],
        view: [f32; 4],
        stroke: f32,
        place: impl Fn(f32, f32) -> [f32; 2],
    ) -> Vec<Step> {
        let put = |t: Transform| {
            let at = |p| {
                let [x, y] = t.of(p);
                place(x, y)
            };
            self.0.iter().map(|s| s.map(at)).collect()
        };
        let (width, height) = ((size[0] - stroke).max(0.0), (size[1] - stroke).max(0.0));
        if fit == Fit::Preserve || (width == 0.0 && height == 0.0) {
            return put(Transform::default());
        }
        let [vx, vy, vw, vh] = view;
        let drawn = if vw > 0.0 && vh > 0.0 { Some([vx, vy, vx + vw, vy + vh]) } else { path::bounds(&self.0) };
        let Some([x0, y0, x1, y1]) = drawn else { return Vec::new() };
        let (x, y) = (width / (x1 - x0), height / (y1 - y0));
        let (x, y) = match fit {
            Fit::Fill => (x, y),
            Fit::Cover => (x.max(y), x.max(y)),
            _ => (x.min(y), x.min(y)),
        };
        // Its middle goes in the middle.
        put(Transform::moved(-(x0 + x1) / 2.0, -(y0 + y1) / 2.0)
            .then(&Transform::sized(x, y))
            .then(&Transform::moved(width / 2.0, height / 2.0)))
    }
}

/// Where a shape covers its element, and how much.
pub fn mask(steps: &[Step], style: Style, width: u32, height: u32) -> Vec<u8> {
    axiokyn_base::raster::mask(steps, style, &Transform::default(), width, height)
}

/// A number that only the same shape, drawn in the same way, has.
pub fn fingerprint(steps: &[Step], style: &Style, width: u32, height: u32) -> u128 {
    let mut h = Fingerprint(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d);
    h.add(width);
    h.add(height);
    match style {
        Style::Fill(f) => h.add(*f as u32),
        Style::Stroke(s) => {
            h.add(16 + s.join as u32);
            h.add(s.cap as u32);
            h.add(s.width.to_bits());
            h.add(s.miter.to_bits());
        }
    }
    for step in steps {
        let mut points = |n: u32, all: &[&[f32; 2]]| {
            h.add(n);
            all.iter().for_each(|p| {
                h.add(p[0].to_bits());
                h.add(p[1].to_bits());
            });
        };
        match step {
            Step::Start(a) => points(1, &[a]),
            Step::Line(a) => points(2, &[a]),
            Step::Quadratic(a, b) => points(3, &[a, b]),
            Step::Cubic(a, b, c) => points(4, &[a, b, c]),
            Step::Close => points(5, &[]),
        }
    }
    h.0
}

/// FNV-1a, four bytes at a time.
struct Fingerprint(u128);

impl Fingerprint {
    fn add(&mut self, v: u32) {
        self.0 = (self.0 ^ v as u128).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILL: Style = Style::Fill(Rule::NonZero);

    #[test]
    fn shapes_fill_their_place() {
        let square = Outline::parse("M 2 2 h 4 v 4 h -4 z");
        let place = |x, y| [x, y];
        let c = square.steps(Fit::Contain, [8.0, 16.0], [0.0; 4], 0.0, place);
        let m = mask(&c, FILL, 8, 16);
        // Eight wide, in the middle of the height.
        for (i, v) in m.iter().enumerate() {
            assert_eq!(*v, if (4..12).contains(&(i / 8)) { 255 } else { 0 });
        }
        let c = square.steps(Fit::Contain, [8.0, 8.0], [0.0, 0.0, 8.0, 8.0], 0.0, place);
        assert_eq!(mask(&c, FILL, 8, 8).iter().filter(|v| **v == 255).count(), 16);
        assert!(Outline::parse("M 2 2 x").is_empty());
    }
}
