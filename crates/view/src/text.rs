//! The texts of the frames: each one is measured and put in its place once,
//! and kept while it is shown.

use crate::SharedString;
use crate::layout::{snap, up};
use crate::style::{Cut, TextAlign, TextStyle};
use gui::text::{Marks, Placed, Side, Space, Style, Text, Wrap};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;
use std::rc::Rc;

/// What two texts have the same when one will do for both.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    text: SharedString,
    family: SharedString,
    plain: bool,
    weight: u32,
    size: u32,
    /// The height of a line.
    line: u32,
    wraps: bool,
    scale: u32,
}

/// Every text is looked for many times in each frame, and the usual hasher
/// is made for keys that come from who knows where.
#[derive(Default)]
struct Quick(u64);

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(word));
        }
        self.write_u64(bytes.len() as u64);
    }
    fn write_u64(&mut self, v: u64) {
        let new = (self.0 ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = new ^ (new >> 32);
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v.into());
    }
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v.into());
    }
    fn finish(&self) -> u64 {
        self.0.wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }
}

struct Entry {
    text: Text,
    lower: f32,
    placed: Vec<(Space, Range<usize>, Rc<Placed>)>,
    /// The text without what does not fit in a width.
    cuts: Vec<(u32, Cut, SharedString, usize)>,
    used: u32,
}

#[derive(Default)]
pub(crate) struct Texts {
    all: HashMap<Key, Entry, BuildHasherDefault<Quick>>,
    /// The height of a line for the engine.
    lines: HashMap<(SharedString, u32, u32, u32, u32), Option<f32>>,
    frame: u32,
}

/// A text in its place.
pub(crate) struct Laid {
    pub placed: Rc<Placed>,
    /// How much lower than its place it goes.
    pub lower: f32,
    pub size: [f32; 2],
}

const DOTS: &str = "…";

/// The engine gives a line whole units over its letters and under them, as the
/// designs are made. Here the letters stand where their font says, and how much
/// lower that is (what is in the middle of two pixels goes to the one above).
pub(crate) fn lower(s: &Style, scale: f32) -> f32 {
    let [over, _, under, _] = gui::text::metrics(s);
    (over + under - over.round() - under.round()) / 2.0 - 0.01 / scale
}

impl Texts {
    /// What is not used in this one or the one before goes.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        let now = self.frame;
        self.all.retain(|_, e| now.wrapping_sub(e.used) <= 2);
        if self.lines.len() > 500 {
            self.lines.clear();
        }
    }

    fn line(&self, s: &TextStyle, scale: f32) -> f32 {
        snap(s.line_height(), scale)
    }

    fn entry(&mut self, text: &SharedString, s: &TextStyle, wraps: bool, scale: f32) -> &mut Entry {
        let line = self.line(s, scale);
        let key = Key {
            text: text.clone(),
            family: s.family.clone(),
            plain: s.features.plain,
            weight: s.weight.to_bits(),
            size: s.size.to_bits(),
            line: line.to_bits(),
            wraps,
            scale: scale.to_bits(),
        };
        let used = self.frame;
        let lines = &mut self.lines;
        let e = self.all.entry(key).or_insert_with_key(|k| {
            let family = if s.features.plain { format!("{}:-calt", s.family).into() } else { s.family.clone() };
            let style = Style { family, weight: s.weight as i32, size: s.size, spacing: 0.0, line: None };
            let of = (style.family.clone(), k.weight, k.size, k.line, k.scale);
            let line = *lines.entry(of).or_insert_with(|| gui::text::line_for(&style, line, scale));
            let lower = lower(&style, scale);
            let wrap = if wraps { Wrap::Word } else { Wrap::No };
            let text = Text::new(text.clone(), Style { line, ..style }, wrap, scale);
            Entry { text, lower, placed: Vec::new(), cuts: Vec::new(), used }
        });
        e.used = used;
        e
    }

    /// The width of a text in a line.
    pub fn width(&mut self, text: &SharedString, s: &TextStyle, scale: f32) -> f32 {
        self.entry(text, s, false, scale).text.size(None)[0]
    }

    /// Its size if it can be this wide.
    pub fn measure(&mut self, text: &SharedString, s: &TextStyle, width: Option<f32>, scale: f32) -> [f32; 2] {
        let line = self.line(s, scale);
        let whole = |v: f32| up(up(v) * scale - 0.01) / scale;
        let size = match width {
            Some(w) if !s.one_line => {
                let [own, height] = self.entry(text, s, true, scale).text.size(Some(w + 0.01));
                let most = s.lines.map_or(f32::MAX, |n| line * n as f32);
                [if height > most { own.min(w) } else { own }, height.min(most)]
            }
            Some(w) if s.cut.is_some() => {
                let own = self.width(text, s, scale);
                let count = text.lines().count().max(1);
                if own <= w || count > 1 {
                    [own, line * count as f32]
                } else {
                    let (cut, ..) = self.cut(text, s, w, scale);
                    [self.width(&cut, s, scale), line]
                }
            }
            _ => self.entry(text, s, false, scale).text.size(None),
        };
        [whole(size[0]), size[1]]
    }

    /// The part of a text that fits in a line of this width, how many bytes of
    /// its start are not there, and how many there are before what is.
    fn cut(&mut self, text: &SharedString, s: &TextStyle, width: f32, scale: f32) -> (SharedString, (usize, usize)) {
        let how = s.cut.unwrap_or(Cut::End);
        let dots = self.width(&DOTS.into(), s, scale);
        let e = self.entry(text, s, false, scale);
        let new = |from: usize| (from, if from > 0 && how == Cut::Start { DOTS.len() } else { 0 });
        if let Some(c) = e.cuts.iter().find(|c| (c.0, c.1) == (width.to_bits(), how)) {
            return (c.2.clone(), new(c.3));
        }
        let [own, height] = e.text.size(None);
        let space = Space { width: own + 1.0, height, ..Space::default() };
        let left = (width - dots).max(0.0);
        // Where the letter that gets this far starts, or the one that ends there.
        let mut at = |x: f32, before: bool| {
            let mut i = e.text.byte_at(&space, x, height / 2.0).0.min(text.len());
            let mut of = |i: usize| e.text.caret(&space, i, false, 0.0)[0] / scale;
            loop {
                let there = of(i);
                let next = match before {
                    true if there > x + 0.01 => text[..i].char_indices().next_back().map(|c| c.0),
                    false if there < x - 0.01 => text[i..].chars().next().map(|c| i + c.len_utf8()),
                    _ => None,
                };
                match next {
                    Some(n) => i = n,
                    None => return i,
                }
            }
        };
        let (cut, from) = match how {
            Cut::End => (format!("{}{DOTS}", text[..at(left, true)].trim_end()), 0),
            Cut::Start => {
                let from = at(own - left, false);
                (format!("{DOTS}{}", &text[from..]), from)
            }
            Cut::Middle => {
                let to = at(left / 2.0, true);
                let from = at(own - left / 2.0, false).max(to);
                (format!("{}{DOTS}{}", &text[..to], &text[from..]), 0)
            }
        };
        let cut = SharedString::from(cut);
        if e.cuts.len() > 4 {
            e.cuts.remove(0);
        }
        e.cuts.push((width.to_bits(), how, cut.clone(), from));
        (cut, new(from))
    }

    /// The letters of a text in an element of this size. `marked`: the bytes
    /// painted with the other colour.
    pub fn place(
        &mut self,
        text: &SharedString,
        s: &TextStyle,
        [width, height]: [f32; 2],
        marked: &Range<usize>,
        scale: f32,
    ) -> Laid {
        let across = match s.align {
            TextAlign::Left => Side::Start,
            TextAlign::Center => Side::Center,
            TextAlign::Right => Side::End,
        };
        let line = self.line(s, scale);
        let mut shown = text.clone();
        // How many bytes are missing at its start, and how many are new.
        let mut moved = (0, 0);
        let mut space = Space { width, height, across, ..Space::default() };
        if s.one_line {
            let own = self.width(text, s, scale);
            if s.cut.is_some() && own > width + 0.5 && !text.contains('\n') {
                (shown, moved) = self.cut(text, s, width, scale);
            }
            if s.align == TextAlign::Left {
                // The place does not matter: it is the same for all.
                space.width = own + 1.0;
            }
        } else {
            space.width = width + 0.01;
            if let Some(n) = s.lines {
                space.height = (line * n as f32).min(height.max(line));
                space.elide = true;
            }
        }
        let marked = match marked.is_empty() {
            true => 0..0,
            false => {
                let to = |i: usize| i.saturating_sub(moved.0) + moved.1;
                // The dots go with what they are instead of.
                let from = if marked.start <= moved.0 { 0 } else { to(marked.start) };
                from..to(marked.end).min(shown.len())
            }
        };
        let e = self.entry(&shown, s, !s.one_line, scale);
        let lower = e.lower;
        let found = e.placed.iter().find(|p| p.0 == space && p.1 == marked);
        let placed = match found {
            Some(p) => p.2.clone(),
            None => {
                let p = e.text.place(&space, &Marks { selected: marked.clone(), caret: None });
                if e.placed.len() > 8 {
                    e.placed.remove(0);
                }
                e.placed.push((space, marked, p.clone()));
                p
            }
        };
        Laid { placed, lower, size: [space.width, height] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> TextStyle {
        crate::design::select_language("");
        TextStyle { size: 13.0, one_line: true, cut: Some(Cut::End), ..TextStyle::default() }
    }

    #[test]
    fn what_does_not_fit_is_cut() {
        let mut t = Texts::default();
        let text: SharedString = "crates/origo/src/ui/dialogs/account.rs".into();
        let s = style();
        let [own, height] = t.measure(&text, &s, None, 1.0);
        assert!(own > 150.0, "{own}");
        assert!((height - 21.0).abs() < 0.001, "{height}");
        assert_eq!(t.measure(&text, &s, Some(own), 1.0)[0], own);
        for how in [Cut::Start, Cut::Middle, Cut::End] {
            let s = TextStyle { cut: Some(how), ..style() };
            let (cut, _) = t.cut(&text, &s, 100.0, 1.0);
            let w = t.width(&cut, &s, 1.0);
            assert!(w <= 100.0 && w > 80.0, "{cut} {w}");
            assert_eq!(cut.matches(DOTS).count(), 1);
            assert_eq!(cut.starts_with(DOTS), how == Cut::Start);
            assert_eq!(cut.ends_with(DOTS), how == Cut::End);
        }
    }

    #[test]
    fn lines_have_the_height_that_is_asked() {
        let mut t = Texts::default();
        let s = TextStyle { one_line: false, cut: None, ..style() };
        let text: SharedString = "one two three four five six seven eight nine ten".into();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let [w, h] = t.measure(&text, &s, Some(100.0), scale);
            let line = snap(13.0 * 1.618_034, scale);
            let lines = h / line;
            assert!(w <= 100.0 && lines > 2.0 && (lines - lines.round()).abs() < 0.01, "{w} {lines} at {scale}");
            let s = TextStyle { lines: Some(2), ..s.clone() };
            assert!((t.measure(&text, &s, Some(100.0), scale)[1] - 2.0 * line).abs() < 0.01);
        }
    }
    #[test]
    fn a_text_fits_in_the_width_it_asks_for() {
        let mut t = Texts::default();
        let mut bad = Vec::new();
        for (_, family, file) in axiokyn_kit::fonts::FONTS {
            crate::design::select_language("");
            let _ = gui::text::add_font(file.into());
            for step in 0..60 {
                let scale = 1.0 + step as f32 * 0.05;
                for size in [11.0, 13.0, 14.5, 17.0, 26.0] {
                    for text in ["Aa", "Letra y tamaño", "a b"] {
                        let s = TextStyle {
                            one_line: false,
                            cut: None,
                            size,
                            weight: 600.0,
                            family: family.into(),
                            ..style()
                        };
                        let text = SharedString::from(text);
                        let one = t.measure(&text, &s, None, scale);
                        let roomy = t.measure(&text, &s, Some(400.0), scale);
                        let again = t.measure(&text, &s, Some(snap(one[0], scale)), scale);
                        if one != roomy || one[1] != again[1] {
                            bad.push(format!("{family} {text} {size} at {scale}: {one:?} {roomy:?} {again:?}"));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} {:#?}", bad.len(), &bad[..bad.len().min(8)]);
    }
}
