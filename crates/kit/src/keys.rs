// SPDX-License-Identifier: GPL-3.0-or-later
//! Combinations of keys as they are written ("Ctrl+Alt+N"), and what each
//! desktop calls them.

/// A key and what is held with it, as one number: the one KDE keeps.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Keys(u32);

pub const SHIFT: u32 = 0x0200_0000;
pub const CTRL: u32 = 0x0400_0000;
pub const ALT: u32 = 0x0800_0000;
pub const META: u32 = 0x1000_0000;
const HELD: [(u32, &str); 4] = [(META, "Meta"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")];

/// The keys that are not a letter: KDE's number, how it is written, its name
/// and its number on Linux (X11 and the portal), its number on Windows, and
/// the character the engine tells it with.
const NAMED: [(u32, &str, &str, u32, u16, char); 13] = [
    (0x20, "Space", "space", 0x20, 0x20, ' '),
    (0x0100_0006, "Ins", "Insert", 0xff63, 0x2d, '\u{f727}'),
    (0x0100_0007, "Del", "Delete", 0xffff, 0x2e, '\u{7f}'),
    (0x0100_0008, "Pause", "Pause", 0xff13, 0x13, '\u{f730}'),
    (0x0100_0009, "Print", "Print", 0xff61, 0x2c, '\u{f731}'),
    (0x0100_0010, "Home", "Home", 0xff50, 0x24, '\u{f729}'),
    (0x0100_0011, "End", "End", 0xff57, 0x23, '\u{f72b}'),
    (0x0100_0012, "Left", "Left", 0xff51, 0x25, '\u{f702}'),
    (0x0100_0013, "Up", "Up", 0xff52, 0x26, '\u{f700}'),
    (0x0100_0014, "Right", "Right", 0xff53, 0x27, '\u{f703}'),
    (0x0100_0015, "Down", "Down", 0xff54, 0x28, '\u{f701}'),
    (0x0100_0016, "PgUp", "Prior", 0xff55, 0x21, '\u{f72c}'),
    (0x0100_0017, "PgDown", "Next", 0xff56, 0x22, '\u{f72d}'),
];
const F1: u32 = 0x0100_0030;
/// As many as Windows and the engine know.
const FUNCTIONS: u32 = 24;
const F1_TYPED: u32 = 0xf704;

/// What Linux calls the signs, from the space on.
const SIGNS: [&str; 32] = [
    "exclam",
    "quotedbl",
    "numbersign",
    "dollar",
    "percent",
    "ampersand",
    "apostrophe",
    "parenleft",
    "parenright",
    "asterisk",
    "plus",
    "comma",
    "minus",
    "period",
    "slash",
    "colon",
    "semicolon",
    "less",
    "equal",
    "greater",
    "question",
    "at",
    "bracketleft",
    "backslash",
    "bracketright",
    "asciicircum",
    "underscore",
    "grave",
    "braceleft",
    "bar",
    "braceright",
    "asciitilde",
];

impl Keys {
    /// "Ctrl+Alt+N", "Meta+F9", "Print".
    pub fn read(text: &str) -> Option<Self> {
        // The key may be a "+".
        let (held, key) = match text.trim() {
            "+" => ("", "+"),
            t => match t.strip_suffix("++") {
                Some(held) => (held, "+"),
                None => t.rsplit_once('+').unwrap_or(("", t)),
            },
        };
        let mut all = 0;
        for h in held.split('+').map(str::trim).filter(|h| !h.is_empty()) {
            all |= HELD.iter().find(|(_, n)| n.eq_ignore_ascii_case(h))?.0;
        }
        let key = key.trim();
        let number = |k: &str| k.strip_prefix(['F', 'f'])?.parse().ok().filter(|n| (1..=FUNCTIONS).contains(n));
        let named = NAMED.iter().find(|n| n.1.eq_ignore_ascii_case(key)).map(|n| n.0);
        let letter = || {
            let c = key.chars().next().filter(|c| c.is_ascii_graphic() && key.len() == 1)?;
            Some(c.to_ascii_uppercase() as u32)
        };
        named.or_else(|| number(key).map(|n: u32| F1 + n - 1)).or_else(letter).map(|k| Self(all | k))
    }

    /// The ones of a key that was typed; nothing if they are no good for a
    /// shortcut of the whole desktop: one that writes, alone.
    pub fn typed(text: &str, held: u32) -> Option<Self> {
        let mut all = text.chars();
        let c = all.next().filter(|_| all.next().is_none())?;
        let function = (c as u32).checked_sub(F1_TYPED).filter(|n| *n < FUNCTIONS).map(|n| F1 + n);
        let named = NAMED.iter().find(|n| n.5 == c).map(|n| n.0);
        let writes = c == ' ' || c.is_ascii_graphic();
        let key = function.or(named).or(c.is_ascii_graphic().then(|| c.to_ascii_uppercase() as u32))?;
        // The Shift of a sign is already in it: it is the "$", not the 4.
        let held = if c.is_ascii_punctuation() { held & !SHIFT } else { held };
        let alone = held & !SHIFT == 0;
        (!alone || function.is_some() || !writes && matches!(c, '\u{f730}' | '\u{f731}')).then_some(Self(held | key))
    }

    pub fn number(self) -> u32 {
        self.0
    }
    /// From the number KDE has.
    pub fn from_number(n: u32) -> Option<Self> {
        // (Only those that can be written.)
        Self::read(&Self(n).to_string()).filter(|k| k.0 == n)
    }
    pub fn held(self) -> u32 {
        self.0 & (SHIFT | CTRL | ALT | META)
    }
    fn key(self) -> u32 {
        self.0 & !(SHIFT | CTRL | ALT | META)
    }
    fn function(self) -> Option<u32> {
        self.key().checked_sub(F1).filter(|n| *n < FUNCTIONS)
    }

    /// The number of the key on X11.
    pub fn sym(self) -> u32 {
        let k = self.key();
        let named = NAMED.iter().find(|n| n.0 == k).map(|n| n.3);
        named.or(self.function().map(|n| 0xffbe + n)).unwrap_or(k + if (0x41..=0x5a).contains(&k) { 0x20 } else { 0 })
    }

    /// As the portal wants them: "CTRL+ALT+n".
    pub fn for_portal(self) -> String {
        let held = [(CTRL, "CTRL+"), (ALT, "ALT+"), (SHIFT, "SHIFT+"), (META, "LOGO+")];
        let held: String = held.iter().filter(|h| self.0 & h.0 != 0).map(|h| h.1).collect();
        let k = self.key();
        let named = NAMED.iter().find(|n| n.0 == k).map(|n| n.2.to_owned());
        let named = named.or(self.function().map(|n| format!("F{}", n + 1)));
        held + &named.unwrap_or_else(|| {
            let c = k as u8;
            match (0x21..0x7f).filter(|c: &u8| c.is_ascii_punctuation()).position(|s| s == c) {
                Some(i) => SIGNS[i].to_owned(),
                None => char::from(c.to_ascii_lowercase()).to_string(),
            }
        })
    }

    /// The key on Windows, or the character it writes there.
    pub fn for_windows(self) -> Result<u16, u16> {
        let k = self.key();
        let named = NAMED.iter().find(|n| n.0 == k).map(|n| n.4);
        let same = (k as u8).is_ascii_alphanumeric().then_some(k as u16);
        named.or(self.function().map(|n| 0x70 + n as u16)).or(same).ok_or(k as u16)
    }

    /// As a person reads them.
    pub fn shown(self) -> String {
        let text = self.to_string();
        let text = if cfg!(windows) { text.replace("Meta+", "Win+") } else { text };
        let (held, key) = match text.strip_suffix("++") {
            Some(h) => (h, "+"),
            None => text.rsplit_once('+').unwrap_or(("", &text)),
        };
        held.split('+').filter(|h| !h.is_empty()).chain([key]).collect::<Vec<_>>().join(" + ")
    }
}

impl std::fmt::Display for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        HELD.iter().filter(|h| self.0 & h.0 != 0).try_for_each(|h| write!(f, "{}+", h.1))?;
        let k = self.key();
        match (NAMED.iter().find(|n| n.0 == k), self.function()) {
            (Some(n), _) => f.write_str(n.1),
            (_, Some(n)) => write!(f, "F{}", n + 1),
            _ => write!(f, "{}", char::from_u32(k).unwrap_or('?')),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_and_read() {
        for t in ["Ctrl+Alt+N", "Meta+Shift+4", "F12", "Print", "Meta+Ctrl+Alt+Shift+F24", "Ctrl+Space", "Ctrl++"] {
            let keys = Keys::read(t).unwrap_or_else(|| panic!("{t}"));
            assert_eq!(keys.to_string(), t);
            assert_eq!(Keys::from_number(keys.number()), Some(keys));
        }
        assert_eq!(Keys::read("ctrl + alt+n"), Keys::read("Ctrl+Alt+N"));
        // The number KDE keeps.
        assert_eq!(Keys::read("Ctrl+Alt+S").unwrap().number(), 201_326_675);
        for t in ["", "Hyper+S", "Ctrl+Ñ", "Ctrl+", "F25", "F0"] {
            assert_eq!(Keys::read(t), None, "{t}");
        }
        assert_eq!(Keys::from_number(0x0100_0022), None);
    }

    #[test]
    fn from_what_is_typed() {
        let typed = |t, held| Keys::typed(t, held).map(|k| k.to_string()).unwrap_or_default();
        assert_eq!(typed("n", CTRL | ALT), "Ctrl+Alt+N");
        assert_eq!(typed("$", CTRL | SHIFT), "Ctrl+$");
        assert_eq!(typed("4", CTRL | SHIFT), "Ctrl+Shift+4");
        assert_eq!(typed("\u{f70c}", 0), "F9");
        assert_eq!(typed("\u{f731}", 0), "Print");
        // What is typed all the time, what is only held, and what ends it.
        for (t, held) in [("a", 0), ("A", SHIFT), (" ", SHIFT), ("\u{f700}", 0), ("\u{11}", CTRL), ("\u{1b}", CTRL)] {
            assert_eq!(typed(t, held), "", "{t:?}");
        }
    }

    #[test]
    fn as_each_desktop_calls_them() {
        let of = |t: &str| Keys::read(t).unwrap();
        assert_eq!(
            (of("Ctrl+N").sym(), of("F2").sym(), of("Alt+Del").sym(), of("Ctrl+4").sym()),
            (0x6e, 0xffbf, 0xffff, 0x34)
        );
        assert_eq!(of("Ctrl+Alt+N").for_portal(), "CTRL+ALT+n");
        assert_eq!(of("Meta+PgUp").for_portal(), "LOGO+Prior");
        assert_eq!(
            (of("Ctrl++").for_portal(), of("Ctrl+~").for_portal()),
            ("CTRL+plus".into(), "CTRL+asciitilde".into())
        );
        assert_eq!((of("Ctrl+N").for_windows(), of("F9").for_windows()), (Ok(0x4e), Ok(0x78)));
        assert_eq!(of("Ctrl+,").for_windows(), Err(0x2c));
        if cfg!(target_os = "linux") {
            assert_eq!((of("Meta+Ctrl++").shown(), of("F1").shown()), ("Meta + Ctrl + +".into(), "F1".into()));
        }
    }
}
