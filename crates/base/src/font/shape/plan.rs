//! Which features of a font are used for an alphabet, and in which order.

use super::apply::{Apply, Use};
use super::buffer::Buffer;
use super::layout::{Layout, Table};
use super::{Job, Kind, indic};
use crate::font::Data;

/// How a feature is used.
pub const EVERYWHERE: u8 = 1;
/// These letters are seen, because who made the font says what to do with them.
pub const NON_JOINERS: u8 = 2;
pub const JOINERS: u8 = 4;
/// It does not go from a syllable to the next.
pub const SYLLABLE: u8 = 8;
/// If the font does not have it, something is done instead.
pub const INSTEAD: u8 = 16;

/// Something to do between two groups of features. It says if it changed which
/// glyphs there are.
pub type Step = fn(&mut Job) -> bool;

type Tag = [u8; 4];

struct Wanted {
    tag: Tag,
    how: u8,
    /// It is not one that others took out.
    on: bool,
    stage: [usize; 2],
}

/// The place of the letters that have it everywhere, among the ones that say
/// which features a letter has.
const ALL: u32 = 1 << 31;

struct Feature {
    tag: Tag,
    index: [Option<u16>; 2],
    stage: [usize; 2],
    mask: u32,
    how: u8,
}

#[derive(Default)]
struct Stage {
    uses: Vec<Use>,
    then: Option<Step>,
}

pub struct Plan {
    pub kind: Kind,
    pub script: Tag,
    pub rtl: bool,
    pub loose: bool,
    /// The features every letter has.
    pub all: u32,
    features: Vec<Feature>,
    stages: [Vec<Stage>; 2],
    pub indic: Option<Box<indic::Known>>,
    pub places: bool,
    pub kerns: bool,
    pub has_marks: bool,
}

/// The features that are wanted, in the order they are asked for.
pub struct Wants<'s, 'a> {
    tables: [Option<(&'s Table<'a>, Data<'a>)>; 2],
    wanted: Vec<Wanted>,
    /// What comes after each stage.
    then: [Vec<Option<Step>>; 2],
}

impl Wants<'_, '_> {
    fn add(&mut self, tag: &Tag, how: u8, on: bool) {
        let stage = [self.then[0].len(), self.then[1].len()];
        self.wanted.push(Wanted { tag: *tag, how, on, stage });
    }
    /// For all the letters.
    pub fn on(&mut self, tag: &Tag, how: u8) {
        self.add(tag, how | EVERYWHERE, true);
    }
    /// For the letters that say so.
    pub fn some(&mut self, tag: &Tag, how: u8) {
        self.add(tag, how, true);
    }
    pub fn off(&mut self, tag: &Tag) {
        self.add(tag, EVERYWHERE, false);
    }
    /// What comes now is done after all that was asked for.
    pub fn pause(&mut self) {
        self.then[0].push(None);
    }
    pub fn then(&mut self, step: Step) {
        self.then[0].push(Some(step));
    }
    pub fn has(&self, tag: &Tag) -> bool {
        self.tables.iter().flatten().any(|(t, s)| find(t, *s, tag).is_some())
    }
}

/// The features of an alphabet with the language most use with it.
fn language<'a>(script: Data<'a>) -> Data<'a> {
    script.at16(0).unwrap_or_default()
}

fn find(table: &Table, script: Data, tag: &Tag) -> Option<u16> {
    let l = language(script);
    let all = (0..l.u16(4)? as usize).map_while(|i| l.u16(6 + i * 2));
    all.into_iter().find(|i| table.feature_tag(*i).as_ref() == Some(tag))
}

fn required(table: &Table, script: Data) -> Option<(u16, Tag)> {
    let i = language(script).u16(2).filter(|i| *i != 0xffff)?;
    Some((i, table.feature_tag(i)?))
}

/// The names an alphabet has in the fonts, from the newest to the oldest.
fn names(script: &Tag) -> Vec<Tag> {
    let new: &[u8] = match script {
        b"Beng" => b"bng",
        b"Deva" => b"dev",
        b"Gujr" => b"gjr",
        b"Guru" => b"gur",
        b"Knda" => b"knd",
        b"Mlym" => b"mlm",
        b"Orya" => b"ory",
        b"Taml" => b"tml",
        b"Telu" => b"tel",
        b"Mymr" => b"mym",
        _ => b"",
    };
    let with = |n| new.first_chunk::<3>().map(|[a, b, c]| [*a, *b, *c, n]);
    let mut all: Vec<Tag> = with(b'3').filter(|_| script != b"Mymr").into_iter().chain(with(b'2')).collect();
    all.push(match script {
        b"Hira" => *b"kana",
        b"Laoo" => *b"lao ",
        b"Yiii" => *b"yi  ",
        b"Nkoo" => *b"nko ",
        b"Vaii" => *b"vai ",
        b"Zmth" => *b"math",
        [a, rest @ ..] => [a.to_ascii_lowercase(), rest[0], rest[1], rest[2]],
    });
    all
}

impl Plan {
    pub fn new(layout: &Layout, script: Tag, rtl: bool, loose: bool, asked: &[Tag]) -> Self {
        // The name an alphabet has even if it is not its own one.
        let mut any = [None; 2];
        let mut tables = [None; 2];
        for (i, t) in [&layout.gsub, &layout.gpos].into_iter().enumerate() {
            let Some(t) = t else { continue };
            let own = names(&script).into_iter().find_map(|n| Some((n, t.script(&n)?)));
            let other = || [b"DFLT", b"dflt", b"latn"].into_iter().find_map(|n| Some((*n, t.script(n)?)));
            let Some((name, data)) = own.or_else(other) else { continue };
            any[i] = Some(name);
            tables[i] = Some((t, data));
        }
        let kind = Kind::of(&script, any[0]);
        let mut w = Wants { tables, wanted: Vec::new(), then: Default::default() };
        ask(&mut w, kind, script, rtl, loose);
        for tag in asked {
            match tag[0] & OFF {
                0 => w.on(tag, 0),
                _ => w.off(&without(*tag)),
            }
        }
        w.then.iter_mut().for_each(|t| t.push(None));
        let mut p = Self {
            kind,
            script,
            rtl,
            loose,
            all: ALL,
            features: Vec::new(),
            stages: Default::default(),
            indic: None,
            places: layout.gpos.is_some() && (kind != Kind::Hebrew || any[1] == Some(*b"hebr")),
            kerns: false,
            has_marks: false,
        };
        p.fill(w);
        let kern = p.features.iter().any(|f| &f.tag == b"kern" && f.index[1].is_some());
        p.kerns = !(kern && p.places) && kind.has_old_ways() && layout.font.table(b"kern").is_some();
        p.has_marks = p.mask(b"mark") != 0;
        p.indic = (kind == Kind::Indic).then(|| Box::new(indic::Known::new(&p, layout, any[0])));
        p
    }

    fn fill(&mut self, mut w: Wants) {
        let need = w.tables.map(|t| t.and_then(|(t, s)| required(t, s)));
        let mut need_at = [0; 2];
        // The same one asked for many times is one, as the last time says.
        w.wanted.sort_by_key(|w| w.tag);
        let mut bit = 4;
        for same in w.wanted.chunk_by(|a, b| a.tag == b.tag) {
            let last = &same[same.len() - 1];
            let since = same.iter().rposition(|w| w.how & EVERYWHERE != 0).unwrap_or(0);
            let on = same[since..].iter().any(|w| w.on);
            if !on {
                continue;
            }
            let least = |k: usize| same.iter().map(|w| w.stage[k]).min().unwrap_or(0);
            let (tag, stage) = (last.tag, [least(0), least(1)]);
            for k in 0..2 {
                if need[k].is_some_and(|n| n.1 == tag) {
                    need_at[k] = stage[k];
                }
            }
            let index = w.tables.map(|t| t.and_then(|(t, s)| find(t, s, &tag)));
            let instead = same.iter().any(|w| w.how & INSTEAD != 0);
            if index == [None; 2] && !instead {
                continue;
            }
            let mask = if last.how & EVERYWHERE != 0 {
                ALL
            } else {
                bit += 1;
                1 << (bit - 1)
            };
            // How it is used is what the first one says.
            self.features.push(Feature { tag, index, stage, mask, how: same[0].how });
        }
        for k in 0..2 {
            let Some((table, _)) = w.tables[k] else { continue };
            for (i, then) in w.then[k].iter().enumerate() {
                let mut uses: Vec<Use> = Vec::new();
                let mut add = |feature: u16, mask: u32, how: u8| {
                    let one = |lookup| Use {
                        lookup,
                        mask,
                        non_joiners: how & NON_JOINERS == 0,
                        joiners: how & JOINERS == 0,
                        syllable: how & SYLLABLE != 0,
                    };
                    uses.extend(table.feature(feature).filter(|l| (*l as usize) < table.many()).map(one));
                };
                if let Some((feature, _)) = need[k].filter(|_| need_at[k] == i) {
                    add(feature, ALL, 0);
                }
                for f in self.features.iter().filter(|f| f.stage[k] == i) {
                    if let Some(feature) = f.index[k] {
                        add(feature, f.mask, f.how);
                    }
                }
                uses.sort_by_key(|u| u.lookup);
                uses.dedup_by(|b, a| {
                    let same = a.lookup == b.lookup;
                    if same {
                        a.mask |= b.mask;
                        a.non_joiners &= b.non_joiners;
                        a.joiners &= b.joiners;
                    }
                    same
                });
                if !uses.is_empty() || then.is_some() {
                    self.stages[k].push(Stage { uses, then: *then });
                }
            }
        }
    }

    /// What a letter needs in its mask to have a feature.
    pub fn mask(&self, tag: &Tag) -> u32 {
        self.features.binary_search_by_key(tag, |f| f.tag).map_or(0, |i| self.features[i].mask)
    }

    /// If any of the lookups of a feature that change glyphs is so.
    pub fn any_lookup(&self, table: &Table, tag: &Tag, so: impl Fn(u16) -> bool) -> bool {
        let index = self.features.binary_search_by_key(tag, |f| f.tag).ok().and_then(|i| self.features[i].index[0]);
        index.is_some_and(|i| table.feature(i).any(so))
    }
}

impl Job<'_, '_> {
    /// Does all the font says to change the glyphs, or to move them.
    pub fn stages(&mut self, moves: bool) {
        let table = if moves { &self.layout.gpos } else { &self.layout.gsub };
        let plan = self.plan;
        for stage in &plan.stages[moves as usize] {
            if let Some(table) = table {
                let b: &mut Buffer = self.b;
                let mut a = Apply::new(self.layout, table, b, moves);
                stage.uses.iter().for_each(|u| a.all(u));
            }
            if stage.then.is_some_and(|then| then(self)) {
                self.b.count_digest();
            }
        }
    }
}

/// In the first letter of a feature that is not wanted.
const OFF: u8 = 0x80;

/// A feature, to ask for texts that do not use it.
pub fn without(mut tag: Tag) -> Tag {
    tag[0] ^= OFF;
    tag
}

/// The features of all the texts, and the ones of each alphabet.
fn ask(w: &mut Wants, kind: Kind, script: Tag, rtl: bool, loose: bool) {
    w.on(b"rvrn", 0);
    w.pause();
    if rtl {
        w.on(b"rtla", 0);
        w.some(b"rtlm", 0);
    } else {
        w.on(b"ltra", 0);
        w.on(b"ltrm", 0);
    }
    for tag in [b"frac", b"numr", b"dnom"] {
        w.some(tag, 0);
    }
    w.on(b"Harf", 0);
    w.on(b"HARF", 0);
    kind.ask(w, script);
    w.on(b"Buzz", 0);
    w.on(b"BUZZ", 0);
    for tag in [b"abvm", b"blwm", b"ccmp", b"locl"] {
        w.on(tag, 0);
    }
    w.on(b"mark", NON_JOINERS | JOINERS);
    w.on(b"mkmk", NON_JOINERS | JOINERS);
    for tag in [b"rlig", b"calt", b"clig", b"curs", b"dist"] {
        w.on(tag, 0);
    }
    w.on(b"kern", INSTEAD);
    w.on(b"liga", 0);
    w.on(b"rclt", 0);
    if loose {
        // Letters with space between them are not joined, if it is only for
        // how they look.
        for tag in [b"liga", b"clig", b"dlig", b"hlig"] {
            w.off(tag);
        }
    }
    kind.change(w);
}
