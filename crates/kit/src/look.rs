// SPDX-License-Identifier: GPL-3.0-or-later
//! The look: the appearance settings read into plain values, and the colour
//! arithmetic a skin needs. `glue/theme.rs` puts it in the design's `Theme`.

use gui::Color;

use crate::settings::Settings;

/// The values the appearance has until someone changes them. An app's own
/// go over these (`AppInfo::defaults`).
pub const DEFAULTS: &[(&str, &str)] = &[
    ("general/language", ""),
    ("general/closeToTray", "false"),
    ("general/renderer", "cpu"),
    ("appearance/skin", "Axiokyn"),
    ("appearance/accent", ""),
    ("appearance/invertedSkins", ""),
    ("appearance/density", "comfortable"),
    ("appearance/font", "inter"),
    ("appearance/scale", "1"),
    ("appearance/iconStyle", "solid"),
    ("appearance/sliderStyle", "line"),
    ("appearance/backdrop", "plain"),
    ("appearance/windowButtons", "windows"),
    ("appearance/windowRadius", "4"),
    ("appearance/windowOutline", "line"),
    ("appearance/animations", "true"),
];

/// The appearance settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The skin's name (skins.ui); one that is not there is the first.
    pub skin: String,
    /// "#rrggbb" over the skin's accent; "" keeps it.
    pub accent: String,
    /// The skins whose side panel and pane trade their shades.
    pub inverted_skins: Vec<String>,
    /// "comfortable", "compact", "spacious" or "auto" (the skin's).
    pub density: String,
    pub icon_style: String,
    pub slider_style: String,
    pub backdrop: String,
    pub window_buttons: String,
    pub window_radius: i64,
    pub window_outline: String,
    pub animations: bool,
    /// `Theme.font-family` (fonts.rs; "" is the system's).
    pub font: String,
}

/// `value` when it is one of `all`, else the first of them.
fn one_of(value: String, all: &[&str]) -> String {
    if all.contains(&value.as_str()) { value } else { all[0].to_owned() }
}

impl Look {
    pub fn load(settings: &Settings) -> Look {
        let text = |key: &str| settings.text(&format!("appearance/{key}"), "");
        Look {
            skin: text("skin"),
            accent: text("accent"),
            inverted_skins: text("invertedSkins").split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            density: one_of(text("density"), &["comfortable", "compact", "spacious", "auto"]),
            icon_style: one_of(text("iconStyle"), &["solid", "line", "tile"]),
            slider_style: one_of(text("sliderStyle"), &["line", "pill", "thick", "classic", "glow", "led", "ring"]),
            backdrop: one_of(text("backdrop"), &["plain", "aurora", "gradient", "glow"]),
            window_buttons: one_of(
                text("windowButtons"),
                &["windows", "mac", "gnome", "breeze", "cinnamon", "minimal"],
            ),
            window_radius: settings.int("appearance/windowRadius", 4).clamp(0, 24),
            window_outline: one_of(text("windowOutline"), &["line", "off", "bold", "highlight", "accent", "glow"]),
            animations: settings.flag("appearance/animations", true),
            font: crate::fonts::choose(&text("font")).to_owned(),
        }
    }
}

/// The interface's scale over the screen's, as the settings have it.
pub fn scale(settings: &Settings) -> f64 {
    settings.number("appearance/scale", 1.0).clamp(0.5, 3.0)
}

// --- Colour arithmetic -------------------------------------------------------------------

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

    #[test]
    fn a_value_that_is_not_one_is_the_first() {
        let mut s = Settings::open("/nonexistent/app.conf");
        s.add_defaults(DEFAULTS);
        let look = Look::load(&s);
        assert_eq!((look.skin.as_str(), look.window_radius, look.font.as_str()), ("Axiokyn", 4, "Inter"));
        s.set_text("appearance/density", "huge");
        s.set_int("appearance/windowRadius", 400);
        let look = Look::load(&s);
        assert_eq!((look.density.as_str(), look.window_radius), ("comfortable", 24));
    }
}
