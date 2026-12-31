// SPDX-License-Identifier: GPL-3.0-or-later
//! The interface font (Settings › General › Font, appearance/font): the
//! families bundled in fonts/ (also imported in ui/exports.ui, so the engine
//! draws with them), or the system's. The text widths Rust and the views compute
//! (metrics.rs, TextMetrics) are measured with the chosen one.

use axiokyn_base::font::{Font, Run, Shaper};
use axiokyn_base::unicode::kind;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

macro_rules! family {
    ($id:literal, $name:literal) => {
        ($id, $name, include_bytes!(concat!("../fonts/", $id, "/", $id, ".ttf")) as &[u8])
    };
}

/// Inter's file alone, for an app that has no other.
pub const INTER: &[u8] = include_bytes!("../fonts/inter/inter.ttf");
/// The one the names of the apps are written with.
pub const SORA: &[u8] = include_bytes!("../fonts/sora/sora.ttf");

/// id (the stored value), family name, its file: from 400 to 700
/// (tools/fonts.py makes them).
pub const FONTS: [(&str, &str, &[u8]); 8] = [
    ("inter", "Inter", INTER),
    family!("manrope", "Manrope"),
    family!("plus-jakarta-sans", "Plus Jakarta Sans"),
    family!("figtree", "Figtree"),
    family!("outfit", "Outfit"),
    family!("dm-sans", "DM Sans"),
    family!("nunito-sans", "Nunito Sans"),
    family!("rubik", "Rubik"),
];

/// "The system's font": measured as Inter, which it most often resembles.
const SYSTEM: usize = usize::MAX;

static CHOSEN: AtomicUsize = AtomicUsize::new(0);

/// The stored value as one of FONTS' ids, or "" for the system's.
pub fn id_of(stored: &str) -> &'static str {
    FONTS.iter().find(|(id, _, _)| *id == stored).map_or("", |(id, _, _)| id)
}

/// Uses the font appearance/font names: returns its family name for
/// `Theme.font-family` ("" for the system's).
pub fn choose(stored: &str) -> &'static str {
    let id = id_of(stored);
    let index = FONTS.iter().position(|(i, _, _)| *i == id).unwrap_or(SYSTEM);
    CHOSEN.store(index, Ordering::Relaxed);
    if index == SYSTEM { "" } else { FONTS[index].1 }
}

/// Whether the chosen font is the bundled Inter (or the system's, measured
/// as Inter): the hinted advances table is Inter's.
pub fn is_inter() -> bool {
    matches!(CHOSEN.load(Ordering::Relaxed), 0 | SYSTEM)
}

/// A font of the app with one of its weights.
pub struct Face {
    pub font: Font<'static>,
    place: Vec<i16>,
    /// How wide each figure and sign is when all the figures are the same.
    figures: OnceLock<Vec<f32>>,
}

impl Face {
    fn new(file: &'static [u8], weight: u16) -> Option<Self> {
        let font = Font::read(file, 0)?;
        Some(Self { font, place: font.place(&[(*b"wght", weight as f32)]), figures: OnceLock::new() })
    }

    /// The advance of a letter in the font's units, if it has it.
    pub fn width(&self, c: char) -> Option<f32> {
        self.font.glyph(c).map(|g| self.font.width_at(g, &self.place).round())
    }

    /// The same with the figures all as wide.
    pub fn tnum_width(&self, c: char) -> Option<f32> {
        const LETTERS: std::ops::RangeInclusive<char> = ' '..='~';
        let all = || {
            let mut shaper = Shaper::new(self.font, &self.place, &[*b"tnum"]);
            let script = kind('a').script();
            let mut one = |c: char| -> f32 {
                let mut bytes = [0; 4];
                let text = &*c.encode_utf8(&mut bytes);
                let run = Run { text, before: "", after: "", script, rtl: false, loose: false };
                shaper.shape(&run).iter().map(|g| g.advance as f32).sum()
            };
            LETTERS.map(&mut one).collect()
        };
        if LETTERS.contains(&c) { Some(self.figures.get_or_init(all)[c as usize - 0x20]) } else { self.width(c) }
    }
}

const WEIGHTS: [u16; 4] = [400, 500, 600, 700];

/// The chosen font's face nearest `weight`.
pub fn face(weight: u16) -> Option<&'static Face> {
    static FACES: [[OnceLock<Option<Face>>; 4]; 8] = [const { [const { OnceLock::new() }; 4] }; 8];
    let index = CHOSEN.load(Ordering::Relaxed);
    let index = if index == SYSTEM { 0 } else { index };
    let near = (0..4).min_by_key(|i| WEIGHTS[*i].abs_diff(weight))?;
    FACES.get(index)?[near].get_or_init(|| Face::new(FONTS[index].2, WEIGHTS[near])).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axiokyn_base::font;

    #[test]
    fn every_bundled_font_has_its_family_name() {
        for (id, name, data) in FONTS {
            let font = Font::read(data, 0).unwrap_or_else(|| panic!("{id}"));
            let family = [font.names(font::WHOLE_FAMILY), font.names(font::FAMILY)].concat();
            assert!(family.iter().any(|f| f == name), "{id}: {family:?}");
            assert_eq!(font.weights(), [400, 700], "{id}");
        }
    }

    /// Heavier is wider, and the figures can be all as wide.
    #[test]
    fn widths_by_weight() {
        for (id, _, data) in FONTS {
            let all = WEIGHTS.map(|w| Face::new(data, w).unwrap());
            let long = |f: &Face| "Hamburgefonstiv".chars().map(|c| f.width(c).unwrap()).sum::<f32>();
            assert!(all.windows(2).all(|f| long(&f[0]) < long(&f[1])), "{id}");
            for f in &all {
                let zero = f.tnum_width('0').unwrap();
                // DM Sans has only the usual ones.
                assert!(id == "dm-sans" || ('1'..='9').all(|c| f.tnum_width(c) == Some(zero)), "{id}");
                assert_eq!(f.tnum_width('a'), f.width('a'), "{id}");
            }
        }
    }

    #[test]
    fn stored_values_map_to_families() {
        assert_eq!(id_of("inter"), "inter");
        assert_eq!(id_of("manrope"), "manrope");
        assert_eq!(id_of(""), "");
        assert_eq!(id_of("comic"), "");
    }
}
