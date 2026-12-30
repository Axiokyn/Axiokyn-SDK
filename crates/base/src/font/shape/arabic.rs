//! Alphabets whose letters are joined: each one has a shape for the start, the
//! middle and the end of a word.

use super::buffer::Buffer;
use super::normal::MARKS;
use super::plan::{INSTEAD, JOINERS, Wants};
use super::tables::join;
use super::{Job, Run, syllables};
use crate::unicode::{general, kind};

/// The ones with their own rules for syllables.
pub const JOINED: [&[u8; 4]; 11] =
    [b"Adlm", b"Chrs", b"Rohg", b"Mand", b"Mani", b"Mong", b"Nkoo", b"Ougr", b"Phag", b"Phlp", b"Sogd"];

/// Alone, at the end (and two that only Syriac has), in the middle (and
/// another of Syriac), and at the start.
const SHAPES: [&[u8; 4]; 7] = [b"isol", b"fina", b"fin2", b"fin3", b"medi", b"med2", b"init"];

pub fn ask(w: &mut Wants, script: [u8; 4]) {
    let arabic = script == *b"Arab";
    w.pause();
    w.on(b"ccmp", JOINERS);
    w.on(b"locl", JOINERS);
    w.pause();
    for s in SHAPES {
        let instead = arabic && !matches!(s[3], b'2' | b'3');
        w.some(s, JOINERS | if instead { INSTEAD } else { 0 });
        w.pause();
    }
    w.on(b"rlig", JOINERS | INSTEAD);
    if arabic {
        w.pause();
    }
    w.on(b"calt", JOINERS);
    if !w.has(b"rclt") {
        w.pause();
    }
    for tag in [b"liga", b"clig", b"mset"] {
        w.on(tag, JOINERS);
    }
}

const ISOL: u8 = 0;
const FINA: u8 = 1;
const FIN2: u8 = 2;
const FIN3: u8 = 3;
const MEDI: u8 = 4;
const MED2: u8 = 5;
const INIT: u8 = 6;
const NO: u8 = 7;

/// For what came before and how a letter is joined: the shape the last one now
/// has, the one of this one, and what comes before the next.
const STATES: [[(u8, u8, u8); 6]; 7] = [
    [(NO, NO, 0), (NO, ISOL, 2), (NO, ISOL, 1), (NO, ISOL, 2), (NO, ISOL, 1), (NO, ISOL, 6)],
    [(NO, NO, 0), (NO, ISOL, 2), (NO, ISOL, 1), (NO, ISOL, 2), (NO, FIN2, 5), (NO, ISOL, 6)],
    [(NO, NO, 0), (NO, ISOL, 2), (INIT, FINA, 1), (INIT, FINA, 3), (INIT, FINA, 4), (INIT, FINA, 6)],
    [(NO, NO, 0), (NO, ISOL, 2), (MEDI, FINA, 1), (MEDI, FINA, 3), (MEDI, FINA, 4), (MEDI, FINA, 6)],
    [(NO, NO, 0), (NO, ISOL, 2), (MED2, ISOL, 1), (MED2, ISOL, 2), (MED2, FIN2, 5), (MED2, ISOL, 6)],
    [(NO, NO, 0), (NO, ISOL, 2), (ISOL, ISOL, 1), (ISOL, ISOL, 2), (ISOL, FIN2, 5), (ISOL, ISOL, 6)],
    [(NO, NO, 0), (NO, ISOL, 2), (NO, ISOL, 1), (NO, ISOL, 2), (NO, FIN3, 5), (NO, ISOL, 6)],
];

/// How a letter is joined with the ones beside it.
fn joins(c: char, general: u8) -> u8 {
    match syllables::kind(c)[0] {
        join::UNKNOWN if matches!(general, general::MN | general::ME | general::CF) => join::THROUGH,
        join::UNKNOWN => join::NONE,
        n => n,
    }
}

impl Job<'_, '_> {
    pub fn join(&mut self, run: &Run) {
        let of = |c: char| Some(joins(c, kind(c).general())).filter(|j| *j != join::THROUGH);
        let mut state = run.before.chars().rev().find_map(of).map_or(0, |j| STATES[0][j as usize].2);
        let mut last: Option<usize> = None;
        let all = &mut self.b.all;
        for i in 0..all.len() {
            let j = joins(all[i].letter(), all[i].general);
            if j == join::THROUGH {
                all[i].position = NO;
                continue;
            }
            let (before, this, next) = STATES[state as usize][j as usize];
            if let Some(k) = last.filter(|_| before != NO) {
                all[k].position = before;
            }
            (all[i].position, last, state) = (this, Some(i), next);
        }
        if let (Some(j), Some(k)) = (run.after.chars().find_map(of), last) {
            let before = STATES[state as usize][j as usize].0;
            if before != NO {
                all[k].position = before;
            }
        }
        if self.plan.script == *b"Mong" {
            // What says which shape is wanted goes as its letter.
            for i in 1..all.len() {
                if matches!(all[i].code, 0x180b..=0x180d | 0x180f) {
                    all[i].position = all[i - 1].position;
                }
            }
        }
        let masks = SHAPES.map(|s| self.plan.mask(s));
        for l in all.iter_mut().filter(|l| l.position != NO) {
            l.mask |= masks[l.position as usize];
        }
    }
}

/// The marks that say something of the letter go before the vowels.
pub fn order_marks(b: &mut Buffer, mut from: usize, to: usize) {
    let first = |c: u32| {
        matches!(
            c,
            0x654 | 0x655 | 0x658 | 0x6dc | 0x6e3 | 0x6e7 | 0x6e8 | 0x8ca | 0x8cb | 0x8cd..=0x8cf | 0x8d3 | 0x8f3
        )
    };
    let mut i = from;
    for (order, now) in [(220, 25), (230, 26)] {
        while i < to && b.all[i].order < order {
            i += 1;
        }
        let n = b.all[i..to].iter().take_while(|l| l.order == order && first(l.code)).count();
        if n == 0 {
            continue;
        }
        debug_assert!(n <= MARKS);
        b.merge(from, i + n);
        b.all[from..i + n].rotate_right(n);
        b.all[from..from + n].iter_mut().for_each(|l| l.order = now);
        from += n;
        i += n;
    }
}
