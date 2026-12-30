//! The letters of a text on their way to be glyphs.

use std::cell::Cell;
use std::rc::Rc;

/// What the font says a glyph is.
pub const BASE: u16 = 2;
pub const LIGATURE: u16 = 4;
pub const MARK: u16 = 8;
/// What was done to it: put in the place of others, made of many, or one of the
/// many that one was made into.
pub const CHANGED: u16 = 0x10;
pub const JOINED: u16 = 0x20;
pub const SPLIT: u16 = 0x40;
pub const DONE: u16 = 0x70;

/// What the letter was.
pub const SILENT: u8 = 1;
pub const HIDDEN: u8 = 2;
/// It goes with the one before.
pub const GOES_ON: u8 = 4;
pub const NON_JOINER: u8 = 8;
pub const JOINER: u8 = 16;

#[derive(Clone, Copy, Default, Debug)]
pub struct Letter {
    pub code: u32,
    /// The number of the letter of the text it comes from.
    pub cluster: u32,
    /// Which of the features of the font it wants.
    pub mask: u32,
    pub glyph: u16,
    pub class: u16,
    /// Which ligature it is in, and which piece of it a mark goes on.
    pub lig: u8,
    pub syllable: u8,
    pub flags: u8,
    pub general: u8,
    /// The order of the marks of a letter, or which kind of space it is.
    pub order: u8,
    /// What it does in a syllable, and where it goes: of each alphabet.
    pub category: u8,
    pub position: u8,
}

impl Letter {
    #[inline]
    pub fn is(&self, class: u16) -> bool {
        self.class & class != 0
    }
    #[inline]
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
    /// Nothing is painted of it, unless the font made something of it.
    #[inline]
    pub fn is_silent(&self) -> bool {
        self.has(SILENT) && !self.is(CHANGED)
    }
    /// It was joined with others and not divided afterwards.
    pub fn is_joined(&self) -> bool {
        self.class & (JOINED | SPLIT) == JOINED
    }
    pub fn lig(&self) -> u8 {
        self.lig >> 5
    }
    fn is_whole(&self) -> bool {
        self.lig & 0x10 != 0
    }
    /// Which of the pieces, from 1; 0 if it is not a mark of one of them.
    pub fn piece(&self) -> u8 {
        if self.is_whole() { 0 } else { self.lig & 15 }
    }
    pub fn pieces(&self) -> u8 {
        if self.is(LIGATURE) && self.is_whole() { self.lig & 15 } else { 1 }
    }
    pub fn set_whole(&mut self, lig: u8, pieces: u8) {
        self.lig = lig << 5 | 0x10 | pieces & 15;
    }
    pub fn set_piece(&mut self, lig: u8, piece: u8) {
        self.lig = lig << 5 | piece & 15;
    }
}

/// Where a glyph goes, in the units of the font.
#[derive(Clone, Copy, Default, Debug)]
pub struct Place {
    pub advance: i32,
    pub x: i32,
    pub y: i32,
    /// How far the glyph it is put on is, if it is on one.
    pub chain: i16,
    /// It is put on it as letters written without lifting the pen are, and not
    /// as a mark.
    pub pen: bool,
}

/// Which glyphs may be in a set: fast, and wrong only by saying yes.
#[derive(Clone, Copy, Default, Debug)]
pub struct Digest([u64; 3]);

const BY: [u32; 3] = [4, 0, 9];

impl Digest {
    #[inline]
    pub fn add(&mut self, g: u16) {
        for (m, by) in self.0.iter_mut().zip(BY) {
            *m |= 1 << (g >> by & 63);
        }
    }
    pub fn add_range(&mut self, a: u16, b: u16) {
        for (m, by) in self.0.iter_mut().zip(BY) {
            let (a, b) = (a >> by, b >> by);
            if b < a || b - a >= 63 {
                *m = !0;
            } else {
                (a..=b).for_each(|v| *m |= 1 << (v & 63));
            }
        }
    }
    pub fn join(&mut self, o: &Self) {
        self.0.iter_mut().zip(o.0).for_each(|(a, b)| *a |= b);
    }
    #[inline]
    pub fn has(&self, g: u16) -> bool {
        self.0.iter().zip(BY).all(|(m, by)| m >> (g >> by & 63) & 1 != 0)
    }
    #[inline]
    pub fn meets(&self, o: &Self) -> bool {
        self.0.iter().zip(o.0).all(|(a, b)| a & b != 0)
    }
}

/// The letters, with a hole that goes through them while they change: before it
/// what is done, after it what is left. Without changes it has no size.
#[derive(Default)]
pub struct Buffer {
    pub all: Vec<Letter>,
    pub places: Vec<Place>,
    /// Where the hole starts and ends.
    pub out: usize,
    pub at: usize,
    /// How much it may grow, how much may be done and how many letters may be
    /// looked at, for fonts that never end.
    pub most: usize,
    pub work: usize,
    pub steps: Rc<Cell<usize>>,
    pub digest: Digest,
    next_lig: u8,
    pub rtl: bool,
    pub has_silent: bool,
    pub has_broken: bool,
}

impl Buffer {
    pub fn clear(&mut self) {
        let (all, places) = (std::mem::take(&mut self.all), std::mem::take(&mut self.places));
        *self = Self { all, places, ..Self::default() };
        self.all.clear();
        self.places.clear();
    }
    #[inline]
    pub fn len(&self) -> usize {
        self.all.len()
    }
    #[inline]
    pub fn now(&mut self) -> &mut Letter {
        &mut self.all[self.at]
    }
    #[inline]
    pub fn more(&self) -> bool {
        self.at < self.all.len()
    }
    pub fn start(&mut self) {
        (self.out, self.at) = (0, 0);
    }
    /// Go to the next one, and leave this one as it is.
    #[inline]
    pub fn next(&mut self) {
        if self.out != self.at {
            self.all[self.out] = self.all[self.at];
        }
        self.out += 1;
        self.at += 1;
    }
    #[inline]
    pub fn skip(&mut self) {
        self.at += 1;
    }
    /// One more letter, before the ones that are left.
    #[inline]
    pub fn put(&mut self, l: Letter) {
        if self.out == self.at {
            let room = 16 + self.all.len() / 8;
            self.all.splice(self.at..self.at, std::iter::repeat_n(Letter::default(), room));
            self.at += room;
        }
        self.all[self.out] = l;
        self.out += 1;
    }
    /// The end: no hole.
    pub fn close(&mut self) {
        while self.more() {
            self.next();
        }
        self.all.truncate(self.out);
        self.start();
    }
    /// How many there are, without the hole.
    pub fn whole(&self) -> usize {
        self.out + self.all.len() - self.at
    }
    /// Take the hole to a place, counted without it.
    pub fn go(&mut self, to: usize) {
        if self.out == self.at {
            (self.out, self.at) = (to, to);
        } else if to > self.out {
            let n = to - self.out;
            self.all.copy_within(self.at..self.at + n, self.out);
            (self.out, self.at) = (to, self.at + n);
        } else {
            let n = self.out - to;
            self.all.copy_within(to..self.out, self.at - n);
            (self.out, self.at) = (to, self.at - n);
        }
    }

    pub fn new_lig(&mut self) -> u8 {
        self.next_lig = self.next_lig % 7 + 1;
        self.next_lig
    }

    fn least(&self, from: usize, to: usize) -> u32 {
        self.all[from..to].iter().map(|l| l.cluster).min().unwrap_or(0)
    }

    /// These ones are now of the same letters of the text.
    pub fn merge(&mut self, mut from: usize, mut to: usize) {
        if to < from + 2 {
            return;
        }
        let cluster = self.least(from, to);
        let of = |s: &Self, i: usize| s.all[i].cluster;
        if of(self, to - 1) != cluster {
            while to < self.len() && of(self, to - 1) == of(self, to) {
                to += 1;
            }
        }
        if of(self, from) != cluster {
            while self.at < from && of(self, from - 1) == of(self, from) {
                from -= 1;
            }
        }
        let first = of(self, from);
        if self.at == from && first != cluster {
            self.all[..self.out].iter_mut().rev().take_while(|l| l.cluster == first).for_each(|l| l.cluster = cluster);
        }
        self.all[from..to].iter_mut().for_each(|l| l.cluster = cluster);
    }

    /// The same, with the ones that are done.
    pub fn merge_out(&mut self, mut from: usize, mut to: usize) {
        if to < from + 2 {
            return;
        }
        let cluster = self.least(from, to);
        let of = |s: &Self, i: usize| s.all[i].cluster;
        while from > 0 && of(self, from - 1) == of(self, from) {
            from -= 1;
        }
        while to < self.out && of(self, to - 1) == of(self, to) {
            to += 1;
        }
        let last = of(self, to - 1);
        if to == self.out {
            self.all[self.at..].iter_mut().take_while(|l| l.cluster == last).for_each(|l| l.cluster = cluster);
        }
        self.all[from..to].iter_mut().for_each(|l| l.cluster = cluster);
    }

    /// Take this one out: its letters are now of the ones beside it.
    pub fn delete(&mut self) {
        let cluster = self.all[self.at].cluster;
        let next = self.all.get(self.at + 1).map(|l| l.cluster);
        let last = self.out.checked_sub(1).map(|i| self.all[i].cluster);
        if next != Some(cluster) && last != Some(cluster) {
            match last {
                Some(old) => {
                    if cluster < old {
                        let done = self.all[..self.out].iter_mut().rev();
                        done.take_while(|l| l.cluster == old).for_each(|l| l.cluster = cluster);
                    }
                }
                None if next.is_some() => self.merge(self.at, self.at + 2),
                None => {}
            }
        }
        self.skip();
    }

    /// Take out the ones that are so, with their places.
    pub fn delete_all(&mut self, so: impl Fn(&Letter) -> bool) {
        let places = std::mem::take(&mut self.places);
        let mut kept = Vec::with_capacity(places.len());
        self.start();
        while self.more() {
            if so(&self.all[self.at]) {
                self.delete();
            } else {
                kept.push(places[self.at]);
                self.next();
            }
        }
        self.close();
        self.places = kept;
    }

    pub fn reverse(&mut self) {
        self.all.reverse();
        self.places.reverse();
    }

    /// The same order inside of each of what is read as one letter, whose
    /// letters are now one.
    pub fn reverse_graphemes(&mut self) {
        self.start();
        self.each(
            |a, _| a.has(GOES_ON),
            |s, from, to| {
                s.merge(from, to);
                s.all[from..to].reverse();
            },
        );
        self.all.reverse();
    }

    /// Goes over the groups: `with` says if a letter is of the group of the one
    /// before it.
    pub fn each(&mut self, with: impl Fn(&Letter, &Letter) -> bool, mut what: impl FnMut(&mut Self, usize, usize)) {
        let mut from = 0;
        while from < self.len() {
            let mut to = from + 1;
            while to < self.len() && with(&self.all[to], &self.all[to - 1]) {
                to += 1;
            }
            what(self, from, to);
            from = to;
        }
    }

    pub fn each_syllable(&mut self, what: impl FnMut(&mut Self, usize, usize)) {
        self.each(|a, b| a.syllable == b.syllable, what);
    }

    /// Puts marks in order; the ones that move are now one with the ones they
    /// go over.
    pub fn sort(&mut self, from: usize, to: usize, after: impl Fn(&Letter, &Letter) -> bool) {
        for i in from + 1..to {
            let mut j = i;
            while j > from && after(&self.all[j - 1], &self.all[i]) {
                j -= 1;
            }
            if i != j {
                self.merge(j, i + 1);
                self.all[j..=i].rotate_right(1);
            }
        }
    }

    pub fn count_digest(&mut self) {
        self.digest = Digest::default();
        self.all.iter().for_each(|l| self.digest.add(l.glyph));
    }
}
