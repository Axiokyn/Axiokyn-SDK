//! What a lookup does to the letters: to put glyphs in the place of others, and
//! to move them.

use super::buffer::{BASE, Buffer, CHANGED, DONE, JOINED, LIGATURE, Letter, MARK, SPLIT};
use super::layout::{Layout, Lookup, NO_MARKS, Part, RIGHT_TO_LEFT, Table};
use crate::font::Data;
use crate::unicode::general;
use std::cell::Cell;

/// How many letters a rule can look at, and how many lookups can be one inside
/// of another.
const LONG: usize = 64;
const DEEP: u8 = 64;

/// The letters a rule found, and where the last one ends.
struct Found {
    at: [u32; LONG],
    end: usize,
    pieces: u8,
}

/// Which letters a rule goes over without seeing them.
#[derive(Clone, Copy)]
struct Seen {
    flags: u32,
    mask: u32,
    non_joiners: bool,
    joiners: bool,
    hidden: bool,
    syllable: u8,
}

#[derive(Clone, Copy, PartialEq)]
enum Met {
    Yes,
    No,
    /// Go on to the next one.
    Over,
}

/// What the numbers of a rule are.
#[derive(Clone, Copy)]
enum Like<'a> {
    Glyph,
    Class(Data<'a>),
    /// Where there is a list of them, from the start of this.
    List(Data<'a>),
}

impl Like<'_> {
    #[inline]
    fn is(self, value: Option<u16>, g: u16) -> bool {
        match (self, value) {
            (Self::Glyph, Some(v)) => v == g,
            (Self::Class(t), Some(v)) => t.class(g) == v,
            (Self::List(t), Some(v)) => v > 0 && t.from(v as usize).and_then(|t| t.covers(g)).is_some(),
            _ => false,
        }
    }
}

/// Some numbers of a rule.
type Values<'a> = (Data<'a>, usize);

/// What has to be there, and what is then done.
#[derive(Clone, Copy)]
struct Rule<'a> {
    before: Values<'a>,
    /// Without the first one, that is already known to be right.
    here: Values<'a>,
    after: Values<'a>,
    then: Values<'a>,
}

type Likes<'a> = [Like<'a>; 3];

impl<'a> Rule<'a> {
    /// `d`: from the numbers before, or from the ones here if it has no others.
    /// `whole`: the first of the ones here is also written.
    fn read(d: Data<'a>, chain: bool, whole: bool) -> Option<Self> {
        let none = (Data::default(), 0);
        if !chain {
            let (n, then) = (d.u16(0)?.checked_sub(1)? as usize, d.u16(2)? as usize);
            let from = 4 + whole as usize * 2;
            return Some(Self {
                before: none,
                here: (d.from(from)?, n),
                after: none,
                then: (d.from(from + n * 2)?, then),
            });
        }
        let list = |at: usize| Some(((d.from(at + 2)?, d.u16(at)? as usize), at + 2 + d.u16(at)? as usize * 2));
        let (before, at) = list(0)?;
        let n = d.u16(at)?.checked_sub(1)? as usize;
        let from = at + 2 + whole as usize * 2;
        let (after, at) = list(from + n * 2)?;
        Some(Self { before, here: (d.from(from)?, n), after, then: (d.from(at + 2)?, d.u16(at)? as usize) })
    }
}

/// All the rules a part has for a glyph, and what their numbers are.
fn rules<'a>(p: &Part<'a>, chain: bool, g: u16) -> Option<(Data<'a>, Likes<'a>, bool)> {
    let d = p.data;
    let class = |at| Like::Class(d.at16(at).unwrap_or_default());
    match (d.u16(0)?, chain) {
        (1, _) => Some((d.at16(6 + p.from.covers(g)? * 2)?, [Like::Glyph; 3], false)),
        (2, false) => {
            p.from.covers(g)?;
            Some((d.at16(8 + d.at16(4)?.class(g) as usize * 2)?, [class(4); 3], false))
        }
        (2, true) => {
            p.from.covers(g)?;
            Some((d.at16(12 + d.at16(6)?.class(g) as usize * 2)?, [class(4), class(6), class(8)], false))
        }
        (3, _) => {
            p.from.covers(g)?;
            Some((d.from(2)?, [Like::List(d); 3], true))
        }
        _ => None,
    }
}

/// Whether more can be looked at.
#[inline]
fn step(steps: &Cell<usize>) -> bool {
    let left = steps.get().saturating_sub(1);
    steps.set(left);
    left > 0
}

/// Calls `what` with each of them until it says that it is done.
fn each_rule<'a>(
    (p, chain, g): (&Part<'a>, bool, u16),
    steps: &Cell<usize>,
    mut what: impl FnMut(&Rule<'a>, &Likes<'a>) -> bool,
) -> bool {
    let Some((d, likes, one)) = rules(p, chain, g) else { return false };
    if one {
        return Rule::read(d, chain, true).is_some_and(|r| what(&r, &likes));
    }
    let n = d.u16(0).unwrap_or(0) as usize;
    let mut each = (0..n).take_while(|_| step(steps));
    each.any(|i| d.at16(2 + i * 2).and_then(|d| Rule::read(d, chain, false)).is_some_and(|r| what(&r, &likes)))
}

/// If a lookup does something with these glyphs and no others.
pub fn would(table: &Table, lookup: usize, glyphs: &[u16], alone: bool) -> bool {
    let Some(l) = table.lookup(lookup).filter(|l| l.digest.has(glyphs[0])) else { return false };
    let rule = |r: &Rule, likes: &Likes| {
        let rest = &glyphs[1..];
        (!alone || r.before.1 == 0 && r.after.1 == 0)
            && rest.len() == r.here.1
            && rest.iter().enumerate().all(|(i, g)| likes[1].is(r.here.0.u16(i * 2), *g))
    };
    l.parts.iter().any(|p| match l.kind {
        1 | 2 | 3 | 8 => glyphs.len() == 1 && p.from.covers(glyphs[0]).is_some(),
        4 => {
            let set = p.from.covers(glyphs[0]).and_then(|i| p.data.at16(6 + i * 2)).unwrap_or_default();
            let ligature = |d: Data| {
                let n = d.u16(2)? as usize;
                Some(n == glyphs.len() && (1..n).all(|k| d.u16(2 + k * 2) == Some(glyphs[k])))
            };
            let n = set.u16(0).unwrap_or(0) as usize;
            (0..n).any(|i| set.at16(2 + i * 2).and_then(ligature) == Some(true))
        }
        5 | 6 => each_rule((p, l.kind == 6, glyphs[0]), &Cell::new(1 << 16), rule),
        _ => false,
    })
}

/// How a lookup is used: for which letters and which ones it does not see.
#[derive(Clone, Copy, Default, Debug)]
pub struct Use {
    pub lookup: u16,
    pub mask: u32,
    /// Joiners and non joiners are not seen; if they are, what they are for is
    /// done by who made the font.
    pub non_joiners: bool,
    pub joiners: bool,
    pub syllable: bool,
}

pub struct Apply<'s, 'a> {
    layout: &'s Layout<'a>,
    table: &'s Table<'a>,
    b: &'s mut Buffer,
    /// It moves glyphs, and does not change them.
    moves: bool,
    how: Use,
    flags: u32,
    deep: u8,
    /// The last glyph that is not a mark, and up to where it was looked for.
    base: Option<usize>,
    base_until: usize,
}

impl<'s, 'a> Apply<'s, 'a> {
    pub fn new(layout: &'s Layout<'a>, table: &'s Table<'a>, b: &'s mut Buffer, moves: bool) -> Self {
        Self { layout, table, b, moves, how: Use::default(), flags: 0, deep: 0, base: None, base_until: 0 }
    }

    /// Does what a lookup says to all the letters.
    pub fn all(&mut self, how: &Use) {
        let table = self.table;
        let Some(l) = table.lookup(how.lookup as usize) else { return };
        if how.mask == 0 || self.b.work == 0 || self.b.all.is_empty() || !l.digest.meets(&self.b.digest) {
            return;
        }
        (self.how, self.flags, self.base, self.base_until) = (*how, l.flags, None, 0);
        self.b.start();
        if l.kind == 8 && !self.moves {
            for i in (0..self.b.len()).rev() {
                (self.b.out, self.b.at) = (i, i);
                if self.wants(l) {
                    self.parts(l);
                }
            }
            return self.b.start();
        }
        while self.b.more() && self.b.steps.get() > 0 {
            if !(self.wants(l) && self.parts(l)) {
                self.b.next();
            }
        }
        if self.moves { self.b.start() } else { self.b.close() }
    }

    #[inline]
    fn wants(&mut self, l: &Lookup) -> bool {
        let now = *self.b.now();
        l.digest.has(now.glyph) && now.mask & self.how.mask != 0 && self.layout.sees(self.flags, now.class, now.glyph)
    }

    fn parts(&mut self, l: &Lookup<'a>) -> bool {
        let g = self.b.now().glyph;
        self.b.steps.set(self.b.steps.get().saturating_sub(l.parts.len() / 16));
        l.parts.iter().any(|p| p.digest.has(g) && step(&self.b.steps) && self.part(l.kind, p, g).is_some())
    }

    fn part(&mut self, kind: u16, p: &Part<'a>, g: u16) -> Option<()> {
        match (self.moves, kind) {
            (false, 1) => self.single(p, g),
            (false, 2) => self.multiple(p, g),
            (false, 3) => self.alternate(p, g),
            (false, 4) => self.ligature(p, g),
            (false, 5) | (true, 7) => self.context(p, false, g),
            (false, 6) | (true, 8) => self.context(p, true, g),
            (false, 8) => self.backwards(p, g),
            (true, 1) => self.move_one(p, g),
            (true, 2) => self.move_pair(p, g),
            (true, 3) => self.join_pen(p, g),
            (true, 4) => self.mark_on_base(p, g),
            (true, 5) => self.mark_on_ligature(p, g),
            (true, 6) => self.mark_on_mark(p, g),
            _ => None,
        }
    }

    // Which letters a rule is about.

    /// `around`: for the letters that are only looked at.
    #[inline]
    fn seen(&self, around: bool) -> Seen {
        Seen {
            flags: self.flags,
            mask: if around { !0 } else { self.how.mask },
            non_joiners: self.moves || around && self.how.non_joiners,
            joiners: around || self.how.joiners,
            hidden: self.moves,
            syllable: if self.how.syllable && !self.moves { self.b.all[self.b.at].syllable } else { 0 },
        }
    }

    /// `is`: if it is what is looked for; without it anything is.
    #[inline]
    fn meets(&self, l: &Letter, s: &Seen, is: Option<impl FnOnce(u16) -> bool>) -> Met {
        if !self.layout.sees(s.flags, l.class, l.glyph) {
            return Met::Over;
        }
        let maybe = l.is_silent()
            && (s.non_joiners || !l.has(super::buffer::NON_JOINER))
            && (s.joiners || !l.has(super::buffer::JOINER))
            && (s.hidden || !l.has(super::buffer::HIDDEN));
        let yes = l.mask & s.mask != 0
            && (s.syllable == 0 || s.syllable == l.syllable)
            && is.map_or(!maybe, |is| is(l.glyph));
        match (yes, maybe) {
            (true, _) => Met::Yes,
            (_, true) => Met::Over,
            _ => Met::No,
        }
    }

    /// The next letter that is seen, if it is what is looked for.
    fn next(&self, mut i: usize, s: &Seen, is: Option<impl Fn(u16) -> bool>) -> Option<usize> {
        loop {
            i += 1;
            match self.meets(self.b.all.get(i)?, s, is.as_ref()) {
                Met::Yes => return Some(i),
                Met::Over if step(&self.b.steps) => {}
                _ => return None,
            }
        }
    }

    fn last(&self, mut i: usize, s: &Seen, is: Option<impl Fn(u16) -> bool>) -> Option<usize> {
        loop {
            i = i.checked_sub(1)?;
            match self.meets(&self.b.all[i], s, is.as_ref()) {
                Met::Yes => return Some(i),
                Met::Over if step(&self.b.steps) => {}
                _ => return None,
            }
        }
    }

    /// The letters of a rule from this one.
    fn find(&self, (values, n): Values, like: Like, found: &mut Found) -> bool {
        if n >= LONG {
            return false;
        }
        let first = self.b.all[self.b.at];
        let (lig, piece) = (first.lig(), first.piece());
        (found.at[0], found.pieces) = (self.b.at as u32, first.pieces());
        let s = self.seen(false);
        let mut over_base = None;
        let mut i = self.b.at;
        for k in 0..n {
            let value = values.u16(k * 2);
            match self.next(i, &s, Some(|g| like.is(value, g))) {
                Some(at) => i = at,
                None => return false,
            }
            found.at[k + 1] = i as u32;
            let this = &self.b.all[i];
            if lig != 0 && piece != 0 {
                // A mark of a piece of a ligature: only with others of the same
                // piece, if the ligature is seen.
                if (lig, piece) != (this.lig(), this.piece())
                    && !*over_base.get_or_insert_with(|| self.no_base(lig, &s))
                {
                    return false;
                }
            } else if this.lig() != 0 && this.piece() != 0 && this.lig() != lig {
                return false;
            }
            found.pieces = found.pieces.wrapping_add(this.pieces());
        }
        found.end = i + 1;
        true
    }

    /// The ligature these marks are of is not seen.
    fn no_base(&self, lig: u8, s: &Seen) -> bool {
        let done = self.b.all[..self.b.out].iter().rev().take_while(|l| l.lig() == lig);
        let base = done.into_iter().find(|l| l.piece() == 0);
        base.is_some_and(|l| !self.layout.sees(s.flags, l.class, l.glyph))
    }

    /// If what a rule wants before and after is there.
    fn around(&self, r: &Rule, likes: &Likes, end: usize) -> bool {
        let s = self.seen(true);
        let mut i = end - 1;
        for k in 0..r.after.1 {
            let value = r.after.0.u16(k * 2);
            match self.next(i, &s, Some(|g| likes[2].is(value, g))) {
                Some(at) => i = at,
                None => return false,
            }
        }
        let mut i = self.b.out;
        for k in 0..r.before.1 {
            let value = r.before.0.u16(k * 2);
            match self.last(i, &s, Some(|g| likes[0].is(value, g))) {
                Some(at) => i = at,
                None => return false,
            }
        }
        true
    }

    fn context(&mut self, p: &Part<'a>, chain: bool, g: u16) -> Option<()> {
        let mut found = Found { at: [0; LONG], end: 0, pieces: 0 };
        let steps = self.b.steps.clone();
        let done = each_rule((p, chain, g), &steps, |r, likes| {
            let is = self.find(r.here, likes[1], &mut found) && self.around(r, likes, found.end);
            if is {
                self.then(r.then, r.here.1 + 1, &mut found);
            }
            is
        });
        done.then_some(())
    }

    /// Does what a rule says to the letters it found.
    fn then(&mut self, (list, n): Values, mut many: usize, found: &mut Found) {
        // All is counted without the hole, that moves.
        let by = self.b.at - self.b.out;
        found.at[..many].iter_mut().for_each(|p| *p -= by as u32);
        let mut end = (found.end - by) as isize;
        for i in 0..n {
            let (Some(k), Some(lookup)) = (list.u16(i * 4), list.u16(i * 4 + 2)) else { break };
            let (k, long) = (k as usize, self.b.whole());
            if k >= many || found.at[k] as usize >= long {
                continue;
            }
            self.b.go(found.at[k] as usize);
            if self.b.work == 0 {
                break;
            }
            if !self.inside(lookup) {
                continue;
            }
            let mut more = self.b.whole() as isize - long as isize;
            if more == 0 {
                continue;
            }
            // There are more or less now: the places after it move.
            end += more;
            if end < found.at[k] as isize {
                more += found.at[k] as isize - end;
                end = found.at[k] as isize;
            }
            let mut next = k + 1;
            if more > 0 {
                if more as usize + many > LONG {
                    break;
                }
            } else {
                more = more.max(next as isize - many as isize);
                next = (next as isize - more) as usize;
            }
            found.at.copy_within(next..many, (next as isize + more) as usize);
            next = (next as isize + more) as usize;
            many = (many as isize + more) as usize;
            for j in k + 1..next {
                found.at[j] = found.at[j - 1] + 1;
            }
            found.at[next..many].iter_mut().for_each(|p| *p = (*p as isize + more) as u32);
        }
        self.b.go(end.max(0) as usize);
    }

    /// A lookup that a rule of another one calls.
    fn inside(&mut self, lookup: u16) -> bool {
        if self.deep == DEEP {
            return false;
        }
        self.b.work = self.b.work.saturating_sub(1);
        let table = self.table;
        let Some(l) = table.lookup(lookup as usize).filter(|_| self.b.more()) else { return false };
        let flags = std::mem::replace(&mut self.flags, l.flags);
        self.deep += 1;
        let done = self.parts(l);
        self.deep -= 1;
        self.flags = flags;
        done
    }

    // Glyphs in the place of others.

    /// `kind`: what it is if the font does not say it. `how`: what was done.
    fn changed(&mut self, g: u16, kind: u16, how: u16) {
        self.b.digest.add(g);
        let l = &mut self.b.all[self.b.at];
        let done = (l.class | CHANGED | how) & if how == JOINED { !SPLIT } else { !0 };
        l.class = match kind {
            _ if self.layout.kinds.is_some() => done & DONE | self.layout.class(g),
            0 => done,
            kind => done & DONE | kind,
        };
        l.glyph = g;
    }

    fn replace(&mut self, g: u16) {
        self.changed(g, 0, 0);
        self.b.next();
    }

    fn single(&mut self, p: &Part, g: u16) -> Option<()> {
        let i = p.from.covers(g)?;
        let to = match p.data.u16(0)? {
            1 => g.wrapping_add(p.data.u16(4)?),
            2 if i < p.data.u16(4)? as usize => p.data.u16(6 + i * 2)?,
            _ => return None,
        };
        self.replace(to);
        Some(())
    }

    fn multiple(&mut self, p: &Part, g: u16) -> Option<()> {
        let list = p.data.at16(6 + p.from.covers(g)? * 2)?;
        match list.u16(0)? as usize {
            0 => self.b.delete(),
            1 => self.replace(list.u16(2)?),
            n => {
                if self.b.whole() + n > self.b.most {
                    return None;
                }
                let kind = if self.b.now().is(LIGATURE) { BASE } else { 0 };
                let alone = self.b.now().lig() == 0;
                for i in 0..n {
                    let to = list.u16(2 + i * 2)?;
                    if alone {
                        self.b.now().set_piece(0, i as u8);
                    }
                    self.changed(to, kind, SPLIT);
                    let l = *self.b.now();
                    self.b.put(l);
                }
                self.b.skip();
            }
        }
        Some(())
    }

    fn alternate(&mut self, p: &Part, g: u16) -> Option<()> {
        let list = p.data.at16(6 + p.from.covers(g)? * 2)?;
        let which = (self.how.mask & self.b.now().mask) >> self.how.mask.trailing_zeros();
        if which == 0 || which > list.u16(0)? as u32 {
            return None;
        }
        self.replace(list.u16(which as usize * 2)?);
        Some(())
    }

    fn ligature(&mut self, p: &Part, g: u16) -> Option<()> {
        let set = p.data.at16(6 + p.from.covers(g)? * 2)?;
        let mut found = Found { at: [0; LONG], end: 0, pieces: 0 };
        // The next letter says at once that most of them are not.
        let s = self.seen(true);
        let next = self.next(self.b.at, &s, Some(|_| true)).map(|i| &self.b.all[i]);
        let next = next.filter(|l| !l.is_silent()).map(|l| l.glyph);
        for i in 0..set.u16(0)? as usize {
            if !step(&self.b.steps) {
                break;
            }
            let Some(l) = set.at16(2 + i * 2) else { continue };
            let (Some(to), Some(n)) = (l.u16(0), l.u16(2)) else { continue };
            if n <= 1 {
                self.replace(to);
                return Some(());
            }
            if next.is_some() && next != l.u16(4) {
                continue;
            }
            let Some(values) = l.from(4) else { continue };
            if self.find((values, n as usize - 1), Like::Glyph, &mut found) {
                self.join(to, n as usize, &found);
                return Some(());
            }
        }
        None
    }

    /// One glyph in the place of the ones that were found. The marks between
    /// them say which piece they were on.
    fn join(&mut self, to: u16, n: usize, found: &Found) {
        self.b.merge(self.b.at, found.end);
        let at = &found.at[..n];
        let marks = at[1..].iter().all(|i| self.b.all[*i as usize].is(MARK));
        let first = *self.b.now();
        // A letter with its marks is still a letter, and marks are still a mark.
        let (letter, mark) = (marks && first.is(BASE), marks && first.is(MARK));
        let ligature = !letter && !mark;
        let lig = if ligature { self.b.new_lig() } else { 0 };
        let (mut last, mut pieces) = (first.lig(), first.pieces());
        let mut so_far = pieces;
        if ligature {
            let l = self.b.now();
            l.set_whole(lig, found.pieces);
            if l.general == general::MN {
                l.general = general::LO;
            }
        }
        self.changed(to, if ligature { LIGATURE } else { 0 }, JOINED);
        self.b.next();
        let piece = |l: &Letter, so_far: u8, pieces: u8| {
            let this = if l.piece() == 0 { pieces } else { l.piece() };
            so_far.wrapping_sub(pieces).wrapping_add(this.min(pieces))
        };
        for i in &at[1..] {
            while self.b.at < *i as usize {
                if ligature {
                    let l = self.b.now();
                    l.set_piece(lig, piece(l, so_far, pieces));
                }
                self.b.next();
            }
            let l = *self.b.now();
            (last, pieces) = (l.lig(), l.pieces());
            so_far = so_far.wrapping_add(pieces);
            self.b.skip();
        }
        if !mark && last != 0 {
            // The marks after it are of its last piece.
            for i in self.b.at..self.b.len() {
                let l = &mut self.b.all[i];
                if l.lig() != last || l.piece() == 0 {
                    break;
                }
                l.set_piece(lig, piece(l, so_far, pieces));
            }
        }
    }

    /// The one that goes from the end to the start.
    fn backwards(&mut self, p: &Part<'a>, g: u16) -> Option<()> {
        let i = p.from.covers(g)?;
        let d = p.data;
        let before = d.u16(4)? as usize;
        let after = d.u16(6 + before * 2)? as usize;
        let list = 8 + (before + after) * 2;
        if self.deep > 0 || i >= d.u16(list)? as usize {
            return None;
        }
        let none = (Data::default(), 0);
        let rule =
            Rule { before: (d.from(6)?, before), here: none, after: (d.from(8 + before * 2)?, after), then: none };
        if !self.around(&rule, &[Like::List(d); 3], self.b.at + 1) {
            return None;
        }
        self.changed(d.u16(list + 2 + i * 2)?, 0, 0);
        Some(())
    }

    // Glyphs that move.

    /// `at`: where what to do is, in `d`; `format`: which of the numbers it has.
    fn shift(&mut self, i: usize, d: Data, at: usize, format: u16) {
        let mut by = [0; 4];
        for (k, at) in (0..8).filter(|k| format >> k & 1 != 0).zip((at..).step_by(2)) {
            by[k & 3] += match k {
                0..4 => d.i16(at).unwrap_or(0) as i32,
                _ => self.layout.change(d, at).round() as i32,
            };
        }
        let p = &mut self.b.places[i];
        p.x += by[0];
        p.y += by[1];
        p.advance += by[2];
    }

    fn move_one(&mut self, p: &Part, g: u16) -> Option<()> {
        let i = p.from.covers(g)?;
        let format = p.data.u16(4)?;
        let at = match p.data.u16(0)? {
            1 => 6,
            2 if i < p.data.u16(6)? as usize => 8 + i * format.count_ones() as usize * 2,
            _ => return None,
        };
        self.shift(self.b.at, p.data, at, format);
        self.b.next();
        Some(())
    }

    fn move_pair(&mut self, p: &Part, g: u16) -> Option<()> {
        let i = p.from.covers(g)?;
        let any = None::<fn(u16) -> bool>;
        let second = self.next(self.b.at, &self.seen(false), any)?;
        let other = self.b.all[second].glyph;
        let d = p.data;
        let formats = [d.u16(4)?, d.u16(6)?];
        let [one, two] = formats.map(|f| f.count_ones() as usize * 2);
        let (d, at) = match d.u16(0)? {
            1 => {
                let set = d.at16(10 + i * 2)?;
                let size = 2 + one + two;
                let k = crate::font::first(set.u16(0)? as usize, |k| set.u16(2 + k * size).is_none_or(|v| v >= other))?;
                if set.u16(2 + k * size)? != other {
                    return None;
                }
                (set, 4 + k * size)
            }
            2 => {
                let (a, b) = (d.at16(8)?.class(g), d.at16(10)?.class(other));
                let (na, nb) = (d.u16(12)?, d.u16(14)?);
                if a >= na || b >= nb {
                    return None;
                }
                (d, 16 + (a as usize * nb as usize + b as usize) * (one + two))
            }
            _ => return None,
        };
        self.shift(self.b.at, d, at, formats[0]);
        self.shift(second, d, at + one, formats[1]);
        self.b.go(second + (formats[1] != 0) as usize);
        Some(())
    }

    /// Letters written without lifting the pen: one ends where the next starts.
    fn join_pen(&mut self, p: &Part, g: u16) -> Option<()> {
        let d = p.data;
        let anchor = |g: u16, k: usize| {
            let i = p.from.covers(g).filter(|i| *i < d.u16(4).unwrap_or(0) as usize)?;
            self.layout.anchor(d.at16(6 + i * 4 + k * 2)?)
        };
        let entry = anchor(g, 0)?;
        let any = None::<fn(u16) -> bool>;
        let (i, j) = (self.last(self.b.at, &Seen { syllable: 0, ..self.seen(false) }, any)?, self.b.at);
        let exit = anchor(self.b.all[i].glyph, 1)?;
        let whole = |v: (f32, f32)| (v.0.round() as i32, v.1.round() as i32);
        let (exit, entry) = (whole(exit), whole(entry));
        let places = &mut self.b.places;
        if self.b.rtl {
            let by = exit.0 + places[i].x;
            places[i].advance -= by;
            places[i].x -= by;
            places[j].advance = entry.0 + places[j].x;
        } else {
            places[i].advance = exit.0 + places[i].x;
            let by = entry.0 + places[j].x;
            places[j].advance -= by;
            places[j].x -= by;
        }
        // Which of the two goes up or down.
        let (child, parent, y) =
            if self.flags & RIGHT_TO_LEFT != 0 { (i, j, entry.1 - exit.1) } else { (j, i, exit.1 - entry.1) };
        self.turn_chain(child, parent);
        let places = &mut self.b.places;
        places[child].pen = true;
        places[child].chain = (parent as isize - child as isize) as i16;
        places[child].y = y;
        if places[parent].chain == -places[child].chain {
            places[parent].chain = 0;
            places[parent].y = 0;
        }
        self.b.next();
        Some(())
    }

    /// What this one was put on goes now on it.
    fn turn_chain(&mut self, mut i: usize, parent: usize) {
        let mut before: Option<(i16, i32)> = None;
        // From the first to the last of the chain, each one takes what the one
        // before it had.
        for _ in 0..self.b.len() {
            let p = self.b.places[i];
            if let Some((chain, y)) = before {
                self.b.places[i].y = -y;
                self.b.places[i].chain = -chain;
                self.b.places[i].pen = true;
            }
            if p.chain == 0 || !p.pen {
                return;
            }
            if before.is_none() {
                self.b.places[i].chain = 0;
            }
            let j = (i as isize + p.chain as isize) as usize;
            if j == parent || j >= self.b.len() {
                return;
            }
            before = Some((p.chain, p.y));
            i = j;
        }
    }

    /// Puts this mark on another glyph, by the points of both.
    fn put_on(&mut self, i: usize, base: (f32, f32), mark: (f32, f32)) -> Option<()> {
        let at = self.b.at;
        let p = &mut self.b.places[at];
        p.x = (base.0 - mark.0).round() as i32;
        p.y = (base.1 - mark.1).round() as i32;
        p.pen = false;
        p.chain = (i as isize - at as isize) as i16;
        self.b.next();
        Some(())
    }

    /// The class and the point of a mark, from the list of them.
    fn mark(&self, list: Data, i: usize) -> Option<(usize, (f32, f32))> {
        if i >= list.u16(0)? as usize {
            return None;
        }
        Some((list.u16(2 + i * 4)? as usize, self.layout.anchor(list.at16(4 + i * 4)?)?))
    }

    /// The point of a glyph for a class of marks.
    fn point(&self, list: Data, row: usize, classes: usize, class: usize) -> Option<(f32, f32)> {
        if row >= list.u16(0)? as usize || class >= classes {
            return None;
        }
        self.layout.anchor(list.at16(2 + (row * classes + class) * 2)?)
    }

    /// The glyph before this one that is not a mark and is good for it.
    fn find_base(&mut self, good: impl Fn(&Self, usize) -> bool) -> Option<usize> {
        if self.base_until > self.b.at {
            (self.base, self.base_until) = (None, 0);
        }
        let s = Seen { flags: NO_MARKS, ..self.seen(false) };
        let any = None::<fn(u16) -> bool>;
        let found = |i: &usize| self.meets(&self.b.all[*i], &s, any) == Met::Yes && good(self, *i);
        self.base = (self.base_until..self.b.at).rev().find(found).or(self.base);
        self.base_until = self.b.at;
        self.base
    }

    fn mark_on_base(&mut self, p: &Part<'a>, g: u16) -> Option<()> {
        let mark = p.from.covers(g)?;
        let d = p.data;
        let bases = d.at16(4)?;
        // Of the many that a glyph was made into, only the first one, unless
        // there is a mark among them.
        let base = self.find_base(|s, i| {
            let l = &s.b.all[i];
            let first = !l.is(SPLIT) || l.piece() == 0 || i == 0 || {
                let last = &s.b.all[i - 1];
                last.is(MARK) || !last.is(SPLIT) || l.lig() != last.lig() || l.piece() != last.piece() + 1
            };
            first || bases.covers(l.glyph).is_some()
        })?;
        let row = bases.covers(self.b.all[base].glyph)?;
        let (class, by) = self.mark(d.at16(8)?, mark)?;
        let on = self.point(d.at16(10)?, row, d.u16(6)? as usize, class)?;
        self.put_on(base, on, by)
    }

    fn mark_on_ligature(&mut self, p: &Part, g: u16) -> Option<()> {
        let mark = p.from.covers(g)?;
        let d = p.data;
        let base = self.find_base(|_, _| true)?;
        let l = self.b.all[base];
        let row = d.at16(4)?.covers(l.glyph)?;
        let list = d.at16(10)?;
        if row >= list.u16(0)? as usize {
            return None;
        }
        let pieces = list.at16(2 + row * 2)?;
        let last = (pieces.u16(0)? as usize).checked_sub(1)?;
        let (lig, piece) = (self.b.now().lig(), self.b.now().piece() as usize);
        // The piece it was on when it was joined, or else the last one.
        let of = if l.lig() != 0 && l.lig() == lig && piece > 0 { (piece - 1).min(last) } else { last };
        let (class, by) = self.mark(d.at16(8)?, mark)?;
        let on = self.point(pieces, of, d.u16(6)? as usize, class)?;
        self.put_on(base, on, by)
    }

    fn mark_on_mark(&mut self, p: &Part, g: u16) -> Option<()> {
        let mark = p.from.covers(g)?;
        let d = p.data;
        let s = Seen { flags: self.flags & !0xe, syllable: 0, ..self.seen(false) };
        let i = self.last(self.b.at, &s, None::<fn(u16) -> bool>)?;
        let (this, that) = (*self.b.now(), self.b.all[i]);
        // Both on the same letter, or one of them is a ligature of marks.
        let same = if this.lig() == that.lig() {
            this.lig() == 0 || this.piece() == that.piece()
        } else {
            this.lig() > 0 && this.piece() == 0 || that.lig() > 0 && that.piece() == 0
        };
        if !that.is(MARK) || !same {
            return None;
        }
        let row = d.at16(4)?.covers(that.glyph)?;
        let (class, by) = self.mark(d.at16(8)?, mark)?;
        let on = self.point(d.at16(10)?, row, d.u16(6)? as usize, class)?;
        self.put_on(i, on, by)
    }
}
