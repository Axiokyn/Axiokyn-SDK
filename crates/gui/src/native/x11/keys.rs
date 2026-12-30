//! The keyboard, and the programs that write what it has no keys for. The
//! dead keys are put together here, unless one of those programs does it.

use super::X11;
use super::lib::*;
use super::link::Link;
use super::mouse::modifiers;
use super::window::Window;
use crate::input::Modifiers;
use crate::native::Event;
use crate::native::xkb::{self, Keyboard};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong};
use std::ptr::{null, null_mut};
use std::rc::{Rc, Weak};

unsafe extern "C" {
    fn setlocale(what: c_int, name: *const c_char) -> *const c_char;
}

pub struct Keys {
    layout: RefCell<Keyboard>,
    /// What each key that is down wrote.
    held: RefCell<HashMap<c_uint, String>>,
    typing: RefCell<Weak<Window>>,

    /// Whether there is one of those programs.
    helped: bool,
    helper: RefCell<Option<Helper>>,
    writing: RefCell<Option<Writing>>,
    /// It went away, with all that was of it.
    gone: Box<Cell<bool>>,
}

/// The program that writes.
struct Helper {
    it: P,
    /// Whether what is being written is painted here.
    shown_here: bool,
    style: c_ulong,
    _on_end: Box<Callback>,
}

/// Where it writes.
struct Writing {
    it: P,
    window: *const Window,
    draft: Box<Draft>,
    _calls: Box<[Callback; 4]>,
}

/// What is not written for good yet.
struct Draft {
    desktop: Weak<X11>,
    window: Weak<Window>,
    text: RefCell<Vec<char>>,
}

impl Draft {
    fn tell(&self, caret: usize) {
        let (Some(d), Some(w)) = (self.desktop.upgrade(), self.window.upgrade()) else { return };
        let text = self.text.borrow();
        let at = text.iter().take(caret).map(|c| c.len_utf8()).sum();
        let shown = (!text.is_empty()).then_some((at, at));
        d.events.push(w.id, Event::Compose(text.iter().collect(), shown));
    }
    fn end(&self) {
        if !self.text.take().is_empty() {
            self.tell(0);
        }
    }
}

// What the program does to the draft. SAFETY of them all: `data` is the
// draft, which lives as long as what calls them.
unsafe extern "C" fn draft_starts(_: P, data: P, _: P) -> c_int {
    unsafe { &*data.cast::<Draft>() }.end();
    const AS_LONG_AS_IT_WANTS: c_int = -1;
    AS_LONG_AS_IT_WANTS
}
unsafe extern "C" fn draft_ends(_: P, data: P, _: P) -> c_int {
    unsafe { &*data.cast::<Draft>() }.end();
    0
}
unsafe extern "C" fn draft_changes(_: P, data: P, call: P) -> c_int {
    // SAFETY: the library gives one that is alive, and the text in it.
    let (draft, change) = unsafe { (&*data.cast::<Draft>(), &*call.cast::<Draw>()) };
    let new = unsafe { change.text.as_ref() }.map(|t| unsafe { read(t) });
    let mut text = draft.text.borrow_mut();
    let first = (change.first.max(0) as usize).min(text.len());
    let last = first.saturating_add(change.length.max(0) as usize).min(text.len());
    text.splice(first..last, new.unwrap_or_default());
    drop(text);
    draft.tell(change.caret.max(0) as usize);
    0
}
unsafe extern "C" fn caret_moves(_: P, data: P, call: P) -> c_int {
    const THERE: c_int = 10;
    // SAFETY: as above.
    let (draft, caret) = unsafe { (&*data.cast::<Draft>(), &*call.cast::<Caret>()) };
    if caret.direction == THERE {
        draft.tell(caret.position.max(0) as usize);
    }
    0
}
unsafe extern "C" fn helper_ends(_: P, data: P, _: P) -> c_int {
    // SAFETY: the flag lives as long as the desktop.
    unsafe { &*data.cast::<Cell<bool>>() }.set(true);
    0
}

/// # Safety
/// The text is alive, and as long as it says.
unsafe fn read(t: &ImText) -> Vec<char> {
    if t.text.is_null() {
        return Vec::new();
    }
    // SAFETY: as this function's.
    unsafe {
        if t.wide != 0 {
            let all = std::slice::from_raw_parts(t.text.cast::<u32>(), t.length as usize);
            all.iter().filter_map(|c| char::from_u32(*c)).collect()
        } else {
            // The language was chosen so that it is UTF-8.
            CStr::from_ptr(t.text.cast()).to_string_lossy().chars().take(t.length as usize).collect()
        }
    }
}

impl Keys {
    pub fn new(link: &Link) -> Result<Self, String> {
        // A key that is held is not told as if it was let go of each time.
        let mut can = 0;
        // SAFETY: it writes where it is told.
        unsafe { (link.l.x.repeat)(link.d, 1, &mut can) };
        // It has a name if there is one: "@im=ibus".
        let named = std::env::var("XMODIFIERS").unwrap_or_default();
        let name = named.split('@').find_map(|p| p.strip_prefix("im=")).unwrap_or_default();
        let mut helped = !name.is_empty() && name != "none";
        if helped {
            const LETTERS: c_int = 0;
            // SAFETY: the names end in zero. It is the only one who asks the
            // system for it, before the app begins.
            helped = unsafe {
                let utf8 = |n: &CStr| {
                    let l = setlocale(LETTERS, n.as_ptr());
                    let l = if l.is_null() { "".into() } else { CStr::from_ptr(l).to_string_lossy() };
                    let l = l.to_ascii_lowercase();
                    l.contains("utf-8") || l.contains("utf8")
                };
                [c"", c"C.UTF-8", c"en_US.UTF-8"].into_iter().any(utf8) && !(link.l.x.locale)(c"".as_ptr()).is_null()
            };
        }
        Ok(Self {
            layout: RefCell::new(Keyboard::new()?),
            held: RefCell::default(),
            typing: RefCell::default(),
            helped,
            helper: RefCell::default(),
            writing: RefCell::default(),
            gone: Box::default(),
        })
    }

    /// Whether it was for the program that writes.
    pub fn filter(&self, link: &Link, e: &mut AnyEvent) -> bool {
        if self.helper.borrow().is_none() {
            return false;
        }
        // SAFETY: it is one of the library's.
        let its = unsafe { (link.l.x.filter)(e, 0) } != 0;
        if self.gone.take() {
            // The library has already let go of all that was its own.
            self.helper.take();
            if let Some(w) = self.writing.take() {
                w.draft.end();
            }
        }
        its
    }

    pub fn focused(&self, d: &X11, w: &Rc<Window>, on: bool) {
        self.held.borrow_mut().clear();
        if !on {
            *self.typing.borrow_mut() = Weak::new();
            d.events.push(w.id, Event::Modifiers(Modifiers::default()));
            d.events.push(w.id, Event::Focused(false));
            return;
        }
        *self.typing.borrow_mut() = Rc::downgrade(w);
        d.events.push(w.id, Event::Focused(true));
        // Of what was held already only this counts.
        let mut keys = [0u8; 32];
        // SAFETY: it writes one bit for each key.
        unsafe { (d.link.l.x.keys)(d.link.d, keys.as_mut_ptr()) };
        for code in (0..=255u8).filter(|c| keys[*c as usize / 8] & 1 << (c % 8) != 0) {
            let text = xkb::named(self.sym(&d.link, code, 0)).filter(|c| xkb::is_modifier(*c));
            if let Some(text) = text.map(String::from) {
                self.held.borrow_mut().insert(c_uint::from(code), text.clone());
                d.events.push(w.id, Event::Key { plain: text.clone(), text, down: true, repeat: false });
            }
        }
        if let Some(x) = self.writing.borrow().as_ref().filter(|x| std::ptr::eq(x.window, &**w)) {
            // SAFETY: it is alive.
            unsafe { (d.link.l.x.ic_focus)(x.it) };
        }
    }

    /// What a key has written on it, alone.
    fn sym(&self, link: &Link, code: u8, layout: c_int) -> u32 {
        // SAFETY: only numbers.
        unsafe { (link.l.x.sym)(link.d, code, layout, 0) as u32 }
    }

    pub fn key(&self, d: &X11, w: &Window, e: &mut AnyEvent) {
        let (k, link) = (e.of::<KeyEvent>(), &d.link);
        let down = k.kind == KEY_PRESS;
        d.time.set(k.time);
        if k.code == 0 {
            // The program wrote it.
            if let Some(text) = self.written(link, e).filter(|_| down) {
                d.events.push(w.id, Event::Commit(text));
            }
            return;
        }
        if down {
            d.used(w);
        }
        let mut sym = 0;
        // SAFETY: it is a key, and nothing is written but its number.
        unsafe { (link.l.x.key)(e, null_mut(), 0, &mut sym, null_mut()) };
        let (mut held, mut layout) = (self.held.borrow_mut(), self.layout.borrow_mut());
        let before = if down { held.contains_key(&k.code).then(String::new) } else { held.remove(&k.code) };
        let repeat = down && before.is_some();
        // What it wrote when it was pressed is what is let go of.
        let text = before.filter(|_| !down).or_else(|| {
            let latin = |l: &Keyboard| l.latin_of((0..4).map(|g| self.sym(link, k.code as u8, g)));
            layout.typed(sym as u32, down && !repeat, modifiers(k.state), latin)
        });
        let text = text.unwrap_or_default();
        if down {
            held.insert(k.code, text.clone());
        }
        if !text.is_empty() {
            d.events.push(w.id, Event::Key { plain: text.clone(), text, down, repeat });
        }
    }

    fn written(&self, link: &Link, e: &mut AnyEvent) -> Option<String> {
        const TOO_LONG: c_int = -1;
        let writing = self.writing.borrow();
        let it = writing.as_ref()?.it;
        let mut out = vec![0u8; 256];
        loop {
            let (mut sym, mut how) = (0, 0);
            // SAFETY: it writes no more than there is room for.
            let n = unsafe { (link.l.x.text)(it, e, out.as_mut_ptr(), out.len() as c_int, &mut sym, &mut how) };
            let n = n.max(0) as usize;
            if how == TOO_LONG && n > out.len() {
                out.resize(n, 0);
                continue;
            }
            out.truncate(n);
            return Some(String::from_utf8(out).ok()?).filter(|t| !t.is_empty());
        }
    }

    pub fn forget(&self, d: &X11, w: &Window) {
        self.end_writing(&d.link, w);
        if std::ptr::eq(self.typing.borrow().as_ptr(), w) {
            *self.typing.borrow_mut() = Weak::new();
        }
    }

    // --------------------------------------------------------------- the texts
    fn end_writing(&self, link: &Link, w: &Window) {
        let its = self.writing.borrow_mut().take_if(|x| std::ptr::eq(x.window, w));
        if let Some(x) = its {
            // SAFETY: it is alive, and nobody calls the draft after it.
            unsafe { (link.l.x.end_ic)(x.it) };
            x.draft.end();
        }
    }

    /// A text is being written there, in pixels, or nowhere.
    pub fn write_in(&self, d: &X11, w: &Window, at: Option<[f64; 4]>) {
        let link = &d.link;
        let Some([x, y, _, height]) = at.filter(|_| self.helped) else { return self.end_writing(link, w) };
        let same = self.writing.borrow().as_ref().is_some_and(|x| std::ptr::eq(x.window, w));
        if !same {
            if let Some(old) = self.writing.take() {
                // SAFETY: as above.
                unsafe { (link.l.x.end_ic)(old.it) };
                old.draft.end();
            }
            if self.helper.borrow().is_none() {
                *self.helper.borrow_mut() = Helper::find(link, &self.gone);
            }
            let new = self.helper.borrow().as_ref().and_then(|h| h.write_in(d, w));
            *self.writing.borrow_mut() = new;
        }
        let writing = self.writing.borrow();
        let Some(it) = writing.as_ref().map(|x| x.it) else { return };
        let there = Point { x: x.round() as i16, y: (y + height).round() as i16 };
        let nothing = null::<c_char>();
        // SAFETY: the names end in zero, and the lists in nothing; the place
        // is alive meanwhile.
        unsafe {
            let list = (link.l.many.list)(0, c"spotLocation".as_ptr(), &raw const there, nothing);
            (link.l.many.set_ic)(it, c"preeditAttributes".as_ptr(), list, nothing);
            (link.l.x.free)(list);
            if !same {
                (link.l.x.ic_focus)(it);
            }
        }
    }
}

impl Helper {
    fn find(link: &Link, gone: &Cell<bool>) -> Option<Self> {
        const HERE: c_ulong = 0x2 | 0x400;
        const THERE: c_ulong = 0x8 | 0x400;
        const NOWHERE: c_ulong = 0x10 | 0x800;
        let nothing = null::<c_char>();
        // SAFETY: the names end in zero, the lists in nothing, and it writes
        // where it is told.
        unsafe {
            let it = (link.l.x.im)(link.d, null_mut(), null(), null());
            if it.is_null() {
                return None;
            }
            let mut on_end = Box::new(Callback { data: (&raw const *gone).cast_mut().cast(), call: helper_ends });
            (link.l.many.set_im)(it, c"destroyCallback".as_ptr(), &raw mut *on_end, nothing);
            let mut all: *const Styles = null();
            (link.l.many.im_values)(it, c"queryInputStyle".as_ptr(), &raw mut all, nothing);
            let mut style = None;
            if let Some(s) = all.as_ref() {
                if s.count > 0 {
                    let can = std::slice::from_raw_parts(s.all, s.count as usize);
                    style = [HERE, THERE, NOWHERE].into_iter().find(|s| can.contains(s));
                }
                (link.l.x.free)(all.cast_mut().cast());
            }
            Some(Self { it, style: style?, shown_here: style == Some(HERE), _on_end: on_end })
        }
    }

    fn write_in(&self, d: &X11, w: &Window) -> Option<Writing> {
        let me = d.windows().into_iter().find(|x| std::ptr::eq(&**x, w))?;
        let draft = Box::new(Draft { desktop: d.me.clone(), window: Rc::downgrade(&me), text: RefCell::default() });
        let data: P = (&raw const *draft).cast_mut().cast();
        let calls = [draft_starts, draft_ends, draft_changes, caret_moves].map(|call: Call| Callback { data, call });
        let calls = Box::new(calls);
        let (many, nothing) = (&d.link.l.many, null::<c_char>());
        // SAFETY: as above; the calls and the draft live as long as it does.
        let it = unsafe {
            let (style, window, focus) = (c"inputStyle".as_ptr(), c"clientWindow".as_ptr(), c"focusWindow".as_ptr());
            if self.shown_here {
                let [starts, ends, changes, moves] = &*calls;
                let list = (many.list)(
                    0,
                    c"preeditStartCallback".as_ptr(),
                    &raw const *starts,
                    c"preeditDoneCallback".as_ptr(),
                    &raw const *ends,
                    c"preeditDrawCallback".as_ptr(),
                    &raw const *changes,
                    c"preeditCaretCallback".as_ptr(),
                    &raw const *moves,
                    nothing,
                );
                let what = c"preeditAttributes".as_ptr();
                let it = (many.ic)(self.it, style, self.style, window, w.x, focus, w.x, what, list, nothing);
                (d.link.l.x.free)(list);
                it
            } else {
                (many.ic)(self.it, style, self.style, window, w.x, focus, w.x, nothing)
            }
        };
        (!it.is_null()).then_some(Writing { it, window: w, draft, _calls: calls })
    }
}

type Call = unsafe extern "C" fn(P, P, P) -> c_int;
