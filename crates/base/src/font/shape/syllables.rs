//! Alphabets where the letters of a syllable are not written in the order they
//! are said. Here is what they share, and the rules of Khmer and Burmese.

use super::buffer::{Buffer, JOINED, Letter};
use super::plan::{JOINERS, NON_JOINERS, SYLLABLE, Wants};
use super::tables::{self, Machine, indic as k, place, what};
use super::{Job, Kind};

/// They say what to do with the letters that join or not.
pub const BOTH: u8 = JOINERS | NON_JOINERS;

/// Some kinds of letters.
pub const fn set(all: &[u8]) -> u64 {
    let (mut out, mut i) = (0, 0);
    while i < all.len() {
        out |= 1 << all[i];
        i += 1;
    }
    out
}

/// Vowels are here as if they were consonants, and so is what takes the place
/// of one: they never go together.
const CONSONANTS: u64 = set(&[k::C, k::CS, k::RA, k::CM, k::V, k::PLACEHOLDER, k::CIRCLE]);

/// See `tables::KINDS`.
pub fn kind(c: char) -> [u8; 4] {
    tables::KINDS[tables::BLOCKS[crate::unicode::spot(c, &tables::TOPS, &tables::STARTS)] as usize]
}

impl Letter {
    /// It is of one of these kinds, and still is what it was.
    pub fn is_of(&self, set: u64) -> bool {
        !self.is(JOINED) && set >> self.category & 1 != 0
    }
    pub fn is_consonant(&self) -> bool {
        self.is_of(CONSONANTS)
    }
    pub fn syllable_kind(&self) -> u8 {
        self.syllable & 15
    }
}

impl Machine {
    /// The longest syllable of the ones that can start there, and what it is.
    fn longest(&self, all: impl Iterator<Item = u8>) -> (usize, u8) {
        let (mut at, mut best) = (self.start as usize, (1, what::OTHER));
        for (i, kind) in all.enumerate() {
            at = self.next[at * self.kinds + kind as usize] as usize;
            if at == 0 {
                break;
            }
            if self.end[at] != what::NONE {
                best = (i + 1, self.end[at]);
            }
        }
        best
    }
}

/// Gives a number to each syllable, with what it is. `seen`: which letters
/// count, the others are of the syllable they are in.
pub fn part(b: &mut Buffer, m: &Machine, seen: &[usize]) {
    let (mut i, mut number) = (0, 1);
    while i < seen.len() {
        let (n, is) = m.longest(seen[i..].iter().map(|j| b.all[*j].category));
        let to = seen.get(i + n).copied().unwrap_or(b.len());
        b.all[seen[i]..to].iter_mut().for_each(|l| l.syllable = number << 4 | is);
        b.has_broken |= is == what::BROKEN;
        number = number % 15 + 1;
        i += n;
    }
}

impl Job<'_, '_> {
    /// A circle of dots where the letter of a syllable that has none would be.
    /// `first`: what goes before it.
    pub fn put_circles(&mut self, circle: u8, first: Option<u8>, position: u8) -> bool {
        let Some(g) = self.glyph('\u{25cc}').filter(|_| self.b.has_broken) else { return false };
        let b = &mut *self.b;
        b.start();
        let mut last = 0;
        while b.more() {
            let l = *b.now();
            if l.syllable == last || l.syllable_kind() != what::BROKEN {
                b.next();
                continue;
            }
            last = l.syllable;
            while b.more() && b.now().syllable == last && Some(b.now().category) == first {
                b.next();
            }
            let (cluster, mask, syllable) = (l.cluster, l.mask, l.syllable);
            b.put(Letter { cluster, mask, syllable, glyph: g, category: circle, position, ..Letter::default() });
        }
        b.close();
        true
    }

    /// The vowels that together look like another one are parted.
    pub fn part_vowels(&mut self) {
        let wrong = |b: &Buffer| {
            let code = |i: usize| b.all.get(b.at + i).map_or(0, |l| l.code);
            match code(0) {
                0x930 if (code(1), code(2)) == (0x94d, 0x907) => 2,
                a => tables::WRONG.binary_search(&(a, code(1))).is_ok() as usize,
            }
        };
        self.b.start();
        while self.b.more() {
            let n = wrong(self.b);
            (0..n).for_each(|_| self.b.next());
            if n > 0 {
                let (cluster, mask) = (self.b.now().cluster, self.b.now().mask);
                self.b.put(Letter::new('\u{25cc}', cluster as usize, mask));
            }
            self.b.next();
        }
        self.b.close();
    }
}

pub fn clear(job: &mut Job) -> bool {
    job.b.all.iter_mut().for_each(|l| l.syllable = 0);
    false
}

/// The syllables of all the alphabets but the universal ones.
pub fn find(job: &mut Job) -> bool {
    let machine = match job.plan.kind {
        Kind::Khmer => &tables::KHMER,
        Kind::Myanmar => &tables::MYANMAR,
        _ => &tables::INDIC,
    };
    let all: Vec<usize> = (0..job.b.len()).collect();
    part(job.b, machine, &all);
    false
}

/// The vowels that go before the letter are in the order they are read; what
/// goes with each one stays after it.
pub fn turn(all: &mut [Letter], vowels: u64) {
    let is = |l: &Letter| l.position == place::PREM;
    let (Some(from), Some(to)) = (all.iter().position(is), all.iter().rposition(is)) else { return };
    if from == to {
        return;
    }
    all[from..=to].reverse();
    let mut start = from;
    for i in from..=to {
        if vowels >> all[i].category & 1 != 0 {
            all[start..=i].reverse();
            start = i + 1;
        }
    }
}

// --- Khmer

pub fn ask_khmer(w: &mut Wants) {
    w.then(find);
    w.then(order_khmer);
    w.on(b"locl", SYLLABLE);
    w.on(b"ccmp", SYLLABLE);
    for tag in [b"pref", b"blwf", b"abvf", b"pstf", b"cfar"] {
        w.some(tag, BOTH | SYLLABLE);
    }
    w.then(clear);
    for tag in [b"pres", b"abvs", b"blws", b"psts"] {
        w.on(tag, BOTH);
    }
}

fn order_khmer(job: &mut Job) -> bool {
    let changed = job.put_circles(k::CIRCLE, Some(k::REPHA), place::START);
    let mask = |t| job.plan.mask(t);
    let after = mask(b"blwf") | mask(b"abvf") | mask(b"pstf");
    let (pref, cfar) = (mask(b"pref"), mask(b"cfar"));
    job.b.each_syllable(|b, from, to| {
        if !matches!(b.all[from].syllable_kind(), what::CONSONANT | what::BROKEN) {
            return;
        }
        b.all[from + 1..to].iter_mut().for_each(|l| l.mask |= after);
        // How many consonants are written below others.
        let mut below = 0;
        for i in from + 1..to {
            if b.all[i].category == k::H && below <= 2 && i + 1 < to {
                below += 1;
                if b.all[i + 1].category == k::RA {
                    // This one goes around: it starts before all of them.
                    b.all[i..i + 2].iter_mut().for_each(|l| l.mask |= pref);
                    b.merge(from, i + 2);
                    b.all[from..i + 2].rotate_right(2);
                    b.all[i + 2..to].iter_mut().for_each(|l| l.mask |= cfar);
                    below = 2;
                }
            } else if b.all[i].category == k::VPRE {
                b.merge(from, i + 1);
                b.all[from..=i].rotate_right(1);
            }
        }
    });
    changed
}

// --- Burmese

pub fn ask_myanmar(w: &mut Wants) {
    w.then(find);
    w.on(b"locl", SYLLABLE);
    w.on(b"ccmp", SYLLABLE);
    w.then(order_myanmar);
    for tag in [b"rphf", b"pref", b"blwf", b"pstf"] {
        w.on(tag, JOINERS | SYLLABLE);
        w.pause();
    }
    w.then(clear);
    for tag in [b"pres", b"abvs", b"blws", b"psts"] {
        w.on(tag, JOINERS);
    }
}

fn order_myanmar(job: &mut Job) -> bool {
    let changed = job.put_circles(k::CIRCLE, None, place::START);
    job.b.each_syllable(|b, from, to| {
        if !matches!(b.all[from].syllable_kind(), what::CONSONANT | what::BROKEN) {
            return;
        }
        let all = &mut b.all[from..to];
        // The one that goes above the next letter.
        let kinzi = all.len() >= 3 && [all[0], all[1], all[2]].map(|l| l.category) == [k::RA, k::AS, k::H];
        let first = if kinzi { 3 } else { 0 };
        let base = all[first..].iter().position(Letter::is_consonant).map(|i| first + i);
        let base = base.unwrap_or(if kinzi { 0 } else { first });
        for (i, l) in all.iter_mut().enumerate() {
            match i {
                _ if i < first => l.position = place::AFTERMAIN,
                _ if i < base => l.position = place::PREC,
                _ => break,
            }
        }
        let at = base.max(first);
        if let Some(l) = all.get_mut(at) {
            l.position = place::BASE;
        }
        let mut now = place::AFTERMAIN;
        for i in at + 1..all.len() {
            all[i].position = match (all[i].category, now) {
                (k::MR, _) => place::PREC,
                (k::VPRE, _) => place::PREM,
                (k::VS, _) => all[i - 1].position,
                (k::A, place::BELOW) => place::BEFORESUB,
                (kind, place::AFTERMAIN | place::BELOW) => {
                    if kind == k::VBLW {
                        now = place::BELOW;
                    } else if now == place::BELOW {
                        now = place::AFTERSUB;
                    }
                    now
                }
                _ => now,
            };
        }
        b.sort(from, to, |a, b| a.position > b.position);
        turn(&mut b.all[from..to], set(&[k::VPRE]));
    });
    changed
}
