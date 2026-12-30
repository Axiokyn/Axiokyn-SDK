//! A piece of a text, as the screen readers of Windows walk through it.

use super::{CANNOT, GONE, Seen, answer, element};
use crate::reader::Ask;
use axiokyn_base::table;
use axiokyn_base::unicode::{graphemes, words};
use axiokyn_base::win::P;
use axiokyn_base::win::com::{Answer, BAD_ARGUMENT, Com, FINE, Faces, Guid, Object};
use axiokyn_base::win::value::{self, Any, put, read_text};
use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Weak;

#[link(name = "uiautomationcore", kind = "raw-dylib")]
unsafe extern "system" {
    fn UiaGetReservedNotSupportedValue(out: *mut P) -> Answer;
}

const NAME: Guid = Guid::new(0x5347ad7b_c355_46f8_aff5_909033582f63);
/// Only ours answer to it.
const OURS: Guid = Guid::new(0x7d2c1f04_93be_4b5a_8e0d_1a6b3f58c9e2);

struct Span {
    seen: Weak<Seen>,
    node: u64,
    /// In bytes.
    ends: Cell<[usize; 2]>,
}

impl Faces<1> for Span {
    #[rustfmt::skip]
    const FACES: [(&'static [Guid], *const c_void); 1] = [(&[NAME, OURS], table!(Span, 1, 0;
        copy, same, compare, expand, no_look, find, look, places, holder, text, go, go_end, go_to,
        select, cannot, cannot, scroll, children))];
}

pub fn new(seen: &Weak<Seen>, node: u64, ends: [usize; 2]) -> Com {
    Object::new(Span { seen: seen.clone(), node, ends: Cell::new(ends) })
}

/// Where the units of a text start, and its end, which is there twice if a
/// line starts there. (Pages and formats: there is only one.)
fn starts(text: &str, unit: i32) -> Vec<usize> {
    const LETTER: i32 = 0;
    const WORD: i32 = 2;
    const LINE: i32 = 3;
    const PARAGRAPH: i32 = 4;
    let mut all: Vec<usize> = match unit {
        LETTER => graphemes(text).map(|(b, _)| b).collect(),
        WORD => [0].into_iter().chain(words(text).map(|(b, _)| b)).collect(),
        LINE | PARAGRAPH => [0].into_iter().chain(text.match_indices('\n').map(|(b, _)| b + 1)).collect(),
        _ => vec![0],
    };
    all.dedup();
    all.push(text.len());
    all
}
/// The places between them.
fn between(text: &str, unit: i32) -> Vec<usize> {
    let mut all = starts(text, unit);
    all.dedup();
    all
}

/// The unit that is there.
fn around(all: &[usize], at: usize, letters: bool) -> [usize; 2] {
    let end = all.last().copied().unwrap_or_default();
    // After the last letter there is none; after the last word, that one.
    let from = match all.partition_point(|s| *s <= at) {
        n if at >= end && !letters => n.saturating_sub(2),
        n => n.saturating_sub(1),
    };
    [all.get(from).copied().unwrap_or(end), all.get(from + 1).copied().unwrap_or(end)]
}

/// So many units further, and how many they were.
fn walk(all: &[usize], at: usize, count: i32) -> (usize, i32) {
    if count == 0 {
        return (at, 0);
    }
    let (here, n) = (all.partition_point(|s| *s < at), count.unsigned_abs() as usize);
    let exact = all.get(here) == Some(&at);
    if count > 0 {
        // From the middle of one, the first step ends it.
        let first = usize::from(!exact);
        let to = (here + n - first).min(all.len().saturating_sub(1));
        let steps = (to + first).saturating_sub(here);
        (all.get(to).copied().unwrap_or(at), steps as i32)
    } else {
        let to = here.saturating_sub(n);
        (all.get(to).copied().unwrap_or(at), -((here - to) as i32))
    }
}

impl Span {
    fn read<R>(&self, f: impl FnOnce(&str, [usize; 2]) -> R) -> Result<R, Answer> {
        let seen = self.seen.upgrade().ok_or(GONE)?;
        seen.read(self.node, |n| {
            let w = n.writing.as_ref().ok_or(CANNOT)?;
            // It may have changed since it was asked for.
            let ends = self.ends.get().map(|b| w.text.floor_char_boundary(b));
            Ok(f(&w.text, ends))
        })?
    }
    /// The one behind that is ours too.
    ///
    /// # Safety
    /// It is an object, or null.
    unsafe fn other<'a>(at: P) -> Result<(Com, &'a Self), Answer> {
        unsafe {
            let it = Com::lent(at).ok_or(BAD_ARGUMENT)?.face(&OURS).map_err(|_| BAD_ARGUMENT)?;
            let span = &Object::<Self, 1>::of::<0>(it.raw()).it;
            Ok((it, span))
        }
    }
    fn set_end(&self, end: i32, to: usize) {
        let [a, b] = self.ends.get();
        self.ends.set(if end == 0 { [to, b.max(to)] } else { [a.min(to), to] });
    }
}

// SAFETY of all of them: the system calls them with one of ours, and with a
// place where the answer goes.

unsafe fn me<'a>(this: P) -> &'a Span {
    unsafe { &Object::<Span, 1>::of::<0>(this).it }
}

unsafe extern "system" fn copy(this: P, out: *mut P) -> Answer {
    unsafe {
        let me = me(this);
        put(out, new(&me.seen, me.node, me.ends.get()).give())
    }
}
unsafe extern "system" fn same(this: P, other: P, out: *mut i32) -> Answer {
    unsafe {
        let me = me(this);
        let is = Span::other(other).is_ok_and(|(_o, x)| x.node == me.node && x.ends == me.ends);
        put(out, i32::from(is))
    }
}
unsafe extern "system" fn compare(this: P, end: i32, other: P, its: i32, out: *mut i32) -> Answer {
    unsafe {
        let at = |s: &Span, end: i32| s.ends.get()[usize::from(end != 0)];
        answer(out, Span::other(other).map(|(_o, x)| at(me(this), end).cmp(&at(x, its)) as i32))
    }
}
unsafe extern "system" fn expand(this: P, unit: i32) -> Answer {
    let me = unsafe { me(this) };
    me.read(|t, [a, _]| me.ends.set(around(&starts(t, unit), a, unit == 0))).err().unwrap_or(FINE)
}
unsafe extern "system" fn no_look(_: P, _: i32, _: Any, _: i32, out: *mut P) -> Answer {
    unsafe { put(out, std::ptr::null_mut()) }
}
unsafe extern "system" fn find(this: P, what: P, last: i32, any_case: i32, out: *mut P) -> Answer {
    let me = unsafe { me(this) };
    let what = unsafe { read_text(what) };
    let found = me.read(|t, [a, b]| {
        let text = &t[a..b.max(a)];
        let long = |at: usize| {
            let rest = &text[at..];
            if any_case == 0 {
                return rest.starts_with(&what).then_some(what.len());
            }
            let mut want = what.chars().flat_map(char::to_lowercase).peekable();
            let mut n = 0;
            for c in rest.chars() {
                if want.peek().is_none() {
                    break;
                }
                c.to_lowercase().all(|c| want.next() == Some(c)).then_some(())?;
                n += c.len_utf8();
            }
            want.peek().is_none().then_some(n)
        };
        let mut all = text.char_indices().filter_map(|(i, _)| long(i).map(|n| [a + i, a + i + n]));
        if last != 0 { all.next_back() } else { all.next() }
    });
    let found = found.map(|f| f.filter(|_| !what.is_empty()));
    unsafe { answer(out, found.map(|f| value::or_null(f.map(|ends| new(&me.seen, me.node, ends))))) }
}
unsafe extern "system" fn look(this: P, what: i32, out: *mut Any) -> Answer {
    const ONLY_READ: i32 = 40015;
    unsafe {
        let me = me(this);
        if what == ONLY_READ {
            let Some(s) = me.seen.upgrade() else { return GONE };
            return answer(out, s.read(me.node, |n| n.writing.as_ref().is_none_or(|w| w.read_only).into()));
        }
        let mut none = std::ptr::null_mut();
        let r = UiaGetReservedNotSupportedValue(&mut none);
        answer(out, Com::got(r, none).map(Any::from))
    }
}
/// (Where each letter is on the screen is not known: it is told where the
/// whole text is.)
unsafe extern "system" fn places(this: P, out: *mut P) -> Answer {
    let me = unsafe { me(this) };
    let place = me.read(|_, [a, b]| a < b).and_then(|some| {
        let s = me.seen.upgrade().ok_or(GONE)?;
        let [dx, dy] = s.corner();
        let [x, y, w, h] = s.read(me.node, |n| n.place)?;
        Ok(if some { [x + dx, y + dy, w, h].map(f64::from).to_vec() } else { Vec::new() })
    });
    unsafe { answer(out, place.map(|p| value::reals(&p))) }
}
unsafe extern "system" fn holder(this: P, out: *mut P) -> Answer {
    unsafe {
        let me = me(this);
        put(out, element(&me.seen, me.node).give())
    }
}
unsafe extern "system" fn text(this: P, most: i32, out: *mut P) -> Answer {
    let me = unsafe { me(this) };
    let text = me.read(|t, [a, b]| {
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let mut n = 0;
        let fits = |c: &char| {
            n += c.len_utf16();
            n <= most
        };
        value::text(&t[a..b.max(a)].chars().take_while(fits).collect::<String>())
    });
    unsafe { answer(out, text) }
}
unsafe extern "system" fn go(this: P, unit: i32, count: i32, out: *mut i32) -> Answer {
    let me = unsafe { me(this) };
    let done = me.read(|t, [a, b]| {
        let all = starts(t, unit);
        if a == b {
            let (to, n) = walk(&between(t, unit), a, count);
            me.ends.set([to; 2]);
            return n;
        }
        // One whole unit goes to be another whole one: never past the last.
        let [from, _] = around(&all, a, false);
        let last = &all[..all.len().max(2) - 1];
        let (to, n) = walk(last, from, count);
        me.ends.set(around(&all, to, false));
        n
    });
    unsafe { answer(out, done) }
}
unsafe extern "system" fn go_end(this: P, end: i32, unit: i32, count: i32, out: *mut i32) -> Answer {
    let me = unsafe { me(this) };
    let done = me.read(|t, ends| {
        let (to, n) = walk(&between(t, unit), ends[usize::from(end != 0)], count);
        me.set_end(end, to);
        n
    });
    unsafe { answer(out, done) }
}
unsafe extern "system" fn go_to(this: P, end: i32, other: P, its: i32) -> Answer {
    unsafe {
        match Span::other(other) {
            Ok((_o, x)) => me(this).set_end(end, x.ends.get()[usize::from(its != 0)]),
            Err(e) => return e,
        }
    }
    FINE
}
unsafe extern "system" fn select(this: P) -> Answer {
    let me = unsafe { me(this) };
    let Some(s) = me.seen.upgrade() else { return GONE };
    me.read(|_, ends| ends).map_or_else(|e| e, |[a, b]| s.wish(me.node, Ask::Select(a, b)))
}
unsafe extern "system" fn cannot(_: P) -> Answer {
    CANNOT
}
unsafe extern "system" fn scroll(_: P, _: i32) -> Answer {
    FINE
}
unsafe extern "system" fn children(_: P, out: *mut P) -> Answer {
    unsafe { put(out, value::objects(&[])) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_of_a_text() {
        let t = "Uno, dos.\nY él";
        let at = |unit, b| {
            let [a, b] = around(&starts(t, unit), b, unit == 0);
            &t[a..b]
        };
        assert_eq!((at(0, 0), at(0, t.len())), ("U", ""));
        assert_eq!((at(2, 6), at(2, t.len())), ("dos.\n", "él"));
        assert_eq!((at(3, 3), at(3, t.len()), at(6, 3)), ("Uno, dos.\n", "Y él", t));
        assert_eq!(around(&starts("", 3), 0, false), [0, 0]);
        // After a line that ends there is an empty one.
        assert_eq!(around(&starts("a\n", 3), 0, false), [0, 2]);
        assert_eq!(around(&starts("a\n", 3), 2, false), [2, 2]);
        assert_eq!(between("a\n", 3), [0, 2]);
    }

    #[test]
    fn walking_through_it() {
        let all = [0, 3, 6, 9];
        assert_eq!(walk(&all, 0, 2), (6, 2));
        assert_eq!(walk(&all, 0, 9), (9, 3));
        assert_eq!(walk(&all, 4, 1), (6, 1));
        assert_eq!(walk(&all, 4, -1), (3, -1));
        assert_eq!(walk(&all, 6, -5), (0, -2));
        assert_eq!(walk(&all, 4, 0), (4, 0));
        assert_eq!(walk(&all, 9, 1), (9, 0));
    }
}
