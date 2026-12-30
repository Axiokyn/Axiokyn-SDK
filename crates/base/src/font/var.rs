//! Fonts with many weights in a file: where in them a text is, and what that
//! changes in the measures.

use super::{Data, Font};

/// Something of a font that can be chosen, like `wght`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Axis {
    pub tag: [u8; 4],
    pub min: f32,
    /// What it is when nobody says it.
    pub usual: f32,
    pub max: f32,
}

/// Division of numbers with 16 bits after the point.
fn over(a: i64, b: i64) -> i64 {
    if b == 0 { 0 } else { (a * 0x10000 + b / 2).div_euclid(b) }
}

impl Font<'_> {
    pub fn axes(&self) -> Vec<Axis> {
        let one = |i: usize| {
            let t = self.table(b"fvar")?;
            let at = t.u16(4)? as usize + i * t.u16(10)? as usize;
            let number = |k: usize| Some(t.u32(at + k)? as i32 as f32 / 65536.0);
            let tag = *t.0.get(at..)?.first_chunk()?;
            Some(Axis { tag, min: number(4)?, usual: number(8)?, max: number(12)? })
        };
        let n = self.table(b"fvar").and_then(|t| t.u16(8)).unwrap_or(0) as usize;
        (0..n).map_while(one).collect()
    }

    /// The place these choices are at: a number for each axis, from -1 to 1
    /// with 14 bits after the point. Empty if it is the usual one.
    pub fn place(&self, choices: &[([u8; 4], f32)]) -> Vec<i16> {
        let axes = self.axes();
        let mut maps = self.table(b"avar").filter(|t| t.u16(6) == Some(axes.len() as u16)).and_then(|t| t.from(8));
        let mut one = |a: &Axis| {
            let fixed = |v: f32| (v as f64 * 65536.0).round() as i64;
            let (min, usual, max) = (fixed(a.min), fixed(a.usual), fixed(a.max));
            let v = choices.iter().rev().find(|c| c.0 == a.tag).map_or(usual, |c| fixed(c.1)).clamp(min, max.max(min));
            let mut v = match v {
                v if v < usual => -over(usual - v, usual - min),
                v => over(v - usual, max - usual),
            };
            if let Some(map) = maps {
                let n = map.u16(0).unwrap_or(0) as usize;
                v = mapped(map, n, v);
                maps = map.from(2 + n * 4);
            }
            ((v.clamp(-0x10000, 0x10000) + 2) >> 2) as i16
        };
        let place: Vec<i16> = axes.iter().map(&mut one).collect();
        if place.iter().all(|v| *v == 0) { Vec::new() } else { place }
    }

    /// How much a measure of the whole font changes at a place, like `hasc`.
    pub fn measure_change(&self, tag: &[u8; 4], place: &[i16]) -> f32 {
        let change = || {
            let t = self.table(b"MVAR").filter(|_| !place.is_empty())?;
            let (size, n) = (t.u16(6)? as usize, t.u16(8)? as usize);
            let at = (0..n).map(|i| 12 + i * size).find(|at| t.0.get(*at..at + 4) == Some(tag))?;
            Changes::read(t.at16(10)?)?.at(t.u16(at + 4)?, t.u16(at + 6)?, place).map(f32::round)
        };
        change().unwrap_or(0.0)
    }

    /// How much wider a glyph is at a place. `None` if the font does not say it
    /// apart from its shape.
    pub(super) fn width_change(&self, glyph: u16, place: &[i16]) -> Option<f32> {
        let t = self.table(b"HVAR")?;
        let (outer, inner) = match t.at32(8) {
            Some(map) => entry(map, glyph as u32)?,
            None => (0, glyph),
        };
        Some(Changes::read(t.at32(4)?)?.at(outer, inner, place).unwrap_or(0.0))
    }
}

/// The line of pieces of an axis that is not even.
fn mapped(map: Data, n: usize, v: i64) -> i64 {
    let at = |i: usize| Some((map.i16(2 + i * 4)? as i64 * 4, map.i16(4 + i * 4)? as i64 * 4));
    let mut last = (0, 0);
    for i in 0..n {
        let Some(p) = at(i) else { return v };
        if p.0 == v {
            return p.1;
        }
        if p.0 > v {
            if i == 0 {
                return v;
            }
            let part = over(v - last.0, p.0 - last.0);
            return last.1 + ((p.1 - last.1) * part + 0x8000).div_euclid(0x10000);
        }
        last = p;
    }
    v
}

/// The two numbers a thing has in a table of changes.
pub(super) fn entry(map: Data, i: u32) -> Option<(u16, u16)> {
    let (n, from) = if map.u8(0)? == 0 { (map.u16(2)? as u32, 4) } else { (map.u32(2)?, 6) };
    let format = map.u8(1)?;
    let (size, inner) = ((format >> 4 & 3) as usize + 1, (format & 15) as u32 + 1);
    let at = from + i.min(n.checked_sub(1)?) as usize * size;
    let v = map.0.get(at..at + size)?.iter().fold(0u32, |v, b| v << 8 | *b as u32);
    Some(((v >> inner) as u16, (v & ((1 << inner) - 1)) as u16))
}

/// How much a number changes at `at` between where it starts, its most and
/// where it ends.
#[inline]
pub(super) fn part(at: i16, [start, most, end]: [i16; 3]) -> f32 {
    let (v, start, most, end) = (at as f32, start as f32, most as f32, end as f32);
    if most == 0.0 || start > most || most > end || start < 0.0 && end > 0.0 || v == most {
        1.0
    } else if v <= start || v >= end {
        0.0
    } else if v < most {
        (v - start) / (most - start)
    } else {
        (end - v) / (end - most)
    }
}

/// A table with how much things change at the places of a font.
#[derive(Clone, Copy)]
pub(super) struct Changes<'a> {
    data: Data<'a>,
    regions: Data<'a>,
}

impl<'a> Changes<'a> {
    pub fn read(data: Data<'a>) -> Option<Self> {
        (data.u16(0)? == 1).then_some(Self { data, regions: data.at32(2)? })
    }

    fn list(&self, outer: u16) -> Option<Data<'a>> {
        if outer >= self.data.u16(6)? { None } else { self.data.at32(8 + outer as usize * 4) }
    }

    /// How much each of the changes of a list counts at a place.
    pub fn parts(&self, outer: u16, place: &[i16]) -> Option<Vec<f32>> {
        let list = self.list(outer)?;
        let axes = self.regions.u16(0)? as usize;
        let one = |i: usize| {
            let region = 4 + list.u16(6 + i * 2)? as usize * axes * 6;
            (0..axes).try_fold(1.0, |by, a| {
                let r = |k: usize| self.regions.i16(region + a * 6 + k * 2);
                Some(by * part(place.get(a).copied().unwrap_or(0), [r(0)?, r(1)?, r(2)?]))
            })
        };
        (0..list.u16(4)? as usize).map(one).collect()
    }

    pub fn at(&self, outer: u16, inner: u16, place: &[i16]) -> Option<f32> {
        let list = self.list(outer)?;
        let (words, n) = (list.u16(2)?, list.u16(4)? as usize);
        let (long, words) = (words & 0x8000 != 0, (words & 0x7fff) as usize);
        let (big, small) = if long { (4, 2) } else { (2, 1) };
        let row = 6 + n * 2 + inner as usize * (words * big + n.checked_sub(words)? * small);
        if inner >= list.u16(0)? {
            return None;
        }
        self.parts(outer, place)?.iter().enumerate().try_fold(0.0, |sum, (i, by)| {
            let at = row + i.min(words) * big + i.saturating_sub(words) * small;
            let v = match if i < words { big } else { small } {
                4 => list.u32(at)? as i32 as f32,
                2 => list.i16(at)? as f32,
                _ => list.u8(at)? as i8 as f32,
            };
            Some(sum + v * by)
        })
    }
}
