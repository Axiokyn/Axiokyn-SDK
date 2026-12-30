//! The rules of nine alphabets of India, whose fonts say how to join the
//! letters but not where each piece goes.

use super::Job;
use super::apply::would;
use super::buffer::{Buffer, CHANGED, JOINED, Letter, SPLIT};
use super::layout::{Layout, Table};
use super::plan::{Plan, SYLLABLE, Wants};
use super::syllables::{self, BOTH, clear, set, turn};
use super::tables::{indic as k, place, what};
use crate::unicode::general;

const JOINERS: u64 = set(&[k::ZWJ, k::ZWNJ]);
const VOWELS: u64 = set(&[k::M, k::MPST]);
const HALANT: u64 = set(&[k::H]);

/// How the r that goes above the next letter is written: with what takes its
/// vowel off, with that and a joiner, or it is a letter.
#[derive(Clone, Copy, PartialEq)]
enum Repha {
    Two,
    Three,
    Letter,
}

/// The features that only some of the letters have.
#[derive(Default)]
struct Masks {
    rphf: u32,
    pref: u32,
    blwf: u32,
    abvf: u32,
    half: u32,
    pstf: u32,
    init: u32,
}

/// What is known of an alphabet with a font.
pub struct Known {
    script: [u8; 4],
    /// What takes the vowel off a letter.
    halant: Option<u16>,
    /// The font follows the first rules there were.
    old: bool,
    /// The rules see nothing around the letters.
    alone: bool,
    repha: Repha,
    repha_at: u8,
    /// The letters before the main one can go below too.
    below_first: bool,
    masks: Masks,
}

pub fn ask(w: &mut Wants) {
    w.then(syllables::find);
    w.on(b"locl", SYLLABLE);
    w.on(b"ccmp", SYLLABLE);
    w.then(first_order);
    let all = [b"nukt", b"akhn", b"rphf", b"rkrf", b"pref", b"blwf", b"abvf", b"half", b"pstf", b"vatu", b"cjct"];
    for tag in all {
        if matches!(tag, b"nukt" | b"akhn" | b"rkrf" | b"vatu" | b"cjct") {
            w.on(tag, BOTH | SYLLABLE);
        } else {
            w.some(tag, BOTH | SYLLABLE);
        }
        w.pause();
    }
    w.then(last_order);
    w.some(b"init", BOTH | SYLLABLE);
    for tag in [b"pres", b"abvs", b"blws", b"psts", b"haln"] {
        w.on(tag, BOTH | SYLLABLE);
    }
}

pub fn change(w: &mut Wants) {
    w.off(b"liga");
    w.then(clear);
}

impl Known {
    /// `name`: the one the alphabet has in the font.
    pub fn new(plan: &Plan, layout: &Layout, name: Option<[u8; 4]>) -> Self {
        let (halant, repha_at) = match &plan.script {
            b"Beng" => ('\u{9cd}', place::AFTERSUB),
            b"Guru" => ('\u{a4d}', place::BEFORESUB),
            b"Gujr" => ('\u{acd}', place::BEFOREPOST),
            b"Orya" => ('\u{b4d}', place::AFTERMAIN),
            b"Taml" => ('\u{bcd}', place::AFTERPOST),
            b"Telu" => ('\u{c4d}', place::AFTERPOST),
            b"Knda" => ('\u{ccd}', place::AFTERPOST),
            b"Mlym" => ('\u{d4d}', place::AFTERMAIN),
            _ => ('\u{94d}', place::BEFOREPOST),
        };
        let old = name.is_none_or(|n| n[3] != b'2');
        let mask = |t| plan.mask(t);
        Self {
            script: plan.script,
            halant: layout.font.glyph(halant),
            old,
            alone: old && plan.script != *b"Mlym",
            repha: match &plan.script {
                b"Telu" => Repha::Three,
                b"Mlym" => Repha::Letter,
                _ => Repha::Two,
            },
            repha_at,
            below_first: !matches!(&plan.script, b"Telu" | b"Knda"),
            masks: Masks {
                rphf: mask(b"rphf"),
                pref: mask(b"pref"),
                blwf: mask(b"blwf"),
                abvf: mask(b"abvf"),
                half: mask(b"half"),
                pstf: mask(b"pstf"),
                init: mask(b"init"),
            },
        }
    }

    fn is(&self, script: &[u8; 4]) -> bool {
        self.script == *script
    }
}

/// The first change, before the font says anything of the shapes: what goes
/// before the letter is taken there, and each letter gets its features.
fn first_order(job: &mut Job) -> bool {
    let (Some(known), Some(table)) = (&job.plan.indic, &job.layout.gsub) else { return false };
    let own = Own { known, plan: job.plan, table };
    if let Some(halant) = known.halant {
        for l in job.b.all.iter_mut().filter(|l| l.position == place::BASE) {
            l.position = own.side(l.glyph, halant);
        }
    }
    let changed = job.put_circles(k::CIRCLE, Some(k::REPHA), place::END);
    job.b.each_syllable(|b, from, to| {
        if matches!(b.all[from].syllable_kind(), what::CONSONANT | what::VOWEL | what::ALONE | what::BROKEN) {
            own.order(b, from, to);
        }
    });
    changed
}

/// The letters `from..to` of a syllable, one of them in another place, and the
/// ones between go one to the other side.
fn carry(b: &mut Buffer, from: usize, to: usize) {
    if from < to {
        b.all[from..=to].rotate_left(1);
    } else {
        b.all[to..=from].rotate_right(1);
    }
}

struct Own<'s, 'a> {
    known: &'s Known,
    plan: &'s Plan,
    table: &'s Table<'a>,
}

impl Own<'_, '_> {
    /// If the font has a shape for these together, in a feature.
    fn has(&self, tag: &[u8; 4], glyphs: &[u16]) -> bool {
        self.plan.any_lookup(self.table, tag, |l| would(self.table, l as usize, glyphs, self.known.alone))
    }

    /// Where a consonant goes if it is not the main one. In the first rules
    /// what takes the vowel off was after it, and many fonts still say it so.
    fn side(&self, g: u16, halant: u16) -> u8 {
        let has = |tag| self.has(tag, &[halant, g]) || self.has(tag, &[g, halant]);
        match () {
            () if has(b"blwf") || has(b"vatu") => place::BELOW,
            () if has(b"pstf") || has(b"pref") => place::POST,
            () => place::BASE,
        }
    }

    /// The main consonant: the last one that is not written below or after
    /// another. And if the syllable starts with an r that goes above it.
    fn base(&self, all: &[Letter]) -> (usize, bool) {
        let known = self.known;
        let joiners = |from: usize| from + all[from..].iter().take_while(|l| l.is_of(JOINERS)).count();
        let (mut base, mut first, mut repha) = (all.len(), 0, false);
        let two = known.repha == Repha::Two && all.get(2).is_some_and(|l| !l.is_of(JOINERS));
        let three = known.repha == Repha::Three && all.get(2).is_some_and(|l| l.category == k::ZWJ);
        if known.masks.rphf != 0 && (two || three) {
            let glyphs = [all[0].glyph, all[1].glyph, all[2].glyph];
            repha = self.has(b"rphf", &glyphs[..2]) || three && self.has(b"rphf", &glyphs);
            first = if repha { joiners(2) } else { 0 };
        } else if known.repha == Repha::Letter && all[0].category == k::REPHA {
            (repha, first) = (true, joiners(1));
        }
        if repha {
            base = 0;
        }
        let mut below = false;
        for i in (0..all.len()).rev() {
            let l = &all[i];
            if l.is_consonant() {
                base = i;
                if l.position != place::BELOW && (l.position != place::POST || below) {
                    break;
                }
                below |= l.position == place::BELOW;
            } else if i > 0 && l.category == k::ZWJ && all[i - 1].category == k::H {
                // It asks for the shape of half a letter.
                break;
            }
            if i <= first {
                break;
            }
        }
        // Without another consonant the r is the main one.
        (base, repha && !(base == 0 && first <= 2))
    }

    fn order(&self, b: &mut Buffer, from: usize, to: usize) {
        let known = self.known;
        let kinds = |all: &[Letter]| all.iter().take(3).map(|l| l.category).eq([k::RA, k::H, k::ZWJ]);
        if known.is(b"Knda") && kinds(&b.all[from..to]) && !b.all[from..from + 3].iter().any(|l| l.is(JOINED)) {
            b.merge(from + 1, from + 3);
            b.all.swap(from + 1, from + 2);
        }
        let all = &mut b.all[from..to];
        let (mut base, repha) = self.base(all);
        all[..base].iter_mut().for_each(|l| l.position = l.position.min(place::PREC));
        if let Some(l) = all.get_mut(base) {
            l.position = place::BASE;
        }
        if repha {
            all[0].position = place::REPH;
        }
        if known.old {
            self.move_halant(all, base);
        }
        place_marks(all);
        // What is between two consonants after the main one is of the second.
        let mut last = base;
        for i in base + 1..all.len() {
            if all[i].is_consonant() {
                let position = all[i].position;
                let between = all[last + 1..i].iter_mut().filter(|l| l.position < place::SMVD);
                between.for_each(|l| l.position = position);
                last = i;
            } else if VOWELS >> all[i].category & 1 != 0 {
                last = i;
            }
        }
        // In order. Where each one was is in the place of its syllable, only for
        // now: what was moved is of the same letters of the text.
        let syllable = all[0].syllable;
        all.iter_mut().enumerate().for_each(|(i, l)| l.syllable = i as u8);
        all.sort_by_key(|l| l.position);
        base = all.iter().position(|l| l.position == place::BASE).unwrap_or(all.len());
        turn(&mut all[..base], VOWELS);
        if known.old || to - from > 127 {
            b.merge(from + base, to);
        } else {
            merge_moved(b, from, to, base);
        }
        b.all[from..to].iter_mut().for_each(|l| l.syllable = syllable);
        self.give(&mut b.all[from..to], base);
    }

    /// Fonts of the first rules want it after the last consonant.
    fn move_halant(&self, all: &mut [Letter], base: usize) {
        let one = self.known.is(b"Knda");
        let Some(i) = (base + 1..all.len()).find(|i| all[*i].category == k::H) else { return };
        let stop = |j: &usize| all[*j].is_consonant() || one && all[*j].category == k::H;
        if let Some(j) = (i + 1..all.len()).rev().find(stop).filter(|j| all[*j].category != k::H) {
            all[i..=j].rotate_left(1);
        }
    }

    /// The features of each letter, once they are in order.
    fn give(&self, all: &mut [Letter], base: usize) {
        let (known, m) = (self.known, &self.known.masks);
        all.iter_mut().take_while(|l| l.position == place::REPH).for_each(|l| l.mask |= m.rphf);
        let before = m.half | if !known.old && known.below_first { m.blwf } else { 0 };
        all[..base].iter_mut().for_each(|l| l.mask |= before);
        all.iter_mut().skip(base + 1).for_each(|l| l.mask |= m.blwf | m.abvf | m.pstf);
        if known.old && known.is(b"Deva") {
            // An r after another consonant can go below it before the main one
            // too, unless it is said with a joiner that it does not.
            for i in 0..base.saturating_sub(1) {
                let here = all[i].category == k::RA && all[i + 1].category == k::H;
                if here && (i + 2 == base || all[i + 2].category != k::ZWJ) {
                    all[i..i + 2].iter_mut().for_each(|l| l.mask |= m.blwf);
                }
            }
        }
        if m.pref != 0 && base + 2 < all.len() {
            let is = |i: &usize| self.has(b"pref", &[all[*i].glyph, all[i + 1].glyph]);
            if let Some(i) = (base + 1..all.len() - 1).find(is) {
                all[i..i + 2].iter_mut().for_each(|l| l.mask |= m.pref);
            }
        }
        // What does not let join does not let the ones before it be a half.
        for i in 1..all.len() {
            if all[i].is_of(set(&[k::ZWNJ])) {
                for j in (0..i).rev() {
                    all[j].mask &= !m.half;
                    if all[j].is_consonant() {
                        break;
                    }
                }
            }
        }
    }
}

/// Marks go with what is before them.
fn place_marks(all: &mut [Letter]) {
    const WITH: u64 = set(&[k::ZWJ, k::ZWNJ, k::N, k::RS, k::CM, k::H]);
    let mut last = place::START;
    for i in 0..all.len() {
        let kind = all[i].category;
        if WITH >> kind & 1 != 0 {
            all[i].position = last;
            if kind == k::H && last == place::PREM {
                // But not with a vowel that goes before the letter.
                if let Some(l) = all[..i].iter().rev().find(|l| l.position != place::PREM) {
                    all[i].position = l.position;
                }
            }
        } else if all[i].position != place::SMVD {
            if kind == k::MPST && i > 0 && all[i - 1].category == k::SM {
                all[i - 1].position = all[i].position;
            }
            last = all[i].position;
        }
    }
}

/// Goes over the letters that were moved among them.
fn merge_moved(b: &mut Buffer, from: usize, to: usize, base: usize) {
    const DONE: u8 = 255;
    let was = |l: &Letter| from + l.syllable as usize;
    for i in from + base..to {
        if b.all[i].syllable == DONE {
            continue;
        }
        let (mut least, mut most, mut j) = (i, i, was(&b.all[i]));
        while j != i {
            (least, most) = (least.min(j), most.max(j));
            let next = was(&b.all[j]);
            b.all[j].syllable = DONE;
            j = next;
        }
        b.merge(least.max(from + base), most + 1);
    }
}

/// The last change, once the shapes are known: what goes before and above the
/// letter goes to its last place.
fn last_order(job: &mut Job) -> bool {
    let Some(known) = &job.plan.indic else { return false };
    job.b.each_syllable(|b, from, to| known.last_order(b, from, to));
    false
}

impl Known {
    fn last_order(&self, b: &mut Buffer, from: usize, to: usize) {
        if let Some(halant) = self.halant {
            for l in b.all[from..to].iter_mut().filter(|l| l.glyph == halant && l.is(JOINED) && l.is(SPLIT)) {
                l.category = k::H;
                l.class &= !(JOINED | SPLIT);
            }
        }
        let mut pref = self.masks.pref != 0;
        let mut base = self.find_base(&mut b.all[..to], from, &mut pref);
        if from + 1 < to && from < base {
            self.move_vowels(b, from, to, &mut base);
        }
        let first = &b.all[from];
        let whole = first.category == k::REPHA;
        if from + 1 < to && first.position == place::REPH && whole != first.is_joined() {
            let at = self.repha_place(&b.all[..to], from, base);
            b.merge(from, at + 1);
            carry(b, from, at);
            if from < base && base <= at {
                base -= 1;
            }
        }
        if pref {
            self.move_consonant(b, from, to, base);
        }
        if b.all[from].position == place::PREM {
            // The first of a word is another one in some fonts.
            let inside = |l: &Letter| matches!(l.general, general::CF..=general::MN);
            if from == 0 || !inside(&b.all[from - 1]) {
                b.all[from].mask |= self.masks.init;
            }
        }
    }

    /// Where the main consonant is now. `pref`: if there may be one that goes
    /// before it.
    fn find_base(&self, all: &mut [Letter], from: usize, pref: &mut bool) -> usize {
        let to = all.len();
        let mut base = (from..to).find(|i| all[*i].position >= place::BASE).unwrap_or(to);
        if base < to {
            if *pref {
                let mine = (base + 1..to).find(|i| all[*i].mask & self.masks.pref != 0);
                if let Some(i) = mine.filter(|i| !(all[*i].is(CHANGED) && all[*i].is_joined())) {
                    // It did not become anything: the main one is here.
                    base = i + all[i..].iter().take_while(|l| l.is_of(HALANT)).count();
                    if base < to {
                        all[base].position = place::BASE;
                    }
                    *pref = false;
                }
            }
            if self.is(b"Mlym") {
                base = skip_below(all, base);
            }
            if from < base && base < to && all[base].position > place::BASE {
                base -= 1;
            }
        }
        if base == to && from < base && all[base - 1].is_of(set(&[k::ZWJ])) {
            base -= 1;
        }
        while base < to && from < base && all[base].is_of(set(&[k::N, k::H])) {
            base -= 1;
        }
        base
    }

    /// Malayalam and Tamil have no halves of letters.
    fn has_halves(&self) -> bool {
        !self.is(b"Mlym") && !self.is(b"Taml")
    }

    /// The vowels that go before the letter go beside it, after the ones that
    /// lost their vowel and are not joined.
    fn move_vowels(&self, b: &mut Buffer, from: usize, to: usize, base: &mut usize) {
        let all = &b.all;
        let mut at = if *base == to { *base - 2 } else { *base - 1 };
        if self.has_halves() {
            loop {
                while at > from && !all[at].is_of(VOWELS | HALANT) {
                    at -= 1;
                }
                if !all[at].is_of(HALANT) || all[at].position == place::PREM {
                    at = from;
                } else if at + 1 < to && all[at + 1].category == k::ZWJ && at > from {
                    at -= 1;
                    continue;
                }
                break;
            }
        }
        if from < at && all[at].position != place::PREM {
            for i in (from..at).rev() {
                if b.all[i].position != place::PREM {
                    continue;
                }
                if i < *base && *base <= at {
                    *base -= 1;
                }
                carry(b, i, at);
                b.merge(at, to.min(*base + 1));
                at -= 1;
            }
        } else if let Some(i) = (from..*base).find(|i| all[*i].position == place::PREM) {
            b.merge(i, to.min(*base + 1));
        }
    }

    /// Where the r that goes above the letter goes among the others.
    fn repha_place(&self, all: &[Letter], from: usize, base: usize) -> usize {
        let to = all.len();
        // After the first one without its vowel that is not joined.
        let halant = (from + 1..base).find(|i| all[*i].is_of(HALANT));
        let halant = halant.map(|i| if i + 1 < base && all[i + 1].is_of(JOINERS) { i + 1 } else { i });
        if let Some(i) = halant {
            return i;
        }
        let while_ =
            |so: &dyn Fn(u8) -> bool| base + all[(base + 1).min(to)..].iter().take_while(|l| so(l.position)).count();
        let at = match self.repha_at {
            place::AFTERMAIN => while_(&|p| p <= place::AFTERMAIN),
            place::AFTERSUB => while_(&|p| !matches!(p, place::POST | place::AFTERPOST | place::SMVD)),
            _ => to,
        };
        if at < to {
            return at;
        }
        // At the end, but before the marks of all the syllable.
        let mut at = to - 1;
        while at > from && all[at].position == place::SMVD {
            at -= 1;
        }
        if all[at].is_of(HALANT) {
            let vowels = all[(base + 1).min(at)..at].iter().filter(|l| VOWELS >> l.category & 1 != 0).count();
            at -= vowels;
        }
        at
    }

    /// The consonant that goes before the main one.
    fn move_consonant(&self, b: &mut Buffer, from: usize, to: usize, base: usize) {
        let mine = (base + 1..to).find(|i| b.all[*i].mask & self.masks.pref != 0);
        let Some(i) = mine.filter(|i| b.all[*i].is_joined()) else { return };
        let mut at = base;
        if self.has_halves() {
            while at > from && !b.all[at - 1].is_of(VOWELS | HALANT) {
                at -= 1;
            }
        }
        if at > from && b.all[at - 1].is_of(HALANT) && at < to && b.all[at].is_of(JOINERS) {
            at += 1;
        }
        b.merge(at, i + 1);
        carry(b, i, at);
    }
}

/// Malayalam: the consonants that would go below, if they do not, are the main
/// one.
fn skip_below(all: &mut [Letter], mut base: usize) -> usize {
    let to = all.len();
    let joiners = |all: &[Letter], i: usize| i + all[i.min(to)..].iter().take_while(|l| l.is_of(JOINERS)).count();
    let mut i = base + 1;
    while i < to {
        i = joiners(all, i);
        if i == to || !all[i].is_of(HALANT) {
            break;
        }
        i = joiners(all, i + 1);
        if i < to && all[i].is_consonant() && all[i].position == place::BELOW {
            base = i;
            all[base].position = place::BASE;
        }
        i += 1;
    }
    base
}
