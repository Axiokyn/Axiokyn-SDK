//! Texts: which font, how big they are, where each letter goes, and letters
//! turned into pixels.
//!
//! `fonts` chooses the font of each letter and `lines` cuts the paragraphs. What
//! is decided here: which lines are seen, where the three dots go, and how
//! letters are painted.

mod fonts;
mod lines;
#[cfg(test)]
mod tests;

use crate::draw::{self, Key, Mask, Of, Paint, Rect, Shape, Sheet, Stencil, Texture};
use crate::image::PixelRgba;
use crate::value::{Color, SharedText};
use axiokyn_base::font::{Look as Brushed, Pixels};
use axiokyn_base::path::Step;
use lines::{Line, Look, Paragraph, Shown};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::num::NonZeroU16;
use std::ops::Range;
use std::rc::Rc;

/// When nobody says the size.
pub const DEFAULT_SIZE: f32 = 12.0;

/// How a text looks, but for its colour.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Style {
    /// "": the one of the system.
    pub family: SharedText,
    /// 0: normal.
    pub weight: i32,
    pub size: f32,
    pub spacing: f32,
    /// How many times its natural height a line has.
    pub line: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Wrap {
    #[default]
    No,
    Word,
    Char,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Side {
    #[default]
    Start,
    Center,
    End,
}

/// The pixels of a letter.
struct Glyph {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    pixels: Ink,
    used: u32,
}

enum Ink {
    None,
    Mask(Mask),
    Colors(Box<[PixelRgba]>),
}

impl Glyph {
    fn bytes(&self) -> usize {
        let of_each = match &self.pixels {
            Ink::None => 0,
            Ink::Mask(_) => 1,
            Ink::Colors(_) => 4,
        };
        size_of::<Self>() + (self.width * self.height) as usize * of_each
    }
}

/// The face, the letter, the part of a pixel it is moved, and the colour of
/// the text if it matters.
type GlyphKey = (u32, NonZeroU16, u8, u32);

/// Mixes the few numbers of a [`GlyphKey`]: letters are looked for by the
/// thousand in each frame, and nobody chooses them to make it slow.
#[derive(Default)]
struct Quick(u64);

impl Quick {
    #[inline]
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(23) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.add(*b as u64));
    }
    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.add(v as u64);
    }
    #[inline]
    fn write_u16(&mut self, v: u16) {
        self.add(v as u64);
    }
    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.add(v as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        // (The map looks at both ends.)
        self.0 ^ self.0 >> 32
    }
}

/// Letters kept, in bytes; with more, the ones that are not being used go.
const KEPT: usize = 1 << 20;
/// Places a letter can start at in a pixel.
const PLACES: i32 = 4;

struct Letters {
    fonts: fonts::Fonts,
    /// A font at a size, and how much it leans: each one has its own pixels.
    faces: Vec<(u32, f32, f32)>,
    /// Which one each of them is.
    numbers: HashMap<(u32, u32, u32), u32>,
    glyphs: HashMap<GlyphKey, Glyph, BuildHasherDefault<Quick>>,
    bytes: usize,
    frame: u32,
}

thread_local! {
    static LETTERS: RefCell<Option<Letters>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Letters) -> R) -> R {
    LETTERS.with(|c| f(c.borrow_mut().get_or_insert_with(|| Letters::new(fonts::Fonts::new()))))
}

/// What the letters used from now on are for: the ones of two frames ago can go.
pub fn begin_frame() {
    LETTERS.with(|f| {
        let Some(f) = &mut *f.borrow_mut() else { return };
        f.frame = f.frame.wrapping_add(1);
        if f.bytes > KEPT {
            let frame = f.frame;
            f.glyphs.retain(|_, g| frame.wrapping_sub(g.used) <= 2);
            f.bytes = f.glyphs.values().map(Glyph::bytes).sum();
        }
    })
}

impl Letters {
    fn new(fonts: fonts::Fonts) -> Self {
        let (faces, numbers, glyphs) = Default::default();
        Self { fonts, faces, numbers, glyphs, bytes: 0, frame: 0 }
    }

    /// `None` if there are no fonts.
    fn look(&mut self, s: &Style, scale: f32) -> Option<Look> {
        let family = self.fonts.family(&s.family, s.weight)?;
        Some(Look { family, size: s.size * scale, spacing: s.spacing * scale })
    }

    /// The font most letters of a style have.
    fn find(&mut self, s: &Style) -> Option<&fonts::Face> {
        let family = self.fonts.family(&s.family, s.weight)?;
        Some(&self.fonts.faces[self.fonts.usual(family) as usize])
    }

    /// The measures of its lines for a size of 1: how far they go up and down
    /// from where the letters stand, what is between them, and all of it for a
    /// text of this style.
    fn line(&mut self, s: &Style) -> Option<[f32; 4]> {
        let f = self.find(s)?;
        let m = f.measures();
        let [up, down, between] = [m.ascent, -m.descent, m.leading].map(|v| v / f.font.units as f32);
        Some([up, down, between, (up + down + between) * s.line.unwrap_or(1.0)])
    }

    /// The number of a font at a size.
    fn face(&mut self, font: u32, size: f32, lean: f32) -> u32 {
        *self.numbers.entry((font, size.to_bits(), lean.to_bits())).or_insert_with(|| {
            self.faces.push((font, size, lean));
            self.faces.len() as u32 - 1
        })
    }

    fn glyph(&mut self, face: u32, id: NonZeroU16, place: u8, color: Color) -> (Key, &Glyph) {
        let (font, size, lean) = self.faces[face as usize];
        let f = &self.fonts.faces[font as usize];
        let rgb = if f.colored { color.bits() & 0xff_ffff } else { 0 };
        let g = self.glyphs.entry((face, id, place, rgb)).or_insert_with(|| {
            let g = paint_glyph(f, size, lean, id, place, rgb);
            self.bytes += g.bytes();
            g
        });
        g.used = self.frame;
        (Key::Letter(face, id.get(), place, rgb), g)
    }

    /// Paints a letter. `at`: where it starts, on the line it stands on, in
    /// pixels. `faded` is `c` with less of it, if something around says so.
    #[allow(clippy::too_many_arguments)]
    fn put(
        &mut self,
        canvas: &mut dyn Sheet,
        face: u32,
        id: NonZeroU16,
        at: [f32; 2],
        c: Color,
        faded: Color,
        paint: &Paint,
        clip: Rect,
        rounds: &[Shape],
    ) {
        let quarters = (at[0] * PLACES as f32).round() as i32;
        let (x, place) = (quarters.div_euclid(PLACES), quarters.rem_euclid(PLACES) as u8);
        let y = at[1].round() as i32;
        let (key, g) = self.glyph(face, id, place, c);
        let (x, y) = (x + g.left, y + g.top);
        let all = Rect::new(x, y, x + g.width, y + g.height);
        let Some(r) = all.and(&clip).filter(|r| canvas.touches(r)) else { return };
        match &g.pixels {
            Ink::None => {}
            Ink::Mask(mask) => canvas.stencil(r, rounds, &Stencil { key, mask, area: all, paint }),
            Ink::Colors(pixels) => {
                let size = [g.width, g.height];
                let alpha = faded.alpha() as u32;
                let of = Of::Letter(&key, pixels);
                let what = Texture { of, size, premultiplied: true, to: all, tint: None, alpha };
                canvas.texture(r, rounds, &what);
            }
        }
    }
}

fn paint_glyph(f: &fonts::Face, size: f32, lean: f32, id: NonZeroU16, place: u8, rgb: u32) -> Glyph {
    let look = Brushed {
        size,
        away: place as f32 / PLACES as f32,
        lean,
        place: &f.place,
        colour: [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8],
    };
    if let Some(s) = f.font.shape(id.get(), &look) {
        let ([left, top], width, height) = (s.at, s.width as i32, s.height as i32);
        return Glyph { left, top, width, height, pixels: Ink::Mask(Mask::new(move || s.mask())), used: 0 };
    }
    let Some(d) = f.font.draw(id.get(), &look) else {
        return Glyph { left: 0, top: 0, width: 0, height: 0, pixels: Ink::None, used: 0 };
    };
    let pixels = match d.pixels {
        Pixels::Mask(m) => Ink::Mask(Mask::new(move || m)),
        Pixels::Colours(all) => Ink::Colors(all.iter().map(|&[r, g, b, a]| PixelRgba { r, g, b, a }).collect()),
    };
    Glyph { left: d.at[0], top: d.at[1], width: d.width as i32, height: d.height as i32, pixels, used: 0 }
}

/// How tall the lines of a text are, in pixels: all of them are the same.
#[derive(Clone, Copy, Default)]
struct Rows {
    height: f32,
    /// From the top of a line to where its letters stand.
    base: f32,
    /// What the caret and the selection take, from the top of a line.
    from: f32,
    to: f32,
}

impl Rows {
    fn new(letters: &mut Letters, s: &Style, scale: f32) -> Self {
        let Some(line) = letters.line(s) else { return Self::default() };
        let [up, down, between, whole] = line.map(|v| v * s.size * scale);
        let round = |v: f32| (v / scale).round() * scale;
        // With a bit less, what is in the middle of two pixels always goes to
        // the same one.
        let (above, below) = (round(up), round(down) - 0.0005 * scale);
        let height = whole - (up + down + between) + above + below + between;
        let base = above + (height - above - below) / 2.0;
        Self { height, base, from: (base - above).min(0.0), to: (base + below).max(height) }
    }

    /// The top of a line of a paragraph.
    fn top(&self, line: usize) -> f32 {
        (line as f64 * self.height as f64) as f32
    }
}

/// Where the lines were cut, and for what. In pixels.
struct Lines {
    width: Option<f32>,
    side: Side,
    dots: Option<Dots>,
    size: [f32; 2],
}

/// The three dots of a text that does not fit.
struct Dots {
    id: u16,
    advance: f32,
    font: u32,
}

/// The place a text is given, and what is done with the one that does not fit.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Space {
    pub width: f32,
    pub height: f32,
    pub across: Side,
    pub down: Side,
    /// It ends in three dots, instead of being cut.
    pub elide: bool,
}

/// What is selected and where the caret is, for the texts that are written.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Marks {
    pub selected: Range<usize>,
    /// The byte it is at, if it belongs to the line above, and its width.
    pub caret: Option<(usize, bool, f32)>,
}

/// A text with its letters chosen.
pub struct Text {
    text: SharedText,
    style: Style,
    wrap: Wrap,
    scale: f32,
    rows: Rows,
    paragraphs: Vec<Paragraph>,
    lines: Option<Lines>,
    /// Its size without a width.
    natural: Option<[f32; 2]>,
    /// The narrowest it can be, and the widest it wants to be.
    widths: Option<[f32; 2]>,
    placed: Option<(Space, Marks, Rc<Placed>)>,
}

/// Where the letters of a text go, in pixels from its element.
#[derive(Default)]
pub struct Placed {
    /// Behind the selected ones.
    selected: Vec<[f32; 4]>,
    runs: Vec<Run>,
    letters: Vec<At>,
    caret: Option<[f32; 4]>,
    /// Nothing is painted out of the element.
    pub clipped: bool,
}

/// The same one, as it is only laid again when something changes.
impl PartialEq for Placed {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self, o)
    }
}

struct Run {
    face: u32,
    letters: Range<u32>,
    selected: bool,
    /// Only from one place to another.
    part: Option<[f32; 2]>,
}

struct At {
    id: NonZeroU16,
    x: f32,
    y: f32,
}

/// The bytes of each one, without what ends it.
fn paragraphs(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut next = Some(0);
    std::iter::from_fn(move || {
        let from = next?;
        let rest = &text[from..];
        let end = rest.find(['\n', '\r', '\u{2028}', '\u{2029}']);
        next = end.map(|e| match rest.as_bytes()[e] {
            b'\r' if rest[e..].starts_with("\r\n") => from + e + 2,
            b'\n' | b'\r' => from + e + 1,
            _ => from + e + 3,
        });
        Some(from..from + end.unwrap_or(rest.len()))
    })
}

/// The size of a letter, and of a line of this text.
pub fn letter_size(s: &Style, c: char) -> [f32; 2] {
    with(|f| {
        let f = f.find(s)?;
        let (m, by) = (f.measures(), s.size / f.font.units as f32);
        let width = f.font.width_at(f.font.glyph(c)?, &f.place) * by;
        Some([width, (m.ascent - m.descent) * by * s.line.unwrap_or(1.0)])
    })
    .unwrap_or_default()
}

/// Ascent, height of the capitals, descent and height of an x.
pub fn metrics(s: &Style) -> [f32; 4] {
    with(|f| {
        let f = f.find(s)?;
        let m = f.measures();
        Some([m.ascent, m.capital, m.descent, m.small].map(|v| v * s.size / f.font.units as f32))
    })
    .unwrap_or_default()
}

/// The height of a text that is only a line.
pub fn line_height(s: &Style) -> Option<f32> {
    with(|f| f.line(s)).map(|l| s.size * l[3])
}

/// The `line` a style needs for its lines to be this tall, in units.
pub fn line_for(s: &Style, height: f32, scale: f32) -> Option<f32> {
    with(|f| {
        let plain = Style { line: None, ..s.clone() };
        let natural = f.line(&plain)?[3] * s.size;
        (natural > 0.0).then(|| (height + natural - Rows::new(f, &plain, scale).height / scale) / natural)
    })
}

/// A font the app brings besides the ones of its design.
pub fn add_font(file: &'static [u8]) {
    with(|f| f.fonts.add(file));
}

fn fits(bottom: f32, height: f32) -> bool {
    bottom <= height + LITTLE
}

impl Text {
    pub fn new(text: SharedText, style: Style, wrap: Wrap, scale: f32) -> Self {
        let (rows, paragraphs) = with(|f| {
            let rows = Rows::new(f, &style, scale);
            let Some(look) = f.look(&style, scale) else { return (rows, Vec::new()) };
            let shape = |range| Paragraph::new(&mut f.fonts, &text, range, &look, wrap);
            (rows, paragraphs(&text).map(shape).collect())
        });
        Self { text, style, wrap, scale, rows, paragraphs, lines: None, natural: None, widths: None, placed: None }
    }

    pub fn is(&self, text: &SharedText, style: &Style, wrap: Wrap, scale: f32) -> bool {
        self.wrap == wrap && self.scale == scale && self.text == *text && self.style == *style
    }

    /// Its size when it can be this wide, or as wide as it wants.
    pub fn size(&mut self, width: Option<f32>) -> [f32; 2] {
        if let (None, Some(s)) = (width, self.natural) {
            return s;
        }
        let scale = self.scale;
        let size = self.cut(width, Side::Start, false).size.map(|v| v / scale);
        if width.is_none() {
            self.natural = Some(size);
        }
        size
    }

    /// The width of its longest word, and the one it has in a single line.
    pub fn widths(&mut self) -> [f32; 2] {
        if let Some(w) = self.widths {
            return w;
        }
        let [min, max] = self.paragraphs.iter().fold([0.0f32; 2], |[min, max], p| {
            let w = p.widths(&self.text[p.range.clone()]);
            [min.max(w[0]), max.max(w[1])]
        });
        *self.widths.insert([min / self.scale, max / self.scale])
    }

    fn cut(&mut self, width: Option<f32>, side: Side, elide: bool) -> &Lines {
        let width = width.map(|w| w * self.scale);
        let same = |l: &Lines| l.width == width && l.side == side && l.dots.is_some() == (elide && width.is_some());
        if !self.lines.as_ref().is_some_and(same) {
            let dots = (elide && width.is_some()).then(|| self.dots()).flatten();
            let mut lines = 0;
            let mut widest = 0.0f32;
            for p in &mut self.paragraphs {
                p.cut(width, self.wrap != Wrap::No);
                p.align(width.unwrap_or(0.0), side);
                p.first = lines;
                lines += p.lines.len();
                widest = p.lines.iter().map(|l| l.width).fold(widest, f32::max);
            }
            self.lines = Some(Lines { width, side, dots, size: [widest, self.rows.top(lines)] });
        }
        self.lines.as_ref().unwrap()
    }

    fn dots(&self) -> Option<Dots> {
        with(|f| {
            let look = f.look(&self.style, self.scale)?;
            let mut p = Paragraph::new(&mut f.fonts, "…", 0..3, &look, Wrap::No);
            p.cut(None, false);
            let s = p.shown(p.lines.first()?).next()?;
            Some(Dots { id: s.glyphs.first()?.id, advance: s.width, font: s.face })
        })
    }

    /// How far down the first line starts.
    fn top(&self, s: &Space) -> f32 {
        let height = self.lines.as_ref().map_or(0.0, |l| l.size[1]);
        match s.down {
            Side::Start => 0.0,
            Side::Center => (s.height * self.scale - height) / 2.0,
            Side::End => s.height * self.scale - height,
        }
    }

    /// Where everything goes.
    pub fn place(&mut self, space: &Space, marks: &Marks) -> Rc<Placed> {
        if let Some((s, m, p)) = &self.placed {
            if s == space && m == marks {
                return p.clone();
            }
        }
        self.cut(Some(space.width), space.across, space.elide);
        let p = Rc::new(with(|f| self.lay(f, space, marks)));
        self.placed = Some((*space, marks.clone(), p.clone()));
        p
    }

    /// All the lines: which paragraph, which one of it, and their top.
    fn lines(&self) -> impl DoubleEndedIterator<Item = (usize, usize, f32)> + Clone {
        let all = self.paragraphs.iter().enumerate();
        all.flat_map(move |(i, p)| (0..p.lines.len()).map(move |k| (i, k, self.rows.top(p.first + k))))
    }

    fn lay(&self, letters: &mut Letters, space: &Space, marks: &Marks) -> Placed {
        let (width, height) = (space.width * self.scale, space.height * self.scale);
        let mut out = Placed { clipped: !space.elide || !fits(self.rows.height, height), ..Default::default() };
        let top = self.top(space);
        let dots = self.lines.as_ref().and_then(|l| l.dots.as_ref());
        // With dots, only the lines that fit are painted.
        let inside = |y: f32| dots.is_none() || fits(y + self.rows.height, height) && y >= -LITTLE;
        let last = dots.and_then(|_| {
            let end = self.lines().next_back()?;
            let last = self.lines().rfind(|l| inside(top + l.2)).or(self.lines().next())?;
            Some((last, last != end))
        });

        let mut spans = Vec::new();
        if !marks.selected.is_empty() {
            self.select(&marks.selected, top, &mut spans);
            out.selected.extend(spans.iter().map(|s| s.area));
        }
        for line in self.lines() {
            let (i, k, y) = line;
            let is_last = last.is_some_and(|l| l.0 == line);
            if !is_last && !inside(top + y) {
                continue;
            }
            let p = &self.paragraphs[i];
            let l = &p.lines[k];
            let y = top + y + self.rows.base;
            let more = is_last && last.is_some_and(|l| l.1);
            let cut = dots.and_then(|d| End::new(d, p, l, more, width));
            let spans: Vec<_> = spans.iter().filter(|s| s.line == (i, k)).map(|s| s.across()).collect();
            let mut pieces = p.shown(l).peekable();
            while let Some(first) = pieces.next() {
                let from = out.letters.len() as u32;
                let mut end = first.x;
                let mut put = |s: Shown| {
                    end = s.x + s.width;
                    if cut.as_ref().is_none_or(|c| c.keeps(&s)) {
                        let all = s
                            .glyphs
                            .iter()
                            .filter_map(|g| Some(At { id: NonZeroU16::new(g.id)?, x: s.x + g.x, y: y + g.y }));
                        out.letters.extend(all);
                    }
                };
                let (font, x) = (first.face, first.x);
                put(first);
                while let Some(next) = pieces.next_if(|s| s.face == font) {
                    put(next);
                }
                let to = out.letters.len() as u32;
                if to > from {
                    let face = letters.face(font, self.style.size * self.scale, 0.0);
                    parts(&(x..end), &spans, |selected, part| {
                        out.runs.push(Run { face, letters: from..to, selected, part });
                    });
                }
            }
            if let (Some(d), Some(c)) = (dots, &cut) {
                if let Some(id) = NonZeroU16::new(d.id) {
                    let face = letters.face(d.font, self.style.size * self.scale, 0.0);
                    let from = out.letters.len() as u32;
                    out.letters.push(At { id, x: c.x, y });
                    out.runs.push(Run { face, letters: from..from + 1, selected: false, part: None });
                }
            }
        }
        out.caret = marks.caret.map(|(at, above, width)| self.caret_at(at, above, width * self.scale, top));
        out
    }

    fn select(&self, range: &Range<usize>, top: f32, out: &mut Vec<Span>) {
        let (from, to) = (self.rows.from, self.rows.to);
        for (i, p) in self.paragraphs.iter().enumerate() {
            let own = range.start.max(p.range.start)..range.end.min(p.range.end);
            if own.is_empty() {
                continue;
            }
            let own = own.start - p.range.start..own.end - p.range.start;
            p.areas(&self.text[p.range.clone()], &own, |k, x0, x1| {
                let (x0, x1) = (x0.round(), x1.round());
                if x1 > x0 {
                    let y = top + self.rows.top(p.first + k) + from;
                    out.push(Span { line: (i, k), area: [x0, y, x1 - x0, to - from] });
                }
            });
        }
    }

    fn caret_at(&self, at: usize, above: bool, width: f32, top: f32) -> [f32; 4] {
        let Some(p) = self.paragraphs.iter().take_while(|p| p.range.start <= at).last() else {
            return [0.0, 0.0, 1.0, 1.0];
        };
        let (k, x) = p.caret(&self.text[p.range.clone()], at - p.range.start, above);
        let (from, to) = (self.rows.from, self.rows.to);
        [x, top + self.rows.top(p.first + k) + from, width, to - from]
    }

    /// Where the caret goes at a byte, and if it belongs to the line above.
    pub fn caret(&mut self, space: &Space, at: usize, above: bool, width: f32) -> [f32; 4] {
        if space.width <= 0.0 || space.height <= 0.0 {
            return [0.0, 0.0, 1.0, self.style.size];
        }
        self.cut(Some(space.width), space.across, space.elide);
        let top = self.top(space);
        self.caret_at(at, above, width * self.scale, top).map(|v| v / self.scale)
    }

    /// The byte at a place, and if it belongs to the line above.
    pub fn byte_at(&mut self, space: &Space, x: f32, y: f32) -> (usize, bool) {
        let (x, y) = (x * self.scale, y * self.scale);
        if space.width <= 0.0 || space.height <= 0.0 || y < 0.0 {
            return (0, false);
        }
        self.cut(Some(space.width), space.across, space.elide);
        let y = y - self.top(space);
        let found = self.lines().find(|l| y < l.2 + self.rows.height).or(self.lines().next_back());
        let Some((i, k, _)) = found else { return (0, true) };
        let p = &self.paragraphs[i];
        let (at, above) = p.byte_at(&self.text[p.range.clone()], k, x);
        (p.range.start + at, above)
    }
}

/// A piece of a line that is selected.
struct Span {
    line: (usize, usize),
    area: [f32; 4],
}

impl Span {
    fn across(&self) -> Range<f32> {
        self.area[0]..self.area[0] + self.area[2]
    }
}

/// The pieces of some letters that are selected and the ones that are not.
fn parts(run: &Range<f32>, spans: &[Range<f32>], mut f: impl FnMut(bool, Option<[f32; 2]>)) {
    if run.end <= run.start || !spans.iter().any(|s| s.start < run.end && s.end > run.start) {
        return f(false, None);
    }
    if spans.iter().any(|s| s.start <= run.start && s.end >= run.end) {
        return f(true, None);
    }
    let mut piece = |selected, from: f32, to: f32| {
        if to > from {
            f(selected, Some([from, to]));
        }
    };
    let mut x = run.start;
    for s in spans.iter().filter(|s| s.end > run.start && s.start < run.end) {
        let (from, to) = (s.start.max(run.start), s.end.min(run.end));
        piece(false, x, from);
        piece(true, from, to);
        x = to;
    }
    piece(false, x, run.end);
}

/// The end of a line that does not fit, with its dots.
struct End {
    /// The letters that are left are between these two places.
    kept: Range<f32>,
    /// Where the dots go.
    x: f32,
}

impl End {
    /// `more`: there are lines after it that are not seen. `None` if it can
    /// stay as it is.
    fn new(d: &Dots, p: &Paragraph, l: &Line, more: bool, width: f32) -> Option<Self> {
        // Spaces at the end do not need a place.
        let over = if p.is_rtl() { l.x + l.hanging < -LITTLE } else { l.x + l.width - l.hanging > width + LITTLE };
        if !(over || more) {
            return None;
        }
        if p.is_rtl() {
            let x = p.shown(l).find(|s| s.x >= d.advance).map_or(width, |s| s.x);
            return Some(Self { kept: x..f32::MAX, x: x - d.advance });
        }
        let ends = p.shown(l).map(|s| s.x + s.width).filter(|x| *x <= width - d.advance);
        let x = ends.last().unwrap_or(l.x.max(0.0));
        Some(Self { kept: f32::MIN..x, x })
    }

    fn keeps(&self, s: &Shown) -> bool {
        // Its middle, so that the last digit does not matter.
        self.kept.contains(&(s.x + s.width / 2.0))
    }
}

/// Less than this out of its place is not seen, in pixels.
const LITTLE: f32 = 0.5;

/// The colours a text is painted with.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Inks {
    pub text: Color,
    pub selected: Color,
    pub behind_selected: Color,
}

impl Placed {
    /// `at`: where the element is, in pixels. `clip`: out of it nothing is
    /// painted. `alpha`: of what is around, for the letters.
    pub fn draw(
        &self,
        canvas: &mut dyn Sheet,
        at: [f32; 2],
        clip: Rect,
        rounds: &[Shape],
        inks: &Inks,
        alpha: f32,
        part: impl Fn([f32; 2]) -> [i32; 2],
    ) {
        let area = |[x, y, w, h]: [f32; 4]| draw::Area::new(x + at[0], y + at[1], w, h).round();
        let mut fill = |area: Rect, c: Color| {
            if let Some(r) = area.and(&clip) {
                let c = draw::premultiply(c);
                if c >> 24 != 0 {
                    canvas.fill(r, rounds, &Paint::Solid(c));
                }
            }
        };
        for s in &self.selected {
            fill(area(*s), inks.behind_selected);
        }
        with(|f| {
            for run in &self.runs {
                let c = if run.selected { inks.selected } else { inks.text };
                let faded = faded(c, alpha);
                let paint = Paint::Solid(draw::premultiply(faded));
                let mut clip = clip;
                if let Some([x0, x1]) = run.part.map(&part) {
                    (clip.x0, clip.x1) = (clip.x0.max(x0), clip.x1.min(x1));
                }
                for l in &self.letters[run.letters.start as usize..run.letters.end as usize] {
                    f.put(canvas, run.face, l.id, [at[0] + l.x, at[1] + l.y], c, faded, &paint, clip, rounds);
                }
            }
        });
        if let Some(c) = self.caret {
            fill_caret(canvas, area(c), clip, rounds, inks.text);
        }
    }
}

fn faded(c: Color, alpha: f32) -> Color {
    if alpha < 1.0 { draw::with_opacity(c, (alpha.max(0.0) * 255.0 + 0.5) as u32) } else { c }
}

fn fill_caret(canvas: &mut dyn Sheet, area: Rect, clip: Rect, rounds: &[Shape], c: Color) {
    if let Some(r) = area.and(&clip) {
        canvas.fill(r, rounds, &Paint::Solid(draw::premultiply(c)));
    }
}

// ------------------------------------------- for who lays its own lines

/// A letter of a text in a single line, that was not placed anywhere yet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Letter {
    /// The byte of the text it comes from.
    pub at: usize,
    /// Its font, and which one it is there.
    pub font: u32,
    pub id: u16,
    /// From the start of the line and from where the letters stand, in units.
    pub x: f32,
    pub y: f32,
    /// What it takes, if it is the first of the ones a person sees as one.
    pub width: f32,
}

/// The letters of a text as they are seen, from left to right, and how wide all
/// of it is. It is not cut: what ends a line is for who asks.
pub fn letters(text: &str, s: &Style) -> (Vec<Letter>, f32) {
    let shaped = with(|f| {
        let look = f.look(s, 1.0)?;
        let mut p = Paragraph::new(&mut f.fonts, text, 0..text.len(), &look, Wrap::No);
        p.cut(None, false);
        Some(p)
    });
    let Some((p, l)) = shaped.as_ref().and_then(|p| Some((p, p.lines.first()?))) else { return (Vec::new(), 0.0) };
    let mut all = Vec::with_capacity(text.len());
    for (at, s) in p.starts(l).zip(p.shown(l)) {
        let one = |(i, g): (usize, &lines::Glyph)| Letter {
            at,
            font: s.face,
            id: g.id,
            x: s.x + g.x,
            y: g.y,
            width: if i == 0 { s.width } else { 0.0 },
        };
        all.extend(s.glyphs.iter().enumerate().map(one));
    }
    (all, l.width)
}

/// The shape of a letter in a text of size 1, from where it stands and with `y`
/// going down: for who has to turn it, or to know what it covers.
pub fn outline(font: u32, id: u16) -> Vec<Step> {
    with(|f| {
        let face = &f.fonts.faces[font as usize];
        let by = 1.0 / face.font.units as f32;
        let steps = face.font.outline(id, &face.place).unwrap_or_default();
        steps.into_iter().map(|s| s.map(|[x, y]| [x * by, -y * by])).collect()
    })
}

/// Letters where someone put them, in units: they can be painted at any scale.
#[derive(Clone, Default, Debug)]
pub struct Written {
    runs: Vec<Same>,
    letters: Vec<Letter>,
}

/// Letters painted the same.
#[derive(Clone, PartialEq, Debug)]
struct Same {
    font: u32,
    size: f32,
    lean: f32,
    color: Color,
    count: usize,
}

impl PartialEq for Written {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self, o) || self.runs == o.runs && self.letters == o.letters
    }
}

impl Written {
    /// `lean`: in degrees, for a font that has no slanted letters.
    pub fn push(&mut self, l: Letter, size: f32, lean: f32, color: Color) {
        self.letters.push(l);
        match self.runs.last_mut() {
            Some(r) if (r.font, r.size, r.lean, r.color) == (l.font, size, lean, color) => r.count += 1,
            _ => self.runs.push(Same { font: l.font, size, lean, color, count: 1 }),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// `at`: where it starts, in pixels.
    pub(crate) fn draw(
        &self,
        canvas: &mut dyn Sheet,
        at: [f32; 2],
        scale: f32,
        clip: Rect,
        rounds: &[Shape],
        alpha: f32,
        moving: bool,
    ) {
        with(|f| {
            // While something grows, its letters do not have a size of their
            // own at every step, nor all the places in a pixel.
            let (sizes, places) = if moving { (4.0, PLACES / 2) } else { (16.0, PLACES) };
            let mut from = 0;
            for run in &self.runs {
                let letters = &self.letters[from..from + run.count];
                from += run.count;
                let size = (run.size * scale * sizes).round() / sizes;
                if size <= 0.0 || run.color.alpha() == 0 {
                    continue;
                }
                let face = f.face(run.font, size, run.lean);
                let faded = faded(run.color, alpha);
                let paint = Paint::Solid(draw::premultiply(faded));
                let (above, below) = (clip.y0 as f32 - size * 2.0, clip.y1 as f32 + size * 2.0);
                let (left, right) = (clip.x0 as f32 - size * 3.0, clip.x1 as f32 + size * 3.0);
                for l in letters {
                    let (x, y) = (at[0] + l.x * scale, at[1] + l.y * scale);
                    let x = if moving { (x * places as f32).round() / places as f32 } else { x };
                    if !(above..below).contains(&y) || !(left..right).contains(&x) {
                        continue;
                    }
                    if let Some(id) = NonZeroU16::new(l.id) {
                        f.put(canvas, face, id, [x, y], run.color, faded, &paint, clip, rounds);
                    }
                }
            }
        });
    }
}
