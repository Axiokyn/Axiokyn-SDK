//! Shapes made of lines and curves.

use lyon_algorithms::{aabb::bounding_box, fit};
use lyon_geom::SvgArc;
use lyon_path::builder::WithSvg;
use lyon_path::math::{Angle, Box2D, Transform, point, vector};
use lyon_path::path::BuilderImpl;
use lyon_path::traits::SvgPathBuilder;
use lyon_path::{ArcFlags, Event, Path};
use std::rc::Rc;
use zeno::{Command, Vector};

#[derive(Clone, Default)]
pub struct Outline(Rc<Path>);

impl PartialEq for Outline {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0) || self.0.iter().eq(o.0.iter())
    }
}

pub struct Builder(WithSvg<BuilderImpl>);

impl Default for Builder {
    fn default() -> Self {
        Self(Path::builder().with_svg())
    }
}

impl Builder {
    pub fn start(&mut self, x: f32, y: f32) {
        self.0.move_to(point(x, y));
    }
    pub fn line(&mut self, x: f32, y: f32) {
        self.0.line_to(point(x, y));
    }
    pub fn quadratic(&mut self, [cx, cy, x, y]: [f32; 4]) {
        self.0.quadratic_bezier_to(point(cx, cy), point(x, y));
    }
    pub fn cubic(&mut self, [ax, ay, bx, by, x, y]: [f32; 6]) {
        self.0.cubic_bezier_to(point(ax, ay), point(bx, by), point(x, y));
    }
    pub fn arc(&mut self, radii: [f32; 2], turn: f32, large_arc: bool, sweep: bool, x: f32, y: f32) {
        let arc = SvgArc {
            from: self.0.current_position(),
            radii: vector(radii[0], radii[1]),
            x_rotation: Angle::degrees(turn),
            flags: ArcFlags { large_arc, sweep },
            to: point(x, y),
        };
        if arc.is_straight_line() {
            self.0.line_to(arc.to);
        } else {
            self.0.arc_to(arc.radii, arc.x_rotation, arc.flags, arc.to);
        }
    }
    pub fn close(&mut self) {
        self.0.close();
    }
    pub fn build(self) -> Outline {
        Outline(Rc::new(self.0.build()))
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
        use lyon_extra::parser::{ParserOptions, PathParser, Source};
        let mut b = Path::builder();
        match PathParser::new().parse(&ParserOptions::DEFAULT, &mut Source::new(text.chars()), &mut b) {
            Ok(()) => Self(Rc::new(b.build())),
            Err(_) => Self::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().next().is_none()
    }

    /// The outline in pixels. `size`: the element; `view`: the part of the
    /// drawing that fills it, or a size of 0 for all of it. When it is fitted
    /// there is still half a line to add to every place.
    pub fn commands(
        &self,
        fit: Fit,
        size: [f32; 2],
        view: [f32; 4],
        stroke: f32,
        place: impl Fn(f32, f32) -> Vector,
    ) -> Vec<Command> {
        let mut out = Vec::new();
        let mut add = |e: Event<lyon_path::math::Point, lyon_path::math::Point>| {
            let p = |p: lyon_path::math::Point| place(p.x, p.y);
            match e {
                Event::Begin { at } => out.push(Command::MoveTo(p(at))),
                Event::Line { to, .. } => out.push(Command::LineTo(p(to))),
                Event::Quadratic { ctrl, to, .. } => out.push(Command::QuadTo(p(ctrl), p(to))),
                Event::Cubic { ctrl1, ctrl2, to, .. } => out.push(Command::CurveTo(p(ctrl1), p(ctrl2), p(to))),
                Event::End { close: true, .. } => out.push(Command::Close),
                Event::End { .. } => {}
            }
        };
        if fit == Fit::Preserve {
            self.0.iter().for_each(add);
            return out;
        }
        let bounds = Box2D::from_size([(size[0] - stroke).max(0.0), (size[1] - stroke).max(0.0)].into());
        let [vx, vy, vw, vh] = view;
        let drawing = if vw > 0.0 && vh > 0.0 {
            Box2D::new(point(vx, vy), point(vx + vw, vy + vh))
        } else {
            bounding_box(self.0.iter())
        };
        let mut transform = Transform::default();
        if bounds.width() > 0.0 || bounds.height() > 0.0 {
            let style = match fit {
                Fit::Fill => fit::FitStyle::Stretch,
                Fit::Cover => fit::FitStyle::Max,
                _ => fit::FitStyle::Min,
            };
            transform = fit::fit_box(&drawing, &bounds, style);
        }
        self.0.iter().for_each(|e| add(e.transformed(&transform)));
        out
    }
}

/// Where a shape covers its element, and how much.
pub fn mask(commands: &[Command], style: impl Into<zeno::Style<'static>>, width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0; width as usize * height as usize];
    zeno::Mask::new(commands).size(width, height).style(style).render_into(&mut out, None);
    out
}

/// A number that only the same shape, drawn in the same way, has.
pub fn fingerprint(commands: &[Command], style: &zeno::Style, width: u32, height: u32) -> u128 {
    let mut h = Fingerprint(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d);
    h.add(width);
    h.add(height);
    match style {
        zeno::Style::Fill(f) => h.add(*f as u32),
        zeno::Style::Stroke(s) => {
            h.add(16 + s.join as u32);
            h.add(s.start_cap as u32);
            h.add(s.width.to_bits());
            h.add(s.miter_limit.to_bits());
        }
    }
    for c in commands {
        let mut points = |n: u32, all: &[&Vector]| {
            h.add(n);
            all.iter().for_each(|p| {
                h.add(p.x.to_bits());
                h.add(p.y.to_bits());
            });
        };
        match c {
            Command::MoveTo(a) => points(1, &[a]),
            Command::LineTo(a) => points(2, &[a]),
            Command::QuadTo(a, b) => points(3, &[a, b]),
            Command::CurveTo(a, b, c) => points(4, &[a, b, c]),
            Command::Close => points(5, &[]),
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

    #[test]
    fn shapes_fill_their_place() {
        let square = Outline::parse("M 2 2 h 4 v 4 h -4 z");
        let place = |x, y| Vector::new(x, y);
        let c = square.commands(Fit::Contain, [8.0, 16.0], [0.0; 4], 0.0, place);
        let m = mask(&c, zeno::Fill::NonZero, 8, 16);
        // Eight wide, in the middle of the height.
        for (i, v) in m.iter().enumerate() {
            assert_eq!(*v, if (4..12).contains(&(i / 8)) { 255 } else { 0 });
        }
        let c = square.commands(Fit::Contain, [8.0, 8.0], [0.0, 0.0, 8.0, 8.0], 0.0, place);
        assert_eq!(mask(&c, zeno::Fill::NonZero, 8, 8).iter().filter(|v| **v == 255).count(), 16);
        assert!(Outline::parse("M 2 2 x").is_empty());
    }
}
