//! A paragraph: its letters turned into glyphs, and where its lines are cut.
//!
//! It is made of pieces, the smallest that can be moved without changing how
//! the letters look: a letter with its accents, or some that are joined. They
//! are in the order they are read; in a line they go as they are seen, which is
//! another one if some are read from right to left.

use super::fonts::Fonts;
use super::{Side, Wrap};
use axiokyn_base::font::Run;
use axiokyn_base::unicode::{self, Script, kind};
use std::ops::Range;

/// How the letters of a text are, in pixels.
#[derive(Clone, Copy)]
pub struct Look {
    pub family: usize,
    pub size: f32,
    pub spacing: f32,
}

/// Letters with the same font that are read the same way.
struct Stretch {
    face: u32,
    /// How deep it is: the odd ones are read from right to left.
    level: u8,
}

struct Piece {
    /// The byte it starts at. It ends where the next one starts.
    at: u32,
    stretch: u32,
    /// Its first glyph, and how many it has.
    glyph: u32,
    glyphs: u16,
    /// How many letters of the ones a person counts.
    letters: u16,
    advance: f32,
    flags: u8,
}

/// A line can start with it.
const BREAK: u8 = 1;
/// A space: at the end of a line it needs no place.
const SPACE: u8 = 2;
/// Nothing is painted of it.
const HIDDEN: u8 = 4;

/// A glyph, and where it is from where its piece starts.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

pub struct Line {
    pieces: Range<usize>,
    /// Where it starts, for the side it goes to.
    pub x: f32,
    pub width: f32,
    /// How much of it are spaces at its end.
    pub hanging: f32,
}

/// A piece of a line, as it is painted.
pub struct Shown<'p> {
    pub face: u32,
    pub x: f32,
    pub width: f32,
    pub glyphs: &'p [Glyph],
}

/// A letter in its line: its bytes and its place.
struct Letter {
    bytes: Range<usize>,
    x: f32,
    width: f32,
    rtl: bool,
}

pub struct Paragraph {
    /// Its bytes in the text.
    pub range: Range<usize>,
    /// How many lines there are before it.
    pub first: usize,
    pub lines: Vec<Line>,
    /// 1 if it is read from right to left.
    level: u8,
    stretches: Vec<Stretch>,
    pieces: Vec<Piece>,
    glyphs: Vec<Glyph>,
    /// Where each piece is from the start of its line.
    places: Vec<f32>,
    /// The pieces from left to right, line by line. Empty if all of them are
    /// read that way.
    order: Vec<u32>,
}

/// Where each letter of a text starts, as a person counts them.
fn starts(text: &str) -> Vec<u32> {
    if text.is_ascii() && !text.contains('\r') {
        return (0..text.len() as u32).collect();
    }
    unicode::graphemes(text).map(|(i, _)| i as u32).collect()
}

/// A part of a text for a font to turn it into glyphs.
struct Part {
    bytes: Range<usize>,
    face: u32,
    level: u8,
    script: Script,
}

/// What goes together: the same font, alphabet and way of being read.
fn parts(fonts: &mut Fonts, text: &str, starts: &[u32], family: usize, base: u8) -> Vec<Part> {
    let (usual, latin) = (fonts.usual(family), kind('a').script());
    if fonts.is_plain(family) && text.bytes().all(|b| matches!(b, b' '..=b'~')) {
        return vec![Part { bytes: 0..text.len(), face: usual, level: 0, script: latin }];
    }
    let levels = unicode::levels(text, base);
    let is = |tag: &[u8; 4]| text.chars().any(|c| kind(c).script().tag() == *tag);
    // The Chinese letters of a Japanese text are drawn as in Japan.
    let han = ["ひ", "カ", "한", "ㄅ"].map(|s| kind(s.chars().next().unwrap_or(' ')).script());
    let han = if text.is_ascii() { None } else { han.into_iter().find(|s| is(&s.tag())) };
    let mut script = text.chars().map(|c| kind(c).script()).find(|s| s.is_real()).unwrap_or(latin);
    let mut all: Vec<Part> = Vec::new();
    let mut number = 0;
    for (i, start) in starts.iter().enumerate() {
        let bytes = *start as usize..starts.get(i + 1).map_or(text.len(), |s| *s as usize);
        let letter = &text[bytes.clone()];
        let level = levels.get(number).copied().unwrap_or(base);
        number += letter.chars().count();
        let own = letter.chars().next().map(|c| kind(c).script()).filter(|s| s.is_real());
        script = own.unwrap_or(script);
        let drawn = han.filter(|_| script.tag() == *b"Hani").unwrap_or(script);
        let face = fonts.choose(family, letter, drawn);
        match all.last_mut().filter(|p| (p.face, p.level, p.script) == (face, level, script)) {
            Some(p) => p.bytes.end = bytes.end,
            None => all.push(Part { bytes, face, level, script }),
        }
    }
    all
}

impl Paragraph {
    pub fn new(fonts: &mut Fonts, text: &str, range: Range<usize>, look: &Look, wrap: Wrap) -> Self {
        let text = &text[range.clone()];
        let level = unicode::first_level(text);
        let mut p = Self {
            range,
            first: 0,
            lines: Vec::new(),
            level,
            stretches: Vec::new(),
            pieces: Vec::with_capacity(text.len()),
            glyphs: Vec::with_capacity(text.len()),
            places: Vec::new(),
            order: Vec::new(),
        };
        let starts = starts(text);
        for part in parts(fonts, text, &starts, look.family, level) {
            p.shape(fonts, text, &starts, part, look);
        }
        if wrap != Wrap::No {
            let breaks = breaks(text, wrap == Wrap::Char);
            let can = |at: u32| breaks.binary_search(&at).is_ok();
            p.pieces.iter_mut().filter(|p| can(p.at)).for_each(|p| p.flags |= BREAK);
        }
        p
    }

    /// Adds the pieces of a part.
    fn shape(&mut self, fonts: &mut Fonts, text: &str, starts: &[u32], part: Part, look: &Look) {
        let Part { bytes, face, level, script } = part;
        let rtl = level & 1 == 1;
        let own = &mut fonts.faces[face as usize];
        let (before, after) = (&text[..bytes.start], &text[bytes.end..]);
        let run = Run { text: &text[bytes.clone()], before, after, script, rtl, loose: look.spacing != 0.0 };
        let glyphs = own.shaper.shape(&run);
        let by = look.size / own.font.units as f32;
        let stretch = self.stretches.len() as u32;
        self.stretches.push(Stretch { face, level });

        let first = self.glyphs.len();
        let n = glyphs.len();
        // The glyphs are as they are seen, and the pieces as they are read.
        let nth = |i: usize| if rtl { n - 1 - i } else { i };
        let from = starts.partition_point(|s| (*s as usize) < bytes.start);
        let to = starts.partition_point(|s| (*s as usize) < bytes.end);
        let starts = &starts[from..to];
        let mut i = 0;
        let mut letter = 0;
        while letter < starts.len() {
            // All the glyphs of a letter, and all the letters of a glyph.
            let glyph = i;
            let mut next = starts.len();
            while i < n {
                let at = bytes.start as u32 + glyphs[nth(i)].at;
                let of = starts.partition_point(|s| *s <= at) - 1;
                if of > letter {
                    next = of;
                    break;
                }
                i += 1;
            }
            let at = starts[letter];
            let c = text[at as usize..].chars().next().unwrap_or(' ');
            // With an accent on it, it is a letter.
            let end = starts.get(letter + 1).map_or(bytes.end, |s| *s as usize);
            let space = matches!(c, ' ' | '\u{3000}' | '\t') && end - at as usize == c.len_utf8();
            let flags = if space { SPACE } else { 0 } | if c.is_control() { HIDDEN } else { 0 };
            let seen = if rtl { n - i..n - glyph } else { glyph..i };
            let sum: i32 = glyphs[seen.clone()].iter().map(|g| g.advance).sum();
            let letters = next - letter;
            self.pieces.push(Piece {
                at,
                stretch,
                glyph: (first + seen.start) as u32,
                glyphs: seen.len().min(u16::MAX as usize) as u16,
                letters: letters.min(u16::MAX as usize) as u16,
                advance: sum as f32 * by + look.spacing,
                flags,
            });
            letter = next;
        }
        // Each glyph is counted from where its piece starts.
        self.glyphs.extend(glyphs.iter().map(|g| Glyph { id: g.id, x: g.x as f32 * by, y: -g.y as f32 * by }));
        let count = self.pieces.iter().rev().take_while(|p| p.stretch == stretch).count();
        for p in &self.pieces[self.pieces.len() - count..] {
            let own = p.glyph as usize..p.glyph as usize + p.glyphs as usize;
            // What is between letters goes after them, which is their left if
            // they are read from there.
            let mut x = if rtl { look.spacing } else { 0.0 };
            for (g, shaped) in self.glyphs[own.clone()].iter_mut().zip(&glyphs[own.start - first..]) {
                g.x += x;
                x += shaped.advance as f32 * by;
            }
        }
    }

    pub fn is_rtl(&self) -> bool {
        self.level == 1
    }

    /// Cuts the lines for a width. `anywhere`: a word that does not fit is cut.
    pub fn cut(&mut self, most: Option<f32>, anywhere: bool) {
        self.lines.clear();
        self.places.clear();
        self.places.resize(self.pieces.len(), 0.0);
        self.order.clear();
        let mut from = 0;
        while let Some(most) = most {
            let Some(to) = self.end(from, most, anywhere) else { break };
            self.line(from..to);
            from = to;
        }
        self.line(from..self.pieces.len());
    }

    /// The first piece that goes in the next line.
    fn end(&self, from: usize, most: f32, anywhere: bool) -> Option<usize> {
        let mut width = 0.0;
        let mut good = None;
        for (i, p) in self.pieces.iter().enumerate().skip(from) {
            if p.flags & BREAK != 0 && i > from {
                good = Some(i);
            }
            width += p.advance;
            if width > most + CLOSE && p.flags & SPACE == 0 {
                let here = (anywhere && i > from).then_some(i);
                if let Some(end) = good.or(here) {
                    return Some(end);
                }
            }
        }
        None
    }

    fn line(&mut self, pieces: Range<usize>) {
        let all = &self.pieces[pieces.clone()];
        let spaces = all.iter().rev().take_while(|p| p.flags & SPACE != 0).count();
        let hanging = all[all.len() - spaces..].iter().map(|p| p.advance).sum();
        let mut x = 0.0;
        let mut put = |i: usize| {
            self.places[i] = x;
            x += self.pieces[i].advance;
        };
        if self.stretches.iter().all(|s| s.level == 0) {
            pieces.clone().for_each(&mut put);
        } else {
            // The spaces at the end go where the paragraph says.
            let end = pieces.end - spaces;
            let level = |i: usize| {
                if i >= end { self.level } else { self.stretches[self.pieces[i].stretch as usize].level }
            };
            let order = seen_order(pieces.clone(), level);
            order.iter().for_each(|i| put(*i as usize));
            // All the ones of the lines before are already here.
            self.order.extend(order);
        }
        self.lines.push(Line { pieces, x: 0.0, width: x, hanging });
    }

    /// Takes the lines to a side of a width.
    pub fn align(&mut self, width: f32, side: Side) {
        for l in &mut self.lines {
            let free = width - l.width + l.hanging;
            l.x = match side {
                _ if free <= 0.0 => 0.0,
                Side::Start => 0.0,
                Side::Center => free / 2.0,
                Side::End => free,
            };
            if self.level == 1 {
                // The spaces are out of it, at its left.
                l.x += free.min(0.0) - l.hanging;
            }
        }
    }

    /// The pieces of a line, from left to right.
    fn seen(&self, l: &Line) -> impl Iterator<Item = (usize, &Piece)> {
        let ordered = !self.order.is_empty();
        l.pieces.clone().map(move |i| if ordered { self.order[i] as usize } else { i }).map(|i| (i, &self.pieces[i]))
    }

    /// The byte each piece of a line starts at, in the order of `shown`.
    pub fn starts(&self, l: &Line) -> impl Iterator<Item = usize> {
        self.seen(l).map(|(_, p)| p.at as usize)
    }

    pub fn shown(&self, l: &Line) -> impl Iterator<Item = Shown<'_>> {
        let x = l.x;
        self.seen(l).map(move |(i, p)| {
            let glyphs = if p.flags & HIDDEN != 0 { 0 } else { p.glyphs as usize };
            Shown {
                face: self.stretches[p.stretch as usize].face,
                x: x + self.places[i],
                width: p.advance,
                glyphs: &self.glyphs[p.glyph as usize..p.glyph as usize + glyphs],
            }
        })
    }

    /// The widest of what cannot be cut, and all of it in a line. Without the
    /// spaces at the end.
    pub fn widths(&self, text: &str) -> [f32; 2] {
        let breaks = breaks(text, false);
        let (mut least, mut word, mut spaces, mut all) = (0.0f32, 0.0, 0.0, 0.0);
        for p in &self.pieces {
            if breaks.binary_search(&p.at).is_ok() {
                least = least.max(word - spaces);
                (word, spaces) = (0.0, 0.0);
            }
            word += p.advance;
            all += p.advance;
            spaces = if p.flags & SPACE != 0 { spaces + p.advance } else { 0.0 };
        }
        [least.max(word - spaces), all - spaces]
    }

    // Where the caret goes.

    /// The letters of a line as a person counts them, from left to right.
    fn letters<'t>(&'t self, text: &'t str, l: &'t Line) -> impl Iterator<Item = Letter> + 't {
        self.seen(l).flat_map(move |(i, p)| {
            let end = self.pieces.get(i + 1).map_or(text.len(), |p| p.at as usize);
            let own = p.at as usize..end;
            let rtl = self.stretches[p.stretch as usize].level & 1 == 1;
            let (n, width) = (p.letters as usize, p.advance / p.letters as f32);
            let mut starts = starts(&text[own.clone()]);
            starts.push(own.len() as u32);
            (0..n.min(starts.len() - 1)).map(move |k| {
                let which = if rtl { n - 1 - k } else { k };
                Letter {
                    bytes: own.start + starts[which] as usize..own.start + starts[which + 1] as usize,
                    x: l.x + self.places[i] + width * k as f32,
                    width,
                    rtl,
                }
            })
        })
    }

    /// The ones of the text a line has.
    pub fn bytes(&self, text: &str, l: &Line) -> Range<usize> {
        let at = |i: usize| self.pieces.get(i).map_or(text.len(), |p| p.at as usize);
        at(l.pieces.start)..at(l.pieces.end)
    }

    /// The line and the place of the caret at a byte. `above`: at the end of a
    /// line, and not at the start of the next one.
    pub fn caret(&self, text: &str, at: usize, above: bool) -> (usize, f32) {
        let above = above && at > 0 || at >= text.len();
        let is = |l: &Line| {
            let b = self.bytes(text, l);
            b.end > at || above && b.end == at
        };
        let i = self.lines.iter().position(is).unwrap_or(self.lines.len().saturating_sub(1));
        let Some(l) = self.lines.get(i) else { return (0, 0.0) };
        let here = |b: &Range<usize>| if above { b.start < at && at <= b.end } else { b.contains(&at) };
        let x = self.letters(text, l).find(|c| here(&c.bytes)).map(|c| {
            // In the middle of a letter it goes to its start.
            let after = above && at == c.bytes.end;
            if after != c.rtl { c.x + c.width } else { c.x }
        });
        (i, x.unwrap_or(l.x))
    }

    /// The byte at a place of a line, and if it belongs to the end of it.
    pub fn byte_at(&self, text: &str, line: usize, x: f32) -> (usize, bool) {
        let Some(l) = self.lines.get(line) else { return (0, false) };
        let mut last = None;
        for c in self.letters(text, l) {
            let found = c.x + c.width > x;
            last = Some(c);
            if found {
                break;
            }
        }
        let Some(c) = last else { return (0, false) };
        let left = x <= c.x + c.width / 2.0;
        if left != c.rtl { (c.bytes.start, false) } else { (c.bytes.end, true) }
    }

    /// Where some bytes are: the line, and from where to where.
    pub fn areas(&self, text: &str, bytes: &Range<usize>, mut each: impl FnMut(usize, f32, f32)) {
        for (i, l) in self.lines.iter().enumerate() {
            let own = self.bytes(text, l);
            if own.end <= bytes.start || own.start >= bytes.end {
                continue;
            }
            let mut last: Option<(f32, f32)> = None;
            for c in self.letters(text, l).filter(|c| bytes.contains(&c.bytes.start)) {
                match &mut last {
                    Some(a) if (a.1 - c.x).abs() < 0.01 => a.1 = c.x + c.width,
                    _ => {
                        if let Some((from, to)) = last.replace((c.x, c.x + c.width)) {
                            each(i, from, to);
                        }
                    }
                }
            }
            if let Some((from, to)) = last {
                each(i, from, to);
            }
        }
    }
}

/// What does not fit for less than this does.
const CLOSE: f32 = 0.01;

/// The bytes a line can start at.
fn breaks(text: &str, anywhere: bool) -> Vec<u32> {
    let can = unicode::line_breaks(text, anywhere);
    text.char_indices().zip(can).filter(|(_, can)| *can).map(|((i, _), _)| i as u32).collect()
}

/// Some pieces from left to right: the deepest ones are turned first, and then
/// what is around them with them inside.
fn seen_order(pieces: Range<usize>, level: impl Fn(usize) -> u8) -> Vec<u32> {
    let levels: Vec<u8> = pieces.clone().map(level).collect();
    let mut order: Vec<u32> = pieces.map(|i| i as u32).collect();
    let deepest = levels.iter().copied().max().unwrap_or(0);
    for deep in (1..=deepest).rev() {
        let mut i = 0;
        while i < levels.len() {
            let n = levels[i..].iter().take_while(|l| **l >= deep).count();
            order[i..i + n].reverse();
            i += n + 1;
        }
    }
    order
}
