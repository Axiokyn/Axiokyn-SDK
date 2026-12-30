//! The fonts of the system: the file of the one that is wanted, and the ones to
//! try for a letter that it does not have.
//!
//! In Linux it is fontconfig who knows, as for the other programs; in Windows,
//! the list of what is installed and what comes with it.

use crate::font::Font;
use crate::unicode::Script;
use std::path::PathBuf;

/// A font: a file, and which one of the ones in it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Source {
    pub file: PathBuf,
    pub index: u32,
}

/// The font of a family with the weight closest to one: 400 is the normal one
/// and 700 the bold one. The names every system knows are also good:
/// `system-ui`, `sans-serif`, `serif` and `monospace`.
pub fn named(family: &str, weight: u16) -> Option<Source> {
    os::named(family, weight)
}

/// What the letters are for which fonts are looked for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Letters {
    Of(Script),
    /// Drawings, in colours if it can be.
    Pictures,
}

/// Fonts for some letters, the best ones first.
pub struct Others(os::Others);

impl Others {
    pub fn new(letters: Letters, weight: u16) -> Self {
        Self(os::Others::new(letters, weight))
    }

    /// The first one, from a place in the list, that seems to have a letter:
    /// who opens it has to look. Also its place.
    pub fn find(&self, from: usize, letter: char) -> Option<(usize, Source)> {
        self.0.find(from, letter)
    }
}

/// How far a weight is from the ones a font has: less is better. Between the
/// normal ones the nearest is taken, and out of them what is lighter for a light
/// one and what is heavier for a heavy one, as the web does.
pub fn away(want: u16, [from, to]: [u16; 2]) -> u16 {
    let (lighter, heavier) = (want.saturating_sub(to), from.saturating_sub(want));
    match want {
        _ if lighter == 0 && heavier == 0 => 0,
        400..=500 if heavier > 0 && from <= 500 => heavier,
        400..=500 if lighter > 0 => 1000 + lighter,
        ..400 if lighter > 0 => lighter,
        501.. if heavier > 0 => heavier,
        _ => 2000 + lighter + heavier,
    }
}

impl Font<'_> {
    /// If it is of a family, by any of its names.
    pub fn is_of(&self, family: &str) -> bool {
        let is = |kind| self.names(kind).iter().any(|n| n.eq_ignore_ascii_case(family));
        is(crate::font::WHOLE_FAMILY) || is(crate::font::FAMILY)
    }

    /// The weights it can have: the same twice if it is only one.
    pub fn weights(&self) -> [u16; 2] {
        let own = self.table(b"OS/2").and_then(|t| t.u16(4)).filter(|w| (1..=1000).contains(w)).unwrap_or(400);
        let axis = self.axes().into_iter().find(|a| a.tag == *b"wght");
        axis.map_or([own; 2], |a| [a.min as u16, a.max as u16])
    }

    /// It leans, or its letters are narrower or wider than the usual ones.
    pub fn is_unusual(&self) -> bool {
        let get = |at| self.table(b"OS/2").and_then(|t| t.u16(at));
        get(62).is_some_and(|flags| flags & 0x201 != 0) || get(6).is_some_and(|w| !matches!(w, 0 | 5))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    use super::{Letters, Source};
    use crate::library::Library;
    use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::sync::OnceLock;

    crate::functions! {
        struct Functions {
            fn new_pattern as "FcPatternCreate" () -> *mut c_void;
            fn end_pattern as "FcPatternDestroy" (*mut c_void);
            fn add_text as "FcPatternAddString" (*mut c_void, *const c_char, *const c_char) -> c_int;
            fn add_number as "FcPatternAddInteger" (*mut c_void, *const c_char, c_int) -> c_int;
            fn text as "FcPatternGetString" (*mut c_void, *const c_char, c_int, *mut *const c_char) -> c_int;
            fn number as "FcPatternGetInteger" (*mut c_void, *const c_char, c_int, *mut c_int) -> c_int;
            fn letters as "FcPatternGetCharSet" (*mut c_void, *const c_char, c_int, *mut *mut c_void) -> c_int;
            fn has as "FcCharSetHasChar" (*mut c_void, u32) -> c_int;
            fn rules as "FcConfigSubstitute" (*mut c_void, *mut c_void, c_int) -> c_int;
            fn defaults as "FcDefaultSubstitute" (*mut c_void);
            fn best as "FcFontMatch" (*mut c_void, *mut c_void, *mut c_int) -> *mut c_void;
            fn sort as "FcFontSort" (*mut c_void, *mut c_void, c_int, *mut *mut c_void, *mut c_int) -> *mut Set;
            fn end_set as "FcFontSetDestroy" (*mut Set);
        }
    }

    #[repr(C)]
    struct Set {
        many: c_int,
        room: c_int,
        all: *mut *mut c_void,
    }

    fn functions() -> Option<&'static Functions> {
        static ALL: OnceLock<Option<Functions>> = OnceLock::new();
        let load = || {
            let library = Library::open(&["libfontconfig.so.1", "libfontconfig.so"])?;
            Functions::load(|name| library.find(name)).ok()
        };
        ALL.get_or_init(load).as_ref()
    }

    /// What a font has to be like, or what one is like.
    struct Pattern(&'static Functions, *mut c_void);

    impl Drop for Pattern {
        fn drop(&mut self) {
            // SAFETY: it is only here.
            unsafe { (self.0.end_pattern)(self.1) }
        }
    }

    impl Pattern {
        fn new(families: &[&str], language: &str, weight: u16) -> Option<Self> {
            let f = functions()?;
            // SAFETY: a new pattern, and texts that end in zero and are copied.
            unsafe {
                let p = Self(f, (f.new_pattern)());
                if p.1.is_null() {
                    return None;
                }
                for name in families {
                    let name = CString::new(*name).ok()?;
                    (f.add_text)(p.1, c"family".as_ptr(), name.as_ptr());
                }
                if !language.is_empty() {
                    let language = CString::new(language).ok()?;
                    (f.add_text)(p.1, c"lang".as_ptr(), language.as_ptr());
                }
                (f.add_number)(p.1, c"weight".as_ptr(), own_weight(weight));
                (f.rules)(std::ptr::null_mut(), p.1, 0);
                (f.defaults)(p.1);
                Some(p)
            }
        }
    }

    /// The numbers fontconfig has for the weights.
    fn own_weight(weight: u16) -> c_int {
        const ALL: [(i32, i32); 10] = [
            (0, 0),
            (100, 0),
            (200, 40),
            (300, 50),
            (400, 80),
            (500, 100),
            (600, 180),
            (700, 200),
            (800, 205),
            (900, 210),
        ];
        let w = (weight as i32).min(1000);
        let Some(i) = ALL.iter().position(|a| a.0 >= w) else { return 210 };
        let (a, b) = (ALL[i.max(1) - 1], ALL[i.max(1)]);
        a.1 + (w - a.0) * (b.1 - a.1) / (b.0 - a.0)
    }

    /// SAFETY: `p` is a pattern.
    unsafe fn source(f: &Functions, p: *mut c_void) -> Option<Source> {
        let (mut name, mut index) = (std::ptr::null(), 0);
        // SAFETY: the text is of the pattern, and it is copied.
        unsafe {
            if (f.text)(p, c"file".as_ptr(), 0, &mut name) != 0 || name.is_null() {
                return None;
            }
            (f.number)(p, c"index".as_ptr(), 0, &mut index);
            let file = OsStr::from_bytes(CStr::from_ptr(name).to_bytes()).into();
            // In its other half there is a place of a font with many weights.
            Some(Source { file, index: index as u32 & 0xffff })
        }
    }

    pub fn named(family: &str, weight: u16) -> Option<Source> {
        let p = Pattern::new(&[family], "", weight)?;
        let mut result = 0;
        // SAFETY: a good pattern; what is found is new.
        let found = Pattern(p.0, unsafe { (p.0.best)(std::ptr::null_mut(), p.1, &mut result) });
        if found.1.is_null() {
            return None;
        }
        let usual = ["system-ui", "sans-serif", "serif", "monospace"].contains(&family);
        let same = |i| {
            let mut name = std::ptr::null();
            // SAFETY: as before.
            unsafe {
                let is = (found.0.text)(found.1, c"family".as_ptr(), i, &mut name) == 0 && !name.is_null();
                is.then(|| CStr::from_ptr(name).to_bytes().eq_ignore_ascii_case(family.as_bytes()))
            }
        };
        // Without it another one is given: that is not what was asked for.
        if !usual && !(0..).map_while(same).any(|is| is) {
            return None;
        }
        // SAFETY: a pattern.
        unsafe { source(found.0, found.1) }
    }

    pub struct Others(Option<(&'static Functions, *mut Set)>);

    impl Drop for Others {
        fn drop(&mut self) {
            if let Some((f, set)) = self.0 {
                // SAFETY: it is only here.
                unsafe { (f.end_set)(set) }
            }
        }
    }

    impl Others {
        pub fn new(letters: Letters, weight: u16) -> Self {
            let p = match letters {
                Letters::Pictures => Pattern::new(&["emoji", "system-ui"], "", weight),
                Letters::Of(s) => Pattern::new(&["system-ui", "sans-serif"], language(&s.tag()), weight),
            };
            let Some(p) = p else { return Self(None) };
            let mut result = 0;
            // Only the ones that have some letter that the ones before do not.
            // SAFETY: a good pattern; the list is new.
            let set = unsafe { (p.0.sort)(std::ptr::null_mut(), p.1, 1, std::ptr::null_mut(), &mut result) };
            Self((!set.is_null()).then_some((p.0, set)))
        }

        pub fn find(&self, from: usize, letter: char) -> Option<(usize, Source)> {
            let (f, set) = self.0?;
            // SAFETY: the patterns of a list that is still here.
            unsafe {
                let has = |p: *mut c_void| {
                    let mut letters = std::ptr::null_mut();
                    (f.letters)(p, c"charset".as_ptr(), 0, &mut letters) == 0
                        && !letters.is_null()
                        && (f.has)(letters, letter as u32) != 0
                };
                let all = (from..(*set).many.max(0) as usize).map(|i| (i, *(*set).all.add(i)));
                all.filter(|(_, p)| has(*p)).find_map(|(i, p)| Some((i, source(f, p)?)))
            }
        }
    }

    /// The language most written in an alphabet, so that the fonts made for it
    /// go first. Nothing for the ones where it is the person who says it.
    fn language(script: &[u8; 4]) -> &'static str {
        match script {
            b"Arab" => "ar",
            b"Armn" => "hy",
            b"Beng" => "bn",
            b"Cans" => "iu",
            b"Cher" => "chr",
            b"Cyrl" => "ru",
            b"Deva" => "hi",
            b"Ethi" => "am",
            b"Geor" => "ka",
            b"Grek" => "el",
            b"Gujr" => "gu",
            b"Guru" => "pa",
            b"Hang" => "ko",
            b"Hebr" => "he",
            b"Hira" | b"Kana" => "ja",
            b"Khmr" => "km",
            b"Knda" => "kn",
            b"Laoo" => "lo",
            b"Mlym" => "ml",
            b"Mong" => "mn-cn",
            b"Mymr" => "my",
            b"Nkoo" => "nqo",
            b"Olck" => "sat",
            b"Orya" => "or",
            b"Sinh" => "si",
            b"Syrc" => "syr",
            b"Taml" => "ta",
            b"Telu" => "te",
            b"Tfng" => "ber-ma",
            b"Thaa" => "dv",
            b"Thai" => "th",
            b"Tibt" => "bo",
            b"Yiii" => "ii",
            _ => "",
        }
    }
}

#[cfg(windows)]
mod os {
    use super::{Letters, Source, away};
    use crate::font::Font;
    use std::cell::OnceCell;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(from: isize, name: *const u16, options: u32, can: u32, key: *mut isize) -> i32;
        fn RegEnumValueW(
            key: isize,
            index: u32,
            name: *mut u16,
            long: *mut u32,
            nothing: *const u32,
            kind: *mut u32,
            value: *mut u8,
            size: *mut u32,
        ) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetWindowsDirectoryW(to: *mut u16, room: u32) -> u32;
        fn GetUserDefaultLocaleName(to: *mut u16, room: i32) -> i32;
    }
    const EVERYONE: isize = 0x8000_0002u32 as i32 as isize;
    const THIS_PERSON: isize = 0x8000_0001u32 as i32 as isize;
    const READ: u32 = 0x20019;

    /// The name each font is installed with, and its file.
    fn installed() -> &'static [(String, PathBuf)] {
        static ALL: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
        ALL.get_or_init(|| {
            let mut to = [0; 260];
            // SAFETY: a place with that room.
            let n = unsafe { GetWindowsDirectoryW(to.as_mut_ptr(), to.len() as u32) } as usize;
            let folder = PathBuf::from(OsString::from_wide(&to[..n.min(to.len())])).join("Fonts");
            let mut all = Vec::new();
            [THIS_PERSON, EVERYONE].iter().for_each(|k| read(*k, &folder, &mut all));
            all
        })
    }

    fn read(from: isize, folder: &Path, all: &mut Vec<(String, PathBuf)>) {
        let name = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let mut key = 0;
        // SAFETY: a name that ends in zero, and places with the room that is said.
        unsafe {
            if RegOpenKeyExW(from, name.as_ptr(), 0, READ, &mut key) != 0 {
                return;
            }
            let (mut name, mut value) = (vec![0u16; 16384], vec![0u16; 2048]);
            for i in 0.. {
                let (mut long, mut size, mut kind) = (name.len() as u32, value.len() as u32 * 2, 0);
                let (to, null) = (value.as_mut_ptr().cast(), std::ptr::null());
                match RegEnumValueW(key, i, name.as_mut_ptr(), &mut long, null, &mut kind, to, &mut size) {
                    // Only texts; one that is too long is not a file.
                    0 if kind == 1 => {}
                    0 | 234 => continue,
                    _ => break,
                }
                let file = value[..size as usize / 2].split(|c| *c == 0).next().unwrap_or_default();
                all.push((String::from_utf16_lossy(&name[..long as usize]), folder.join(OsString::from_wide(file))));
            }
            RegCloseKey(key);
        }
    }

    pub fn named(family: &str, weight: u16) -> Option<Source> {
        let family = match family {
            "system-ui" | "sans-serif" => "Segoe UI",
            "serif" => "Times New Roman",
            "monospace" => "Consolas",
            other => other,
        };
        let starts = |name: &str| name.get(..family.len()).is_some_and(|n| n.eq_ignore_ascii_case(family));
        // Files with many say all their names.
        let seems = |name: &str| name.split('&').any(|n| starts(n.trim_start()));
        let mut best: Option<((bool, u16), Source)> = None;
        for (_, file) in installed().iter().filter(|f| seems(&f.0)) {
            let Some(data) = crate::map::open(file) else { continue };
            for (index, font) in (0..Font::many(data)).filter_map(|i| Some((i, Font::read(data, i)?))) {
                if font.is_of(family) {
                    let far = (font.is_unusual(), away(weight, font.weights()));
                    if best.as_ref().is_none_or(|b| far < b.0) {
                        best = Some((far, Source { file: file.clone(), index }));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    pub struct Others {
        /// Each family, and what it is once it was looked for.
        families: Vec<(&'static str, OnceCell<Option<Source>>)>,
        weight: u16,
    }

    impl Others {
        pub fn new(letters: Letters, weight: u16) -> Self {
            let own: &[&str] = match letters {
                Letters::Pictures => &["Segoe UI Emoji"],
                Letters::Of(s) => match &s.tag() {
                    b"Hira" | b"Kana" => &["Yu Gothic UI", "Meiryo UI", "MS Gothic"],
                    b"Hang" => &["Malgun Gothic"],
                    b"Bopo" => &["Microsoft JhengHei UI"],
                    b"Hani" => han(),
                    b"Thai" | b"Laoo" | b"Khmr" | b"Bugi" => &["Leelawadee UI"],
                    b"Mymr" => &["Myanmar Text"],
                    b"Tibt" => &["Microsoft Himalaya"],
                    b"Beng" | b"Deva" | b"Gujr" | b"Guru" | b"Knda" | b"Mlym" | b"Olck" | b"Orya" | b"Sinh"
                    | b"Sora" | b"Taml" | b"Telu" => &["Nirmala UI", "Nirmala Text"],
                    b"Adlm" | b"Ethi" | b"Nkoo" | b"Osma" | b"Tfng" | b"Vaii" => &["Ebrima"],
                    b"Cans" | b"Cher" | b"Osge" => &["Gadugi"],
                    b"Java" => &["Javanese Text"],
                    b"Mong" => &["Mongolian Baiti"],
                    b"Phag" => &["Microsoft PhagsPa"],
                    b"Tale" => &["Microsoft Tai Le"],
                    b"Talu" => &["Microsoft New Tai Lue"],
                    b"Thaa" => &["MV Boli"],
                    b"Yiii" => &["Microsoft Yi Baiti"],
                    _ => &[],
                },
            };
            // What has a bit of everything.
            const LAST: [&str; 10] = [
                "Segoe UI",
                "Segoe UI Symbol",
                "Segoe UI Historic",
                "Segoe UI Emoji",
                "Cambria Math",
                "Microsoft YaHei UI",
                "Yu Gothic UI",
                "Malgun Gothic",
                "Microsoft JhengHei UI",
                "SimSun-ExtB",
            ];
            Self { families: own.iter().chain(&LAST).map(|f| (*f, OnceCell::new())).collect(), weight }
        }

        pub fn find(&self, from: usize, _: char) -> Option<(usize, Source)> {
            let all = self.families.iter().enumerate().skip(from);
            let source = |f: &(&str, OnceCell<_>)| f.1.get_or_init(|| named(f.0, self.weight)).clone();
            all.into_iter().find_map(|(i, f)| Some((i, source(f)?)))
        }
    }

    /// The same letters are drawn in another way in each country.
    fn han() -> &'static [&'static str] {
        let mut to = [0; 85];
        // SAFETY: a place with that room.
        let n = unsafe { GetUserDefaultLocaleName(to.as_mut_ptr(), to.len() as i32) }.max(0) as usize;
        let name = String::from_utf16_lossy(&to[..n.min(to.len())]);
        match name.get(..2) {
            Some("ja") => &["Yu Gothic UI"],
            Some("ko") => &["Malgun Gothic"],
            Some("zh") if ["TW", "HK", "MO", "Hant"].iter().any(|c| name.contains(c)) => &["Microsoft JhengHei UI"],
            _ => &["Microsoft YaHei UI"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unicode::kind;

    #[test]
    fn the_nearest_weight() {
        let best = |want| *[100, 300, 400, 700, 900].iter().min_by_key(|w| away(want, [**w; 2])).unwrap();
        assert_eq!([100, 200, 350, 400, 500, 600, 800, 1000].map(best), [100, 100, 300, 400, 400, 700, 900, 900]);
        assert_eq!(away(550, [100, 900]), 0);
        assert!(away(400, [500; 2]) < away(400, [300; 2]) && away(400, [300; 2]) < away(400, [600; 2]));
    }

    /// Only where there are fonts: a small system may have none.
    #[test]
    fn what_the_system_gives_has_the_letters() {
        let read = |s: &Source| crate::map::open(&s.file);
        let Some(usual) = named("system-ui", 400) else { return };
        let data = read(&usual).unwrap();
        assert!(Font::read(data, usual.index).unwrap().glyph('a').is_some());
        assert_eq!(named("no such family as this one", 400), None);
        for c in "aжαעابक字あ한ก→".chars() {
            let all = Others::new(Letters::Of(kind(c).script()), 400);
            let mut from = 0;
            while let Some((i, s)) = all.find(from, c) {
                from = i + 1;
                let Some(font) = read(&s).and_then(|d| Font::read(d, s.index)) else { continue };
                if font.glyph(c).is_some() {
                    break;
                }
                assert!(!cfg!(unix), "{s:?} should have {c}");
            }
        }
    }
}
