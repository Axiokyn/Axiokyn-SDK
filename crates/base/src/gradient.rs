//! Colours that go from one to another, along a line or from a point out.

use crate::path::{Point, Transform};

/// Red, green and blue multiplied by how opaque it is, and that.
pub type Colour = [f32; 4];

#[derive(Clone, PartialEq, Debug)]
pub struct Gradient {
    /// The point of a round one where it begins, in a circle of 1.
    pub round: Option<Point>,
    /// From where it is seen to the gradient: along x from 0 to 1, or a circle
    /// of 1 around the origin.
    pub back: Transform,
    pub spread: Spread,
    /// Where each colour is, from 0 to 1 and in order, and the colour, not
    /// multiplied.
    pub stops: Vec<(f32, [f32; 4])>,
}

/// What there is before the first colour and after the last one.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Spread {
    /// Those two.
    #[default]
    Pad,
    /// The same ones again, back and forth.
    Reflect,
    /// The same ones again.
    Repeat,
}

impl Gradient {
    pub fn at(&self, p: Point) -> Colour {
        self.colour(self.along(p))
    }

    /// How far a place is, from 0 to 1.
    pub fn along(&self, p: Point) -> f32 {
        let [x, y] = self.back.of(p);
        let t = match self.round {
            None => x,
            // From the point where it begins, how far it is to the edge.
            Some([fx, fy]) => {
                let (dx, dy) = (x - fx, y - fy);
                let (a, b, c) = (dx * dx + dy * dy, fx * dx + fy * dy, 1.0 - fx * fx - fy * fy);
                if a > 0.0 { a / ((b * b + a * c).sqrt() - b) } else { 0.0 }
            }
        };
        match self.spread {
            Spread::Pad => t.clamp(0.0, 1.0),
            Spread::Repeat => t.rem_euclid(1.0),
            Spread::Reflect => 1.0 - (t.rem_euclid(2.0) - 1.0).abs(),
        }
    }

    /// The colour of a place that is so far.
    pub fn colour(&self, t: f32) -> Colour {
        let i = self.stops.partition_point(|s| s.0 <= t);
        let c = match (i.checked_sub(1).map(|i| self.stops[i]), self.stops.get(i)) {
            (Some((from, a)), Some((to, b))) => {
                let part = (t - from) / (to - from);
                std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
            }
            (Some((_, c)), None) | (None, Some(&(_, c))) => c,
            (None, None) => [0.0; 4],
        };
        full(c)
    }
}

pub fn full([r, g, b, a]: Colour) -> Colour {
    [r * a, g * a, b * a, a]
}
