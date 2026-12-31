//! Which font each letter has: the one that was asked for, and another one of
//! the system for the letters it does not have.

use crate::unit;
use crate::value::SharedText;
use axiokyn_base::font::{Font, Measures, Run, Shaper, without};
use axiokyn_base::fonts::{self, Letters, Others, Source};
use axiokyn_base::map;
use axiokyn_base::unicode::{Script, decompose, general, kind, nfc};
use std::collections::HashMap;
use std::rc::Rc;

/// A font with its weight, ready to be used.
pub struct Face {
    pub font: Font<'static>,
    pub place: Vec<i16>,
    asked: Rc<[Tag]>,
    pub shaper: Shaper<'static>,
    /// Some letters have colours of their own.
    pub colored: bool,
}

impl Face {
    pub fn measures(&self) -> Measures {
        self.font.measures(&self.place)
    }

    /// How much of a letter it does not have: 0 if it can be drawn well.
    fn lacks(&mut self, letter: &str, script: Script) -> usize {
        match missing(&self.font, letter) {
            0 if self.puts_accents(letter, script) => 0,
            0 => 1,
            n => n * 2,
        }
    }

    /// Whether it knows where the accents of a letter go. There are fonts that
    /// have one, but not its place on every letter: it would be on the next one.
    fn puts_accents(&mut self, letter: &str, script: Script) -> bool {
        let mut chars = letter.chars();
        let alone = chars.next().is_none_or(|c| self.font.glyph(c).is_some()) && chars.next().is_none();
        if alone || !matches!(&script.tag(), b"Latn" | b"Grek" | b"Cyrl") {
            return true;
        }
        let run = Run { text: letter, before: "", after: "", script, rtl: false, loose: false };
        self.shaper.shape(&run).iter().skip(1).all(|g| (g.x, g.y) != (0, 0))
    }
}

/// Something a font can do that is asked for by name, like `tnum`.
type Tag = [u8; 4];

/// A name can say what to ask the font for after two points, as in
/// "Inter:tnum": what it is of, and what is asked. With a minus it is what the
/// font has to leave out ([`axiokyn_base::font::without`]).
fn parts(name: &str) -> (&str, Rc<[Tag]>) {
    let (name, asked) = name.split_once(':').unwrap_or((name, ""));
    let tag = |t: &str| match t.strip_prefix('-') {
        Some(t) => t.as_bytes().try_into().ok().map(without),
        None => t.as_bytes().try_into().ok(),
    };
    (name.trim(), asked.split([',', ' ']).filter_map(tag).collect())
}

/// The fonts for a family and a weight.
struct Family {
    name: SharedText,
    weight: i32,
    first: u32,
    /// It has all the letters of a keyboard.
    plain: bool,
    /// The face of each letter it does not have.
    others: HashMap<(Script, Box<str>), u32>,
}

/// More fonts than these are not tried for a letter.
const MOST: usize = 16;

pub struct Fonts {
    /// The ones that come with the app.
    own: Vec<Font<'static>>,
    pub faces: Vec<Face>,
    /// Which face a font of the system is with a weight.
    system: HashMap<(Source, u16, Rc<[Tag]>), Option<u32>>,
    /// The ones to try for some letters with a weight: it takes a while to know.
    others: HashMap<(Letters, u16), Others>,
    families: Vec<Family>,
}

impl Fonts {
    pub fn new() -> Self {
        Self::with(unit::unit().unit.fonts.iter().map(|r| unit::resource(*r)))
    }

    /// `files`: the ones that come with the app.
    pub fn with(files: impl Iterator<Item = &'static [u8]>) -> Self {
        let own = files.flat_map(|d| (0..Font::many(d)).filter_map(|i| Font::read(d, i))).collect();
        Self { own, faces: Vec::new(), system: HashMap::new(), others: HashMap::new(), families: Vec::new() }
    }

    pub fn add(&mut self, file: &'static [u8]) {
        self.own.extend((0..Font::many(file)).filter_map(|i| Font::read(file, i)));
        // Some may have been looked for already.
        self.families.clear();
    }

    /// The number of a family with a weight. `None` if there are no fonts.
    pub fn family(&mut self, name: &SharedText, weight: i32) -> Option<usize> {
        if let Some(i) = self.families.iter().position(|f| f.weight == weight && f.name == *name) {
            return Some(i);
        }
        let wanted = if weight == 0 { 400 } else { weight.clamp(1, 1000) as u16 };
        let first = self.first(name, wanted)?;
        let font = &self.faces[first as usize].font;
        let plain = (' '..='~').all(|c| font.glyph(c).is_some());
        self.families.push(Family { name: name.clone(), weight, first, plain, others: HashMap::new() });
        Some(self.families.len() - 1)
    }

    fn first(&mut self, name: &str, weight: u16) -> Option<u32> {
        let (name, asked) = parts(name);
        if !name.is_empty() {
            let best = |f: &&Font| (f.is_unusual(), fonts::away(weight, f.weights()));
            if let Some(font) = self.own.iter().filter(|f| f.is_of(name)).min_by_key(best).copied() {
                return Some(self.face(font, weight, &asked));
            }
        }
        let named = [name, "system-ui"].into_iter().filter(|n| !n.is_empty());
        let mut named = named.filter_map(|n| fonts::named(n, weight));
        if let Some(face) = named.find_map(|s| self.open(s, weight, &asked)) {
            return Some(face);
        }
        // Without fonts in the system, any of the app is better than none.
        self.own.first().copied().map(|f| self.face(f, weight, &asked))
    }

    fn open(&mut self, s: Source, weight: u16, asked: &Rc<[Tag]>) -> Option<u32> {
        let key = (s, weight, asked.clone());
        if let Some(known) = self.system.get(&key) {
            return *known;
        }
        let font = map::open(&key.0.file).and_then(|d| Font::read(d, key.0.index));
        let face = font.map(|f| self.face(f, weight, asked));
        self.system.insert(key, face);
        face
    }

    fn face(&mut self, font: Font<'static>, weight: u16, asked: &Rc<[Tag]>) -> u32 {
        let place = font.place(&[(*b"wght", weight as f32)]);
        let same = |f: &Face| f.font.is(&font) && f.place == place && f.asked == *asked;
        if let Some(i) = self.faces.iter().position(same) {
            return i as u32;
        }
        let shaper = Shaper::new(font, &place, asked);
        self.faces.push(Face { font, shaper, colored: font.has_colours(), place, asked: asked.clone() });
        self.faces.len() as u32 - 1
    }

    /// The face a family has for most letters.
    pub fn usual(&self, family: usize) -> u32 {
        self.families[family].first
    }

    /// If all the letters of a keyboard are in its usual face.
    pub fn is_plain(&self, family: usize) -> bool {
        self.families[family].plain
    }

    /// The face for a letter, with all that goes with it.
    pub fn choose(&mut self, family: usize, letter: &str, script: Script) -> u32 {
        let f = &self.families[family];
        let picture = is_picture(letter);
        let own = self.faces[f.first as usize].lacks(letter, script);
        if own == 0 && !picture {
            return f.first;
        }
        let key = (script, letter.into());
        if let Some(face) = f.others.get(&key) {
            return *face;
        }
        let weight = if f.weight == 0 { 400 } else { f.weight.clamp(1, 1000) as u16 };
        let mut best = (own, f.first);
        if !(picture && self.search(Letters::Pictures, letter, script, weight, &mut best)) && best.0 > 0 {
            self.search(Letters::Of(script), letter, script, weight, &mut best);
        }
        self.families[family].others.insert(key, best.1);
        best.1
    }

    /// Takes the first one that has all of it, or the one with more of it.
    fn search(&mut self, kind: Letters, letter: &str, script: Script, weight: u16, best: &mut (usize, u32)) -> bool {
        let Some(c) = letter.chars().find(|c| counts(*c)) else { return best.0 == 0 };
        let (mut from, nothing) = (0, Rc::default());
        for _ in 0..MOST {
            let others = self.others.entry((kind, weight)).or_insert_with(|| Others::new(kind, weight));
            let Some((i, source)) = others.find(from, c) else { break };
            from = i + 1;
            let Some(face) = self.open(source, weight, &nothing) else { continue };
            let missing = self.faces[face as usize].lacks(letter, script);
            if missing == 0 {
                *best = (0, face);
                return true;
            }
            if missing < best.0 {
                *best = (missing, face);
            }
        }
        false
    }
}

/// It is to be a drawing in colours.
fn is_picture(letter: &str) -> bool {
    let Some(c) = letter.chars().next().filter(|c| *c > '\u{a8}' || letter.len() > 1) else { return false };
    let k = kind(c);
    k.is_picture() && !letter.contains('\u{fe0e}') || k.is_emoji() && letter.contains('\u{fe0f}')
}

/// If a font needs to have it.
fn counts(c: char) -> bool {
    let k = kind(c);
    !k.is_silent() && !k.is_control() && !matches!(c, '\u{fe00}'..='\u{fe0f}')
}

/// How many of these letters a font does not have.
fn missing(font: &Font, letter: &str) -> usize {
    let is_there = |c: char| has(font, c) || !counts(c);
    let n = letter.chars().filter(|c| !is_there(*c)).count();
    // A letter with its accent can be a single one there.
    if n > 0 && letter.chars().nth(1).is_some() && nfc(letter).chars().all(is_there) { 0 } else { n }
}

/// What it is made of, or something like it, is also good.
fn has(font: &Font, c: char) -> bool {
    font.glyph(c).is_some()
        || match c {
            '\u{2011}' => has(font, '\u{2010}'),
            c if kind(c).general() == general::ZS => has(font, ' '),
            c => decompose(c).is_some_and(|(a, b)| has(font, a) && b.is_none_or(|b| has(font, b))),
        }
}
