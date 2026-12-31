//! The look every Axiokyn app shares: the skins, the sizes, and what a button, a
//! field or a switch is painted with, at rest, under the pointer and pressed.
//! The pieces of `crates/kit/ui` are the same ones in the design's language:
//! what changes here changes there (`look.rs` in the kit compares the skins).
//!
//! An app says a [`Skin`] and gets a [`Style`]; what is its own goes over it.

mod colour;
mod pieces;
mod skins;
mod title;

pub use colour::{Color, contrast, deeper, luminance, over, parse_color, tones, write_color};
pub use pieces::{Face, Kind, Press, SwitchFace, size};
pub use skins::{SKINS, Skin, skin};
pub use title::{TitleButton, TitleButtons, TitleFace, under_close};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

/// The colours and the roundness everything is drawn with.
#[derive(Clone, PartialEq, Debug)]
pub struct Style {
    pub dark: bool,
    pub bg: Color,
    /// The side panel and the bars.
    pub frame: Color,
    /// Behind the pages.
    pub pane: Color,
    /// Cards, menus.
    pub surface: Color,
    /// Buttons and fields.
    pub surface_hi: Color,
    pub hover: Color,
    pub border: Color,
    pub text: Color,
    pub text_dim: Color,
    /// For what is not needed to use the app.
    pub text_faint: Color,
    pub accent: Color,
    /// What is written over the accent.
    pub on_accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub radius: f32,
    pub density: Density,
}

impl Default for Style {
    fn default() -> Self {
        Self::of(&SKINS[0], None, Density::default())
    }
}

impl Style {
    /// `accent` goes over the skin's.
    pub fn of(skin: &Skin, accent: Option<Color>, density: Density) -> Self {
        let (frame, pane) = tones(skin.bg, skin.sidebar, skin.surface, skin.dark, false);
        Self {
            dark: skin.dark,
            bg: skin.bg,
            frame,
            pane,
            surface: skin.surface,
            surface_hi: skin.surface_hi,
            hover: skin.hover,
            border: skin.border,
            text: skin.text,
            text_dim: skin.text_dim,
            text_faint: skin.text_faint,
            accent: accent.unwrap_or(skin.accent),
            on_accent: accent.map_or(skin.on_accent, over),
            good: skin.good,
            warn: skin.warn,
            bad: Color::hex(if skin.dark { 0xff6b6b } else { 0xc62828 }),
            radius: f32::from(skin.radius),
            density,
        }
    }
    /// For a window of any colour: the rest is as far from it as in the skin of
    /// the apps, dark or light.
    pub fn around(frame: Color, dark: bool, accent: Option<Color>, density: Density) -> Self {
        let s = Self::of(skin(if dark { "Axiokyn" } else { "Axiokyn Light" }), accent, density);
        if frame == s.frame {
            return s;
        }
        // As much of each channel: the tint of the skin would show on a gray.
        let moved = |c: Color| {
            let far = |c: u8, from: u8| i16::from(c) - i16::from(from);
            let by = far(c.red(), s.frame.red()) + far(c.green(), s.frame.green()) + far(c.blue(), s.frame.blue());
            let of = |to: u8| (f32::from(to) + f32::from(by) / 3.0).round().clamp(0.0, 255.0) as u8;
            Color::rgb(of(frame.red()), of(frame.green()), of(frame.blue()))
        };
        Self {
            bg: moved(s.bg),
            frame,
            pane: moved(s.pane),
            surface: moved(s.surface),
            surface_hi: moved(s.surface_hi),
            hover: moved(s.hover),
            border: moved(s.border),
            text_dim: s.text.mix(frame, 0.62),
            text_faint: s.text.mix(frame, 0.36),
            ..s
        }
    }
    /// Behind what is chosen in a list.
    pub fn accent_soft(&self) -> Color {
        self.accent.with_opacity(if self.dark { 0.16 } else { 0.12 })
    }
    /// The corner of a control.
    pub fn radius_small(&self) -> f32 {
        (self.radius * 0.6).round().max(2.0)
    }
    /// Straight corners all over: buttons and switches are not round either.
    pub fn square(&self) -> bool {
        self.radius <= 2.0
    }
    fn by_density(&self, compact: f32, comfortable: f32, spacious: f32) -> f32 {
        match self.density {
            Density::Compact => compact,
            Density::Comfortable => comfortable,
            Density::Spacious => spacious,
        }
    }
    pub fn compact(&self) -> bool {
        self.density == Density::Compact
    }
    /// A line of a menu.
    pub fn menu_row_height(&self) -> f32 {
        self.by_density(28.0, 32.0, 36.0)
    }
    /// A row of a list, of one line and of two.
    pub fn row_height(&self) -> f32 {
        self.by_density(28.0, 34.0, 40.0)
    }
    pub fn tall_row_height(&self) -> f32 {
        self.by_density(44.0, 54.0, 64.0)
    }
    /// An entry of the side panel.
    pub fn nav_height(&self) -> f32 {
        self.by_density(28.0, 36.0, 42.0)
    }
    pub fn top_bar_height(&self) -> f32 {
        self.by_density(42.0, 48.0, 54.0)
    }
    pub fn page_margin(&self) -> f32 {
        self.by_density(16.0, 22.0, 28.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skin_by_its_name() {
        assert_eq!(skin("Fjord").accent, Color::hex(0x88c0d0));
        assert_eq!(skin("nothing like it").name, "Axiokyn");
        let mut names: Vec<_> = SKINS.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SKINS.len());
    }

    #[test]
    fn around_a_colour() {
        let base = Style::default();
        let same = Style::around(base.frame, true, None, Density::Comfortable);
        assert_eq!((same.pane, same.surface, same.border), (base.pane, base.surface, base.border));
        for (hex, dark) in [(0x2a3b4c, true), (0x000000, true), (0xfdf6d8, false), (0xffffff, false)] {
            let s = Style::around(Color::hex(hex), dark, None, Density::Comfortable);
            assert!(contrast(s.text, s.surface_hi) >= 7.0, "{hex:06x}");
            assert!(contrast(s.text_dim, s.frame) >= 4.4, "{hex:06x}: {}", contrast(s.text_dim, s.frame));
            assert!(s.surface_hi != s.hover && s.surface != s.border, "{hex:06x}");
        }
        for (gray, dark) in [(0x202020, true), (0xeaeaea, false)] {
            let s = Style::around(Color::hex(gray), dark, None, Density::Comfortable);
            for c in [s.surface, s.surface_hi, s.hover, s.border] {
                assert!(c.red() == c.green() && c.green() == c.blue(), "{c:?}");
            }
        }
    }

    #[test]
    fn an_accent_of_the_apps_own_can_be_written_over() {
        for hex in [0x2ea043, 0xffff00, 0x000000, 0xffffff] {
            let s = Style::of(skin("Axiokyn"), Some(Color::hex(hex)), Density::Comfortable);
            assert_eq!(s.accent, Color::hex(hex));
            assert!(contrast(s.accent, s.on_accent) >= 4.5, "{hex:06x}");
        }
    }
}
