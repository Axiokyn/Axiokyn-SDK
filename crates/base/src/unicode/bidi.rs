//! Texts with letters that are read from right to left.

use super::kind;
use super::tables::BRACKETS;
use super::tables::bidi::*;

/// The deepest that texts inside of others go.
const DEEPEST: u8 = 125;

fn is_start(c: u8) -> bool {
    matches!(c, LRI | RLI | FSI)
}

/// These only say something to the rules: they have no place in the text.
fn is_gone(c: u8) -> bool {
    matches!(c, LRE | RLE | LRO | RLO | PDF | BN)
}

/// Which way a text goes from its first letter that says it: 0 from left to
/// right, 1 from right to left. `None` if none does.
fn first(classes: &[u8]) -> Option<u8> {
    let mut deep = 0;
    for &c in classes {
        match c {
            L if deep == 0 => return Some(0),
            R | AL if deep == 0 => return Some(1),
            PDI if deep > 0 => deep -= 1,
            c if is_start(c) => deep += 1,
            _ => {}
        }
    }
    None
}

/// 1 if a text is read from right to left, and 0 if not.
pub fn first_level(text: &str) -> u8 {
    first(&text.chars().map(|c| kind(c).bidi()).collect::<Vec<_>>()).unwrap_or(0)
}

/// How deep each letter of a paragraph is: the odd ones are read from right to
/// left. Empty if all of them go from left to right. `base`: the one of the
/// paragraph.
///
/// The spaces at the end of a line go where the paragraph says: that is for
/// who cuts the lines.
pub fn levels(text: &str, base: u8) -> Vec<u8> {
    let plain =
        |c: char| c < '\u{590}' || !matches!(kind(c).bidi(), R | AL | AN | RLE | RLO | RLI | LRE | LRO | FSI | LRI);
    if base == 0 && text.chars().all(plain) {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut w = Work::new(&chars, base);
    w.explicit();
    for s in w.sequences() {
        w.weak(&s);
        w.brackets(&s, &chars);
        w.neutral(&s);
    }
    w.finish()
}

struct Work {
    base: u8,
    /// What each letter is; it changes.
    classes: Vec<u8>,
    original: Vec<u8>,
    levels: Vec<u8>,
    /// The other end of what is isolated.
    other: Vec<Option<usize>>,
}

/// Letters with the same level that count as if they were together.
struct Sequence {
    all: Vec<usize>,
    level: u8,
    /// What is before and after it.
    from: u8,
    to: u8,
}

impl Work {
    fn new(chars: &[char], base: u8) -> Self {
        let classes: Vec<u8> = chars.iter().map(|c| kind(*c).bidi()).collect();
        let mut other = vec![None; classes.len()];
        let mut open = Vec::new();
        for (i, &c) in classes.iter().enumerate() {
            match c {
                PDI => {
                    if let Some(o) = open.pop() {
                        (other[i], other[o]) = (Some(o), Some(i));
                    }
                }
                B => open.clear(),
                c if is_start(c) => open.push(i),
                _ => {}
            }
        }
        Self { base, original: classes.clone(), levels: vec![base; classes.len()], classes, other }
    }

    /// The rules X1 to X8.
    fn explicit(&mut self) {
        #[derive(Clone, Copy)]
        struct State {
            level: u8,
            /// What every letter is taken as.
            forced: Option<u8>,
            isolated: bool,
        }
        let bottom = State { level: self.base, forced: None, isolated: false };
        let mut stack = vec![bottom];
        let (mut lost_isolates, mut lost, mut isolates) = (0, 0, 0);
        for i in 0..self.classes.len() {
            let c = self.classes[i];
            let top = *stack.last().unwrap_or(&bottom);
            let next = |rtl: bool| if rtl { (top.level + 1) | 1 } else { (top.level + 2) & !1 };
            match c {
                RLE | LRE | RLO | LRO => {
                    self.levels[i] = top.level;
                    let level = next(matches!(c, RLE | RLO));
                    if level <= DEEPEST && lost_isolates == 0 && lost == 0 {
                        let forced = match c {
                            RLO => Some(R),
                            LRO => Some(L),
                            _ => None,
                        };
                        stack.push(State { level, forced, isolated: false });
                    } else if lost_isolates == 0 {
                        lost += 1;
                    }
                }
                RLI | LRI | FSI => {
                    self.levels[i] = top.level;
                    let rtl = match c {
                        FSI => first(&self.original[i + 1..self.other[i].unwrap_or(self.original.len())]) == Some(1),
                        c => c == RLI,
                    };
                    self.classes[i] = top.forced.unwrap_or(c);
                    let level = next(rtl);
                    if level <= DEEPEST && lost_isolates == 0 && lost == 0 {
                        isolates += 1;
                        stack.push(State { level, forced: None, isolated: true });
                    } else {
                        lost_isolates += 1;
                    }
                }
                PDI => {
                    if lost_isolates > 0 {
                        lost_isolates -= 1;
                    } else if isolates > 0 {
                        lost = 0;
                        while stack.pop().is_some_and(|s| !s.isolated) {}
                        isolates -= 1;
                    }
                    let top = stack.last().unwrap_or(&bottom);
                    self.levels[i] = top.level;
                    self.classes[i] = top.forced.unwrap_or(c);
                }
                PDF => {
                    self.levels[i] = top.level;
                    if lost_isolates > 0 {
                    } else if lost > 0 {
                        lost -= 1;
                    } else if !top.isolated && stack.len() > 1 {
                        stack.pop();
                    }
                }
                B => {
                    stack.truncate(1);
                    (lost_isolates, lost, isolates) = (0, 0, 0);
                }
                BN => self.levels[i] = top.level,
                _ => {
                    self.levels[i] = top.level;
                    self.classes[i] = top.forced.unwrap_or(c);
                }
            }
        }
    }

    /// The rule X10.
    fn sequences(&self) -> Vec<Sequence> {
        let there: Vec<usize> = (0..self.levels.len()).filter(|i| !is_gone(self.original[*i])).collect();
        let mut all: Vec<Sequence> = Vec::new();
        // Where each one that is waiting for its other end is.
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut from = 0usize;
        for run in there.chunk_by(|a, b| self.levels[*a] == self.levels[*b]) {
            let (start, end) = (run[0], run[run.len() - 1]);
            let level = self.levels[start];
            let side = |other: Option<&usize>| level.max(other.map_or(self.base, |o| self.levels[*o])) & 1;
            let before = side(from.checked_sub(1).and_then(|i| there.get(i)));
            from += run.len();
            let after = match is_start(self.original[end]) && self.other[end].is_none() {
                true => side(None),
                false => side(there.get(from)),
            };
            let same = open.iter().position(|o| self.original[start] == PDI && Some(o.0) == self.other[start]);
            let k = match same {
                Some(o) => {
                    let (_, k) = open.swap_remove(o);
                    all[k].all.extend(run);
                    all[k].to = after;
                    k
                }
                None => {
                    all.push(Sequence { all: run.to_vec(), level, from: before, to: after });
                    all.len() - 1
                }
            };
            if is_start(self.original[end]) && self.other[end].is_some() {
                open.push((end, k));
            }
        }
        all
    }

    /// The rules W1 to W7: marks and numbers.
    fn weak(&mut self, s: &Sequence) {
        let c = &mut self.classes;
        let mut before = s.from;
        for &i in &s.all {
            if c[i] == NSM {
                c[i] = if is_start(before) || before == PDI { ON } else { before };
            }
            before = c[i];
        }
        let mut strong = s.from;
        for &i in &s.all {
            match c[i] {
                EN if strong == AL => c[i] = AN,
                L | R | AL => strong = c[i],
                _ => {}
            }
        }
        for &i in &s.all {
            if c[i] == AL {
                c[i] = R;
            }
        }
        for k in 1..s.all.len().saturating_sub(1) {
            let (a, i, b) = (c[s.all[k - 1]], s.all[k], c[s.all[k + 1]]);
            if a == b && (a == EN && matches!(c[i], ES | CS) || a == AN && c[i] == CS) {
                c[i] = a;
            }
        }
        let mut k = 0;
        while k < s.all.len() {
            let n = s.all[k..].iter().take_while(|i| c[**i] == ET).count();
            let near = |k: Option<usize>| k.and_then(|k| s.all.get(k)).is_some_and(|i| c[*i] == EN);
            let to = if near(k.checked_sub(1)) || near(Some(k + n)) { EN } else { ON };
            s.all[k..k + n].iter().for_each(|i| c[*i] = to);
            k += n.max(1);
        }
        let mut strong = s.from;
        for &i in &s.all {
            match c[i] {
                ES | CS => c[i] = ON,
                L | R => strong = c[i],
                EN if strong == L => c[i] = L,
                _ => {}
            }
        }
    }

    /// The rule N0: the two brackets of a pair go the same way.
    fn brackets(&mut self, s: &Sequence, chars: &[char]) {
        /// The same one, with two numbers.
        fn one(c: char) -> char {
            match c {
                '\u{2329}' => '\u{3008}',
                '\u{232a}' => '\u{3009}',
                c => c,
            }
        }
        let mut open: Vec<(char, usize)> = Vec::new();
        let mut pairs = Vec::new();
        for (k, &i) in s.all.iter().enumerate() {
            if self.classes[i] != ON {
                continue;
            }
            let Ok(b) = BRACKETS.binary_search_by_key(&chars[i], |b| b.0) else { continue };
            let (c, other, opens) = BRACKETS[b];
            if opens {
                if open.len() == 63 {
                    break;
                }
                open.push((one(other), k));
            } else if let Some(o) = open.iter().rposition(|o| o.0 == one(c)) {
                pairs.push((open[o].1, k));
                open.truncate(o);
            }
        }
        pairs.sort_unstable();
        let strong = |c: u8| match c {
            L => Some(L),
            R | EN | AN => Some(R),
            _ => None,
        };
        let own = s.level & 1;
        for (from, to) in pairs {
            let inside = s.all[from + 1..to].iter().filter_map(|i| strong(self.classes[*i]));
            let mut found = None;
            for c in inside {
                found = Some(c);
                if c == own {
                    break;
                }
            }
            let Some(mut side) = found else { continue };
            if side != own {
                let before = s.all[..from].iter().rev().find_map(|i| strong(self.classes[*i])).unwrap_or(s.from);
                if before != side {
                    side = own;
                }
            }
            for k in [from, to] {
                self.classes[s.all[k]] = side;
                for &i in s.all[k + 1..].iter().take_while(|i| self.original[**i] == NSM) {
                    self.classes[i] = side;
                }
            }
        }
    }

    /// The rules N1 to I2: what has no side goes with what is around.
    fn neutral(&mut self, s: &Sequence) {
        let c = &mut self.classes;
        let is_neutral = |c: u8| matches!(c, B | S | WS | ON | FSI | LRI | RLI | PDI);
        let side = |c: u8| if c == L { L } else { R };
        let mut k = 0;
        while k < s.all.len() {
            let n = s.all[k..].iter().take_while(|i| is_neutral(c[**i])).count();
            if n > 0 {
                let before = if k == 0 { s.from } else { side(c[s.all[k - 1]]) };
                let after = s.all.get(k + n).map_or(s.to, |i| side(c[*i]));
                let to = if before == after { before } else { s.level & 1 };
                s.all[k..k + n].iter().for_each(|i| c[*i] = to);
            }
            k += n.max(1);
        }
        for &i in &s.all {
            self.levels[i] += match (s.level & 1, c[i]) {
                (0, R) => 1,
                (0, AN | EN) => 2,
                (1, L | EN | AN) => 1,
                _ => 0,
            };
        }
    }

    /// The first part of L1, and what is not there goes with what is before.
    fn finish(mut self) -> Vec<u8> {
        let mut last = self.base;
        for i in 0..self.levels.len() {
            if is_gone(self.original[i]) {
                self.levels[i] = last;
            }
            last = self.levels[i];
        }
        let mut reset = false;
        for i in (0..self.levels.len()).rev() {
            match self.original[i] {
                B | S => reset = true,
                WS | FSI | LRI | RLI | PDI => {}
                c if is_gone(c) => {}
                _ => reset = false,
            }
            if reset {
                self.levels[i] = self.base;
            }
        }
        self.levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed() {
        assert!(levels("plain", 0).is_empty());
        assert_eq!((first_level("אב abc"), first_level("- abc אב")), (1, 0));
        assert_eq!(levels("a אב 12 (ג) b", 0), [0, 0, 1, 1, 1, 2, 2, 1, 1, 1, 1, 0, 0]);
        assert_eq!(levels("א ab", 1), [1, 1, 2, 2]);
    }

    /// As if the text was a line.
    fn whole(classes: &[u8], base: u8, mut levels: Vec<u8>) -> Vec<Option<u8>> {
        if levels.is_empty() {
            levels = vec![base; classes.len()];
        }
        for i in (0..levels.len()).rev() {
            match classes[i] {
                WS | FSI | LRI | RLI | PDI => levels[i] = base,
                c if is_gone(c) => {}
                _ => break,
            }
        }
        levels.iter().zip(classes).map(|(l, c)| (!is_gone(*c)).then_some(*l)).collect()
    }

    fn data(name: &str) -> String {
        std::fs::read_to_string(format!("{}/{name}.txt", std::env::var("UCD").unwrap())).unwrap()
    }

    fn numbers(l: &str) -> Vec<Option<u8>> {
        l.split_whitespace().map(|n| n.parse().ok()).collect()
    }

    #[test]
    #[ignore = "needs the data files of Unicode: tools/unicode.py --test"]
    fn official_letters() {
        let mut n = 0;
        for l in data("BidiCharacterTest").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let f: Vec<&str> = l.split(';').collect();
            let c = |c: &str| char::from_u32(u32::from_str_radix(c, 16).unwrap()).unwrap();
            let text: String = f[0].split(' ').map(c).collect();
            let classes: Vec<u8> = text.chars().map(|c| kind(c).bidi()).collect();
            let base = match f[1] {
                "0" => 0,
                "1" => 1,
                _ => first_level(&text),
            };
            assert_eq!(base.to_string(), f[2], "{l}");
            assert_eq!(whole(&classes, base, levels(&text, base)), numbers(f[3]), "{l}");
            n += 1;
        }
        assert!(n > 90000);
    }

    #[test]
    #[ignore = "needs the data files of Unicode: tools/unicode.py --test"]
    fn official_classes() {
        let letter = |c: &str| match c {
            "L" => 'a',
            "R" => 'א',
            "AL" => 'ا',
            "EN" => '1',
            "ES" => '+',
            "ET" => '#',
            "AN" => '٠',
            "CS" => ',',
            "NSM" => '\u{300}',
            "BN" => '\u{ad}',
            "B" => '\u{2029}',
            "S" => '\t',
            "WS" => ' ',
            "ON" => '!',
            "LRE" => '\u{202a}',
            "LRO" => '\u{202d}',
            "RLE" => '\u{202b}',
            "RLO" => '\u{202e}',
            "PDF" => '\u{202c}',
            "LRI" => '\u{2066}',
            "RLI" => '\u{2067}',
            "FSI" => '\u{2068}',
            "PDI" => '\u{2069}',
            _ => panic!("{c}"),
        };
        let (mut n, mut right) = (0, Vec::new());
        for l in data("BidiTest").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            if let Some(l) = l.strip_prefix("@Levels:") {
                right = numbers(l);
            }
            if l.starts_with('@') {
                continue;
            }
            let (classes, bases) = l.split_once(';').unwrap();
            let bases: u8 = bases.trim().parse().unwrap();
            let text: String = classes.split_whitespace().map(letter).collect();
            let classes: Vec<u8> = text.chars().map(|c| kind(c).bidi()).collect();
            for (bit, base) in [(1, first_level(&text)), (2, 0), (4, 1)] {
                if bases & bit != 0 {
                    assert_eq!(whole(&classes, base, levels(&text, base)), right, "{l} {base}");
                    n += 1;
                }
            }
        }
        assert!(n > 700000, "{n}");
    }
}
