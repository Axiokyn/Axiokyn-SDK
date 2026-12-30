//! Hebrew, Thai, Lao and Korean: what they need besides what their fonts say.

use super::Job;
use super::buffer::{Buffer, Letter};
use super::plan::Wants;
use crate::unicode::{self, general};

/// A letter of Hebrew with its point in one, in fonts that do not say where the
/// points go.
pub fn compose_hebrew(a: char, b: char) -> Option<char> {
    const DAGESH: [u32; 27] = [
        0xfb30, 0xfb31, 0xfb32, 0xfb33, 0xfb34, 0xfb35, 0xfb36, 0, 0xfb38, 0xfb39, 0xfb3a, 0xfb3b, 0xfb3c, 0, 0xfb3e,
        0, 0xfb40, 0xfb41, 0, 0xfb43, 0xfb44, 0, 0xfb46, 0xfb47, 0xfb48, 0xfb49, 0xfb4a,
    ];
    let one = match (b as u32, a as u32) {
        (0x5b4, 0x5d9) => 0xfb1d,
        (0x5b7, 0x5d9) => 0xfb1f,
        (0x5b7, 0x5d0) => 0xfb2e,
        (0x5b8, 0x5d0) => 0xfb2f,
        (0x5b9, 0x5d5) => 0xfb4b,
        (0x5bc, a @ 0x5d0..=0x5ea) => DAGESH[a as usize - 0x5d0],
        (0x5bc, 0xfb2a) | (0x5c1, 0xfb49) => 0xfb2c,
        (0x5bc, 0xfb2b) | (0x5c2, 0xfb49) => 0xfb2d,
        (0x5bf, 0x5d1) => 0xfb4c,
        (0x5bf, 0x5db) => 0xfb4d,
        (0x5bf, 0x5e4) => 0xfb4e,
        (0x5c1, 0x5e9) => 0xfb2a,
        (0x5c2, 0x5e9) => 0xfb2b,
        _ => 0,
    };
    char::from_u32(one).filter(|c| *c != '\0')
}

/// A point below, after the vowel it is with.
pub fn order_hebrew(b: &mut Buffer, from: usize, to: usize) {
    for i in from + 2..to {
        let order = [i - 2, i - 1, i].map(|i| b.all[i].order);
        if matches!(order, [20 | 21, 22 | 23, 25 | 220]) {
            b.merge(i - 1, i + 1);
            b.all.swap(i - 1, i);
            return;
        }
    }
}

/// The parts of a Korean syllable: how it starts, its vowel and how it ends.
const PARTS: [&[u8; 4]; 3] = [b"ljmo", b"vjmo", b"tjmo"];

pub fn ask_hangul(w: &mut Wants) {
    PARTS.iter().for_each(|p| w.some(p, 0));
}

fn is_first(c: u32) -> bool {
    matches!(c, 0x1100..=0x115f | 0xa960..=0xa97c)
}
fn is_vowel(c: u32) -> bool {
    matches!(c, 0x1160..=0x11a7 | 0xd7b0..=0xd7c6)
}
fn is_last(c: u32) -> bool {
    matches!(c, 0x11a8..=0x11ff | 0xd7cb..=0xd7fb)
}

impl Job<'_, '_> {
    /// Thai and Lao: the vowel AM is a mark and a letter, and the mark goes
    /// before the tones.
    pub fn split_am(&mut self) {
        self.b.start();
        while self.b.more() {
            let l = *self.b.now();
            if l.code & !0x80 != 0xe33 {
                self.b.next();
                continue;
            }
            // Only its class is the one of a mark.
            let circle = Letter { code: l.code - 0xe33 + 0xe4d, general: general::MN, ..l };
            self.b.put(circle);
            self.b.now().code = l.code - 1;
            self.b.next();
            let to = self.b.out;
            let above = |l: &&Letter| matches!(l.code & !0x80, 0xe31 | 0xe34..=0xe37 | 0xe3b | 0xe47..=0xe4e);
            let marks = self.b.all[..to - 2].iter().rev().take_while(above).count();
            if marks > 0 {
                let from = to - 2 - marks;
                self.b.merge_out(from, to);
                self.b.all[from..to - 1].rotate_right(1);
            }
        }
        self.b.close();
    }

    /// Puts other letters in the place of the next `n`.
    fn instead(&mut self, n: usize, others: &[u32]) {
        self.b.merge(self.b.at, self.b.at + n);
        let l = *self.b.now();
        others.iter().for_each(|c| self.b.put(Letter { code: *c, ..l }));
        self.b.at += n;
    }

    /// Korean: each syllable in one letter if the font has it, and if not all
    /// of it in its parts.
    pub fn join_syllables(&mut self) {
        let has = |s: &Self, c: u32| char::from_u32(c).is_some_and(|c| s.glyph(c).is_some());
        // The last syllable, for the tones, which are written before it.
        let mut last = 0..0;
        self.b.start();
        while self.b.more() {
            let l = *self.b.now();
            let code = |i: usize| self.b.all.get(self.b.at + i).map_or(0, |l| l.code);
            let (u, next, third) = (l.code, code(1), code(2));
            if matches!(u, 0x302e..=0x302f) {
                let thin = self.glyph(l.letter()).is_some_and(|g| self.width(g) == 0);
                if !last.is_empty() && last.end == self.b.out {
                    self.b.next();
                    if !thin {
                        self.b.all[last.start..=last.end].rotate_right(1);
                    }
                } else if has(self, 0x25cc) {
                    self.instead(1, &if thin { [0x25cc, u] } else { [u, 0x25cc] });
                } else {
                    self.b.next();
                }
                last = self.b.out..self.b.out;
                continue;
            }
            let from = self.b.out;
            // How many letters it has at the end, each with its feature.
            let mut parts = 0;
            if is_first(u) && is_vowel(next) {
                let end = if is_last(third) { char::from_u32(third) } else { None };
                let two = char::from_u32(next).and_then(|v| unicode::compose(l.letter(), v));
                let whole = match end {
                    Some(t) => two.and_then(|s| unicode::compose(s, t)),
                    None => two,
                };
                let n = 2 + end.is_some() as usize;
                if let Some(s) = whole.filter(|s| self.glyph(*s).is_some()) {
                    self.instead(n, &[s as u32]);
                    last = from..from + 1;
                    continue;
                }
                parts = n;
                (0..n).for_each(|_| self.b.next());
            } else if let Some((first, Some(second))) =
                unicode::decompose(l.letter()).filter(|_| (0xac00..0xd7a4).contains(&u))
            {
                let mine = has(self, u);
                let open = !(0xac00..0xd7a4).contains(&(first as u32));
                let more = char::from_u32(next).and_then(|t| unicode::compose(l.letter(), t)).filter(|_| open);
                if let Some(s) = more.filter(|s| self.glyph(*s).is_some()) {
                    self.instead(2, &[s as u32]);
                    last = from..from + 1;
                    continue;
                }
                if !mine || open && is_last(next) {
                    let all = match unicode::decompose(first) {
                        Some((l, Some(v))) if !open => vec![l as u32, v as u32, second as u32],
                        _ => vec![first as u32, second as u32],
                    };
                    if all.iter().all(|c| has(self, *c)) {
                        self.instead(1, &all);
                        parts = all.len();
                        if mine && open {
                            self.b.next();
                            parts += 1;
                        }
                    }
                }
                if parts == 0 {
                    if mine {
                        last = from..from + 1;
                    }
                    self.b.next();
                    continue;
                }
            } else {
                self.b.next();
                continue;
            }
            last = from..from + parts;
            for (l, i) in self.b.all[last.clone()].iter_mut().zip(1..) {
                l.category = i;
            }
        }
        self.b.close();
    }

    pub fn hangul_masks(&mut self) {
        let masks = PARTS.map(|p| self.plan.mask(p));
        for l in self.b.all.iter_mut().filter(|l| l.category > 0) {
            l.mask |= masks[l.category as usize - 1];
        }
    }
}
