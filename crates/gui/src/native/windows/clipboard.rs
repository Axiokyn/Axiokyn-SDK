//! The clipboard of the system: only text, and there is no other one for what
//! is merely selected.

use super::sys::*;
use axiokyn_base::win::{bytes, from_bytes, shared};
use std::time::Duration;

/// Text of 16 bits, which ends in a zero (CF_UNICODETEXT).
const TEXT: u32 = 13;

pub struct System;

/// It is ours until this goes.
struct Open;

impl Open {
    fn new() -> Option<Self> {
        // Another program may have it for a moment.
        for wait in [0, 5, 10, 20, 40, 80] {
            std::thread::sleep(Duration::from_millis(wait));
            // SAFETY: the window is one of this thread, or none.
            if unsafe { OpenClipboard(GetActiveWindow()) } != 0 {
                return Some(Self);
            }
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened it.
        unsafe { CloseClipboard() };
    }
}

impl crate::field::Clipboard for System {
    fn text(&self, primary: bool) -> Option<String> {
        let _open = (!primary).then(Open::new)??;
        // SAFETY: what is read belongs to the clipboard, which is open.
        let all = unsafe {
            let of = GetClipboardData(TEXT);
            (!of.is_null()).then(|| from_bytes(&shared::read(of)))?
        };
        let text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or_default());
        Some(text.replace("\r\n", "\n"))
    }

    fn set_text(&self, primary: bool, text: &str) {
        if primary {
            return;
        }
        // As the other programs end the lines.
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let Some(_open) = Open::new() else { return };
        // SAFETY: from then on it is the clipboard's, if it takes it.
        unsafe {
            EmptyClipboard();
            let Some(to) = shared::new(&bytes(&text)) else { return };
            if SetClipboardData(TEXT, to).is_null() {
                shared::free(to);
            }
        }
    }
}
