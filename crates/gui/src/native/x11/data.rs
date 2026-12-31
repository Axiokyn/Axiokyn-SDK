//! What goes from one program to another: what is copied, what is only
//! selected, for the middle button, and the files that are dragged. Whoever
//! has something gives it each time it is asked for.

use super::X11;
use super::lib::*;
use super::link::{Link, Value};
use super::window::Window;
use crate::field::{self, Clipboard};
use crate::native::{Event, sys};
use std::cell::RefCell;
use std::ffi::{c_int, c_long, c_ulong};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// How files are dragged: the version that is spoken here.
pub const DRAGS: c_ulong = 5;
/// Whoever has it may not answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// More than this is given in parts.
const PART: usize = 1 << 18;
/// More than this is not a text to paste.
const MOST: usize = 256 << 20;

/// The property is there, or it was taken away.
const THERE: c_int = 0;
const TAKEN: c_int = 1;

/// A text for the ones that only know the letters of the West.
pub fn latin(text: &str) -> Option<Vec<u8>> {
    text.chars().map(|c| u8::try_from(c as u32).ok().filter(|_| c != '\0')).collect()
}

/// What this program has for the others.
struct Mine {
    text: Option<Rc<str>>,
    /// The same in other ways, by the number of their names.
    ways: Vec<(Xid, field::Data)>,
    since: Time,
}

/// What is being given in parts.
struct Giving {
    to: Xid,
    property: Xid,
    kind: Xid,
    bytes: Rc<[u8]>,
    given: usize,
}

/// Files over a window.
struct Drag {
    from: Xid,
    window: Weak<Window>,
    /// They are files.
    good: bool,
    asked: bool,
    /// It comes in parts.
    parts: bool,
    read: Vec<u8>,
    files: Option<Vec<PathBuf>>,
    dropped: bool,
}

pub struct Data {
    /// One that is never seen, for what is not of any other.
    window: Xid,
    /// First what was copied, then what is selected, and the files that are
    /// dragged.
    mine: [RefCell<Option<Mine>>; 3],
    giving: RefCell<Vec<Giving>>,
    drag: RefCell<Option<Drag>>,
}

impl Data {
    pub fn new(link: &Link) -> Self {
        const REDIRECT: c_ulong = 1 << 9;
        const EVENTS: c_ulong = 1 << 11;
        const NOT_SEEN: u32 = 2;
        let how = WindowAttributes { redirect: 1, events: PROPERTY_MASK, ..WindowAttributes::default() };
        // SAFETY: what it reads is alive.
        let window = unsafe {
            (link.l.x.window)(link.d, link.root, -9, -9, 1, 1, 0, 0, NOT_SEEN, null_mut(), REDIRECT | EVENTS, &how)
        };
        Self { window, mine: Default::default(), giving: RefCell::default(), drag: RefCell::default() }
    }

    fn selections(link: &Link) -> [Xid; 3] {
        [link.names.clipboard, link.names.primary, link.names.dnd_selection]
    }

    pub fn forget(&self, w: &Window) {
        self.drag.borrow_mut().take_if(|g| std::ptr::eq(g.window.as_ptr(), w));
    }

    // ------------------------------------------------------- what others have
    /// The next event of that kind for the window that is never seen, while
    /// what is asked of it is answered. (Of two programs that wait for each
    /// other none would answer.)
    fn next(&self, d: &X11, kind: c_int, until: Instant) -> Option<AnyEvent> {
        let link = &d.link;
        let mut e = AnyEvent::new();
        loop {
            // SAFETY: it writes where it is told.
            let mut of = |kind| unsafe { (link.l.x.next_of)(link.d, self.window, kind, &mut e) != 0 };
            if of(SELECTION_REQUEST) {
                self.requested(d, &e.of());
                continue;
            }
            if of(kind) {
                return Some(e);
            }
            let now = Instant::now();
            if now >= until {
                return None;
            }
            link.flush();
            // SAFETY: the connection is open.
            let file = unsafe { (link.l.x.file)(link.d) };
            sys::wait(&[(file, false)], Some(until - now)).ok()?;
        }
    }

    /// The time it is for the desktop.
    pub fn now(&self, d: &X11) -> Time {
        let (link, n) = (&d.link, &d.link.names);
        // Something that changes nothing is told with the time.
        link.set(self.window, n.now, n.cardinal, Value::Words(&[]));
        let until = Instant::now() + PATIENCE;
        while let Some(e) = self.next(d, PROPERTY, until) {
            let p: PropertyEvent = e.of();
            if p.atom == n.now {
                d.time.set(p.time);
                break;
            }
        }
        d.time.get()
    }

    fn text(&self, d: &X11, selected: bool) -> Option<String> {
        let (link, n) = (&d.link, &d.link.names);
        if let Some(m) = &*self.mine[usize::from(selected)].borrow() {
            return m.text.as_ref().map(|t| t.to_string());
        }
        let selection = Self::selections(link)[usize::from(selected)];
        // SAFETY: only numbers.
        if unsafe { (link.l.x.owner)(link.d, selection) } == 0 {
            return None;
        }
        // First the ones that say how it is written.
        for kind in [n.utf8, n.plain_utf8, n.string] {
            // Who does not answer once does not answer twice.
            if let Some(b) = self.ask(d, selection, kind)? {
                let text = if kind == n.string {
                    b.iter().map(|b| char::from(*b)).collect()
                } else {
                    String::from_utf8_lossy(&b).into_owned()
                };
                return Some(text.replace("\r\n", "\n"));
            }
        }
        None
    }

    fn data(&self, d: &X11, kinds: &[&str]) -> Option<field::Data> {
        let link = &d.link;
        if let Some(m) = &*self.mine[0].borrow() {
            return kinds.iter().find_map(|k| m.ways.iter().find(|w| w.1.0 == *k)).map(|w| w.1.clone());
        }
        // SAFETY: only numbers.
        if unsafe { (link.l.x.owner)(link.d, link.names.clipboard) } == 0 {
            return None;
        }
        for kind in kinds {
            if let Some(b) = self.ask(d, link.names.clipboard, link.named(kind)?)? {
                return Some((kind.to_string(), b));
            }
        }
        None
    }

    /// Nothing at all if nobody answers.
    fn ask(&self, d: &X11, selection: Xid, kind: Xid) -> Option<Option<Vec<u8>>> {
        let (link, n) = (&d.link, &d.link.names);
        link.unset(self.window, n.here);
        // SAFETY: only numbers.
        unsafe { (link.l.x.convert)(link.d, selection, kind, n.here, self.window, d.time.get()) };
        let until = Instant::now() + PATIENCE;
        let answer = loop {
            let s: SelectionNotify = self.next(d, SELECTION_NOTIFY, until)?.of();
            // Not one that came late to the one before.
            if (s.selection, s.target) == (selection, kind) {
                break s;
            }
        };
        if answer.property == 0 {
            return Some(None);
        }
        let Some(p) = link.read(self.window, n.here, true) else { return Some(None) };
        if p.kind != n.incremental {
            return Some(Some(p.bytes));
        }
        let mut all = Vec::new();
        while all.len() < MOST {
            let p: PropertyEvent = self.next(d, PROPERTY, Instant::now() + PATIENCE)?.of();
            if (p.atom, p.state) != (n.here, THERE) {
                continue;
            }
            match link.read(self.window, n.here, true) {
                Some(p) if p.bytes.is_empty() => break,
                Some(p) => all.extend(p.bytes),
                None => {}
            }
        }
        Some(Some(all))
    }

    // ----------------------------------------------------- what this one has
    /// The files that go with the mouse. Whether they could be offered.
    pub fn offer_files(&self, d: &X11, all: &[PathBuf]) -> bool {
        self.offer(d, 2, Some(&axiokyn_base::url::file_list(all)), Vec::new());
        self.mine[2].borrow().is_some()
    }
    fn offer(&self, d: &X11, i: usize, text: Option<&str>, ways: Vec<field::Data>) {
        let (link, since) = (&d.link, d.time.get());
        let selection = Self::selections(link)[i];
        // SAFETY: only numbers.
        let owner = unsafe {
            (link.l.x.own)(link.d, selection, self.window, since);
            (link.l.x.owner)(link.d, selection)
        };
        *self.mine[i].borrow_mut() = (owner == self.window).then(|| Mine {
            text: text.map(Rc::from),
            ways: ways.into_iter().filter_map(|w| Some((link.named(&w.0)?, w))).collect(),
            since,
        });
        link.flush();
    }

    /// Another program has it from now on.
    pub fn cleared(&self, d: &X11, e: &SelectionClear) {
        if let Some(i) = Self::selections(&d.link).iter().position(|s| *s == e.selection) {
            self.mine[i].take();
        }
    }

    pub fn requested(&self, d: &X11, e: &SelectionRequest) {
        let link = &d.link;
        let i = Self::selections(link).iter().position(|s| *s == e.selection);
        // The older ones do not say where.
        let property = if e.property == 0 { e.target } else { e.property };
        let given = i.is_some_and(|i| {
            let mine = self.mine[i].borrow();
            mine.as_ref().is_some_and(|m| self.give(link, m, i == 2, e.asker, e.target, property))
        });
        let mut answer = AnyEvent::from(SelectionNotify {
            kind: SELECTION_NOTIFY,
            serial: 0,
            sent: 1,
            display: link.d,
            asker: e.asker,
            selection: e.selection,
            target: e.target,
            property: if given { property } else { 0 },
            time: e.time,
        });
        // SAFETY: it is of that kind.
        unsafe { (link.l.x.send)(link.d, e.asker, 0, 0, &mut answer) };
        link.flush();
    }

    /// Whether it can be had that way.
    fn give(&self, link: &Link, m: &Mine, files: bool, to: Xid, kind: Xid, property: Xid) -> bool {
        let n = &link.names;
        let words = |kind, v: &[c_ulong]| link.set(to, property, kind, Value::Words(v));
        let text = |kind, bytes: &[u8]| self.give_text(link, to, property, kind, bytes);
        let its = m.text.as_deref();
        match kind {
            k if k == n.targets && files => words(n.atom, &[n.targets, n.several, n.timestamp, n.files]),
            k if k == n.files => match files {
                true => text(k, its.unwrap_or_default().as_bytes()),
                false => return false,
            },
            k if k == n.targets => {
                let mut all = vec![n.targets, n.several, n.timestamp, n.save];
                all.extend(m.ways.iter().map(|w| w.0));
                if let Some(t) = its {
                    all.extend([n.utf8, n.plain_utf8, n.plain, n.text]);
                    all.extend(latin(t).map(|_| n.string));
                }
                words(n.atom, &all);
            }
            k if k == n.timestamp => words(n.integer, &[m.since]),
            k if k == n.save => words(n.null, &[]),
            k if k == n.several => {
                let Some(mut asked) = link.read(to, property, false).map(|p| p.words) else { return false };
                for pair in asked.chunks_exact_mut(2) {
                    if pair[0] == n.several || pair[1] == 0 || !self.give(link, m, files, to, pair[0], pair[1]) {
                        pair[1] = 0;
                    }
                }
                words(n.atoms_2, &asked);
            }
            _ if files => return false,
            k => {
                if let Some((_, (_, bytes))) = m.ways.iter().find(|w| w.0 == k) {
                    text(k, bytes);
                    return true;
                }
                let Some(t) = its else { return false };
                match k {
                    k if [n.utf8, n.plain_utf8, n.plain].contains(&k) => text(k, t.as_bytes()),
                    k if k == n.text => text(n.utf8, t.as_bytes()),
                    k if k == n.string => match latin(t) {
                        Some(b) => text(k, &b),
                        None => return false,
                    },
                    _ => return false,
                }
            }
        }
        true
    }

    fn give_text(&self, link: &Link, to: Xid, property: Xid, kind: Xid, bytes: &[u8]) {
        if bytes.len() <= PART {
            return link.set(to, property, kind, Value::Bytes(bytes));
        }
        // Each part goes when the one before was taken.
        // SAFETY: only numbers: what other programs hear does not change.
        unsafe { (link.l.x.listen)(link.d, to, PROPERTY_MASK) };
        link.set(to, property, link.names.incremental, Value::Words(&[bytes.len() as c_ulong]));
        let mut all = self.giving.borrow_mut();
        all.retain(|g| (g.to, g.property) != (to, property));
        // Of the ones that went away nobody says anything.
        if all.len() >= 16 {
            all.remove(0);
        }
        all.push(Giving { to, property, kind, bytes: bytes.into(), given: 0 });
    }

    /// A property changed: a part was taken, or another one of the files came.
    pub fn property(&self, d: &X11, e: &PropertyEvent) {
        let link = &d.link;
        let mut all = self.giving.borrow_mut();
        if let Some(i) = all.iter().position(|g| (g.to, g.property, e.state) == (e.window, e.atom, TAKEN)) {
            let g = &mut all[i];
            let part = &g.bytes[g.given..(g.given + PART).min(g.bytes.len())];
            link.set(g.to, g.property, g.kind, Value::Bytes(part));
            link.flush();
            g.given += part.len();
            // An empty one is the last one.
            if part.is_empty() {
                all.remove(i);
            }
        }
        drop(all);
        if (e.atom, e.state) == (link.names.dragged, THERE) {
            let mut drag = self.drag.borrow_mut();
            let Some(g) = drag.as_mut().filter(|g| g.parts) else { return };
            match link.read(e.window, e.atom, true) {
                Some(p) if p.bytes.is_empty() || g.read.len() > MOST => {
                    drop(drag);
                    self.files_came(d);
                }
                Some(p) => g.read.extend(p.bytes),
                None => {}
            }
        }
    }

    /// The program ends: what was copied goes to whoever keeps it for the
    /// others, if someone does.
    pub fn hand_over(&self, d: &X11) {
        let (link, n) = (&d.link, &d.link.names);
        // SAFETY: only numbers.
        let there = unsafe { (link.l.x.owner)(link.d, n.manager) } != 0;
        if !there || self.mine[0].borrow().is_none() {
            return;
        }
        // SAFETY: as above.
        unsafe { (link.l.x.convert)(link.d, n.manager, n.save, n.here, self.window, d.time.get()) };
        let until = Instant::now() + PATIENCE;
        let mut e = AnyEvent::new();
        loop {
            // SAFETY: it writes where it is told.
            while unsafe { (link.l.x.pending)(link.d) } > 0 {
                unsafe { (link.l.x.next)(link.d, &mut e) };
                match e.kind() {
                    SELECTION_REQUEST => self.requested(d, &e.of()),
                    PROPERTY => self.property(d, &e.of()),
                    SELECTION_NOTIFY if e.of::<SelectionNotify>().selection == n.manager => return,
                    _ => {}
                }
            }
            let now = Instant::now();
            // SAFETY: the connection is open.
            let file = unsafe { (link.l.x.file)(link.d) };
            if now >= until || sys::wait(&[(file, false)], Some(until - now)).is_err() {
                return;
            }
        }
    }

    // ------------------------------------------------------ the files dragged
    /// Whether it was one of theirs.
    pub fn dragged(&self, d: &X11, w: &Rc<Window>, e: &ClientMessage) -> bool {
        let (link, n) = (&d.link, &d.link.names);
        let from = e.data[0] as Xid;
        let mut drag = self.drag.borrow_mut();
        let its = |g: &Drag| g.from == from && std::ptr::eq(g.window.as_ptr(), &**w);
        if e.about == n.dnd_enter {
            let more = e.data[1] & 1 != 0;
            let kinds = if more {
                link.read(from, n.dnd_kinds, false).map(|p| p.words).unwrap_or_default()
            } else {
                e.data[2..].iter().map(|v| *v as Xid).collect()
            };
            let good = kinds.contains(&n.files);
            *drag = Some(Drag {
                from,
                window: Rc::downgrade(w),
                good,
                asked: false,
                parts: false,
                read: Vec::new(),
                files: None,
                dropped: false,
            });
            if good {
                d.events.push(w.id, Event::FilesOver(Vec::new()));
            }
        } else if e.about == n.dnd_at {
            let good = drag.as_mut().filter(|g| its(g)).is_some_and(|g| {
                if g.good && !std::mem::replace(&mut g.asked, true) {
                    // Now, so that it can be said what will be done with them.
                    Self::ask_files(link, w, e.data[3] as Time);
                }
                g.good
            });
            // Where it is, of the whole screen, in one number.
            let at = [e.data[2] >> 16, e.data[2]].map(|v| f64::from(v as i16));
            if let Some(from) = w.position().filter(|_| good) {
                d.events.push(w.id, Event::FilesAt([0, 1].map(|i| at[i] - f64::from(from[i]))));
            }
            const ALWAYS_TELL: c_long = 2;
            let action = if good { n.dnd_copy as c_long } else { 0 };
            link.tell(from, from, n.dnd_status, [w.x as c_long, c_long::from(good) | ALWAYS_TELL, 0, 0, action]);
        } else if e.about == n.dnd_leave {
            if drag.take_if(|g| its(g) && !g.dropped).is_some_and(|g| g.good) {
                d.events.push(w.id, Event::FilesLeft);
            }
        } else if e.about == n.dnd_drop {
            let Some(g) = drag.as_mut().filter(|g| its(g) && g.good) else {
                Self::done(link, w, from, false);
                return true;
            };
            g.dropped = true;
            if !std::mem::replace(&mut g.asked, true) {
                Self::ask_files(link, w, e.data[2] as Time);
            }
            drop(drag);
            self.end_drag(d);
        } else {
            return false;
        }
        true
    }

    fn ask_files(link: &Link, w: &Window, time: Time) {
        let n = &link.names;
        // SAFETY: only numbers.
        unsafe { (link.l.x.convert)(link.d, n.dnd_selection, n.files, n.dragged, w.x, time) };
    }
    fn done(link: &Link, w: &Window, from: Xid, good: bool) {
        let action = if good { link.names.dnd_copy as c_long } else { 0 };
        link.tell(from, from, link.names.dnd_done, [w.x as c_long, c_long::from(good), action, 0, 0]);
    }

    /// The answer to what was asked for a window.
    pub fn notified(&self, d: &X11, e: &SelectionNotify) {
        let (link, n) = (&d.link, &d.link.names);
        if e.selection != n.dnd_selection {
            return;
        }
        let p = if e.property == 0 { None } else { link.read(e.asker, e.property, true) };
        let mut drag = self.drag.borrow_mut();
        let Some(g) = drag.as_mut().filter(|g| g.window.upgrade().is_some_and(|w| w.x == e.asker)) else { return };
        match p {
            Some(p) if p.kind == n.incremental => return g.parts = true,
            Some(p) => g.read = p.bytes,
            None => {}
        }
        drop(drag);
        self.files_came(d);
    }

    fn files_came(&self, d: &X11) {
        let mut drag = self.drag.borrow_mut();
        let Some(g) = &mut *drag else { return };
        g.parts = false;
        let files = axiokyn_base::url::local_files(&String::from_utf8_lossy(&std::mem::take(&mut g.read)));
        if let Some(w) = g.window.upgrade().filter(|_| !g.dropped) {
            d.events.push(w.id, Event::FilesOver(files.clone()));
        }
        g.files = Some(files);
        drop(drag);
        self.end_drag(d);
    }

    /// It was dropped, and it is known what it is.
    fn end_drag(&self, d: &X11) {
        let g = self.drag.borrow_mut().take_if(|g| g.dropped && g.files.is_some());
        let Some(g) = g else { return };
        let (Some(w), Some(files)) = (g.window.upgrade(), g.files) else { return };
        Self::done(&d.link, &w, g.from, !files.is_empty());
        d.events.push(w.id, Event::FilesDropped(files));
    }
}

/// The clipboard of the desktop.
pub struct Pocket(pub Weak<X11>);

impl Clipboard for Pocket {
    fn text(&self, primary: bool) -> Option<String> {
        let d = self.0.upgrade()?;
        d.data.text(&d, primary)
    }
    fn set_text(&self, primary: bool, text: &str) {
        if let Some(d) = self.0.upgrade() {
            d.data.offer(&d, usize::from(primary), Some(text), Vec::new());
        }
    }
    fn data(&self, kinds: &[&str]) -> Option<field::Data> {
        let d = self.0.upgrade()?;
        d.data.data(&d, kinds)
    }
    fn set_data(&self, text: Option<&str>, ways: Vec<field::Data>) {
        if let Some(d) = self.0.upgrade() {
            d.data.offer(&d, 0, text, ways);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_some_texts_are_latin() {
        assert_eq!(latin("ñu"), Some(vec![0xf1, 0x75]));
        assert_eq!(latin("€"), None);
        assert_eq!(latin("a\0"), None);
    }
}
