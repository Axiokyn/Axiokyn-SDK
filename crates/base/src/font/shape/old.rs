//! What is done with fonts that do not say how their marks, their spaces and
//! their pairs of letters go, as the old ones.

use super::buffer::{JOINED, Letter, Place, SILENT};
use super::normal::space;
use super::{Buffer, Job};
use crate::font::{Data, Font};
use crate::path::Step;
use crate::unicode::general;

/// Where a mark goes: around the letter, and next to it or stuck to it.
mod at {
    pub const STUCK_BELOW: u8 = 202;
    pub const STUCK_ABOVE: u8 = 214;
    pub const STUCK_BELOW_LEFT: u8 = 200;
    pub const STUCK_ABOVE_RIGHT: u8 = 216;
    pub const BELOW_LEFT: u8 = 218;
    pub const BELOW: u8 = 220;
    pub const BELOW_RIGHT: u8 = 222;
    pub const ABOVE_LEFT: u8 = 228;
    pub const ABOVE: u8 = 230;
    pub const ABOVE_RIGHT: u8 = 232;
    /// Over two letters.
    pub const TWO_BELOW: u8 = 233;
    pub const TWO_ABOVE: u8 = 234;
}

/// Each mark says where it goes, and not only in which order.
pub fn group_marks(b: &mut Buffer) {
    for l in b.all.iter_mut().filter(|l| l.general == general::MN) {
        l.order = match (l.code, l.order) {
            (_, 200..) => l.order,
            (0xe31 | 0xe34..=0xe37 | 0xe47 | 0xe4c..=0xe4e, 0) => at::ABOVE_RIGHT,
            (0xeb1 | 0xeb4..=0xeb7 | 0xebb | 0xecc | 0xecd, 0) => at::ABOVE,
            (0xebc, 0) => at::BELOW,
            (0xe3a, _) => at::BELOW_RIGHT,
            // Hebrew, in the order that `normal::order` gives.
            (_, 22 | 15..=21 | 23 | 24 | 25) => at::BELOW,
            (_, 13) => at::STUCK_ABOVE,
            (_, 10) => at::ABOVE_RIGHT,
            (_, 11 | 14) => at::ABOVE_LEFT,
            // Arabic, Thai, Lao and Tibetan.
            (_, 26 | 28 | 29 | 31 | 32 | 27 | 34..=36 | 122 | 132) => at::ABOVE,
            (_, 30 | 33 | 118 | 129 | 131) => at::BELOW,
            (_, 3) => at::BELOW_RIGHT,
            (_, 107) => at::ABOVE_RIGHT,
            (_, order) => order,
        };
    }
}

/// The box of what is seen of a glyph: from the left, up from the line, how
/// wide, and how tall as a negative number.
#[derive(Clone, Copy, Debug)]
struct Seen {
    x: i32,
    y: i32,
    wide: i32,
    tall: i32,
}

impl Job<'_, '_> {
    fn seen(&self, g: u16) -> Option<Seen> {
        let steps = self.layout.font.outline(g, &self.layout.place)?;
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut add = |x: f32, y: f32| b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        for s in steps {
            match s {
                Step::Start(p) | Step::Line(p) => add(p[0], p[1]),
                Step::Quadratic(a, p) => [a, p].iter().for_each(|p| add(p[0], p[1])),
                Step::Cubic(a, b, p) => [a, b, p].iter().for_each(|p| add(p[0], p[1])),
                Step::Close => {}
            }
        }
        if b[0] > b[2] {
            return Some(Seen { x: 0, y: 0, wide: 0, tall: 0 });
        }
        let (x, y) = (b[0].floor() as i32, b[3].ceil() as i32);
        Some(Seen { x, y, wide: b[2].ceil() as i32 - x, tall: b[1].floor() as i32 - y })
    }

    /// Puts each mark around the letter it is of.
    pub fn old_marks(&mut self, back: bool) {
        let goes = |l: &Letter| l.is_mark() || l.has(SILENT);
        let mut from = 0;
        while from < self.b.len() {
            let many = 1 + self.b.all[from + 1..].iter().take_while(|l| goes(l)).count();
            if many > 1 && !self.b.all[from].is_mark() {
                self.marks_around(from, from + many, back);
            }
            from += many;
        }
    }

    fn marks_around(&mut self, base: usize, to: usize, back: bool) {
        let (l, p) = (self.b.all[base], self.b.places[base]);
        let Some(mut whole) = self.seen(l.glyph) else {
            for i in base + 1..to {
                if self.b.all[i].general == general::MN {
                    let p = &mut self.b.places[i];
                    p.x -= if back { p.advance } else { 0 };
                    p.advance = 0;
                }
            }
            return;
        };
        whole.y += p.y;
        (whole.x, whole.wide) = (0, self.width(l.glyph));
        let pieces = l.pieces() as i32;
        let mut away = if self.b.rtl { 0 } else { -p.advance };
        let (mut last_piece, mut last_order) = (-1, 255);
        let (mut of_piece, mut now) = (whole, whole);
        for i in base + 1..to {
            let (m, p) = (self.b.all[i], self.b.places[i]);
            if m.mark_order() == 0 {
                away += if self.b.rtl { p.advance } else { -p.advance };
                continue;
            }
            if pieces > 1 {
                // Over the piece of the ligature it was on.
                let mut piece = m.piece() as i32 - 1;
                if l.lig() == 0 || l.lig() != m.lig() || piece >= pieces {
                    piece = pieces - 1;
                }
                if last_piece != piece {
                    (last_piece, last_order, of_piece) = (piece, 255, whole);
                    let from_left = if self.plan.rtl { pieces - 1 - piece } else { piece };
                    of_piece.x += from_left * of_piece.wide / pieces;
                    of_piece.wide /= pieces;
                }
            }
            if last_order != m.order {
                (last_order, now) = (m.order, of_piece);
            }
            if let Some((x, y)) = self.around(&mut now, m.glyph, m.order) {
                (self.b.places[i].x, self.b.places[i].y) = (x, y);
            }
            let p = &mut self.b.places[i];
            p.advance = 0;
            p.x += away;
        }
    }

    /// Where a mark goes around what is there, that is now also the mark.
    fn around(&self, on: &mut Seen, g: u16, order: u8) -> Option<(i32, i32)> {
        let mark = self.seen(g)?;
        let gap = self.layout.font.units as i32 / 16;
        let x = match order {
            at::TWO_BELOW | at::TWO_ABOVE => on.x + if self.b.rtl { 0 } else { on.wide } - mark.wide / 2,
            at::STUCK_BELOW_LEFT | at::BELOW_LEFT | at::ABOVE_LEFT => on.x,
            at::STUCK_ABOVE_RIGHT | at::BELOW_RIGHT | at::ABOVE_RIGHT => on.x + on.wide - mark.wide,
            _ => on.x + (on.wide - mark.wide) / 2,
        };
        let stuck = matches!(order, at::STUCK_BELOW_LEFT | at::STUCK_BELOW | at::STUCK_ABOVE | at::STUCK_ABOVE_RIGHT);
        let gap_now = if stuck { 0 } else { gap };
        let mut y = 0;
        match order {
            at::TWO_BELOW | at::BELOW_LEFT | at::BELOW | at::BELOW_RIGHT | at::STUCK_BELOW_LEFT | at::STUCK_BELOW => {
                on.tall -= gap_now;
                y = on.y + on.tall - mark.y;
                // It never goes up.
                if y > 0 {
                    on.tall -= y;
                    y = 0;
                }
                on.tall += mark.tall;
            }
            at::TWO_ABOVE | at::ABOVE_LEFT | at::ABOVE | at::ABOVE_RIGHT | at::STUCK_ABOVE | at::STUCK_ABOVE_RIGHT => {
                on.y += gap_now;
                on.tall -= gap_now;
                y = on.y - (mark.y + mark.tall);
                // It never goes down, but then it takes half of it.
                if y <= 0 {
                    let more = -y / 2;
                    on.y += more;
                    on.tall -= more;
                    y += more;
                }
                on.y -= mark.tall;
                on.tall += mark.tall;
            }
            _ => {}
        }
        Some((x - mark.x, y))
    }

    /// The spaces the font does not have are as wide as they should be.
    pub fn old_spaces(&mut self) {
        let units = self.layout.font.units as i32;
        for i in 0..self.b.len() {
            let l = &self.b.all[i];
            if l.general != general::ZS || l.order == 0 || l.is(JOINED) {
                continue;
            }
            let first = |all: &str| all.chars().find_map(|c| self.glyph(c)).map(|g| self.width(g));
            let now = self.b.places[i].advance;
            let wide = match l.order {
                n @ 1..=16 => Some((units + n as i32 / 2) / n as i32),
                space::FOUR_18 => Some(units * 4 / 18),
                space::FIGURE => first("0123456789"),
                space::PERIOD => first(".,"),
                space::NARROW => Some(now / 2),
                _ => None,
            };
            self.b.places[i].advance = wide.unwrap_or(now);
        }
    }

    /// The pairs of letters of a "kern" table.
    pub fn old_kerning(&mut self) {
        let mask = self.plan.mask(b"kern");
        if mask != 0 {
            let font = self.layout.font;
            pairs(&font, &mut |d, head, format| self.kern(d, head, format, mask));
        }
    }

    fn kern(&mut self, d: Data, head: usize, format: u16, mask: u32) {
        let value = |a: u16, b: u16| pair(d, head, format, a, b).unwrap_or(0) as i32;
        // The table is of what is seen, from the left.
        let n = self.b.len();
        let place = |i: usize, rtl: bool| if rtl { n - 1 - i } else { i };
        let mut last: Option<usize> = None;
        for i in 0..n {
            let j = place(i, self.b.rtl);
            let l = &self.b.all[j];
            if l.is(super::buffer::MARK) || l.is_silent() {
                continue;
            }
            if let Some(k) = last.filter(|k| self.b.all[*k].mask & l.mask & mask != 0) {
                let by = value(self.b.all[k].glyph, l.glyph);
                // Half of it for each one.
                let half = by >> 1;
                self.b.places[k].advance += half;
                let p: &mut Place = &mut self.b.places[j];
                p.advance += by - half;
                p.x += by - half;
            }
            last = Some(j);
        }
    }
}

/// Gives each list of pairs of a "kern" table: where it is, how long its head
/// is and how it is written.
fn pairs(font: &Font, give: &mut dyn FnMut(Data, usize, u16)) {
    let Some(t) = font.table(b"kern") else { return };
    // The new one of Apple has other heads.
    let new = t.u16(0) == Some(1);
    let (n, mut at) = if new { (t.u32(4), 8) } else { (t.u16(2).map(u32::from), 4) };
    for _ in 0..n.unwrap_or(0) {
        let part = || {
            let d = t.from(at)?;
            Some(if new {
                let kind = d.u16(4)?;
                // Only the ones that go along the line and do not change.
                (d, d.u32(0)? as usize, 8, kind & 0xff, kind & 0xe000 == 0)
            } else {
                let kind = d.u16(4)?;
                (d, d.u16(2)? as usize, 6, kind >> 8, kind & 5 == 1)
            })
        };
        let Some((d, long, head, format, good)) = part() else { return };
        if good && matches!(format, 0 | 2) {
            give(d, head, format);
        }
        if long == 0 {
            return;
        }
        at += long;
    }
}

impl Font<'_> {
    /// How much further apart two glyphs go, in `units`, as its "kern" table
    /// says: for who puts the letters one by one, without a
    /// [`Shaper`](super::Shaper).
    pub fn kerning(&self, a: u16, b: u16) -> i32 {
        let mut sum = 0;
        pairs(self, &mut |d, head, format| sum += pair(d, head, format, a, b).unwrap_or(0) as i32);
        sum
    }
}

fn pair(d: Data, head: usize, format: u16, a: u16, b: u16) -> Option<i16> {
    if format == 0 {
        let (n, at) = (d.u16(head)? as usize, |i: usize| head + 8 + i * 6);
        let key = (a as u32) << 16 | b as u32;
        let i = crate::font::first(n, |i| d.u32(at(i)).is_none_or(|v| v >= key))?;
        return if d.u32(at(i))? == key { d.i16(at(i) + 4) } else { None };
    }
    let class = |at: usize, g: u16| {
        let t = d.at16(at)?;
        let i = g.checked_sub(t.u16(0)?)?;
        if i < t.u16(2)? { t.u16(4 + i as usize * 2) } else { None }
    };
    let array = d.u16(head + 6)? as usize;
    let (left, right) = (class(head + 2, a), class(head + 4, b));
    // The ones of the left already have where the list is.
    d.i16((left.unwrap_or(array as u16) as usize + right.unwrap_or(0) as usize).max(array))
}
