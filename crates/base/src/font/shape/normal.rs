//! Letters in one piece or in many, as the font has them, and their marks in
//! order.

use super::buffer::{HIDDEN, Letter};
use super::{Job, Kind, arabic, east};
use crate::unicode::{self, general, kind};

/// How many marks of a letter are put in order.
pub const MARKS: usize = 32;

/// The order of a mark among the ones of its letter. It is the one of Unicode
/// except where that would not let fonts put them well.
pub fn order(c: char) -> u8 {
    match (c, kind(c).combining()) {
        // Tai Tham, and two of Tibetan and of the marks of all.
        ('\u{1a60}' | '\u{fc6}', _) => 254,
        ('\u{f39}', _) => 127,
        // Hebrew: the points of a letter before the ones of vowels.
        (_, n @ 10..=26) => [22, 15, 16, 17, 23, 18, 19, 20, 21, 14, 24, 12, 25, 13, 10, 11, 26][n as usize - 10],
        // Arabic: the one that doubles a letter before the vowels.
        (_, n @ 27..=32) => n + 1,
        (_, 33) => 27,
        // Telugu, Thai and Tibetan.
        (_, 84 | 91) => 0,
        (_, 103) => 3,
        (_, 130) => 132,
        (_, 132) => 131,
        (_, n) => n,
    }
}

/// How wide a space is that the font does not have, as a part of a letter: the
/// other ones are named.
pub mod space {
    pub const WHOLE: u8 = 18;
    pub const FOUR_18: u8 = 17;
    pub const FIGURE: u8 = 19;
    pub const PERIOD: u8 = 20;
    pub const NARROW: u8 = 21;
}

fn space(c: char) -> Option<u8> {
    Some(match c {
        ' ' | '\u{a0}' => space::WHOLE,
        '\u{2001}' | '\u{2003}' | '\u{3000}' => 1,
        '\u{2000}' | '\u{2002}' => 2,
        '\u{2004}' => 3,
        '\u{2005}' => 4,
        '\u{2009}' => 5,
        '\u{2006}' => 6,
        '\u{200a}' => 16,
        '\u{2007}' => space::FIGURE,
        '\u{2008}' => space::PERIOD,
        '\u{202f}' => space::NARROW,
        '\u{205f}' => space::FOUR_18,
        _ => return None,
    })
}

fn is_selector(l: &Letter) -> bool {
    matches!(l.code, 0xfe00..=0xfe0f | 0xe0100..=0xe01ef)
}

impl Job<'_, '_> {
    fn apart(&self, c: char) -> Option<(char, Option<char>)> {
        match (self.plan.kind, c) {
            // Ones that fonts have whole.
            (Kind::Indic, '\u{931}' | '\u{9dc}' | '\u{9dd}' | '\u{b94}') => None,
            (Kind::Khmer, '\u{17be}'..='\u{17c0}' | '\u{17c4}' | '\u{17c5}') => Some(('\u{17c1}', Some(c))),
            _ => unicode::decompose(c),
        }
    }

    fn together(&self, a: char, b: char) -> Option<char> {
        let mark = || matches!(kind(a).general(), general::MC | general::ME | general::MN);
        match self.plan.kind {
            Kind::Indic | Kind::Khmer | Kind::Universal if mark() => None,
            Kind::Indic if (a, b) == ('\u{9af}', '\u{9bc}') => Some('\u{9df}'),
            Kind::Hebrew if !self.plan.has_marks => unicode::compose(a, b).or_else(|| east::compose_hebrew(a, b)),
            _ => unicode::compose(a, b),
        }
    }

    fn put(&mut self, c: char, g: u16) {
        let mut l = *self.b.now();
        l.set(c);
        l.glyph = g;
        self.b.put(l);
    }

    fn keep(&mut self, g: u16) {
        self.b.now().glyph = g;
        self.b.next();
    }

    /// Puts the parts of a letter that the font has. `short`: the biggest ones.
    fn put_parts(&mut self, c: char, short: bool) -> bool {
        let Some((a, b)) = self.apart(c) else { return false };
        let ga = self.glyph(a);
        let b = match b {
            Some(b) => match self.glyph(b) {
                Some(g) => Some((b, g)),
                None => return false,
            },
            None => None,
        };
        if !(ga.is_some() && short) && self.put_parts(a, short) {
        } else if let Some(g) = ga {
            self.put(a, g);
        } else {
            return false;
        }
        if let Some((b, g)) = b {
            self.put(b, g);
        }
        true
    }

    fn part(&mut self, short: bool) {
        let c = self.b.now().letter();
        let g = self.glyph(c);
        if let Some(g) = g.filter(|_| short) {
            return self.keep(g);
        }
        if self.put_parts(c, short) {
            return self.b.skip();
        }
        if let Some(g) = g {
            return self.keep(g);
        }
        if self.b.now().general == general::ZS
            && let (Some(kind), Some(g)) = (space(c), self.glyph(' '))
        {
            self.b.now().order = kind;
            return self.keep(g);
        }
        let hyphen = if c == '\u{2011}' { self.glyph('\u{2010}') } else { None };
        self.keep(hyphen.unwrap_or(0));
    }

    fn left(&self) -> usize {
        self.b.len() - self.b.at
    }

    fn keep_as_is(&mut self) {
        let letter = self.b.now().letter();
        let g = self.glyph(letter).unwrap_or(0);
        self.keep(g);
    }

    /// A letter and what comes with it, where there is something that says
    /// which of its shapes is wanted. `left`: how many come after it.
    fn select(&mut self, left: usize) {
        while self.left() > left {
            let at = self.b.at;
            if self.left() == left + 1 || !is_selector(&self.b.all[at + 1]) {
                self.keep_as_is();
                continue;
            }
            match self.layout.font.variant(self.b.all[at].letter(), self.b.all[at + 1].letter()) {
                Some(g) => {
                    self.b.merge(at, at + 2);
                    self.keep(g);
                    self.b.skip();
                }
                None => {
                    self.keep_as_is();
                    self.keep_as_is();
                }
            }
            while self.left() > left && is_selector(self.b.now()) {
                self.keep_as_is();
            }
        }
    }

    pub fn normalize(&mut self) {
        let kind = self.plan.kind;
        // If the font has a letter whole, that is how it is wanted.
        let always = kind == Kind::Hangul;
        let maybe = !matches!(kind, Kind::Indic | Kind::Khmer | Kind::Myanmar | Kind::Universal);
        let mut simple = true;
        self.b.start();
        while self.b.more() {
            // Up to the letter that has marks. All is counted from the end, that
            // does not move when a letter is put in pieces.
            let all = &self.b.all;
            let mark = (self.b.at + 1..all.len()).find(|i| all[*i].is_mark());
            let left = mark.map_or(0, |i| all.len() - i + 1);
            while self.left() > left {
                self.part(maybe);
            }
            if mark.is_none() {
                break;
            }
            simple = false;
            let all = &self.b.all[self.b.at..];
            let many = 1 + all[1..].iter().take_while(|l| l.is_mark()).count();
            let left = all.len() - many;
            if all[..many].iter().any(is_selector) {
                self.select(left);
            }
            while self.left() > left {
                self.part(always);
            }
        }
        self.b.close();
        if !simple {
            self.order_marks();
        }
        let all = &mut self.b.all;
        // Not there in most texts.
        let last = if self.b.has_silent { all.len() } else { 0 };
        for i in 1..last.saturating_sub(1) {
            // The one that keeps marks from being put in another order: if it
            // does nothing, it is seen as any other.
            if all[i].code == 0x34f {
                let (last, next) = (all[i - 1].mark_order(), all[i + 1].mark_order());
                if next == 0 || last <= next {
                    all[i].flags &= !HIDDEN;
                }
            }
        }
        if !simple && !always {
            self.compose();
        }
    }

    fn order_marks(&mut self) {
        let marks = |a: &Letter, b: &Letter| (a.mark_order() == 0) == (b.mark_order() == 0);
        let kind = self.plan.kind;
        self.b.each(marks, |b, from, to| {
            if b.all[from].mark_order() == 0 || to - from > MARKS {
                return;
            }
            b.sort(from, to, |a, b| a.order > b.order);
            match kind {
                Kind::Arabic => arabic::order_marks(b, from, to),
                Kind::Hebrew => east::order_hebrew(b, from, to),
                _ => {}
            }
        });
    }

    /// Letters with their marks in one, if the font has it.
    fn compose(&mut self) {
        let mut first = 0;
        self.b.start();
        self.b.next();
        while self.b.more() {
            let l = *self.b.now();
            let last = self.b.out - 1;
            if l.is_mark() && (first == last || self.b.all[last].mark_order() < l.mark_order()) {
                let one = self.together(self.b.all[first].letter(), l.letter());
                if let Some((c, g)) = one.and_then(|c| Some((c, self.glyph(c)?))) {
                    self.b.next();
                    self.b.merge_out(first, self.b.out);
                    self.b.out -= 1;
                    self.b.all[first].set(c);
                    self.b.all[first].glyph = g;
                    continue;
                }
            }
            self.b.next();
            if self.b.all[self.b.out - 1].mark_order() == 0 {
                first = self.b.out - 1;
            }
        }
        self.b.close();
    }
}
