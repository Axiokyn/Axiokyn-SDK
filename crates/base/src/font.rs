//! Fonts in OpenType files: which glyph is each letter, how wide it is, and how
//! it is drawn.

mod cff;
mod color;
mod glyf;
mod glyph;
mod shape;
mod var;

pub use glyph::{Drawn, Look, Pixels, Shape};
pub use shape::{Glyph, Run, Shaper, without};
pub use var::Axis;

/// Inter, the letters of the apps, from 400 to 700: for one that draws by
/// itself (the kit brings it with the others). It weighs only where it is used.
pub const INTER: &[u8] = include_bytes!("../../kit/fonts/inter/inter.ttf");

/// Numbers at a place of a file, which may not be there.
#[derive(Clone, Copy, Debug, Default)]
pub struct Data<'a>(pub &'a [u8]);

impl<'a> Data<'a> {
    #[inline]
    pub fn u8(self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }
    #[inline]
    pub fn u16(self, at: usize) -> Option<u16> {
        Some(u16::from_be_bytes(*self.0.get(at..)?.first_chunk()?))
    }
    #[inline]
    pub fn i16(self, at: usize) -> Option<i16> {
        self.u16(at).map(|v| v as i16)
    }
    #[inline]
    pub fn u24(self, at: usize) -> Option<u32> {
        let [a, b, c] = *self.0.get(at..)?.first_chunk()?;
        Some(u32::from_be_bytes([0, a, b, c]))
    }
    #[inline]
    pub fn u32(self, at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(*self.0.get(at..)?.first_chunk()?))
    }
    #[inline]
    pub fn from(self, at: usize) -> Option<Self> {
        self.0.get(at..).map(Self)
    }
    /// What is at the place that a number of two bytes says, if it is not 0.
    #[inline]
    pub fn at16(self, at: usize) -> Option<Self> {
        self.u16(at).filter(|v| *v > 0).and_then(|v| self.from(v as usize))
    }
    #[inline]
    pub fn at32(self, at: usize) -> Option<Self> {
        self.u32(at).filter(|v| *v > 0).and_then(|v| self.from(v as usize))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Font<'a> {
    data: Data<'a>,
    /// Where its list of tables is.
    list: usize,
    letters: Letters<'a>,
    widths: Data<'a>,
    /// How many of them there are: the rest are like the last one.
    many: u16,
    pub glyphs: u16,
    /// The size its measures are in.
    pub units: u16,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Measures {
    pub ascent: f32,
    /// Negative: it goes down.
    pub descent: f32,
    /// Between two lines.
    pub leading: f32,
    /// How tall a capital and an x are; 0 if it is not known.
    pub capital: f32,
    pub small: f32,
}

/// The part of its table that says which glyph is each letter.
#[derive(Clone, Copy, Debug)]
struct Letters<'a> {
    data: Data<'a>,
    /// Letters have 0xf000 more.
    symbols: bool,
}

/// A name of a font: its family; the one with every weight.
pub const FAMILY: u16 = 1;
pub const WHOLE_FAMILY: u16 = 16;

impl<'a> Font<'a> {
    /// How many there are in a file.
    pub fn many(file: &[u8]) -> u32 {
        let data = Data(file);
        if file.starts_with(b"ttcf") { data.u32(8).unwrap_or(0).min(file.len() as u32 / 4) } else { 1 }
    }

    /// `index`: which one, in a file with many.
    pub fn read(file: &'a [u8], index: u32) -> Option<Self> {
        let data = Data(file);
        let list = match data.0.get(..4)? {
            b"ttcf" if index < data.u32(8)? => data.u32(12 + index as usize * 4)? as usize,
            b"ttcf" => return None,
            _ if index == 0 => 0,
            _ => return None,
        };
        if !matches!(data.u32(list)?, 0x0001_0000 | 0x4f54_544f | 0x7472_7565) {
            return None;
        }
        let table = |tag| find(data, list, tag);
        let units = table(b"head")?.u16(18).filter(|u| (16..=16384).contains(u))?;
        let glyphs = table(b"maxp")?.u16(4)?;
        let many = table(b"hhea")?.u16(34).filter(|n| *n > 0)?;
        let letters = letters(table(b"cmap")?)?;
        Some(Self { data, list, letters, widths: table(b"hmtx")?, many, glyphs, units })
    }

    /// If it is the same one, in the same place of memory.
    pub fn is(&self, other: &Self) -> bool {
        std::ptr::eq(self.data.0, other.data.0) && self.list == other.list
    }

    pub fn table(&self, tag: &[u8; 4]) -> Option<Data<'a>> {
        find(self.data, self.list, tag)
    }

    /// The glyph of a letter, if it has one.
    pub fn glyph(&self, letter: char) -> Option<u16> {
        let c = letter as u32;
        let more = if self.letters.symbols && c < 0x100 { 0xf000 } else { 0 };
        self.letters.data.glyph(c + more).filter(|g| *g > 0 && *g < self.glyphs)
    }

    /// The glyph of a letter when another one after it says which of its shapes
    /// is wanted. Few fonts have them.
    pub fn variant(&self, letter: char, selector: char) -> Option<u16> {
        let table = self.table(b"cmap")?;
        let places = (0..table.u16(2)? as usize).filter(|i| table.u16(4 + i * 8) == Some(0));
        let all = places.filter_map(|i| table.at32(8 + i * 8)).find(|t| t.u16(0) == Some(14))?;
        let (n, letter) = (all.u32(6)? as usize, letter as u32);
        let i = first(n, |i| all.u24(10 + i * 11).is_none_or(|s| s >= selector as u32))?;
        let at = 10 + i * 11;
        if all.u24(at)? != selector as u32 {
            return None;
        }
        // The ones that are like the letter alone, in ranges; and the others.
        if let Some(t) = all.at32(at + 3) {
            let end = |i: usize| Some(t.u24(4 + i * 4)? + t.u8(7 + i * 4)? as u32);
            let i = first(t.u32(0)? as usize, |i| end(i).is_none_or(|e| e >= letter));
            if i.and_then(|i| t.u24(4 + i * 4)).is_some_and(|start| start <= letter) {
                return char::from_u32(letter).and_then(|c| self.glyph(c));
            }
        }
        let t = all.at32(at + 7)?;
        let i = first(t.u32(0)? as usize, |i| t.u24(4 + i * 5).is_none_or(|c| c >= letter))?;
        t.u16(7 + i * 5).filter(|g| t.u24(4 + i * 5) == Some(letter) && *g < self.glyphs)
    }

    /// How wide a glyph is, in `units`.
    pub fn width(&self, glyph: u16) -> u16 {
        self.widths.u16(glyph.min(self.many - 1) as usize * 4).unwrap_or(0)
    }

    /// The measures of its lines and letters, in `units`, at a place of a font
    /// with many weights.
    pub fn measures(&self, place: &[i16]) -> Measures {
        let get = |tag, at| self.table(tag).and_then(|t| t.i16(at)).unwrap_or(0) as f32;
        let (own, typographic) = (|at| get(b"hhea", at), |at| get(b"OS/2", at));
        let lines = |of: &dyn Fn(usize) -> f32, at: usize| [of(at), of(at + 2), of(at + 4)];
        // What FreeType does: the font says which ones are good, and if they are
        // not there, the others.
        let chosen = self.table(b"OS/2").and_then(|t| t.u16(62)).is_some_and(|flags| flags & 0x80 != 0);
        let mut m = lines(&own, 4);
        if chosen || m[0] == 0.0 && m[1] == 0.0 {
            m = lines(&typographic, 68);
        }
        if !chosen && m[0] == 0.0 && m[1] == 0.0 {
            let get = |at| self.table(b"OS/2").and_then(|t| t.u16(at)).unwrap_or(0) as f32;
            m = [get(74), -get(76), m[2]];
        }
        let new = self.table(b"OS/2").and_then(|t| t.u16(0)).is_some_and(|v| v >= 2);
        let letter = |at| if new { typographic(at) } else { 0.0 };
        let by = |tag| self.measure_change(tag, place);
        Measures {
            ascent: m[0] + by(b"hasc"),
            descent: m[1] + by(b"hdsc"),
            leading: m[2] + by(b"hlgp"),
            capital: letter(88) + by(b"cpht"),
            small: letter(86) + by(b"xhgt"),
        }
    }

    /// Where what is seen of a glyph starts.
    fn side(&self, glyph: u16) -> i16 {
        let many = self.many as usize;
        let at = match glyph as usize {
            g if g < many => g * 4 + 2,
            g => many * 4 + (g - many) * 2,
        };
        self.widths.i16(at).unwrap_or(0)
    }

    /// Its name of a kind: in English, if it has it.
    pub fn name(&self, kind: u16) -> Option<String> {
        let mut all = self.names_in(kind);
        let english = all.iter().position(|n| n.0).unwrap_or(0);
        (english < all.len()).then(|| all.swap_remove(english).1)
    }

    /// Its names of a kind, in all the languages it has them.
    pub fn names(&self, kind: u16) -> Vec<String> {
        self.names_in(kind).into_iter().map(|n| n.1).collect()
    }

    /// The same, and if each one is in English.
    fn names_in(&self, kind: u16) -> Vec<(bool, String)> {
        let Some(t) = self.table(b"name") else { return Vec::new() };
        let one = |i: usize| {
            let at = 6 + i * 12;
            let (platform, long) = (t.u16(at)?, t.u16(at + 8)? as usize);
            let from = t.u16(4)? as usize + t.u16(at + 10)? as usize;
            let text = t.0.get(from..from + long)?;
            if t.u16(at + 6)? != kind {
                return None;
            }
            let text = match platform {
                0 | 3 => {
                    let units = text.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]]));
                    char::decode_utf16(units).collect::<Result<_, _>>().ok()?
                }
                // An old one, of which only the letters everyone has are sure.
                1 if text.is_ascii() => String::from_utf8(text.to_vec()).ok()?,
                _ => return None,
            };
            let language = t.u16(at + 4)?;
            Some((if platform == 3 { language & 0x3ff == 9 } else { language == 0 }, text))
        };
        (0..t.u16(2).unwrap_or(0) as usize).filter_map(one).collect()
    }
}

fn find<'a>(data: Data<'a>, list: usize, tag: &[u8; 4]) -> Option<Data<'a>> {
    let n = data.u16(list + 4)? as usize;
    let at = (0..n).map(|i| list + 12 + i * 16).find(|&at| data.0.get(at..at + 4) == Some(tag))?;
    let (from, long) = (data.u32(at + 8)? as usize, data.u32(at + 12)? as usize);
    data.0.get(from..from.checked_add(long)?.min(data.0.len())).map(Data)
}

/// The best part of a "cmap": with every letter, or with the ones of two bytes.
fn letters(t: Data) -> Option<Letters> {
    let all = (0..t.u16(2)? as usize).filter_map(|i| {
        let at = 4 + i * 8;
        let data = t.at32(at + 4)?;
        let format = data.u16(0)?;
        let rank = match (t.u16(at)?, t.u16(at + 2)?) {
            _ if !matches!(format, 0 | 4 | 6 | 10 | 12 | 13) => return None,
            (3, 10) => 6,
            (0, 4 | 6) => 5,
            (3, 1) => 4,
            (0, 0..=3) => 3,
            (3, 0) => 2,
            // One of the first computers, right for the letters everyone has.
            (1, 0) => 1,
            _ => return None,
        };
        Some((rank, Letters { data, symbols: rank == 2 }))
    });
    all.max_by_key(|l| l.0).map(|l| l.1)
}

impl Data<'_> {
    fn glyph(self, c: u32) -> Option<u16> {
        match self.u16(0)? {
            0 => self.u8(6 + usize::try_from(c).ok().filter(|c| *c < 256)?).map(u16::from),
            4 => {
                let c = u16::try_from(c).ok()?;
                let n = self.u16(6)? as usize / 2;
                let (ends, starts) = (14, 16 + n * 2);
                let i = first(n, |i| self.u16(ends + i * 2).is_none_or(|end| end >= c))?;
                let start = self.u16(starts + i * 2)?;
                let (by, away) = (starts + n * 2 + i * 2, starts + n * 4 + i * 2);
                if c < start {
                    return None;
                }
                let by = self.u16(by)?;
                match self.u16(away)? {
                    0 | 0xffff => Some(c.wrapping_add(by)),
                    // Counted from where it is written.
                    a => match self.u16(away + a as usize + (c - start) as usize * 2)? {
                        0 => None,
                        g => Some(g.wrapping_add(by)),
                    },
                }
            }
            6 => {
                let i = c.checked_sub(self.u16(6)? as u32)?;
                if i < self.u16(8)? as u32 { self.u16(10 + i as usize * 2) } else { None }
            }
            10 => {
                let i = c.checked_sub(self.u32(12)?)?;
                if i < self.u32(16)? { self.u16(20 + i as usize * 2) } else { None }
            }
            kind @ (12 | 13) => {
                let n = self.u32(12)? as usize;
                let at = 16 + 12 * first(n, |i| self.u32(16 + i * 12 + 4).is_none_or(|end| end >= c))?;
                let start = self.u32(at)?;
                let i = if kind == 12 { c.checked_sub(start)? } else { c.checked_sub(start)?.min(0) };
                u16::try_from(self.u32(at + 8)?.checked_add(i)?).ok()
            }
            _ => None,
        }
    }
}

/// The first of `n` things in order for which it is so.
#[inline]
pub fn first(n: usize, so: impl Fn(usize) -> bool) -> Option<usize> {
    let (mut from, mut to) = (0, n);
    while from < to {
        let middle = (from + to) / 2;
        if so(middle) { to = middle } else { from = middle + 1 }
    }
    (from < n).then_some(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font with nothing but what is asked of it here.
    fn small(cmap: &[u8]) -> Vec<u8> {
        let mut head = vec![0; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        let mut hhea = vec![0; 36];
        hhea[35] = 2;
        let maxp = [0, 1, 0, 0, 0, 9];
        let hmtx = [0, 5, 0, 0, 0, 7, 0, 0, 0, 0];
        let name = [0, 0, 0, 1, 0, 18, 0, 3, 0, 1, 4, 9, 0, 1, 0, 4, 0, 0, 0, b'A', 0, 0xe9];
        let tables: [(&[u8; 4], &[u8]); 6] =
            [(b"cmap", cmap), (b"head", &head), (b"hhea", &hhea), (b"hmtx", &hmtx), (b"maxp", &maxp), (b"name", &name)];
        let mut out = vec![0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0];
        let mut from = 12 + 16 * 6;
        for (tag, t) in tables {
            out.extend(tag);
            out.extend([0; 4]);
            out.extend((from as u32).to_be_bytes());
            out.extend((t.len() as u32).to_be_bytes());
            from += t.len();
        }
        tables.iter().for_each(|t| out.extend(t.1));
        out
    }

    #[test]
    fn letters_and_widths() {
        // From "a" to "c", three glyphs after the letter less 95; and nothing.
        let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
        for v in [4, 32, 0, 4, 0, 0, 0, b'c' as u16, 0xffff, 0, b'a' as u16, 0xffff, 0u16.wrapping_sub(95), 1, 0, 0] {
            cmap.extend((v as u16).to_be_bytes());
        }
        let file = small(&cmap);
        let f = Font::read(&file, 0).unwrap();
        assert_eq!((f.units, f.glyphs), (1000, 9));
        assert_eq!(['a', 'b', 'c', 'd', '`', '€'].map(|c| f.glyph(c)), [Some(2), Some(3), Some(4), None, None, None]);
        assert_eq!([0, 1, 2, 8].map(|g| f.width(g)), [5, 7, 7, 7]);
        assert_eq!(f.names(FAMILY), ["Aé"]);
        assert!(f.names(WHOLE_FAMILY).is_empty() && Font::read(&file, 1).is_none());
        // Cut anywhere, it says that it is wrong or that it has nothing.
        for n in 0..file.len() {
            if let Some(f) = Font::read(&file[..n], 0) {
                (f.glyph('a'), f.width(3), f.names(1));
            }
        }
    }

    static INTER: &[u8] = include_bytes!("../../kit/fonts/inter/inter.ttf");

    #[test]
    fn a_real_font() {
        let f = Font::read(INTER, 0).unwrap();
        assert_eq!((Font::many(INTER), f.units), (1, 2048));
        assert!(f.is_of("inter") && !f.is_of("Inte") && !f.is_unusual() && !f.has_colours());
        assert_eq!((f.weights(), f.axes().len()), ([400, 700], 1));
        let m = f.measures(&[]);
        assert!(m.ascent > m.capital && m.capital > m.small && m.small > 0.0 && m.descent < 0.0);
        assert_eq!(f.glyph('a'), Some(385));
        assert_eq!(f.width(385), 1150);
    }

    /// The dot of an "i" is a square that is known, so its pixels are too.
    #[test]
    fn letters_are_drawn() {
        let f = Font::read(INTER, 0).unwrap();
        let look = Look { size: 40.0, away: 0.0, lean: 0.0, place: &[], colour: [0; 3] };
        let draw = |c, look: &Look| f.draw(f.glyph(c).unwrap(), look);
        assert!(draw(' ', &look).is_none());
        let ink = |d: &Drawn| match &d.pixels {
            Pixels::Mask(m) => m.iter().map(|v| *v as f32 / 255.0).sum::<f32>(),
            Pixels::Colours(_) => unreachable!(),
        };
        let l = draw('l', &look).unwrap();
        // As tall as the letter is, and nothing under the line.
        assert_eq!(l.at[1] + l.height as i32, 0);
        assert!((25..=32).contains(&l.height) && l.width <= 6, "{} {}", l.width, l.height);
        // Moved a part of a pixel it has the same ink, and with it twice as big
        // it has four times as much.
        let (away, big) = (Look { away: 0.5, ..look }, Look { size: 80.0, ..look });
        for c in ['l', 'o', '&', 'é'] {
            let all = ink(&draw(c, &look).unwrap());
            assert!((ink(&draw(c, &away).unwrap()) / all - 1.0).abs() < 0.01, "{c}");
            assert!((ink(&draw(c, &big).unwrap()) / all - 4.0).abs() < 0.04, "{c}");
        }
    }

    #[test]
    fn wrong_fonts_do_no_harm() {
        let look = Look { size: 20.0, away: 0.0, lean: 0.0, place: &[], colour: [0; 3] };
        for n in (0..INTER.len()).step_by(9973) {
            if let Some(f) = Font::read(&INTER[..n], 0) {
                for g in [0, 1, 385, 459, f.glyphs, u16::MAX] {
                    (f.draw(g, &look), f.width_at(g, &[]), f.measures(&[]), f.names(FAMILY));
                }
            }
        }
    }
}
