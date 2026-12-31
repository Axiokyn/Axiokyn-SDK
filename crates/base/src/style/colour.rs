//! Colours, and what is worked out of them.

/// A colour, eight bits a channel, not premultiplied.
#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Color(u32);

impl std::fmt::Debug for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "#{:08x}", self.0)
    }
}

impl Color {
    pub const fn from_bits(c: u32) -> Self {
        Self(c)
    }
    pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Self((a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32)
    }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::argb(255, r, g, b)
    }
    /// 0xrrggbb
    pub const fn hex(c: u32) -> Self {
        Self(0xff00_0000 | c)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }
    pub const fn alpha(self) -> u8 {
        (self.0 >> 24) as u8
    }
    pub const fn red(self) -> u8 {
        (self.0 >> 16) as u8
    }
    pub const fn green(self) -> u8 {
        (self.0 >> 8) as u8
    }
    pub const fn blue(self) -> u8 {
        self.0 as u8
    }

    /// Red, green and blue changed with `f`, from 0 to 255 or more: what does
    /// not fit is the most there is.
    fn each(self, f: impl Fn(f32) -> f32) -> Self {
        let [r, g, b] = [self.red(), self.green(), self.blue()].map(|c| f(c as f32).round() as u8);
        Self::argb(self.alpha(), r, g, b)
    }

    /// `alpha` from 0 to 1.
    pub fn with_opacity(self, alpha: f32) -> Self {
        Self(self.0 & 0xff_ffff | ((alpha * 255.0).round() as u8 as u32) << 24)
    }

    /// With a part of its alpha taken away.
    pub fn faded(self, part: f32) -> Self {
        self.with_opacity(self.alpha() as f32 / 255.0 * (1.0 - part))
    }

    /// The same hue with more light, or with less.
    pub fn lighter(self, part: f32) -> Self {
        self.each(|c| c * (1.0 + part))
    }
    pub fn deeper(self, part: f32) -> Self {
        self.each(|c| c / (1.0 + part))
    }

    /// `part` of this colour and the rest of the other. Each one counts as
    /// much as it covers: what cannot be seen does not tint the result.
    pub fn mix(self, other: Self, part: f32) -> Self {
        let part = part.clamp(0.0, 1.0);
        let (mine, its) = (self.alpha() as f32 * part, other.alpha() as f32 * (1.0 - part));
        let all = mine + its;
        if all <= 0.0 {
            return Self::default();
        }
        let of = |a: u8, b: u8| ((a as f32 * mine + b as f32 * its) / all).round() as u8;
        Self::argb(
            all.round() as u8,
            of(self.red(), other.red()),
            of(self.green(), other.green()),
            of(self.blue(), other.blue()),
        )
    }
}

/// How light a colour is, 0 to 1.
pub fn luminance(c: Color) -> f64 {
    0.2126 * c.red() as f64 / 255.0 + 0.7152 * c.green() as f64 / 255.0 + 0.0722 * c.blue() as f64 / 255.0
}

/// Darker (factor·100 %): the HSV value divided by the factor.
pub fn deeper(c: Color, factor: f64) -> Color {
    let (r, g, b) = (c.red() as f64 / 255.0, c.green() as f64 / 255.0, c.blue() as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let v = max;
    let s = if max > 0.0 { (max - min) / max } else { 0.0 };
    let h = if max == min {
        0.0
    } else if max == r {
        60.0 * (((g - b) / (max - min)).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / (max - min) + 2.0)
    } else {
        60.0 * ((r - g) / (max - min) + 4.0)
    };
    let v = v * 100.0 / (factor * 100.0).round();
    let c2 = v * s;
    let x = c2 * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c2;
    let (r1, g1, b1) = match (h / 60.0) as i32 {
        0 => (c2, x, 0.0),
        1 => (x, c2, 0.0),
        2 => (0.0, c2, x),
        3 => (0.0, x, c2),
        4 => (x, 0.0, c2),
        _ => (c2, 0.0, x),
    };
    let to = |f: f64| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::rgb(to(r1), to(g1), to(b1))
}

/// The frame (side panel, bars) and pane (behind the content) of a skin, from
/// its ground, its side panel and its surface: the pane a shade apart from the
/// frame, enough to see.
pub fn tones(bg: Color, side: Color, surface: Color, dark: bool, inverted: bool) -> (Color, Color) {
    let apart = |c: Color| luminance(side) - luminance(c) >= 0.0157;
    let mut pane = if luminance(bg) < luminance(side) { bg } else { deeper(side, if dark { 1.35 } else { 1.05 }) };
    if !apart(pane) {
        pane = deeper(side, 1.6);
    }
    if !apart(pane) {
        pane = if luminance(bg) - luminance(side) >= 0.0157 { bg } else { surface };
    }
    if inverted { (pane, side) } else { (side, pane) }
}

/// What is written over `accent`: black or white, whichever reads better.
pub fn over(accent: Color) -> Color {
    if contrast(accent, Color::rgb(0, 0, 0)) >= contrast(accent, Color::rgb(255, 255, 255)) {
        Color::rgb(0, 0, 0)
    } else {
        Color::rgb(255, 255, 255)
    }
}

/// The contrast between two colours as WCAG measures it, 1 to 21: text needs
/// 4.5, a control's edge 3.
pub fn contrast(a: Color, b: Color) -> f64 {
    let linear = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let light = |c: Color| 0.2126 * linear(c.red()) + 0.7152 * linear(c.green()) + 0.0722 * linear(c.blue());
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// "#rrggbb" or "#aarrggbb".
pub fn parse_color(s: &str) -> Option<Color> {
    let hex = s.trim().strip_prefix('#')?;
    let v = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        8 => Some(Color::argb((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8)),
        _ => None,
    }
}

/// "#rrggbb".
pub fn write_color(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn darker_matches_reference() {
        // "#0e0e11" deeper by 135 % (the default skin's pane).
        let c = deeper(Color::rgb(0x0e, 0x0e, 0x11), 1.35);
        assert_eq!((c.red(), c.green(), c.blue()), (10, 10, 13));
    }

    #[test]
    fn colours_read_and_written() {
        assert_eq!(parse_color("#5b47e0"), Some(Color::rgb(0x5b, 0x47, 0xe0)));
        assert_eq!(parse_color(" #805b47e0 "), Some(Color::argb(0x80, 0x5b, 0x47, 0xe0)));
        assert_eq!(parse_color("5b47e0"), None);
        assert_eq!(parse_color("#5b4"), None);
        assert_eq!(write_color(Color::rgb(0x5b, 0x47, 0xe0)), "#5b47e0");
    }

    #[test]
    fn what_is_written_over_a_colour_reads() {
        assert!((contrast(Color::rgb(0, 0, 0), Color::rgb(255, 255, 255)) - 21.0).abs() < 1e-9);
        for (r, g, b) in
            [(0x5b, 0x47, 0xe0), (0x1e, 0xd7, 0x60), (0xff, 0xff, 0), (0x80, 0x80, 0x80), (0xe5, 0x39, 0x35)]
        {
            let c = Color::rgb(r, g, b);
            assert!(contrast(c, over(c)) >= 4.5, "{}", write_color(c));
        }
    }
}
