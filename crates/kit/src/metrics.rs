// SPDX-License-Identifier: GPL-3.0-or-later
//! Text widths in the interface font (fonts.rs) (horizontal advances, with
//! absolute letter spacing): for the layouts computed from text (column
//! widths, badges).

/// The advance of `text` at `px` pixels and `weight`, `spacing` px after
/// each character.
pub fn width(text: &str, px: f32, weight: u16, spacing: f32) -> f32 {
    let Some(face) = crate::fonts::face(weight) else { return text.chars().count() as f32 * px * 0.55 };
    let scale = px / face.font.units as f32;
    text.chars().map(|c| face.width(c).map_or(px * 0.55, |a| a * scale) + spacing).sum()
}

/// A text's hinted width in the interface font (fonts.rs): each glyph's
/// advance rounded to whole pixels, plus `spacing` per character.
pub fn hinted_width(text: &str, px: f32, weight: u16, spacing: f32) -> f32 {
    let Some(face) = crate::fonts::face(weight) else { return text.chars().count() as f32 * px * 0.55 };
    let scale = px / face.font.units as f32;
    // Inter's advances are hinted: a few glyphs are a pixel off the rounded
    // design advance (hinted_advances.rs).
    let inter = crate::fonts::is_inter();
    let w = [400u16, 500, 600, 700].into_iter().min_by_key(|w| w.abs_diff(weight)).unwrap_or(400);
    let hinted = |c: char| {
        (inter && px.fract() == 0.0)
            .then(|| {
                crate::hinted_advances::HINTED.iter().find(|(hw, hp, hc, _)| *hw == w && *hp as f32 == px && *hc == c)
            })
            .flatten()
            .map(|(_, _, _, a)| *a as f32)
    };
    text.chars()
        .map(|c| hinted(c).unwrap_or_else(|| face.width(c).map_or(px * 0.55, |a| (a * scale).round())) + spacing)
        .sum()
}

/// As `hinted_width`, with figures all as wide (`Theme.tnum-family`).
pub fn hinted_tnum_width(text: &str, px: f32, weight: u16) -> f32 {
    let Some(face) = crate::fonts::face(weight) else { return text.chars().count() as f32 * px * 0.55 };
    let scale = px / face.font.units as f32;
    text.chars().map(|c| face.tnum_width(c).map_or(px * 0.55, |a| (a * scale).round())).sum()
}
