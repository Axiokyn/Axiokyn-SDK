//! Colours, as the apps write them and as the engine paints them.

use gui::value::{Gradient, Shape, Stop};
use gui::{Brush, Color};

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Hue, saturation, lightness and alpha, each one from 0 to 1.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Hsla {
    pub h: f32,
    pub s: f32,
    pub l: f32,
    pub a: f32,
}

/// 0xrrggbbaa
pub const fn rgba(v: u32) -> Rgba {
    let [r, g, b, a] = v.to_be_bytes();
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
}
/// 0xrrggbb
pub const fn rgb(v: u32) -> Rgba {
    rgba(v << 8 | 0xff)
}
pub const fn hsla(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    Hsla { h: h.clamp(0.0, 1.0), s: s.clamp(0.0, 1.0), l: l.clamp(0.0, 1.0), a: a.clamp(0.0, 1.0) }
}
pub const fn white() -> Hsla {
    Hsla { h: 0.0, s: 0.0, l: 1.0, a: 1.0 }
}
pub const fn black() -> Hsla {
    Hsla { h: 0.0, s: 0.0, l: 0.0, a: 1.0 }
}
pub const fn transparent_black() -> Hsla {
    Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.0 }
}

impl Hsla {
    pub fn opacity(self, part: f32) -> Self {
        Self { a: self.a * part.clamp(0.0, 1.0), ..self }
    }
    pub fn alpha(self, a: f32) -> Self {
        Self { a: a.clamp(0.0, 1.0), ..self }
    }
}

impl From<Rgba> for Hsla {
    fn from(c: Rgba) -> Self {
        let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
        let (l, d) = ((max + min) / 2.0, max - min);
        if d == 0.0 {
            return Self { h: 0.0, s: 0.0, l, a: c.a };
        }
        let s = if l < 0.5 { d / (max + min) } else { d / (2.0 - max - min) };
        let h = if max == c.r {
            (c.g - c.b) / d
        } else if max == c.g {
            2.0 + (c.b - c.r) / d
        } else {
            4.0 + (c.r - c.g) / d
        };
        Self { h: (h / 6.0).rem_euclid(1.0), s, l, a: c.a }
    }
}

impl From<Hsla> for Rgba {
    fn from(c: Hsla) -> Self {
        let far = (1.0 - (2.0 * c.l - 1.0).abs()) * c.s;
        let base = c.l - far / 2.0;
        let [r, g, b] = [0.0, 4.0, 2.0].map(|from: f32| {
            let at = c.h * 6.0 + from;
            // (what is left of a division is a call, and this is asked for all the time)
            let at = match at {
                0.0..6.0 => at,
                6.0..12.0 => at - 6.0,
                _ => at.rem_euclid(6.0),
            };
            base + far * ((at - 3.0).abs() - 1.0).clamp(0.0, 1.0)
        });
        Self { r, g, b, a: c.a }
    }
}

impl From<Hsla> for Color {
    fn from(c: Hsla) -> Self {
        Rgba::from(c).into()
    }
}
impl From<Rgba> for Color {
    fn from(c: Rgba) -> Self {
        let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        Self::argb(a, r, g, b)
    }
}

/// A colour, or two that turn one into the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Background {
    Solid(Hsla),
    Linear { angle: f32, stops: [LinearColorStop; 2] },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LinearColorStop {
    color: Hsla,
    position: f32,
}

/// `position`: from 0 to 1.
pub fn linear_color_stop(color: impl Into<Hsla>, position: f32) -> LinearColorStop {
    LinearColorStop { color: color.into(), position }
}
/// `angle` in degrees: 0 goes up, 90 to the right.
pub fn linear_gradient(angle: f32, from: LinearColorStop, to: LinearColorStop) -> Background {
    Background::Linear { angle, stops: [from, to] }
}

impl From<Hsla> for Background {
    fn from(c: Hsla) -> Self {
        Self::Solid(c)
    }
}
impl From<Rgba> for Background {
    fn from(c: Rgba) -> Self {
        Self::Solid(c.into())
    }
}

impl Background {
    pub(crate) fn brush(&self) -> Brush {
        match self {
            Self::Solid(c) => Brush::Solid((*c).into()),
            Self::Linear { angle, stops } => {
                let stops = stops.iter().map(|s| Stop { color: s.color.into(), position: s.position }).collect();
                Brush::Gradient(std::rc::Rc::new(Gradient { shape: Shape::Linear(*angle), stops }))
            }
        }
    }
    /// The colour it starts with.
    pub(crate) fn first(&self) -> Hsla {
        match self {
            Self::Solid(c) => *c,
            Self::Linear { stops, .. } => stops.first().map_or_else(transparent_black, |s| s.color),
        }
    }
    pub(crate) fn is_transparent(&self) -> bool {
        match self {
            Self::Solid(c) => c.a <= 0.0,
            Self::Linear { stops, .. } => stops.iter().all(|s| s.color.a <= 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_comes_back() {
        for v in [0x000000ff_u32, 0xffffffff, 0xff0000ff, 0x00ff00ff, 0x0000ffff, 0x2f81f780, 0xc2410cff, 0x123456ff] {
            let back: Color = Hsla::from(rgba(v)).into();
            assert_eq!(back, rgba(v).into(), "{v:08x}");
        }
    }
}
