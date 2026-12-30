//! What the keys write, as the keyboard's layout says, with the library of
//! the system: the layouts and the dead keys come with it.

use crate::input::{Modifiers, key};
use axiokyn_base::functions;
use axiokyn_base::library::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};

type P = *mut c_void;

functions! {
    struct Xkb {
        fn context as "xkb_context_new"(c_int) -> P;
        fn keymap as "xkb_keymap_new_from_buffer"(P, *const u8, usize, c_int, c_int) -> P;
        fn end_keymap as "xkb_keymap_unref"(P);
        fn repeats as "xkb_keymap_key_repeats"(P, u32) -> c_int;
        fn layouts as "xkb_keymap_num_layouts"(P) -> u32;
        fn at_level as "xkb_keymap_key_get_syms_by_level"(P, u32, u32, u32, *mut *const u32) -> c_int;
        fn state as "xkb_state_new"(P) -> P;
        fn end_state as "xkb_state_unref"(P);
        fn update as "xkb_state_update_mask"(P, u32, u32, u32, u32, u32, u32) -> c_int;
        fn sym as "xkb_state_key_get_one_sym"(P, u32) -> u32;
        fn held as "xkb_state_mod_name_is_active"(P, *const c_char, c_int) -> c_int;
        fn letter as "xkb_keysym_to_utf32"(u32) -> u32;
        fn compose_table as "xkb_compose_table_new_from_locale"(P, *const c_char, c_int) -> P;
        fn compose_state as "xkb_compose_state_new"(P, c_int) -> P;
        fn feed as "xkb_compose_state_feed"(P, u32) -> c_int;
        fn status as "xkb_compose_state_get_status"(P) -> c_int;
        fn composed as "xkb_compose_state_get_utf8"(P, *mut c_char, usize) -> c_int;
        fn forget as "xkb_compose_state_reset"(P);
    }
}

/// The letter of a key that writes none, by its number in X11.
pub fn named(sym: u32) -> Option<char> {
    Some(match sym {
        0xff08 => key::BACKSPACE,
        // Also the one with Shift, which is another one for X11.
        0xff09 | 0xff89 | 0xfe20 => key::TAB,
        0xff0d | 0xff8d => key::RETURN,
        0xff1b => key::ESCAPE,
        0xffff | 0xff9f => key::DELETE,
        0xffe1 => key::SHIFT,
        0xffe2 => key::SHIFT_R,
        0xffe3 => key::CONTROL,
        0xffe4 => key::CONTROL_R,
        // The second ones are the same key with Shift.
        0xffe9 | 0xffea | 0xffe7 | 0xffe8 => key::ALT,
        0xfe03 => key::ALT_GR,
        0xffeb => key::META,
        0xffec => key::META_R,
        0xff80 => ' ',
        0xff52 | 0xff97 => key::UP,
        0xff54 | 0xff99 => key::DOWN,
        0xff51 | 0xff96 => key::LEFT,
        0xff53 | 0xff98 => key::RIGHT,
        0xff63 | 0xff9e => key::INSERT,
        0xff50 | 0xff95 => key::HOME,
        0xff57 | 0xff9c => key::END,
        0xff55 | 0xff9a => key::PAGE_UP,
        0xff56 | 0xff9b => key::PAGE_DOWN,
        0xff14 => key::SCROLL_LOCK,
        0xff13 => key::PAUSE,
        0xff61 => key::SYS_REQ,
        0xff67 => key::MENU,
        0xffbe..=0xffd5 => char::from_u32(key::F1 as u32 + sym - 0xffbe)?,
        0xff91..=0xff94 => char::from_u32(key::F1 as u32 + sym - 0xff91)?,
        _ => return None,
    })
}

/// Whether it only changes what others do.
pub fn is_modifier(c: char) -> bool {
    matches!(
        c,
        key::SHIFT | key::SHIFT_R | key::CONTROL | key::CONTROL_R | key::ALT | key::ALT_GR | key::META | key::META_R
    )
}

/// The keyboard with its layout.
pub struct Keyboard {
    x: Xkb,
    context: P,
    keymap: P,
    state: P,
    /// The dead keys, if there is a table for the language of the system.
    compose: P,
}

const HAPPENING: c_int = 1;
const COMPOSED: c_int = 2;
const CANCELLED: c_int = 3;
/// What is in force, however it came to be.
const EFFECTIVE: c_int = 8;

impl Keyboard {
    pub fn new() -> Result<Self, String> {
        let l = Library::open(&["libxkbcommon.so.0", "libxkbcommon.so"]).ok_or("there is no libxkbcommon")?;
        let x = Xkb::load(|n| l.find(n)).map_err(|n| format!("libxkbcommon has no {n}"))?;
        // The layouts come whole from the desktop: no files are looked for,
        // which there may not be.
        const NO_FILES: c_int = 1 | 2;
        // SAFETY: only numbers.
        let context = unsafe { (x.context)(NO_FILES) };
        if context.is_null() {
            return Err("libxkbcommon does not start".into());
        }
        let mut k = Self { x, context, keymap: null_mut(), state: null_mut(), compose: null_mut() };
        let first = ["LC_ALL", "LC_CTYPE", "LANG"].iter().filter_map(|n| std::env::var(n).ok()).find(|v| !v.is_empty());
        let language = CString::new(first.unwrap_or_else(|| "C".into())).unwrap_or_default();
        // SAFETY: the context is alive and the name ends in zero.
        unsafe {
            let table = (k.x.compose_table)(context, language.as_ptr(), 0);
            if !table.is_null() {
                k.compose = (k.x.compose_state)(table, 0);
            }
        }
        Ok(k)
    }

    /// The layout, as text.
    pub fn set_layout(&mut self, text: &[u8]) {
        let text = text.strip_suffix(b"\0").unwrap_or(text);
        // SAFETY: as many bytes as it says; the ones before are not used any
        // more.
        unsafe {
            let keymap = (self.x.keymap)(self.context, text.as_ptr(), text.len(), 1, 0);
            if keymap.is_null() {
                eprintln!("the layout of the keyboard is not understood");
                return;
            }
            self.end_layout();
            self.keymap = keymap;
            self.state = (self.x.state)(keymap);
        }
    }
    fn end_layout(&mut self) {
        if !self.keymap.is_null() {
            // SAFETY: both are alive until here.
            unsafe {
                (self.x.end_state)(self.state);
                (self.x.end_keymap)(self.keymap);
            }
        }
        (self.keymap, self.state) = (null_mut(), null_mut());
    }

    /// What is held, latched, locked, and which layout.
    pub fn set_modifiers(&mut self, held: u32, latched: u32, locked: u32, layout: u32) {
        if !self.state.is_null() {
            // SAFETY: it is alive.
            unsafe { (self.x.update)(self.state, held, latched, locked, 0, 0, layout) };
        }
    }

    pub fn modifiers(&self) -> Modifiers {
        // SAFETY: it is alive, and the names end in zero.
        let held = |n: &CStr| !self.state.is_null() && unsafe { (self.x.held)(self.state, n.as_ptr(), EFFECTIVE) == 1 };
        Modifiers { alt: held(c"Mod1"), control: held(c"Control"), meta: held(c"Mod4"), shift: held(c"Shift") }
    }

    /// Whether it goes on while it is held.
    pub fn repeats(&self, key: u32) -> bool {
        // SAFETY: it is alive.
        !self.keymap.is_null() && unsafe { (self.x.repeats)(self.keymap, key) == 1 }
    }

    pub fn letter(&self, sym: u32) -> Option<String> {
        if let Some(c) = named(sym) {
            return Some(c.into());
        }
        // SAFETY: only a number.
        let c = char::from_u32(unsafe { (self.x.letter)(sym) })?;
        (c != '\0').then(|| c.into())
    }

    /// What a key writes, by its number in X11 (8 more than Linux's).
    /// Nothing if it is dead or means nothing. `first`: it has just been
    /// pressed, and a dead key before it counts.
    pub fn key(&mut self, key: u32, first: bool) -> Option<String> {
        if self.state.is_null() {
            return None;
        }
        // SAFETY: the state is alive.
        let sym = unsafe { (self.x.sym)(self.state, key) };
        self.typed(sym, first, self.modifiers(), |k| k.latin(key))
    }

    /// The same for who already knows what is written on the key. `latin`: the
    /// letter from a to z it has in another layout.
    pub fn typed(
        &mut self,
        sym: u32,
        first: bool,
        m: Modifiers,
        latin: impl FnOnce(&Self) -> Option<String>,
    ) -> Option<String> {
        let mut text = self.letter(sym);
        if first && !self.compose.is_null() {
            // SAFETY: it is alive.
            let status = unsafe {
                (self.x.feed)(self.compose, sym);
                (self.x.status)(self.compose)
            };
            match status {
                HAPPENING => return None,
                CANCELLED => {
                    // SAFETY: as above.
                    unsafe { (self.x.forget)(self.compose) };
                    return None;
                }
                COMPOSED => {
                    text = self.composed();
                    // SAFETY: as above.
                    unsafe { (self.x.forget)(self.compose) };
                }
                _ => {}
            }
        }
        let text = text?;
        if m.control && !text.is_ascii() && text.chars().all(char::is_alphabetic) {
            // The shortcuts are the same ones with every alphabet.
            return latin(self).map(|t| if m.shift { t.to_uppercase() } else { t }).or(Some(text));
        }
        Some(text)
    }

    fn composed(&self) -> Option<String> {
        let mut out = [0u8; 64];
        // SAFETY: it writes no more than there is room for, with a zero.
        let n = unsafe { (self.x.composed)(self.compose, out.as_mut_ptr().cast(), out.len()) };
        let n = usize::try_from(n).ok().filter(|n| (1..out.len()).contains(n))?;
        Some(std::str::from_utf8(&out[..n]).ok()?.into())
    }

    /// The letter from a to z it has in another of its layouts.
    fn latin(&self, key: u32) -> Option<String> {
        // SAFETY: the keymap is alive, and it writes where some of its own are.
        let syms = unsafe {
            (0..(self.x.layouts)(self.keymap)).filter_map(|layout| {
                let mut syms = null();
                let n = (self.x.at_level)(self.keymap, key, layout, 0, &mut syms);
                (n > 0 && !syms.is_null()).then(|| *syms)
            })
        };
        self.latin_of(syms)
    }
    /// The first one that is a letter from a to z.
    pub fn latin_of(&self, mut syms: impl Iterator<Item = u32>) -> Option<String> {
        syms.find_map(|s| self.letter(s).filter(|t| t.bytes().all(|b| b.is_ascii_lowercase())))
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        // The rest is a few words, and the program ends with it.
        self.end_layout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_letter() {
        assert_eq!(named(0xffc1), Some('\u{f707}'));
        assert_eq!(named(0xffd5), Some('\u{f71b}'));
        assert_eq!(named(0xffe4), Some(key::CONTROL_R));
        assert_eq!(named(0x61), None);
    }
}
