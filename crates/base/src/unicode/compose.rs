//! Letters and the parts they are made of.

use super::kind;
use super::tables::{APART, JOINED};
use std::borrow::Cow;

/// The Korean syllables, which are counted instead of listed.
mod hangul {
    pub const S: u32 = 0xac00;
    pub const L: u32 = 0x1100;
    pub const V: u32 = 0x1161;
    pub const T: u32 = 0x11a7;
    pub const VS: u32 = 21;
    pub const TS: u32 = 28;
    pub const ALL: u32 = 19 * VS * TS;
}

/// The letter that two make, if there is one.
pub fn compose(a: char, b: char) -> Option<char> {
    use hangul::*;
    let (a, b) = (a as u32, b as u32);
    if (L..L + 19).contains(&a) && (V..V + VS).contains(&b) {
        return char::from_u32(S + ((a - L) * VS + (b - V)) * TS);
    }
    if (S..S + ALL).contains(&a) && (a - S).is_multiple_of(TS) && (T + 1..T + TS).contains(&b) {
        return char::from_u32(a + (b - T));
    }
    let i = JOINED.binary_search_by_key(&(a, b), |j| (j.0, j.1)).ok()?;
    char::from_u32(JOINED[i].2)
}

/// What a letter is made of: one or two, which may be made of others.
pub fn decompose(c: char) -> Option<(char, Option<char>)> {
    use hangul::*;
    let c = c as u32;
    let two = |a, b| Some((char::from_u32(a)?, char::from_u32(b)));
    if (S..S + ALL).contains(&c) {
        let i = c - S;
        return match i % TS {
            0 => two(L + i / (VS * TS), V + i / TS % VS),
            t => two(c - t, T + t),
        };
    }
    let (_, a, b) = APART[APART.binary_search_by_key(&c, |d| d.0).ok()?];
    Some((char::from_u32(a)?, char::from_u32(b).filter(|b| *b != '\0')))
}

/// A text with each letter in a single piece where it can be: what the
/// keyboards with keys for the accents write (its form C).
pub fn nfc(text: &str) -> Cow<'_, str> {
    // None of these goes with another or is in pieces.
    if text.chars().all(|c| c < '\u{300}') {
        return Cow::Borrowed(text);
    }
    let mut all: Vec<char> = Vec::with_capacity(text.len());
    fn apart(c: char, all: &mut Vec<char>) {
        match decompose(c) {
            Some((a, b)) => {
                apart(a, all);
                all.extend(b);
            }
            None => all.push(c),
        }
    }
    text.chars().for_each(|c| apart(c, &mut all));
    let class = |c: char| kind(c).combining();
    for marks in all.chunk_by_mut(|a, b| (class(*a) == 0) == (class(*b) == 0)) {
        if class(marks[0]) != 0 {
            marks.sort_by_key(|c| class(*c));
        }
    }
    // Each one with the last that starts something, if nothing is in the way.
    let mut out: Vec<char> = Vec::with_capacity(all.len());
    let (mut start, mut last) = (None, 0);
    for c in all {
        let now = class(c);
        if let Some(i) = start {
            let near = i + 1 == out.len();
            if near || last < now && last != 0 {
                if let Some(both) = compose(out[i], c) {
                    out[i] = both;
                    continue;
                }
            }
        }
        if now == 0 {
            start = Some(out.len());
        }
        last = now;
        out.push(c);
    }
    Cow::Owned(out.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces() {
        assert_eq!(nfc("man\u{303}ana e\u{301}"), "mañana é");
        assert_eq!(nfc("\u{1112}\u{1161}\u{11ab}"), "한");
        assert_eq!(compose('n', '\u{303}'), Some('ñ'));
        assert_eq!(compose('x', '\u{303}'), None);
        assert_eq!(decompose('ñ'), Some(('n', Some('\u{303}'))));
        assert_eq!(decompose('한'), Some(('하', Some('\u{11ab}'))));
    }

    #[test]
    #[ignore = "needs the data files of Unicode: tools/unicode.py --test"]
    fn official() {
        let all = std::fs::read_to_string(format!("{}/NormalizationTest.txt", std::env::var("UCD").unwrap())).unwrap();
        let text = |f: &str| -> String {
            f.split(' ').map(|c| char::from_u32(u32::from_str_radix(c, 16).unwrap()).unwrap()).collect()
        };
        let mut n = 0;
        for l in all.lines().filter(|l| !l.starts_with(['#', '@'])) {
            let c: Vec<String> = l.split(';').take(5).map(text).collect();
            assert!(nfc(&c[0]) == c[1] && nfc(&c[1]) == c[1] && nfc(&c[2]) == c[1], "{l}");
            assert!(nfc(&c[3]) == c[3] && nfc(&c[4]) == c[3], "{l}");
            n += 1;
        }
        assert!(n > 15000);
    }
}
