// SPDX-License-Identifier: GPL-3.0-or-later
//! Text widths in the interface font (fonts.rs) (horizontal advances, with
//! absolute letter spacing): for the layouts computed from text (column
//! widths, badges).

/// The advance of `text` at `px` pixels and `weight`, `spacing` px after
/// each character.
pub fn width(text: &str, px: f32, weight: u16, spacing: f32) -> f32 {
    let Some(face) = crate::fonts::face(weight) else { return text.chars().count() as f32 * px * 0.55 };
    let scale = px / face.units_per_em() as f32;
    text.chars()
        .map(|c| {
            face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).map_or(px * 0.55, |a| a as f32 * scale)
                + spacing
        })
        .sum()
}

/// A text's hinted width in the interface font (fonts.rs): each glyph's
/// advance rounded to whole pixels, plus `spacing` per character.
pub fn hinted_width(text: &str, px: f32, weight: u16, spacing: f32) -> f32 {
    let Some(face) = crate::fonts::face(weight) else { return text.chars().count() as f32 * px * 0.55 };
    let scale = px / face.units_per_em() as f32;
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
        .map(|c| {
            hinted(c).unwrap_or_else(|| {
                face.glyph_index(c)
                    .and_then(|g| face.glyph_hor_advance(g))
                    .map_or(px * 0.55, |a| (a as f32 * scale).round())
            }) + spacing
        })
        .sum()
}

/// As `hinted_width`, with tabular figures ("tnum": the Inter Tnum faces).
pub fn hinted_tnum_width(text: &str, px: f32, weight: u16) -> f32 {
    use std::sync::OnceLock;
    const TNUM: [(u16, &[u8]); 3] = [
        (400, include_bytes!("../fonts/inter/tnum-400.ttf")),
        (500, include_bytes!("../fonts/inter/tnum-500.ttf")),
        (600, include_bytes!("../fonts/inter/tnum-600.ttf")),
    ];
    static FACES: OnceLock<Vec<(u16, ttf_parser::Face<'static>)>> = OnceLock::new();
    let faces = FACES
        .get_or_init(|| TNUM.iter().filter_map(|(w, d)| ttf_parser::Face::parse(d, 0).ok().map(|f| (*w, f))).collect());
    let Some((_, face)) = faces.iter().filter(|_| crate::fonts::is_inter()).min_by_key(|(w, _)| w.abs_diff(weight))
    else {
        return hinted_width(text, px, weight, 0.0);
    };
    let scale = px / face.units_per_em() as f32;
    text.chars()
        .map(|c| {
            face.glyph_index(c)
                .and_then(|g| face.glyph_hor_advance(g))
                .map_or(px * 0.55, |a| (a as f32 * scale).round())
        })
        .sum()
}
