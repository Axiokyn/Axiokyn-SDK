//! What Unicode says of letters: where one ends, where words and lines can be
//! cut, which way they are read, and which alphabet they are of.
//!
//! The rules have the names they have in its annexes 9 (`bidi`), 14 (`lines`)
//! and 29 (`graphemes` and `words`). `tools/unicode.py --test` runs the tests
//! it publishes.

mod bidi;
mod breaks;
mod compose;
#[rustfmt::skip]
#[allow(dead_code)]
mod tables;

pub use bidi::{first_level, levels};
pub use breaks::{
    graphemes, is_grapheme_start, line_breaks, next_grapheme, previous_grapheme, segments, sentences, words,
};
pub use compose::{compose, decompose, nfc};
pub use tables::{bidi as direction, general, line};

/// What is known of a letter, in bits: see `tools/unicode.py`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Kind(u64);

/// Where a letter is in the blocks of a table that `packed` of
/// `tools/unicode.py` makes.
#[inline]
pub(crate) fn spot(c: char, tops: &[u8], starts: &[u16]) -> usize {
    const BLOCK: usize = 8;
    const GROUP: usize = 64;
    let (block, at) = (c as usize / BLOCK, c as usize % BLOCK);
    starts[tops[block / GROUP] as usize * GROUP + block % GROUP] as usize * BLOCK + at
}

#[inline]
pub fn kind(c: char) -> Kind {
    Kind(tables::KINDS[tables::BLOCKS[spot(c, &tables::TOPS, &tables::STARTS)] as usize])
}

impl Kind {
    fn grapheme(self) -> u8 {
        (self.0 & 15) as u8
    }
    fn word(self) -> u8 {
        (self.0 >> 4 & 31) as u8
    }
    pub fn line(self) -> u8 {
        (self.0 >> 9 & 63) as u8
    }
    /// The class it has for the direction of the text.
    pub fn bidi(self) -> u8 {
        (self.0 >> 15 & 31) as u8
    }
    fn conjunct(self) -> u8 {
        (self.0 >> 20 & 3) as u8
    }
    pub fn script(self) -> Script {
        Script((self.0 >> 22) as u8)
    }
    /// Where it goes among the marks of its letter; 0 if it is not one that
    /// changes places with others.
    pub fn combining(self) -> u8 {
        (self.0 >> 30) as u8
    }
    /// If it is a letter, a mark, a number…: see `general`.
    pub fn general(self) -> u8 {
        (self.0 >> 47 & 31) as u8
    }
    fn flag(self, i: u32) -> bool {
        self.0 >> (38 + i) & 1 != 0
    }
    /// As wide as an ideograph.
    pub fn is_wide(self) -> bool {
        self.flag(0)
    }
    fn opens_quote(self) -> bool {
        self.flag(1)
    }
    fn closes_quote(self) -> bool {
        self.flag(2)
    }
    /// It is a drawing, or may be one some day.
    pub fn is_pictograph(self) -> bool {
        self.flag(3)
    }
    fn is_unknown(self) -> bool {
        self.flag(4)
    }
    /// There is a drawing in colours of it, maybe only if it is asked for.
    pub fn is_emoji(self) -> bool {
        self.flag(5)
    }
    /// It is a drawing in colours if nothing else is said.
    pub fn is_picture(self) -> bool {
        self.flag(6)
    }
    /// It has nothing to paint: no font needs to have it.
    pub fn is_silent(self) -> bool {
        self.flag(7)
    }
    pub fn is_control(self) -> bool {
        self.flag(8)
    }
    /// It goes with the one before it.
    pub fn is_mark(self) -> bool {
        matches!(self.grapheme(), tables::grapheme::EXTEND | tables::grapheme::SPACINGMARK)
    }
    /// One of the two that make a flag.
    pub fn is_flag(self) -> bool {
        self.grapheme() == tables::grapheme::REGIONAL_INDICATOR
    }
}

/// An alphabet.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Script(u8);

impl Script {
    pub const COMMON: Self = Self(0);
    pub const INHERITED: Self = Self(1);
    pub const UNKNOWN: Self = Self(2);
    pub const LATIN: Self = Self(3);
    pub const HAN: Self = Self(4);

    /// It is of one, and not of all of them.
    pub fn is_real(self) -> bool {
        self.0 > 2
    }
    /// Its four letters, like `Latn`.
    pub fn tag(self) -> [u8; 4] {
        tables::SCRIPTS[self.0 as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        assert_eq!(kind('a').script(), Script::LATIN);
        assert_eq!(kind('漢').script(), Script::HAN);
        assert_eq!(&kind('ñ').script().tag(), b"Latn");
        assert_eq!(&kind('ع').script().tag(), b"Arab");
        assert_eq!(kind(' ').script(), Script::COMMON);
        assert!(kind('😀').is_picture() && kind('漢').is_wide() && kind('\n').is_control());
        assert!(kind('\u{301}').is_mark() && kind('\u{200b}').is_silent());
    }

    /// The tests of Unicode: a file with a text a line, and where it is cut.
    fn official(file: &str, cut: impl Fn(&str) -> Vec<usize>) {
        let all = std::fs::read_to_string(format!("{}/{file}.txt", std::env::var("UCD").unwrap())).unwrap();
        let (mut n, mut bad) = (0, 0);
        for l in all.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty()) {
            let (mut text, mut places) = (String::new(), Vec::new());
            for part in l.split_whitespace() {
                match part {
                    "÷" => places.push(text.len()),
                    "×" => {}
                    c => text.push(char::from_u32(u32::from_str_radix(c, 16).unwrap()).unwrap()),
                }
            }
            n += 1;
            if cut(&text) != places {
                bad += 1;
                if bad < 9 {
                    println!("{l}\n  {:?}", cut(&text));
                }
            }
        }
        assert_eq!((bad, n > 500), (0, true), "of {n}");
    }

    #[test]
    #[ignore = "needs the data files of Unicode: tools/unicode.py --test"]
    fn official_graphemes() {
        let ends = |t: &str| graphemes(t).map(|(i, g)| i + g.len()).collect::<Vec<_>>();
        official("GraphemeBreakTest", |t| [vec![0], ends(t)].concat());
        // The same from any place, forward and back.
        official("GraphemeBreakTest", |t| {
            let mut all = vec![0];
            while let Some(i) = next_grapheme(t, *all.last().unwrap()) {
                all.push(i);
            }
            all
        });
        official("GraphemeBreakTest", |t| {
            let mut all = vec![t.len()];
            while let Some(i) = previous_grapheme(t, *all.last().unwrap()) {
                all.push(i);
            }
            all.reverse();
            all
        });
    }

    #[test]
    #[ignore = "needs the data files of Unicode: tools/unicode.py --test"]
    fn official_words() {
        official("WordBreakTest", |t| [vec![0], segments(t).map(|(i, g)| i + g.len()).collect::<Vec<_>>()].concat());
    }

    #[test]
    #[ignore = "needs the data files of Unicode: tools/unicode.py --test"]
    fn official_lines() {
        official("LineBreakTest", |t| {
            let breaks = line_breaks(t, false);
            let places = t.char_indices().map(|c| c.0).zip(&breaks).filter(|(_, b)| **b).map(|(i, _)| i);
            places.chain([t.len()]).collect()
        });
    }
}
