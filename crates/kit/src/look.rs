// SPDX-License-Identifier: GPL-3.0-or-later
//! The look: the appearance settings read into plain values. `glue/theme.rs`
//! puts it in the design's `Theme`.

pub use axiokyn_base::style::{contrast, deeper, luminance, over, parse_color, tones, write_color};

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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The skins of the design (skins.ui) and those of who draws in Rust are
    /// the same, one by one.
    #[test]
    fn the_skins_are_the_same_in_both_languages() {
        use axiokyn_base::style::{Color, SKINS};
        let hex = |c: Color| write_color(c);
        let ours: Vec<String> = SKINS
            .iter()
            .map(|s| {
                format!(
                    "{{ name: {:?}, hint: {:?}, dark: {}, radius: {}, compact: {}, bg: {}, sidebar: {}, surface: {}, \
                     surface-hi: {}, hover: {}, border: {}, text: {}, text-dim: {}, text-faint: {}, accent: {}, \
                     on-accent: {}, good: {}, warn: {} }},",
                    s.name,
                    s.hint,
                    s.dark,
                    s.radius,
                    s.compact,
                    hex(s.bg),
                    hex(s.sidebar),
                    hex(s.surface),
                    hex(s.surface_hi),
                    hex(s.hover),
                    hex(s.border),
                    hex(s.text),
                    hex(s.text_dim),
                    hex(s.text_faint),
                    hex(s.accent),
                    hex(s.on_accent),
                    hex(s.good),
                    hex(s.warn)
                )
            })
            .collect();
        let design = include_str!("../ui/skins.ui");
        let theirs: Vec<&str> = design.lines().map(str::trim).filter(|l| l.starts_with("{ name:")).collect();
        assert_eq!(ours, theirs);
    }
}
