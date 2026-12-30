//! Where a text can be cut: between the letters as a person counts them,
//! between words, and at the end of a line.

use super::tables::{conjunct, grapheme as g, line as l, word as w};
use super::{Kind, kind};

/// Whether two letters are apart. `before`: the ones before both, backwards.
fn apart(a: char, b: char, mut before: impl Iterator<Item = char>) -> bool {
    if a < '\u{300}' && b < '\u{300}' && a != '\r' {
        return true;
    }
    let (ka, kb) = (kind(a), kind(b));
    let (ga, gb) = (ka.grapheme(), kb.grapheme());
    match (ga, gb) {
        (g::CR, g::LF) => false,
        (g::CONTROL | g::CR | g::LF, _) | (_, g::CONTROL | g::CR | g::LF) => true,
        (g::L, g::L | g::V | g::LV | g::LVT) | (g::LV | g::V, g::V | g::T) | (g::LVT | g::T, g::T) => false,
        (_, g::EXTEND | g::ZWJ | g::SPACINGMARK) | (g::PREPEND, _) => false,
        (g::ZWJ, _) if kb.is_pictograph() => {
            !before.find(|c| kind(*c).grapheme() != g::EXTEND).is_some_and(|c| kind(c).is_pictograph())
        }
        (g::REGIONAL_INDICATOR, g::REGIONAL_INDICATOR) => before.take_while(|c| kind(*c).is_flag()).count() % 2 == 1,
        _ if kb.conjunct() == conjunct::CONSONANT => {
            let mut linked = false;
            for c in std::iter::once(a).chain(before) {
                match kind(c).conjunct() {
                    conjunct::LINKER => linked = true,
                    conjunct::EXTEND => {}
                    conjunct::CONSONANT => return !linked,
                    _ => return true,
                }
            }
            true
        }
        _ => true,
    }
}

/// Whether a letter, with all that goes with it, starts at a byte.
pub fn is_grapheme_start(text: &str, at: usize) -> bool {
    let Some((before, after)) = text.split_at_checked(at) else { return false };
    let mut before = before.chars().rev();
    match (before.next(), after.chars().next()) {
        (Some(a), Some(b)) => apart(a, b, before),
        _ => true,
    }
}

/// Where the letter that starts at a byte ends. `None` at the end.
pub fn next_grapheme(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    let mut all = rest.char_indices();
    let mut a = all.next()?.1;
    for (i, b) in all {
        if apart(a, b, rest[..i].chars().rev().skip(1)) {
            return Some(at + i);
        }
        a = b;
    }
    Some(text.len())
}

/// Where the letter before a byte starts. `None` at the start.
pub fn previous_grapheme(text: &str, at: usize) -> Option<usize> {
    text[..at].char_indices().rev().map(|c| c.0).find(|i| is_grapheme_start(text, *i))
}

/// The letters as a person counts them, and the byte each one starts at.
pub fn graphemes(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let from = at;
        at = next_grapheme(text, from)?;
        Some((from, &text[from..at]))
    })
}

/// The words, the spaces and the signs, and the byte each one starts at.
pub fn segments(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut all: Vec<(usize, Kind)> = text.char_indices().map(|(i, c)| (i, kind(c))).collect();
    all.push((text.len(), kind('\n')));
    let mut at = 0;
    std::iter::from_fn(move || {
        let from = at;
        if from + 1 >= all.len() {
            return None;
        }
        at += 1;
        while at + 1 < all.len() && !words_apart(&all[from..], at - from) {
            at += 1;
        }
        Some((all[from].0, &text[all[from].0..all[at].0]))
    })
}

/// The words of a text, without what is between them.
pub fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    segments(text).filter(|(_, s)| s.chars().any(char::is_alphanumeric))
}

/// The sentences, with the spaces after them: a rule of thumb, for reading
/// aloud a piece at a time.
pub fn sentences(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let from = at;
        let rest = &text[from..];
        let mut all = rest.char_indices().peekable();
        while let Some((i, c)) = all.next() {
            at = from + i + c.len_utf8();
            let stops = matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？' | '؟' | '।');
            if !stops && c != '\n' {
                continue;
            }
            let closes = |c: char| "\"')]}»”’.!?…。！？」』".contains(c);
            let mut spaced = false;
            while stops
                && let Some((i, c)) = all.next_if(|n| match n.1.is_whitespace() {
                    true => n.1 != '\n',
                    false => !spaced && closes(n.1),
                })
            {
                spaced |= c.is_whitespace();
                at = from + i + c.len_utf8();
            }
            let spaced = spaced || c == '\n' || !c.is_ascii();
            match all.peek() {
                Some((_, '\n')) if stops => {}
                Some((_, c)) if !spaced || stops && c.is_lowercase() => {}
                _ => break,
            }
        }
        (at > from).then(|| (from, &text[from..at]))
    })
}

/// `all`: from the start of a word to the end of the text, which has a line
/// end more.
fn words_apart(all: &[(usize, Kind)], at: usize) -> bool {
    let end = |c| matches!(c, w::CR | w::LF | w::NEWLINE);
    let skipped = |c| matches!(c, w::EXTEND | w::FORMAT | w::ZWJ);
    let class = |i: usize| all[i].1.word();
    let (a, b) = (class(at - 1), class(at));
    if a == w::CR && b == w::LF {
        return false;
    }
    if end(a) || end(b) {
        return true;
    }
    if a == w::ZWJ && all[at].1.is_pictograph() || a == w::WSEGSPACE && b == w::WSEGSPACE || skipped(b) {
        return false;
    }
    // What goes with others does not count from here on.
    let mut before = (0..at).rev().map(class).filter(|c| !skipped(*c));
    let a = before.next().unwrap_or(w::OTHER);
    let first = before.next().unwrap_or(w::OTHER);
    let after = || (at + 1..all.len()).map(class).find(|c| !skipped(*c)).unwrap_or(w::OTHER);
    let letter = |c| matches!(c, w::ALETTER | w::HEBREW_LETTER);
    let in_word = |c| matches!(c, w::MIDLETTER | w::MIDNUMLET | w::SINGLE_QUOTE);
    let in_number = |c| matches!(c, w::MIDNUM | w::MIDNUMLET | w::SINGLE_QUOTE);
    let joined = match (a, b) {
        _ if letter(a) && letter(b) => true,
        (w::HEBREW_LETTER, w::SINGLE_QUOTE) => true,
        (w::HEBREW_LETTER, w::DOUBLE_QUOTE) => after() == w::HEBREW_LETTER,
        (w::DOUBLE_QUOTE, w::HEBREW_LETTER) => first == w::HEBREW_LETTER,
        _ if letter(a) && in_word(b) => letter(after()),
        _ if in_word(a) && letter(b) => letter(first),
        (w::NUMERIC, w::NUMERIC) => true,
        (w::NUMERIC, b) if letter(b) => true,
        (a, w::NUMERIC) if letter(a) => true,
        (a, w::NUMERIC) if in_number(a) => first == w::NUMERIC,
        (w::NUMERIC, b) if in_number(b) => after() == w::NUMERIC,
        (w::KATAKANA, w::KATAKANA) => true,
        (w::NUMERIC | w::KATAKANA | w::EXTENDNUMLET, w::EXTENDNUMLET) => true,
        (a, w::EXTENDNUMLET) if letter(a) => true,
        (w::EXTENDNUMLET, w::NUMERIC | w::KATAKANA) => true,
        (w::EXTENDNUMLET, b) if letter(b) => true,
        // The start of the word is the start of the pair too.
        (w::REGIONAL_INDICATOR, w::REGIONAL_INDICATOR) => {
            let flags = (0..at).rev().map(class).filter(|c| !skipped(*c)).take_while(|c| *c == w::REGIONAL_INDICATOR);
            flags.count() % 2 == 1
        }
        _ => false,
    };
    !joined
}

/// A letter for the rules of the lines, with the marks after it.
#[derive(Clone, Copy)]
struct Unit {
    class: u8,
    kind: Kind,
    /// It is ◌, the place of a letter that is not there.
    empty: bool,
}

/// Whether a line can end before each letter of a text. `anywhere`: in the
/// middle of words and numbers too.
///
/// Thai and the other ones that do not leave spaces between words would need a
/// dictionary: they are cut between syllables.
pub fn line_breaks(text: &str, anywhere: bool) -> Vec<bool> {
    let mut out = by_the_rules(text, anywhere);
    let joined = |c: char| matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}');
    if text.contains(joined) {
        let chars: Vec<char> = text.chars().collect();
        (1..chars.len()).filter(|i| starts_syllable(&chars, *i)).for_each(|i| out[i] = true);
    }
    out
}

/// Whether a syllable starts for sure at a letter that follows another one of
/// its alphabet, for the ones without spaces. Not all of them are found.
fn starts_syllable(chars: &[char], i: usize) -> bool {
    let (before, c) = (chars[i - 1], chars[i]);
    let next = |n: usize| chars.get(i + n).copied().unwrap_or(' ');
    match c {
        // Thai and Lao: a vowel that is written before its consonant, and what
        // follows a sign that says that the word is twice.
        '\u{e01}'..='\u{e4e}' => match before {
            '\u{e46}' => !matches!(c, '\u{e30}'..='\u{e3a}' | '\u{e45}'..='\u{e4e}'),
            '\u{e40}'..='\u{e44}' => false,
            '\u{e01}'..='\u{e4e}' => matches!(c, '\u{e40}'..='\u{e44}'),
            _ => false,
        },
        '\u{e81}'..='\u{edf}' => match before {
            '\u{ec6}' => !matches!(c, '\u{eb0}'..='\u{ebd}' | '\u{ec5}'..='\u{ece}'),
            '\u{ec0}'..='\u{ec4}' => false,
            '\u{e81}'..='\u{edf}' => matches!(c, '\u{ec0}'..='\u{ec4}'),
            _ => false,
        },
        // Burmese: a consonant that has its own vowel, and is not the one below.
        '\u{1000}'..='\u{102a}' | '\u{103f}' => {
            let last = matches!(next(1), '\u{1039}' | '\u{103a}') || next(1) == '\u{1037}' && next(2) == '\u{103a}';
            matches!(before, '\u{1000}'..='\u{1038}' | '\u{103a}'..='\u{109d}') && !last
        }
        // Khmer: a consonant, with the ones below it, that has a vowel.
        '\u{1780}'..='\u{17b3}' => {
            let below = (1..).step_by(2).take_while(|n| next(*n) == '\u{17d2}').count() * 2;
            matches!(before, '\u{1780}'..='\u{17d1}') && matches!(next(below + 1), '\u{17b6}'..='\u{17c5}')
        }
        _ => false,
    }
}

/// The ones that Unicode says.
fn by_the_rules(text: &str, anywhere: bool) -> Vec<bool> {
    let mut out = Vec::with_capacity(text.len());
    let mut units: Vec<Unit> = Vec::with_capacity(text.len());
    // The number of the letter where each unit starts; if a joiner is before it.
    let mut starts = Vec::with_capacity(text.len());
    let mut joiner = false;
    for (i, c) in text.chars().enumerate() {
        let kind = kind(c);
        let mark = matches!(kind.line(), l::CM | l::ZWJ);
        let alone = |u: &Unit| matches!(u.class, l::BK | l::CR | l::LF | l::NL | l::SP | l::ZW);
        if !mark || units.last().is_none_or(alone) {
            let class = match kind.line() {
                l::CM | l::ZWJ => l::AL,
                class => class,
            };
            let class = if anywhere && matches!(class, l::AL | l::NU) { l::ID } else { class };
            units.push(Unit { class, kind: if mark { super::kind('A') } else { kind }, empty: c == '◌' });
            starts.push((i, joiner));
        }
        out.push(false);
        joiner = kind.line() == l::ZWJ;
    }
    let mut flags = 0;
    for k in 1..units.len() {
        flags = if units[k - 1].class == l::RI { flags + 1 } else { 0 };
        let (i, joiner) = starts[k];
        out[i] = line_ends(&units, k, joiner, flags);
    }
    out
}

/// Whether a line can end before a unit. `joiner`: there is one just before.
/// `flags`: how many halves of flags are before it.
fn line_ends(units: &[Unit], k: usize, joiner: bool, flags: usize) -> bool {
    use l::*;
    const NONE: u8 = 255;
    let class = |i: Option<usize>| i.and_then(|i| units.get(i)).map_or(NONE, |u| u.class);
    // Out of the text there is nothing as wide as an ideograph.
    let wide = |i: Option<usize>| i.and_then(|i| units.get(i)).is_some_and(|u| u.kind.is_wide());
    let (a, b) = (units[k - 1].class, units[k].class);
    let (first, after) = (k.checked_sub(2), Some(k + 1));
    // LB4 to LB7.
    match (a, b) {
        (CR, LF) => return false,
        (BK | CR | LF | NL, _) => return true,
        (_, BK | CR | LF | NL | SP | ZW) => return false,
        _ => {}
    }
    // The last one that is not a space.
    let last = (0..k).rev().find(|i| units[*i].class != SP);
    let p = class(last);
    // LB8 to LB13.
    if p == ZW {
        return true;
    }
    if joiner || a == WJ || b == WJ || a == GL || b == GL && !matches!(a, SP | BA | HY | HH) {
        return false;
    }
    if matches!(b, CL | CP | EX | SY) || p == OP {
        return false;
    }
    // LB15.
    let opens = |i: Option<usize>| i.is_some_and(|i| units[i].class == QU && units[i].kind.opens_quote());
    let closes = |i: usize| units[i].class == QU && units[i].kind.closes_quote();
    if opens(last) {
        let before = class(last.and_then(|i| i.checked_sub(1)));
        if matches!(before, NONE | BK | CR | LF | NL | OP | QU | GL | SP | ZW) {
            return false;
        }
    }
    let ends = |c| matches!(c, NONE | SP | GL | WJ | CL | QU | CP | EX | IS | SY | BK | CR | LF | NL | ZW);
    if closes(k) && ends(class(after)) {
        return false;
    }
    if a == SP && b == IS && class(after) == NU {
        return true;
    }
    // LB15d to LB18.
    if b == IS || matches!(p, CL | CP) && b == NS || p == B2 && b == B2 {
        return false;
    }
    if a == SP {
        return true;
    }
    // LB19.
    if b == QU && (!opens(Some(k)) || !wide(Some(k - 1)) || !wide(after)) {
        return false;
    }
    if a == QU && (!closes(k - 1) || !wide(Some(k)) || !wide(first)) {
        return false;
    }
    // LB20 and LB21.
    if a == CB || b == CB {
        return true;
    }
    if matches!(a, HY | HH) {
        let word = matches!(class(first), NONE | BK | CR | LF | NL | SP | ZW | CB | GL) && matches!(b, AL | HL);
        if word || class(first) == HL && b != HL {
            return false;
        }
    }
    // LB25, which looks further than the two.
    let number = |mut i: Option<usize>| {
        while matches!(class(i), SY | IS) {
            i = i.and_then(|i| i.checked_sub(1));
        }
        class(i) == NU
    };
    let is = |c, all: &[u8]| all.contains(&c);
    if is(b, &[PO, PR]) && number(if is(a, &[CL, CP]) { first } else { Some(k - 1) }) {
        return false;
    }
    if is(a, &[PO, PR]) && b == OP {
        let next = class(after);
        if next == NU || next == IS && class(Some(k + 2)) == NU {
            return false;
        }
    }
    if b == NU && number(Some(k - 1)) {
        return false;
    }
    // LB28a.
    let brahmic = |i: Option<usize>| is(class(i), &[AK, AS]) || i.is_some_and(|i| units[i].empty);
    let base = |i: Option<usize>| brahmic(i) && class(i) != AS;
    if a == AP && brahmic(Some(k))
        || brahmic(Some(k - 1)) && (is(b, &[VF, VI]) || brahmic(Some(k)) && class(after) == VF)
        || a == VI && brahmic(first) && base(Some(k))
    {
        return false;
    }
    let korean = |c| is(c, &[JL, JV, JT, H2, H3]);
    let joined = match (a, b) {
        (_, BA | HH | HY | NS | IN) | (BB, _) | (SY, HL) => true,
        (AL | HL, NU | PR | PO | AL | HL) | (NU | PR | PO | IS, AL | HL) => true,
        (PR, ID | EB | EM) | (ID | EB | EM, PO) => true,
        (PO | PR | HY | IS, NU) => true,
        (JL, JL | JV | H2 | H3) | (JV | H2, JV | JT) | (JT | H3, JT) => true,
        (a, PO) if korean(a) => true,
        (PR, b) if korean(b) => true,
        (AL | HL | NU, OP) => !wide(Some(k)),
        (CP, AL | HL | NU) => !wide(Some(k - 1)),
        (RI, RI) => flags % 2 == 1,
        (EB, EM) => true,
        (_, EM) => units[k - 1].kind.is_pictograph() && units[k - 1].kind.is_unknown(),
        _ => false,
    };
    !joined
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        let all = |t| graphemes(t).map(|g| g.1).collect::<Vec<_>>();
        assert_eq!(all("e\u{301}s\r\n👩‍👩‍👧🇦🇷🇺🇾한"), ["e\u{301}", "s", "\r\n", "👩‍👩‍👧", "🇦🇷", "🇺🇾", "한"]);
        let flags = "🇦🇷🇺🇾";
        assert_eq!((next_grapheme(flags, 0), previous_grapheme(flags, 16)), (Some(8), Some(8)));
        assert!(is_grapheme_start(flags, 8) && !is_grapheme_start(flags, 4) && !is_grapheme_start(flags, 1));
    }

    #[test]
    fn words_and_lines() {
        assert_eq!(words("¿Can't stop, 3.5 días?").map(|w| w.1).collect::<Vec<_>>(), ["Can't", "stop", "3.5", "días"]);
        let cut = |t: &str, anywhere| {
            let (mut out, mut last) = (Vec::new(), 0);
            for ((i, _), b) in t.char_indices().zip(line_breaks(t, anywhere)) {
                if b {
                    out.push(t[last..i].to_owned());
                    last = i;
                }
            }
            out.push(t[last..].to_owned());
            out
        };
        assert_eq!(cut("one two-three (a) $5.00", false), ["one ", "two-", "three ", "(a) ", "$5.00"]);
        assert_eq!(cut("漢字。あ", false), ["漢", "字。", "あ"]);
        assert_eq!(cut("สวัสดีไทยเก่งๆนะ", false), ["สวัสดี", "ไทย", "เก่งๆ", "นะ"]);
        assert_eq!(cut("ສະບາຍດີເຈົ້າ", false), ["ສະບາຍດີ", "ເຈົ້າ"]);
        assert_eq!(cut("မြန်မာနိုင်ငံသင်္ဘော", false), ["မြန်", "မာ", "နိုင်", "ငံ", "သင်္ဘော"]);
        assert_eq!(cut("ភាសាខ្មែរ", false), ["ភា", "សា", "ខ្មែរ"]);
        let said = "Hi. I paid 3.50, e.g. two!  \"Yes?\" No\nEnd";
        let sentences: Vec<_> = sentences(said).map(|s| s.1).collect();
        assert_eq!(sentences, ["Hi. ", "I paid 3.50, e.g. two!  ", "\"Yes?\" ", "No\n", "End"]);
        assert_eq!(cut("ab, c", true), ["a", "b, ", "c"]);
    }
}
