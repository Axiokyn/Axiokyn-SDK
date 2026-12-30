//! What a key writes, or the letter that stands for it.

use super::State;
use super::sys::*;
use crate::input::{Modifiers, key};
use crate::native::Event;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::zeroed;
use std::ptr::null_mut;

pub const KEY_DOWN: u32 = 0x100;
pub const KEY_UP: u32 = 0x101;
/// Then comes a dead one.
pub const CHAR: u32 = 0x102;
/// The same with Alt held.
pub const SYSTEM_KEY_DOWN: u32 = 0x104;
pub const SYSTEM_KEY_UP: u32 = 0x105;
pub const SYSTEM_CHAR: u32 = 0x106;

const SHIFT: u16 = 0x10;
const CONTROL: u16 = 0x11;
const ALT: u16 = 0x12;
const CAPS: u16 = 0x14;
const SPACE: u16 = 0x20;
/// The one that helps to write took it.
const TAKEN: u16 = 0xe5;
/// The places of the two keys with Shift on them.
const SHIFTS: [u16; 2] = [0x2a, 0x36];
/// The ones on the right have it in their place.
const FAR: u16 = 0x100;

/// The keys that are held, by their place, with what they wrote.
#[derive(Default)]
pub struct Held {
    all: RefCell<HashMap<u16, [String; 2]>>,
    /// The right Alt writes other letters, and is not Alt nor Control.
    altgr: Cell<bool>,
    /// The first half of a letter that takes two words.
    half: Cell<Option<u16>>,
    told: Cell<Modifiers>,
}

/// The letter of a key that writes none.
fn named(k: u16, scan: u16, altgr: bool) -> Option<char> {
    let far = scan & FAR != 0;
    Some(match k {
        0x08 => key::BACKSPACE,
        0x09 => key::TAB,
        0x0d => key::RETURN,
        0x1b => key::ESCAPE,
        0x2e => key::DELETE,
        SHIFT if scan == SHIFTS[1] => key::SHIFT_R,
        SHIFT => key::SHIFT,
        CONTROL if far => key::CONTROL_R,
        CONTROL => key::CONTROL,
        ALT if far && altgr => key::ALT_GR,
        ALT => key::ALT,
        0x5b => key::META,
        0x5c => key::META_R,
        0x26 => key::UP,
        0x28 => key::DOWN,
        0x25 => key::LEFT,
        0x27 => key::RIGHT,
        0x2d => key::INSERT,
        0x24 => key::HOME,
        0x23 => key::END,
        0x21 => key::PAGE_UP,
        0x22 => key::PAGE_DOWN,
        0x91 => key::SCROLL_LOCK,
        0x13 => key::PAUSE,
        0x2c => key::SYS_REQ,
        0x5d => key::MENU,
        0x70..=0x87 => char::from_u32(key::F1 as u32 + k as u32 - 0x70)?,
        _ => return None,
    })
}

fn is_held(k: u16) -> bool {
    // SAFETY: only a number.
    unsafe { GetKeyState(k.into()) < 0 }
}

fn modifiers(altgr: bool) -> Modifiers {
    const RIGHT_CONTROL: u16 = 0xa3;
    const LEFT_ALT: u16 = 0xa4;
    Modifiers {
        shift: is_held(SHIFT),
        control: is_held(if altgr { RIGHT_CONTROL } else { CONTROL }),
        alt: is_held(if altgr { LEFT_ALT } else { ALT }),
        meta: is_held(0x5b) || is_held(0x5c),
    }
}

/// What the layout has on a key with these held; nothing if it is dead.
fn on_key(k: u16, scan: u16, shift: bool, caps: bool, altgr: bool) -> String {
    const DO_NOT_REMEMBER: u32 = 4;
    let mut held = [0u8; 256];
    held[usize::from(CAPS)] = caps.into();
    held[usize::from(SHIFT)] = u8::from(shift) << 7;
    for k in [CONTROL, ALT] {
        held[usize::from(k)] = u8::from(altgr) << 7;
    }
    let mut out = [0u16; 16];
    // SAFETY: it reads 256 and writes no more than there is room for.
    let n = unsafe {
        let layout = GetKeyboardLayout(0);
        ToUnicodeEx(k.into(), scan.into(), held.as_ptr(), out.as_mut_ptr(), 16, DO_NOT_REMEMBER, layout)
    };
    letters(&out[..n.clamp(0, 16) as usize])
}

/// Without those that are only for the machine.
fn letters(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide).chars().filter(|c| !c.is_control()).collect()
}

/// The shortcuts are the same ones with every alphabet: the letter from a to
/// z of the key, whatever is written on it.
fn latin(k: u16, text: &str, shift: bool) -> Option<String> {
    let other = !text.is_ascii() && text.chars().all(char::is_alphabetic);
    let c = u8::try_from(k).ok().filter(|c| other && c.is_ascii_uppercase())?;
    Some(char::from(if shift { c } else { c.to_ascii_lowercase() }).into())
}

impl State {
    /// The words of what the key that was just pressed writes, and whether it
    /// is a dead one.
    fn written(&self, system: bool) -> (Vec<u16>, bool) {
        const TAKE: u32 = 1;
        let kind = if system { SYSTEM_CHAR } else { CHAR };
        let (mut all, mut dead) = (Vec::from_iter(self.keys.half.take()), false);
        // SAFETY: it writes one there.
        unsafe {
            let mut m: Message = zeroed();
            while PeekMessageW(&mut m, self.window(), kind, kind + 1, TAKE) != 0 {
                if m.what == kind {
                    all.push(m.word as u16);
                } else {
                    dead = true;
                }
            }
        }
        if let Some(last) = all.pop_if(|c| (0xd800..0xdc00).contains(c)) {
            self.keys.half.set(Some(last));
        }
        (all, dead)
    }

    /// The right Alt of some layouts comes with a Control that nobody
    /// pressed, right before it.
    fn alt_comes(&self) -> bool {
        // SAFETY: it writes one there, and leaves it where it is.
        unsafe {
            let mut m: Message = zeroed();
            let there = PeekMessageW(&mut m, null_mut(), 0, 0, 0) != 0;
            there
                && (KEY_DOWN..=SYSTEM_KEY_UP).contains(&m.what)
                && m.word == ALT.into()
                && place(m.long) & FAR != 0
                && m.time as i32 == GetMessageTime()
        }
    }

    pub fn tell_modifiers(&self, m: Modifiers) {
        if self.keys.told.replace(m) != m {
            self.tell(Event::Modifiers(m));
        }
    }

    /// A key was pressed or let go of. Nothing if the system has to know too.
    pub fn key(&self, what: u32, word: Word, long: Long) -> Option<Long> {
        let (k, scan) = (word as u16, place(long));
        let (down, system) = (matches!(what, KEY_DOWN | SYSTEM_KEY_DOWN), what >= SYSTEM_KEY_DOWN);
        let repeat = down && long >> 30 & 1 == 1;
        if k == TAKEN {
            return None;
        }
        if k == CONTROL && scan & FAR == 0 && self.alt_comes() {
            self.keys.altgr.set(down);
            return Some(0);
        }
        // Those that no keyboard has are known by their number.
        let slot = if scan & 0xff == 0 { 0x8000 | k } else { scan };
        let altgr = self.keys.altgr.get();
        let m = modifiers(altgr);
        self.tell_modifiers(m);
        let what = named(k, scan, altgr);
        if k == ALT && scan & FAR != 0 && !down {
            self.keys.altgr.set(false);
            self.tell_modifiers(modifiers(false));
        }
        let (all, dead) = if down { self.written(system) } else { Default::default() };
        let read = || {
            if let Some(c) = what {
                return [c.into(), c.into()];
            }
            // SAFETY: only a number.
            let caps = unsafe { GetKeyState(CAPS.into()) } & 1 != 0;
            let text = Some(letters(&all)).filter(|t| !t.is_empty());
            let text = text.unwrap_or_else(|| on_key(k, scan, m.shift, caps, altgr));
            let text = latin(k, &text, m.shift).filter(|_| m.control).unwrap_or(text);
            [text, on_key(k, scan, false, false, false)]
        };
        let mut held = self.keys.all.borrow_mut();
        if down {
            // (Half a letter waits for the other half.)
            if !dead && self.keys.half.get().is_none() {
                let [text, plain] = read();
                held.insert(slot, [text.clone(), plain.clone()]);
                self.tell_key(text, plain, true, repeat);
            }
        } else {
            let [text, plain] = held.remove(&slot).unwrap_or_else(read);
            self.tell_key(text, plain, false, false);
            // With both held the system tells of only one.
            if k == SHIFT {
                for [text, plain] in SHIFTS.iter().filter_map(|s| held.remove(s)) {
                    self.tell_key(text, plain, false, false);
                }
            }
        }
        drop(held);
        if system && down && k == SPACE && !all.is_empty() {
            // The menu of the window.
            // SAFETY: the window is alive.
            unsafe { DefWindowProcW(self.window(), SYSTEM_CHAR, word, long) };
        }
        (!system).then_some(0)
    }
    fn tell_key(&self, text: String, plain: String, down: bool, repeat: bool) {
        if !text.is_empty() {
            self.tell(Event::Key { text, plain, down, repeat });
        }
    }

    /// Letters without a key: another program writes them.
    pub fn letter(&self, word: Word) {
        let c = word as u16;
        let all = Vec::from_iter(self.keys.half.take().into_iter().chain([c]));
        if (0xd800..0xdc00).contains(&c) {
            return self.keys.half.set(Some(c));
        }
        let text = letters(&all);
        if !text.is_empty() {
            self.tell(Event::Commit(text));
        }
    }

    pub fn focused(&self, on: bool) {
        self.keys.all.borrow_mut().clear();
        self.keys.altgr.set(false);
        self.keys.half.set(None);
        if !on {
            self.tell_modifiers(Modifiers::default());
            self.tell(Event::Focused(false));
            return;
        }
        self.tell(Event::Focused(true));
        // Of what was held already only this counts.
        const ALL: [(u16, u16, char); 7] = [
            (0xa0, SHIFTS[0], key::SHIFT),
            (0xa1, SHIFTS[1], key::SHIFT_R),
            (0xa2, 0x1d, key::CONTROL),
            (0xa3, FAR | 0x1d, key::CONTROL_R),
            (0xa4, 0x38, key::ALT),
            (0x5b, FAR | 0x5b, key::META),
            (0x5c, FAR | 0x5c, key::META_R),
        ];
        for (_, scan, c) in ALL.into_iter().filter(|x| is_held(x.0)) {
            let text = String::from(c);
            self.keys.all.borrow_mut().insert(scan, [text.clone(), text.clone()]);
            self.tell_key(text.clone(), text, true, false);
        }
        self.tell_modifiers(modifiers(false));
    }
}

/// Where the key is on the keyboard.
fn place(long: Long) -> u16 {
    (long >> 16) as u16 & 0x1ff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_letter() {
        assert_eq!(named(0x73, 0x3e, false), Some('\u{f707}'));
        assert_eq!(named(0x87, 0, false), Some('\u{f71b}'));
        assert_eq!(named(CONTROL, 0x11d, false), Some(key::CONTROL_R));
        assert_eq!(named(ALT, 0x138, false), Some(key::ALT));
        assert_eq!(named(ALT, 0x138, true), Some(key::ALT_GR));
        assert_eq!(named(0xb3, 0, false), None);
    }

    #[test]
    fn shortcuts_have_letters_of_every_alphabet() {
        assert_eq!(latin(b'C'.into(), "с", false).as_deref(), Some("c"));
        assert_eq!(latin(b'C'.into(), "С", true).as_deref(), Some("C"));
        assert_eq!(latin(b'C'.into(), "c", false), None);
        assert_eq!(latin(0xba, "ñ", false), None);
        assert_eq!(letters(&[3]), "");
        assert_eq!(on_key(b'A'.into(), 0x1e, true, false, false), "A");
    }
}
