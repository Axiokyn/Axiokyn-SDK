//! The tables where a font says which glyphs go in the place of others and how
//! some are put next to or on others: "GDEF", "GSUB" and "GPOS".

use std::cell::{Cell, OnceCell};

use super::buffer::{BASE, Digest, LIGATURE, MARK};
use crate::font::var::Changes;
use crate::font::{Data, Font, first};

impl Data<'_> {
    /// The place of a glyph in a list of them.
    #[inline]
    pub(super) fn covers(self, g: u16) -> Option<usize> {
        let n = self.u16(2)? as usize;
        match self.u16(0)? {
            1 => {
                let i = first(n, |i| self.u16(4 + i * 2).is_none_or(|v| v >= g))?;
                (self.u16(4 + i * 2)? == g).then_some(i)
            }
            2 => {
                let at = 4 + 6 * first(n, |i| self.u16(4 + i * 6 + 2).is_none_or(|v| v >= g))?;
                let from = self.u16(at)?;
                Some(self.u16(at + 4)? as usize + g.checked_sub(from)? as usize)
            }
            _ => None,
        }
    }

    /// The class a list of them gives it: 0 if it does not name it.
    #[inline]
    pub(super) fn class(self, g: u16) -> u16 {
        let class = || match self.u16(0)? {
            1 => {
                let i = g.checked_sub(self.u16(2)?)?;
                if i < self.u16(4)? { self.u16(6 + i as usize * 2) } else { None }
            }
            2 => {
                let n = self.u16(2)? as usize;
                let at = 4 + 6 * first(n, |i| self.u16(4 + i * 6 + 2).is_none_or(|v| v >= g))?;
                if self.u16(at)? <= g { self.u16(at + 4) } else { None }
            }
            _ => None,
        };
        class().unwrap_or(0)
    }

    fn digest(self) -> Digest {
        let mut d = Digest::default();
        let n = self.u16(2).unwrap_or(0) as usize;
        match self.u16(0) {
            Some(1) => (0..n).map_while(|i| self.u16(4 + i * 2)).for_each(|g| d.add(g)),
            Some(2) => {
                let ranges = (0..n).map_while(|i| Some((self.u16(4 + i * 6)?, self.u16(6 + i * 6)?)));
                ranges.for_each(|(a, b)| d.add_range(a, b));
            }
            _ => {}
        }
        d
    }
}

/// Which letters a lookup does not see.
pub const RIGHT_TO_LEFT: u32 = 1;
pub const NO_MARKS: u32 = 8;
const NOT_SEEN: u32 = BASE as u32 | LIGATURE as u32 | MARK as u32;
/// Only the marks of a set, which is in the other half of the number, or of a
/// class.
const SET: u32 = 0x10;
const OF_CLASS: u32 = 0xff00;

/// Something to do with the glyphs, in one of a few ways.
pub struct Lookup<'a> {
    pub flags: u32,
    pub kind: u16,
    pub digest: Digest,
    pub parts: Vec<Part<'a>>,
}

pub struct Part<'a> {
    pub data: Data<'a>,
    /// The glyphs it starts with.
    pub from: Data<'a>,
    pub digest: Digest,
}

pub struct Table<'a> {
    pub data: Data<'a>,
    list: Data<'a>,
    lookups: Vec<OnceCell<Option<Lookup<'a>>>>,
    /// The kind of lookup that only says where the other one is.
    far: u16,
    /// Which of its groups of changes is for the place of the font.
    changed: Option<Data<'a>>,
    /// How much may be read of it: a broken one can be very long.
    left: Cell<usize>,
}

impl<'a> Table<'a> {
    fn read(data: Data<'a>, far: u16, place: &[i16]) -> Option<Self> {
        if data.u16(0)? != 1 {
            return None;
        }
        let list = data.at16(8)?;
        let n = (list.u16(0)? as usize).min(list.0.len() / 2);
        let lookups = std::iter::repeat_with(OnceCell::new).take(n).collect();
        let changed = if data.u16(2)? > 0 { data.at32(10).and_then(|t| changes(t, place)) } else { None };
        Some(Self { data, list, lookups, far, changed, left: Cell::new(1 << 24) })
    }

    pub fn many(&self) -> usize {
        self.lookups.len()
    }

    #[inline]
    pub fn lookup(&self, i: usize) -> Option<&Lookup<'a>> {
        self.lookups.get(i)?.get_or_init(|| self.read_lookup(i)).as_ref()
    }

    fn read_lookup(&self, i: usize) -> Option<Lookup<'a>> {
        let t = self.list.at16(2 + i * 2)?;
        let (mut kind, flags, n) = (t.u16(0)?, t.u16(2)? as u32, t.u16(4)? as usize);
        let set = if flags & SET != 0 { t.u16(6 + n * 2)? as u32 } else { 0 };
        let mut parts = Vec::new();
        for i in 0..n {
            let Some(mut data) = t.at16(6 + i * 2) else { continue };
            if t.u16(0)? == self.far {
                let Some(there) = data.at32(4) else { continue };
                (kind, data) = (data.u16(2)?, there);
            }
            // Where the list of glyphs is depends on what it is.
            let from = match (self.far, kind, data.u16(0)) {
                (7, 5, Some(3)) | (9, 7, Some(3)) => data.at16(6),
                (7, 6, Some(3)) | (9, 8, Some(3)) => {
                    let back = data.u16(2).unwrap_or(0) as usize;
                    if data.u16(4 + back * 2) == Some(0) { None } else { data.at16(6 + back * 2) }
                }
                _ => data.at16(2),
            };
            let Some(from) = from else { continue };
            self.left.set(self.left.get().saturating_sub(16 + from.u16(2).unwrap_or(0) as usize));
            if !(1..=8).contains(&kind) || self.left.get() == 0 {
                return None;
            }
            parts.push(Part { data, from, digest: from.digest() });
        }
        let mut digest = Digest::default();
        parts.iter().for_each(|p| digest.join(&p.digest));
        Some(Lookup { flags: flags | set << 16, kind, digest, parts })
    }

    /// The part for an alphabet and the language most use with it.
    pub fn script(&self, tag: &[u8; 4]) -> Option<Data<'a>> {
        let list = self.data.at16(4)?;
        let n = list.u16(0)? as usize;
        let at = (0..n).map(|i| 2 + i * 6).find(|at| list.0.get(*at..at + 4) == Some(tag))?;
        list.at16(at + 4)
    }

    /// The lookups of a feature, by its number.
    pub fn feature(&self, i: u16) -> impl Iterator<Item = u16> + use<'a> {
        let list = || self.data.at16(6)?.at16(2 + i as usize * 6 + 4);
        let other = || {
            let t = self.changed?;
            let n = t.u16(4)? as usize;
            let at = 6 + 6 * first(n, |k| t.u16(6 + k * 6).is_none_or(|v| v >= i))?;
            if t.u16(at)? == i { t.at32(at + 2) } else { None }
        };
        let f = other().or_else(list).unwrap_or_default();
        (0..f.u16(2).unwrap_or(0) as usize).map_while(move |k| f.u16(4 + k * 2))
    }

    pub fn feature_tag(&self, i: u16) -> Option<[u8; 4]> {
        let list = self.data.at16(6)?;
        if i >= list.u16(0)? { None } else { list.0.get(2 + i as usize * 6..)?.first_chunk().copied() }
    }
}

/// The features that are others at a place of a font with many weights.
fn changes<'a>(t: Data<'a>, place: &[i16]) -> Option<Data<'a>> {
    let so = |set: Data| {
        (0..set.u16(0)? as usize).try_fold(true, |all, i| {
            let c = set.at32(2 + i * 4)?;
            let v = place.get(c.u16(2)? as usize).copied().unwrap_or(0);
            Some(all && c.u16(0)? == 1 && c.i16(4)? <= v && v <= c.i16(6)?)
        })
    };
    let n = t.u32(4)? as usize;
    let at = (0..n).map(|i| 8 + i * 8).take_while(|at| t.u32(*at).is_some());
    let mut at = at.filter(|at| t.at32(*at).is_none_or(|set| so(set) == Some(true)));
    t.at32(at.next()? + 4)
}

pub struct Layout<'a> {
    pub font: Font<'a>,
    pub place: Vec<i16>,
    /// The kind of each glyph, the class of each mark and some sets of them.
    pub kinds: Option<Data<'a>>,
    marks: Option<Data<'a>>,
    sets: Option<Data<'a>>,
    changes: Option<Changes<'a>>,
    pub gsub: Option<Table<'a>>,
    pub gpos: Option<Table<'a>>,
}

impl<'a> Layout<'a> {
    pub fn read(font: Font<'a>, place: &[i16]) -> Self {
        let table = |tag, far| font.table(tag).and_then(|t| Table::read(t, far, place));
        let long = |tag| font.table(tag).map_or(0, |t| t.0.len());
        let gdef = font.table(b"GDEF").filter(|t| t.u16(0) == Some(1));
        let bad = is_bad([long(b"GDEF"), long(b"GSUB"), long(b"GPOS")]);
        let gdef = gdef.filter(|_| !bad).unwrap_or_default();
        let version = gdef.u16(2).unwrap_or(0);
        Self {
            place: place.to_vec(),
            kinds: gdef.at16(4),
            marks: gdef.at16(10),
            sets: if version >= 2 { gdef.at16(12) } else { None },
            changes: if version >= 3 { gdef.at32(14).and_then(Changes::read) } else { None },
            gsub: table(b"GSUB", 7),
            gpos: table(b"GPOS", 9),
            font,
        }
    }

    pub fn class(&self, g: u16) -> u16 {
        match self.kinds.map_or(0, |t| t.class(g)) {
            1 => BASE,
            2 => LIGATURE,
            3 => MARK | self.marks.map_or(0, |t| t.class(g)) << 8,
            _ => 0,
        }
    }

    /// If a lookup with these flags sees a glyph.
    pub fn sees(&self, flags: u32, class: u16, g: u16) -> bool {
        if class as u32 & flags & NOT_SEEN != 0 {
            return false;
        }
        if class & MARK == 0 {
            true
        } else if flags & SET != 0 {
            let set = || self.sets?.at32(4 + (flags >> 16) as usize * 4)?.covers(g);
            set().is_some()
        } else {
            flags & OF_CLASS == 0 || flags & OF_CLASS == class as u32 & OF_CLASS
        }
    }

    /// How much a number changes at the place of the font. `at`: where it says
    /// how, counted from `data`.
    pub fn change(&self, data: Data, at: usize) -> f32 {
        let change = || {
            let changes = self.changes.as_ref()?;
            let d = data.at16(at)?;
            if d.u16(4)? != 0x8000 {
                return None;
            }
            changes.at(d.u16(0)?, d.u16(2)?, &self.place)
        };
        change().unwrap_or(0.0)
    }

    /// The point by which a glyph is put on others.
    pub fn anchor(&self, d: Data) -> Option<(f32, f32)> {
        let (x, y) = (d.i16(2)? as f32, d.i16(4)? as f32);
        Some(if d.u16(0)? == 3 { (x + self.change(d, 6), y + self.change(d, 8)) } else { (x, y) })
    }
}

/// Some old fonts say that glyphs which are not marks are: HarfBuzz knows them
/// by how long their tables are.
fn is_bad(long: [usize; 3]) -> bool {
    BAD.contains(&long.map(|l| l as u32))
}

#[rustfmt::skip]
const BAD: [[u32; 3]; 40] = [
    [442, 2874, 42038], [430, 2874, 40662], [442, 2874, 39116], [430, 2874, 39374], [490, 3046, 41638],
    [478, 3046, 41902], [898, 12554, 46470], [910, 12566, 47732], [928, 23298, 59332], [940, 23310, 60732],
    [964, 23836, 60072], [976, 23832, 61456], [994, 24474, 60336], [1006, 24470, 61740], [1006, 24576, 61346],
    [1018, 24572, 62828], [1006, 24576, 61352], [1018, 24572, 62834], [832, 7324, 47162], [844, 7302, 45474],
    [180, 13054, 7254], [192, 12638, 7254], [192, 12690, 7254], [188, 248, 3852], [188, 264, 3426],
    [1058, 47032, 11818], [1046, 47030, 12600], [1058, 71796, 16770], [1046, 71790, 17862], [1046, 71788, 17112],
    [1058, 71794, 17514], [1330, 109904, 57938], [1330, 109904, 58972], [1004, 59092, 14836], [588, 5078, 14418],
    [588, 5078, 14238], [894, 17162, 33960], [894, 17154, 34472], [816, 7868, 17052], [816, 7868, 17138],
];
