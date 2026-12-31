//! From a text to the glyphs of a font and where each one goes: what is written
//! in many alphabets is not a letter beside another.
//!
//! It gives what HarfBuzz does, from which its rules are taken: the ones of
//! OpenType do not say everything, and fonts are made by looking at what comes
//! out of it. What it leaves out is said in `docs/gui.md`.

mod apply;
mod arabic;
mod buffer;
mod east;
mod indic;
mod layout;
mod normal;
mod old;
mod plan;
mod syllables;
#[rustfmt::skip]
#[allow(dead_code)]
mod tables;
mod universal;

use super::Font;
use crate::unicode::{Script, general, kind};
use buffer::{BASE, Buffer, GOES_ON, HIDDEN, JOINER, Letter, MARK, NON_JOINER, Place, SILENT};
use layout::Layout;
pub use plan::without;
use plan::{Plan, Wants};

/// Some letters of the same alphabet that go the same way.
#[derive(Clone, Copy, Debug)]
pub struct Run<'t> {
    pub text: &'t str,
    /// What is around it: the shape of its first and last letters may depend
    /// on it.
    pub before: &'t str,
    pub after: &'t str,
    pub script: Script,
    /// From right to left.
    pub rtl: bool,
    /// There will be space between its letters, so they are not joined only for
    /// how they look.
    pub loose: bool,
}

/// One of the drawings of a text, from the leftmost one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glyph {
    pub id: u16,
    /// Where the letters it is of start in the text. The ones of many glyphs
    /// and the glyphs of many letters have the first.
    pub at: u32,
    /// In the units of the font: how far the next one is, and how much this one
    /// is moved, to the right and up.
    pub advance: i32,
    pub x: i32,
    pub y: i32,
}

/// The rules an alphabet has besides the ones of the font.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Usual,
    Arabic,
    Hebrew,
    Thai,
    Hangul,
    Indic,
    Khmer,
    Myanmar,
    Universal,
}

/// When the marks stop being as wide as the font says.
#[derive(PartialEq)]
enum Narrow {
    Before,
    After,
    Never,
}

impl Kind {
    /// `font`: the name the alphabet has in the font. If it has the one of any
    /// alphabet, what it says is enough.
    fn of(script: &[u8; 4], font: Option<[u8; 4]>) -> Self {
        let any = font.is_some_and(|f| matches!(&f, b"DFLT" | b"latn"));
        match script {
            b"Arab" => Self::Arabic,
            b"Syrc" if font != Some(*b"DFLT") => Self::Arabic,
            b"Thai" | b"Laoo" => Self::Thai,
            b"Hang" => Self::Hangul,
            b"Hebr" => Self::Hebrew,
            b"Beng" | b"Deva" | b"Gujr" | b"Guru" | b"Knda" | b"Mlym" | b"Orya" | b"Taml" | b"Telu" if !any => {
                if font.is_some_and(|f| f[3] == b'3') { Self::Universal } else { Self::Indic }
            }
            b"Khmr" => Self::Khmer,
            b"Mymr" if !any && font != Some(*b"mymr") => Self::Myanmar,
            s if universal::SCRIPTS.contains(&s) && !any => Self::Universal,
            _ => Self::Usual,
        }
    }

    fn ask(self, w: &mut Wants, script: [u8; 4]) {
        match self {
            Self::Arabic => arabic::ask(w, script),
            Self::Hangul => east::ask_hangul(w),
            Self::Indic => indic::ask(w),
            Self::Khmer => syllables::ask_khmer(w),
            Self::Myanmar => syllables::ask_myanmar(w),
            Self::Universal => universal::ask(w),
            Self::Usual | Self::Hebrew | Self::Thai => {}
        }
    }

    /// What it does with the features of all the texts.
    fn change(self, w: &mut Wants) {
        match self {
            Self::Hangul => w.off(b"calt"),
            Self::Indic => indic::change(w),
            Self::Khmer => {
                w.on(b"clig", 0);
                w.off(b"liga");
            }
            _ => {}
        }
    }

    /// What fonts without the new tables need can be done with it.
    fn has_old_ways(self) -> bool {
        matches!(self, Self::Usual | Self::Arabic | Self::Hebrew | Self::Hangul)
    }

    fn narrow(self) -> Narrow {
        match self {
            Self::Usual | Self::Arabic | Self::Hebrew | Self::Thai => Narrow::After,
            Self::Myanmar | Self::Universal => Narrow::Before,
            Self::Hangul | Self::Indic | Self::Khmer => Narrow::Never,
        }
    }
}

/// The way an alphabet is read, if it is always the same.
fn is_rtl(script: &[u8; 4]) -> Option<bool> {
    const RTL: [&[u8; 4]; 34] = [
        b"Adlm", b"Arab", b"Armi", b"Avst", b"Chrs", b"Cprt", b"Elym", b"Gara", b"Hatr", b"Hebr", b"Khar", b"Lydi",
        b"Mand", b"Mani", b"Mend", b"Merc", b"Mero", b"Narb", b"Nbat", b"Nkoo", b"Orkh", b"Ougr", b"Palm", b"Phli",
        b"Phlp", b"Phnx", b"Prti", b"Rohg", b"Samr", b"Sarb", b"Sidt", b"Sogd", b"Sogo", b"Syrc",
    ];
    match script {
        b"Hung" | b"Ital" | b"Runr" | b"Tfng" => None,
        b"Thaa" | b"Yezi" => Some(true),
        s => Some(RTL.contains(&s)),
    }
}

/// What a text is being shaped with.
struct Job<'s, 'a> {
    layout: &'s Layout<'a>,
    plan: &'s Plan,
    b: &'s mut Buffer,
}

/// A font at a place of its weights, with what was found out of it.
pub struct Shaper<'a> {
    layout: Layout<'a>,
    asked: Vec<[u8; 4]>,
    plans: Vec<Plan>,
    buffer: Buffer,
}

impl<'a> Shaper<'a> {
    /// `place`: what `Font::place` gives; `asked`: the features to use besides
    /// the ones all texts have, like `tnum`.
    pub fn new(font: Font<'a>, place: &[i16], asked: &[[u8; 4]]) -> Self {
        let layout = Layout::read(font, place);
        Self { layout, asked: asked.to_vec(), plans: Vec::new(), buffer: Buffer::default() }
    }

    pub fn shape(&mut self, run: &Run) -> Vec<Glyph> {
        let script = run.script.tag();
        let so = |p: &Plan| (p.script, p.rtl, p.loose) == (script, run.rtl, run.loose);
        let i = self.plans.iter().position(so).unwrap_or_else(|| {
            self.plans.push(Plan::new(&self.layout, script, run.rtl, run.loose, &self.asked));
            self.plans.len() - 1
        });
        let mut job = Job { layout: &self.layout, plan: &self.plans[i], b: &mut self.buffer };
        job.start(run.text);
        if !job.b.all.is_empty() {
            job.shape(run);
        }
        let of = |(l, p): (&Letter, &Place)| Glyph { id: l.glyph, at: l.cluster, advance: p.advance, x: p.x, y: p.y };
        job.b.all.iter().zip(&job.b.places).map(of).collect()
    }
}

impl Letter {
    /// What a letter is, as it is written.
    fn new(c: char, cluster: usize, mask: u32) -> Self {
        let mut l = Self { cluster: cluster as u32, mask, ..Self::default() };
        l.set(c);
        l
    }

    fn set(&mut self, c: char) {
        let k = kind(c);
        (self.code, self.general, self.flags, self.order) = (c as u32, k.general(), 0, 0);
        if is_silent(c) {
            self.flags |= match c {
                '\u{200c}' => SILENT | NON_JOINER,
                '\u{200d}' => SILENT | JOINER,
                '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{e0020}'..='\u{e007f}' | '\u{34f}' => SILENT | HIDDEN,
                _ => SILENT,
            };
        }
        if self.is_mark() {
            self.flags |= GOES_ON;
            self.order = normal::order(c);
        }
    }

    fn letter(&self) -> char {
        char::from_u32(self.code).unwrap_or('\u{fffd}')
    }
    /// It is written on or with another one.
    fn is_mark(&self) -> bool {
        matches!(self.general, general::MC | general::ME | general::MN)
    }
    /// The place it has among the marks of a letter: 0 for all the others.
    fn mark_order(&self) -> u8 {
        if self.is_mark() { self.order } else { 0 }
    }
}

/// Nothing is painted of it if the font does not know it.
fn is_silent(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{fff0}'..='\u{fff8}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

impl Job<'_, '_> {
    fn start(&mut self, text: &str) {
        let b = &mut *self.b;
        b.clear();
        let mask = self.plan.all;
        b.all.extend(text.char_indices().map(|(i, c)| Letter::new(c, i, mask)));
        let n = b.all.len();
        (b.most, b.work) = ((n * 64).max(1024), (n * 1024).max(16384));
        b.steps.set((1 << 20) + (n << 14));
        b.has_silent = b.all.iter().any(|l| l.has(SILENT));
        b.rtl = self.plan.rtl;
        self.go_on();
    }

    /// Letters that go with the one before them and are not marks.
    fn go_on(&mut self) {
        let all = &mut self.b.all;
        let mut i = 0;
        while i < all.len() {
            let flag = |l: &Letter| matches!(l.code, 0x1f1e6..=0x1f1ff);
            let more = match all[i].code {
                0..0x80 => false,
                // Colours of the skin, and the ones that say which flag it is.
                0x1f3fb..=0x1f3ff | 0xff9e..=0xff9f | 0xe0020..=0xe007f => true,
                0x1f1e6..=0x1f1ff => i > 0 && flag(&all[i - 1]) && !all[i - 1].has(GOES_ON),
                0x200d => {
                    if all.get(i + 1).is_some_and(|l| kind(l.letter()).is_pictograph()) {
                        all[i + 1].flags |= GOES_ON;
                        all[i].flags |= GOES_ON;
                        i += 1;
                    }
                    true
                }
                _ => false,
            };
            if more {
                all[i].flags |= GOES_ON;
            }
            i += 1;
        }
    }

    fn glyph(&self, c: char) -> Option<u16> {
        self.layout.font.glyph(c)
    }
    fn width(&self, g: u16) -> i32 {
        self.layout.font.width_at(g, &self.layout.place).round() as i32
    }

    fn shape(&mut self, run: &Run) {
        self.own_way();
        match self.plan.kind {
            Kind::Thai => self.split_am(),
            Kind::Hangul => self.join_syllables(),
            Kind::Universal | Kind::Indic => self.part_vowels(),
            _ => {}
        }
        if self.plan.rtl {
            self.mirror();
        }
        self.normalize();
        self.fractions();
        self.masks(run);
        let old = !self.plan.places && self.plan.kind.has_old_ways();
        if old {
            old::group_marks(self.b);
        }
        self.classes();
        self.b.count_digest();
        self.stages(false);
        self.place(old);
        if self.b.rtl {
            self.b.reverse();
        }
        self.hide();
    }

    /// Alphabets are read in their way even inside of texts that go the other
    /// one: the glyphs are then turned.
    fn own_way(&mut self) {
        let Some(mut rtl) = is_rtl(&self.plan.script) else { return };
        if rtl && !self.plan.rtl {
            // Numbers and flags without letters go to the right.
            let letter = |l: &Letter| matches!(l.general, general::LL..=general::LU);
            let other = |l: &Letter| l.general == general::ND || matches!(l.code, 0x1f1e6..=0x1f1ff);
            rtl = self.b.all.iter().any(letter) || !self.b.all.iter().any(other);
        }
        if rtl != self.plan.rtl {
            self.b.reverse_graphemes();
            self.b.rtl = rtl;
        }
    }

    /// Parentheses and the like, for a text that goes to the left.
    fn mirror(&mut self) {
        let mask = self.plan.mask(b"rtlm");
        for i in 0..self.b.len() {
            let l = &self.b.all[i];
            let other = tables::MIRRORS.binary_search_by_key(&l.code, |m| m.0).ok().map(|i| tables::MIRRORS[i].1);
            match other.and_then(char::from_u32).filter(|c| self.glyph(*c).is_some()) {
                Some(c) => self.b.all[i].code = c as u32,
                None => self.b.all[i].mask |= mask,
            }
        }
    }

    /// The numbers at the sides of a fraction slash.
    fn fractions(&mut self) {
        let [frac, numr, dnom] = [b"frac", b"numr", b"dnom"].map(|t| self.plan.mask(t));
        if frac == 0 && (numr == 0 || dnom == 0) {
            return;
        }
        let (before, after) = if self.b.rtl { (frac | dnom, frac | numr) } else { (frac | numr, frac | dnom) };
        let all = &mut self.b.all;
        let number = |l: &Letter| l.general == general::ND;
        let mut i = 0;
        while i < all.len() {
            if all[i].code == 0x2044 {
                let from = i - all[..i].iter().rev().take_while(|l| number(l)).count();
                let to = i + 1 + all[i + 1..].iter().take_while(|l| number(l)).count();
                if from < i && to > i + 1 {
                    all[from..i].iter_mut().for_each(|l| l.mask |= before);
                    all[i].mask |= frac;
                    all[i + 1..to].iter_mut().for_each(|l| l.mask |= after);
                    i = to - 1;
                }
            }
            i += 1;
        }
    }

    /// Which features each letter has.
    fn masks(&mut self, run: &Run) {
        match self.plan.kind {
            Kind::Arabic => self.join(run),
            Kind::Hangul => self.hangul_masks(),
            Kind::Universal => {
                if arabic::JOINED.contains(&&self.plan.script) {
                    self.join(run);
                }
                self.categories(true);
            }
            Kind::Indic | Kind::Khmer | Kind::Myanmar => self.categories(false),
            Kind::Usual | Kind::Hebrew | Kind::Thai => {}
        }
    }

    fn categories(&mut self, universal: bool) {
        for l in &mut self.b.all {
            let [_, u, i, place] = syllables::kind(l.letter());
            (l.category, l.position) = if universal { (u, 0) } else { (i, place) };
        }
    }

    /// What the font says each glyph is, or what it seems to be.
    fn classes(&mut self) {
        let known = self.layout.kinds.is_some();
        for l in &mut self.b.all {
            l.class = match () {
                () if known => self.layout.class(l.glyph),
                () if l.general == general::MN && !l.has(SILENT) => MARK,
                () => BASE,
            };
            l.syllable = 0;
        }
    }

    fn place(&mut self, old: bool) {
        let widths = self.b.all.iter().map(|l| Place { advance: self.width(l.glyph), ..Place::default() });
        let widths = widths.collect();
        self.b.places = widths;
        self.old_spaces();
        // The mark goes back over its letter if nothing else puts it there.
        let back = !self.plan.places && !self.b.rtl;
        let narrow = self.plan.kind.narrow();
        if narrow == Narrow::Before {
            self.narrow_marks(back);
        }
        if self.plan.places {
            self.stages(true);
        }
        if self.plan.kerns {
            self.old_kerning();
        }
        if narrow == Narrow::After {
            self.narrow_marks(back);
        }
        if self.b.has_silent {
            let silent = self.b.all.iter().zip(&mut self.b.places).filter(|(l, _)| l.is_silent());
            silent.for_each(|(_, p)| (p.advance, p.x) = (0, 0));
        }
        for i in 0..self.b.len() {
            follow(&mut self.b.places, i, self.b.rtl, 64);
        }
        if old {
            self.old_marks(back);
        }
    }

    fn narrow_marks(&mut self, back: bool) {
        for (_, p) in self.b.all.iter().zip(&mut self.b.places).filter(|(l, _)| l.is(MARK)) {
            if back {
                p.x -= p.advance;
            }
            p.advance = 0;
        }
    }

    /// Nothing is seen of the letters that only say something of others.
    fn hide(&mut self) {
        if !self.b.has_silent {
            return;
        }
        match self.glyph(' ') {
            Some(g) => self.b.all.iter_mut().filter(|l| l.is_silent()).for_each(|l| l.glyph = g),
            None => self.b.delete_all(Letter::is_silent),
        }
    }
}

/// A glyph that is on another goes where that one went.
fn follow(places: &mut [Place], i: usize, rtl: bool, deep: u8) {
    let (chain, pen) = (places[i].chain, places[i].pen);
    if chain == 0 {
        return;
    }
    places[i].chain = 0;
    let j = i as isize + chain as isize;
    if deep == 0 || j < 0 || j as usize >= places.len() || !pen && j as usize > i {
        return;
    }
    let j = j as usize;
    follow(places, j, rtl, deep - 1);
    let on = places[j];
    places[i].y += on.y;
    if pen {
        return;
    }
    // A mark is always after what it is on.
    let long = |p: &[Place]| p.iter().map(|p| p.advance).sum::<i32>();
    let between = if rtl { long(&places[j + 1..=i]) } else { -long(&places[j..i]) };
    places[i].x += on.x + between;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{Letters, Others};

    static INTER: &[u8] = include_bytes!("../../../kit/fonts/inter/inter.ttf");
    static RUBIK: &[u8] = include_bytes!("../../../kit/fonts/rubik/rubik.ttf");

    fn run(text: &str) -> Run<'_> {
        let script = text.chars().map(|c| kind(c).script()).find(|s| s.is_real()).unwrap_or(kind('a').script());
        let rtl = is_rtl(&script.tag()) == Some(true);
        Run { text, before: "", after: "", script, rtl, loose: false }
    }

    fn shape(font: &[u8], run: Run) -> Vec<(u16, u32, i32, i32, i32)> {
        let mut shaper = Shaper::new(Font::read(font, 0).unwrap(), &[], &[]);
        shaper.shape(&run).iter().map(|g| (g.id, g.at, g.advance, g.x, g.y)).collect()
    }

    /// What HarfBuzz gives for the same.
    #[test]
    fn like_the_others_do() {
        let inter: [(&str, &[_]); 9] = [
            ("AV", &[(2, 0, 1273, 0, 0), (343, 1, 1413, 0, 0)]),
            ("->", &[(1250, 0, 1954, 0, 0)]),
            ("e\u{301}", &[(459, 0, 1194, 0, 0)]),
            // The one below goes first, and both over the letter.
            ("x\u{301}\u{323}", &[(720, 0, 1118, 0, 0), (1222, 1, 0, -803, 0), (1217, 1, 0, -806, 0)]),
            ("1⁄2", &[(1174, 0, 589, 0, 0), (1155, 1, 393, 0, 0), (1158, 4, 753, 0, 0)]),
            ("ж", &[(853, 0, 1659, 0, 0)]),
            ("של", &[(0, 0, 1344, 0, 0), (0, 2, 1344, 0, 0)]),
            ("a\u{200d}b", &[(385, 0, 1150, 0, 0), (1224, 1, 0, 0, 0), (424, 4, 1254, 0, 0)]),
            ("!=", &[(1011, 0, 589, 0, 0), (1113, 1, 1355, 0, 0)]),
        ];
        for (text, glyphs) in inter {
            assert_eq!(shape(INTER, Run { rtl: false, ..run(text) }), glyphs, "{text}");
        }
        let office = [(95, 0, 568, 0, 0), (123, 1, 856, 0, 0), (69, 4, 552, 0, 0), (73, 5, 560, 0, 0)];
        assert_eq!(shape(RUBIK, run("office")), office);
        assert_eq!(shape(RUBIK, run("fi")).len(), 1);
        assert_eq!(shape(RUBIK, Run { loose: true, ..run("fi") }).len(), 2);
        assert!(shape(RUBIK, run("")).is_empty());
    }

    /// The same at another weight, and with something asked for.
    #[test]
    fn heavier_and_with_a_wish() {
        let ids = |font, text, wish: &[_]| {
            let font = Font::read(font, 0).unwrap();
            let mut shaper = Shaper::new(font, &font.place(&[(*b"wght", 600.0)]), wish);
            shaper.shape(&run(text)).iter().map(|g| (g.id, g.advance)).collect::<Vec<_>>()
        };
        assert_eq!(ids(INTER, "AV", &[]), [(2, 1337), (343, 1490)]);
        assert_eq!(ids(INTER, "Të 11", &[]), [(299, 1247), (456, 1210), (1224, 516), (935, 865), (935, 865)]);
        let figures = [(299, 1247), (456, 1210), (1006, 550), (949, 1326), (949, 1326)];
        assert_eq!(ids(INTER, "Të 11", &[*b"tnum"]), figures);
        assert_eq!(ids(RUBIK, "fi", &[]).len(), 1);
        assert_eq!(ids(RUBIK, "fi", &[super::without(*b"liga")]).len(), 2);
        // It has another drawing for the heavy ones.
        assert_eq!(ids(RUBIK, "€ 1", &[]), [(291, 774), (186, 221), (130, 479)]);
    }

    /// The glyphs of a text in a font of the system that has all of it.
    fn with_the_system(text: &str) -> Option<Vec<Glyph>> {
        let c = text.chars().next()?;
        let all = Others::new(Letters::Of(kind(c).script()), 400);
        let mut from = 0;
        while let Some((i, s)) = all.find(from, c) {
            from = i + 1;
            let Some(font) = crate::map::open(&s.file).and_then(|d| Font::read(d, s.index)) else { continue };
            if text.chars().all(|c| font.glyph(c).is_some()) {
                return Some(Shaper::new(font, &[], &[]).shape(&run(text)));
            }
        }
        None
    }

    /// Alphabets with rules of their own. Only where there is a font for them.
    #[test]
    fn other_alphabets() {
        let ids = |text| with_the_system(text).map(|g| g.iter().map(|g| g.id).collect::<Vec<_>>());
        // In Arabic a letter is another one at the start, in the middle and at
        // the end. It is read from the right, so that is where the first is.
        if let (Some(one), Some(three)) = (ids("ب"), ids("ببب")) {
            assert!(!three.contains(&one[0]) && three[0] != three[1] && three[1] != three[2], "{three:?}");
            let at: Vec<u32> = with_the_system("ببب").unwrap().iter().map(|g| g.at).collect();
            assert_eq!(at, [4, 2, 0]);
        }
        // The vowel is said after the consonant, and written before it.
        for (alone, text) in [("क", "कि"), ("ক", "কি"), ("ខ", "ខេ"), ("က", "ကေ"), ("ක", "කෙ")]
        {
            if let (Some(alone), Some(both)) = (ids(alone), ids(text)) {
                assert_eq!((both.len(), both[1]), (2, alone[0]), "{text}");
            }
        }
        // Three letters that are written as one, or as two that are joined.
        if let Some(g) = ids("क्ष") {
            assert!(g.len() < 3, "{g:?}");
        }
        if let (Some(whole), Some(parts)) = (ids("한"), ids("\u{1112}\u{1161}\u{11ab}")) {
            assert_eq!(whole, parts);
        }
    }

    /// A font can say anything, and the one who made it may not be a friend.
    #[test]
    fn wrong_fonts_do_no_harm() {
        let texts = ["office AV -> x\u{301}\u{323} 1⁄2", "שלום", "Жук"];
        let mut seed = 7u32;
        let mut next = |most: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % most
        };
        let tables = |f: &Font| {
            [b"GSUB", b"GPOS", b"GDEF", b"cmap"].map(|t| {
                f.table(t).map_or(0..0, |t| {
                    let from = t.0.as_ptr() as usize - RUBIK.as_ptr() as usize;
                    from..from + t.0.len()
                })
            })
        };
        let tables = tables(&Font::read(RUBIK, 0).unwrap());
        for _ in 0..300 {
            let mut font = RUBIK.to_vec();
            for _ in 0..1 + next(8) {
                let table = &tables[next(4)];
                font[table.start + next(table.len())] = [0, 1, 0x7f, 0xff, next(256) as u8][next(5)];
            }
            for text in texts {
                shape(&font, run(text));
            }
        }
    }
}
