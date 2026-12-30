//! Screen readers on Windows (UI Automation): the elements of a window as the
//! objects they ask for, all in the thread of the windows.

mod span;

use super::{Place, Task, access};
use crate::native::{self, Id, Long, Word};
use crate::reader::{Ask, Node, Nodes, Role, WINDOW};
use axiokyn_base::table;
use axiokyn_base::win::com::{Answer, BAD_ARGUMENT, Com, FINE, Faces, Guid, NO_FACE, Object};
use axiokyn_base::win::value::{self, Any, or_null, put};
use axiokyn_base::win::{P, text_at};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::rc::{Rc, Weak};

/// What a reader wants of a window.
pub enum Wish {
    /// To know everything in it.
    Look,
    Do(u64, Ask),
}

#[link(name = "uiautomationcore", kind = "raw-dylib")]
unsafe extern "system" {
    fn UiaReturnRawElementProvider(w: P, word: Word, long: Long, it: P) -> Long;
    fn UiaHostProviderFromHwnd(w: P, out: *mut P) -> Answer;
    fn UiaClientsAreListening() -> i32;
    fn UiaRaiseAutomationEvent(it: P, what: i32) -> Answer;
    fn UiaRaiseAutomationPropertyChangedEvent(it: P, what: i32, was: Any, is: Any) -> Answer;
    fn UiaRaiseStructureChangedEvent(it: P, how: i32, id: *mut i32, long: i32) -> Answer;
}
/// It is not there any more.
const GONE: Answer = 0x8004_0201_u32 as i32;
const DISABLED: Answer = 0x8004_0200_u32 as i32;
const CANNOT: Answer = 0x8013_1509_u32 as i32;

mod event {
    pub const FOCUS: i32 = 20005;
    pub const SELECTED: i32 = 20012;
    pub const TEXT_SELECTED: i32 = 20014;
    pub const TEXT_CHANGED: i32 = 20015;
    pub const NEWS: i32 = 20024;
}
mod property {
    pub const KIND: i32 = 30003;
    pub const NAME: i32 = 30005;
    pub const FOCUSED: i32 = 30008;
    pub const FOCUSABLE: i32 = 30009;
    pub const ENABLED: i32 = 30010;
    pub const CONTROL: i32 = 30016;
    pub const CONTENT: i32 = 30017;
    pub const OUTSIDE: i32 = 30022;
    pub const FRAMEWORK: i32 = 30024;
    pub const VALUE: i32 = 30045;
    pub const NUMBER: i32 = 30047;
    pub const OPEN: i32 = 30070;
    pub const SELECTED: i32 = 30079;
    pub const CHECKED: i32 = 30086;
    pub const LIVE: i32 = 30135;
    pub const ABOUT: i32 = 30159;
    pub const HEADING: i32 = 30173;
    pub const DIALOG: i32 = 30174;
}

/// A window as it was told the last time.
struct Seen {
    window: P,
    id: Id,
    nodes: RefCell<Nodes>,
    focus: Cell<u64>,
}

impl Seen {
    fn read<R>(&self, node: u64, f: impl FnOnce(&Node) -> R) -> Result<R, Answer> {
        self.nodes.borrow().get(&node).map(f).ok_or(GONE)
    }
    fn wish(&self, node: u64, ask: Ask) -> Answer {
        match self.read(node, |n| n.disabled) {
            Ok(true) => DISABLED,
            Ok(false) => {
                let _ = super::send(Task::Access(self.id, Wish::Do(node, ask)));
                FINE
            }
            Err(e) => e,
        }
    }
    fn is_active(&self) -> bool {
        native::is_active(self.window)
    }
    fn corner(&self) -> [i32; 2] {
        native::corner(self.window).unwrap_or_default()
    }
    /// The innermost one that is there; the last ones are above.
    fn under(&self, node: u64, at: [i32; 2]) -> Option<u64> {
        let all = self.nodes.borrow();
        let n = all.get(&node)?;
        n.children.iter().rev().find_map(|c| self.under(*c, at)).or_else(|| {
            let [x, y, w, h] = n.place;
            ((x..x + w).contains(&at[0]) && (y..y + h).contains(&at[1])).then_some(node)
        })
    }
}

/// What can be done with one of them.
fn has_toggle(n: &Node) -> bool {
    n.checked.is_some() && n.role != Role::Radio
}
fn is_chosen(n: &Node) -> Option<bool> {
    n.selected.or(n.checked.filter(|_| n.role == Role::Radio))
}
fn has_choice(n: &Node) -> bool {
    matches!(n.role, Role::Tabs | Role::List | Role::Table | Role::Menu)
}

/// One of them, as it is asked for: another object each time.
struct Element {
    seen: Weak<Seen>,
    node: u64,
}

const SIMPLE: usize = 0;
const FRAGMENT: usize = 1;
const ROOT: usize = 2;
const INVOKE: usize = 3;
const TOGGLE: usize = 4;
const VALUE: usize = 5;
const RANGE: usize = 6;
const SELECTION: usize = 7;
const ITEM: usize = 8;
const EXPAND: usize = 9;
const TEXT: usize = 10;
const FACES: usize = 11;

impl Faces<FACES> for Element {
    #[rustfmt::skip]
    const FACES: [(&'static [Guid], *const c_void); FACES] = [
        (&[Guid::new(0xd6dd68d1_86fd_4332_8666_9abedea2d24c)], table!(Element, 11, 0; options, pattern, property, host)),
        (&[Guid::new(0xf7063da8_8359_439c_9297_bbc5299a7d87)],
            table!(Element, 11, 1; navigate, runtime_id, place, no_roots, set_focus, root)),
        (&[Guid::new(0x620ce2a5_ab8f_40a9_86cb_de3c75599b58)], table!(Element, 11, 2; at_point, focus)),
        (&[Guid::new(0x54fcb24b_e18e_47a2_b4d3_eccbe77599a2)], table!(Element, 11, 3; press::<INVOKE>)),
        (&[Guid::new(0x56d00bd0_c4f4_433c_a836_1a52a57e0892)], table!(Element, 11, 4; press::<TOGGLE>, toggled)),
        (&[Guid::new(0xc7935180_6fb3_4201_b174_7df73adbf64a)], table!(Element, 11, 5; write, written, only_read)),
        (&[Guid::new(0x36dc7aef_33e6_4691_afe1_2be7274b3d33)],
            table!(Element, 11, 6; move_to, now, fixed, most, least, large_step, step)),
        (&[Guid::new(0xfb8b03af_3bdf_48d4_bd36_1a65793be168)], table!(Element, 11, 7; chosen, no::<SELECTION>, no::<SELECTION>)),
        (&[Guid::new(0x2acad808_b2d4_452d_a407_91ff1ad167b2)], table!(Element, 11, 8; choose, choose, cannot, is_chosen_, holder)),
        (&[Guid::new(0xd847d3a5_cab0_4a98_8c32_ecb45c59ad24)], table!(Element, 11, 9; open::<true>, open::<false>, opened)),
        (&[Guid::new(0x3589c92c_63f3_4367_99bb_ada653b77cf2)],
            table!(Element, 11, 10; selection, all_text, of_child, of_point, one_text, how_selected)),
    ];

    fn has(&self, face: usize) -> bool {
        let has = |n: &Node| match face {
            ROOT => self.node == WINDOW,
            INVOKE => n.pressable && !has_toggle(n) && is_chosen(n).is_none() && n.open.is_none(),
            TOGGLE => has_toggle(n),
            VALUE => n.writing.is_some() || !n.value.is_empty(),
            RANGE => n.range.is_some(),
            SELECTION => has_choice(n),
            ITEM => is_chosen(n).is_some(),
            EXPAND => n.open.is_some(),
            TEXT => n.writing.is_some(),
            _ => true,
        };
        face <= FRAGMENT || self.read(has).unwrap_or(false)
    }
}

fn element(seen: &Weak<Seen>, node: u64) -> Com {
    Object::new(Element { seen: seen.clone(), node })
}

impl Element {
    fn read<R>(&self, f: impl FnOnce(&Node) -> R) -> Result<R, Answer> {
        self.seen.upgrade().ok_or(GONE)?.read(self.node, f)
    }
    fn wish(&self, ask: Ask) -> Answer {
        self.seen.upgrade().map_or(GONE, |s| s.wish(self.node, ask))
    }
    fn other(&self, node: u64) -> Com {
        element(&self.seen, node)
    }
    /// Those of a list that are chosen.
    fn chosen(&self) -> Result<Vec<Com>, Answer> {
        let children = self.read(|n| n.children.clone())?;
        let seen = self.seen.upgrade().ok_or(GONE)?;
        let is = |c: &u64| seen.read(*c, |n| is_chosen(n) == Some(true)).unwrap_or(false);
        Ok(children.into_iter().filter(is).map(|c| self.other(c)).collect())
    }

    fn property(&self, what: i32) -> Result<Any, Answer> {
        let seen = self.seen.upgrade().ok_or(GONE)?;
        self.read(|n| {
            let text = |s: &str| if s.is_empty() { Any::NOTHING } else { s.into() };
            match what {
                property::KIND => kind(n).into(),
                property::NAME => text(&n.name),
                property::ABOUT => text(&n.about),
                property::FOCUSED => (seen.focus.get() == self.node && seen.is_active()).into(),
                property::FOCUSABLE => n.focusable.into(),
                property::ENABLED => (!n.disabled).into(),
                property::CONTROL | property::CONTENT => (n.role != Role::None).into(),
                property::OUTSIDE => n.outside.into(),
                property::FRAMEWORK => "axiokyn-gui".into(),
                property::DIALOG => (n.role == Role::Dialog).into(),
                // The design does not say of which level.
                property::HEADING if n.role == Role::Heading => 80051.into(),
                property::LIVE if n.role == Role::Alert => 2.into(),
                _ => Any::NOTHING,
            }
        })
    }
}

fn kind(n: &Node) -> i32 {
    use Role as R;
    match n.role {
        R::Button | R::Switch => 50000,
        R::Checkbox => 50002,
        R::Choice => 50003,
        R::Field if n.writing.as_ref().is_some_and(|w| w.lines) => 50030,
        R::Field => 50004,
        R::Link => 50005,
        R::Image => 50006,
        R::Row => 50007,
        R::List => 50008,
        R::Menu => 50009,
        R::MenuItem => 50011,
        R::Progress => 50012,
        R::Radio => 50013,
        R::Slider => 50015,
        R::Tabs => 50018,
        R::Tab => 50019,
        R::Text | R::Heading | R::Alert => 50020,
        R::Tip => 50022,
        R::None => 50025,
        R::Group => 50026,
        R::Window => 50032,
        R::Dialog => 50033,
        R::Table => 50036,
    }
}

// ---------------------------------------------------------- what they answer
// SAFETY of all of them: the system calls them with one of ours, by the face
// they are of, and with a place where the answer goes.

unsafe fn me<'a, const I: usize>(this: P) -> &'a Element {
    unsafe { &Object::<Element, FACES>::of::<I>(this).it }
}
/// The answer goes there, or why there is none.
unsafe fn answer<T>(out: *mut T, what: Result<T, Answer>) -> Answer {
    what.map_or_else(|e| e, |v| unsafe { put(out, v) })
}
unsafe fn read<T, const I: usize>(this: P, out: *mut T, f: impl FnOnce(&Node) -> T) -> Answer {
    unsafe { answer(out, me::<I>(this).read(f)) }
}

unsafe extern "system" fn options(_: P, out: *mut i32) -> Answer {
    const OF_A_PROGRAM: i32 = 1;
    const IN_THIS_THREAD: i32 = 0x20;
    unsafe { put(out, OF_A_PROGRAM | IN_THIS_THREAD) }
}
unsafe extern "system" fn pattern(this: P, what: i32, out: *mut P) -> Answer {
    let face = match what {
        10000 => INVOKE,
        10001 => SELECTION,
        10002 => VALUE,
        10003 => RANGE,
        10005 => EXPAND,
        10010 => ITEM,
        10014 => TEXT,
        10015 => TOGGLE,
        _ => return unsafe { put(out, null_mut()) },
    };
    unsafe {
        let r = Object::<Element, FACES>::ask::<SIMPLE>(this, &Element::FACES[face].0[0], out);
        // It is not an error that it has none.
        if r == NO_FACE { FINE } else { r }
    }
}
unsafe extern "system" fn property(this: P, what: i32, out: *mut Any) -> Answer {
    unsafe { answer(out, me::<SIMPLE>(this).property(what)) }
}
unsafe extern "system" fn host(this: P, out: *mut P) -> Answer {
    unsafe {
        let me = me::<SIMPLE>(this);
        match me.seen.upgrade() {
            Some(s) if me.node == WINDOW => UiaHostProviderFromHwnd(s.window, out),
            Some(_) => put(out, null_mut()),
            None => GONE,
        }
    }
}

unsafe extern "system" fn navigate(this: P, to: i32, out: *mut P) -> Answer {
    let me = unsafe { me::<FRAGMENT>(this) };
    let parent = || me.read(|n| n.parent).ok().filter(|_| me.node != WINDOW);
    let beside = |next: bool| {
        let beside = |p: &Node| {
            let at = p.children.iter().position(|c| *c == me.node)?;
            p.children.get(if next { at + 1 } else { at.checked_sub(1)? }).copied()
        };
        me.seen.upgrade()?.read(parent()?, beside).ok()?
    };
    let child = |last: bool| {
        me.read(|n| if last { n.children.last().copied() } else { n.children.first().copied() }).ok().flatten()
    };
    let to = match to {
        0 => parent(),
        1 => beside(true),
        2 => beside(false),
        3 => child(false),
        _ => child(true),
    };
    unsafe { put(out, or_null(to.map(|n| me.other(n)))) }
}
unsafe extern "system" fn runtime_id(this: P, out: *mut P) -> Answer {
    /// After it, what is its own in the window.
    const IN_THE_WINDOW: i32 = 3;
    unsafe {
        let n = me::<FRAGMENT>(this).node;
        // The one of the window is the system's.
        let id = || value::numbers(&[IN_THE_WINDOW, (n >> 32) as i32, n as i32]);
        put(out, if n == WINDOW { null_mut() } else { id() })
    }
}
unsafe extern "system" fn place(this: P, out: *mut [f64; 4]) -> Answer {
    unsafe {
        let me = me::<FRAGMENT>(this);
        let from = me.seen.upgrade().map_or([0; 2], |s| s.corner());
        read::<_, FRAGMENT>(this, out, |n| {
            let [x, y, w, h] = n.place;
            [x + from[0], y + from[1], w, h].map(f64::from)
        })
    }
}
unsafe extern "system" fn no_roots(_: P, out: *mut P) -> Answer {
    unsafe { put(out, null_mut()) }
}
unsafe extern "system" fn set_focus(this: P) -> Answer {
    unsafe { me::<FRAGMENT>(this).wish(Ask::Focus) }
}
unsafe extern "system" fn root(this: P, out: *mut P) -> Answer {
    unsafe { put(out, me::<FRAGMENT>(this).other(WINDOW).give()) }
}
unsafe extern "system" fn at_point(this: P, x: f64, y: f64, out: *mut P) -> Answer {
    unsafe {
        let me = me::<ROOT>(this);
        let Some(s) = me.seen.upgrade() else { return GONE };
        let from = s.corner();
        let found = s.under(WINDOW, [x as i32 - from[0], y as i32 - from[1]]);
        put(out, or_null(found.map(|n| me.other(n))))
    }
}
unsafe extern "system" fn focus(this: P, out: *mut P) -> Answer {
    unsafe {
        let me = me::<ROOT>(this);
        let Some(s) = me.seen.upgrade() else { return GONE };
        put(out, or_null(Some(s.focus.get()).filter(|f| *f != WINDOW).map(|n| me.other(n))))
    }
}

unsafe extern "system" fn press<const I: usize>(this: P) -> Answer {
    unsafe { me::<I>(this).wish(Ask::Press) }
}
unsafe extern "system" fn toggled(this: P, out: *mut i32) -> Answer {
    unsafe { read::<_, TOGGLE>(this, out, |n| i32::from(n.checked == Some(true))) }
}

unsafe extern "system" fn write(this: P, text: *const u16) -> Answer {
    unsafe {
        let me = me::<VALUE>(this);
        if me.read(|n| n.writing.as_ref().is_none_or(|w| w.read_only)) == Ok(true) {
            return CANNOT;
        }
        me.wish(Ask::Write(text_at(text).to_string_lossy().into_owned()))
    }
}
unsafe extern "system" fn written(this: P, out: *mut P) -> Answer {
    unsafe { read::<_, VALUE>(this, out, |n| value::text(value_of(n))) }
}
unsafe extern "system" fn only_read(this: P, out: *mut i32) -> Answer {
    unsafe { read::<_, VALUE>(this, out, |n| i32::from(n.writing.as_ref().is_none_or(|w| w.read_only))) }
}
fn value_of(n: &Node) -> &str {
    n.writing.as_ref().map_or(&n.value, |w| &w.text)
}

unsafe extern "system" fn move_to(this: P, to: f64) -> Answer {
    unsafe {
        let me = me::<RANGE>(this);
        match me.read(|n| n.range.filter(|_| n.movable)) {
            Ok(Some(r)) if to.is_finite() => me.wish(Ask::Move(to.clamp(r.least, r.most.max(r.least)))),
            Ok(Some(_)) => BAD_ARGUMENT,
            Ok(None) => CANNOT,
            Err(e) => e,
        }
    }
}
unsafe fn number(this: P, out: *mut f64, f: fn(&crate::reader::Range) -> f64) -> Answer {
    unsafe { read::<_, RANGE>(this, out, |n| n.range.as_ref().map_or(0.0, f)) }
}
unsafe extern "system" fn now(this: P, out: *mut f64) -> Answer {
    unsafe { number(this, out, |r| r.now) }
}
unsafe extern "system" fn fixed(this: P, out: *mut i32) -> Answer {
    unsafe { read::<_, RANGE>(this, out, |n| i32::from(!n.movable)) }
}
unsafe extern "system" fn most(this: P, out: *mut f64) -> Answer {
    unsafe { number(this, out, |r| r.most) }
}
unsafe extern "system" fn least(this: P, out: *mut f64) -> Answer {
    unsafe { number(this, out, |r| r.least) }
}
/// A twentieth of all of it, if nobody says.
fn small(r: &crate::reader::Range) -> f64 {
    if r.step > 0.0 { r.step } else { (r.most - r.least) / 20.0 }
}
unsafe extern "system" fn large_step(this: P, out: *mut f64) -> Answer {
    unsafe { number(this, out, |r| (small(r) * 10.0).min((r.most - r.least).max(0.0))) }
}
unsafe extern "system" fn step(this: P, out: *mut f64) -> Answer {
    unsafe { number(this, out, small) }
}

unsafe extern "system" fn chosen(this: P, out: *mut P) -> Answer {
    unsafe { answer(out, me::<SELECTION>(this).chosen().map(|all| value::objects(&all))) }
}
unsafe extern "system" fn no<const I: usize>(this: P, out: *mut i32) -> Answer {
    unsafe { read::<_, I>(this, out, |_| 0) }
}
unsafe extern "system" fn choose(this: P) -> Answer {
    unsafe {
        let me = me::<ITEM>(this);
        if me.read(is_chosen) == Ok(Some(true)) { FINE } else { me.wish(Ask::Press) }
    }
}
unsafe extern "system" fn cannot(_: P) -> Answer {
    CANNOT
}
unsafe extern "system" fn is_chosen_(this: P, out: *mut i32) -> Answer {
    unsafe { read::<_, ITEM>(this, out, |n| i32::from(is_chosen(n) == Some(true))) }
}
unsafe extern "system" fn holder(this: P, out: *mut P) -> Answer {
    unsafe {
        let me = me::<ITEM>(this);
        let parent = me.read(|n| n.parent).unwrap_or_default();
        let good = me.seen.upgrade().is_some_and(|s| s.read(parent, has_choice) == Ok(true));
        put(out, or_null(good.then(|| me.other(parent))))
    }
}

unsafe extern "system" fn open<const ON: bool>(this: P) -> Answer {
    unsafe {
        let me = me::<EXPAND>(this);
        if me.read(|n| n.open) == Ok(Some(ON)) { FINE } else { me.wish(Ask::Press) }
    }
}
unsafe extern "system" fn opened(this: P, out: *mut i32) -> Answer {
    unsafe { read::<_, EXPAND>(this, out, |n| i32::from(n.open == Some(true))) }
}

impl Element {
    fn span(&self, of: impl FnOnce(&crate::reader::Writing) -> [usize; 2]) -> Result<Com, Answer> {
        let ends = self.read(|n| n.writing.as_ref().map(of))?.ok_or(CANNOT)?;
        Ok(span::new(&self.seen, self.node, ends))
    }
}
unsafe extern "system" fn selection(this: P, out: *mut P) -> Answer {
    let ends = |w: &crate::reader::Writing| {
        let [a, b] = w.selected;
        [a.min(b), a.max(b)]
    };
    unsafe { answer(out, me::<TEXT>(this).span(ends).map(|s| value::objects(&[s]))) }
}
unsafe extern "system" fn all_text(this: P, out: *mut P) -> Answer {
    unsafe { answer(out, me::<TEXT>(this).span(|w| [0, w.text.len()]).map(|s| value::objects(&[s]))) }
}
/// A place on the screen.
#[repr(C)]
struct Point(f64, f64);
unsafe extern "system" fn of_child(_: P, _: P, _: *mut P) -> Answer {
    BAD_ARGUMENT
}
unsafe extern "system" fn of_point(this: P, _: Point, out: *mut P) -> Answer {
    unsafe { answer(out, me::<TEXT>(this).span(|_| [0; 2]).map(Com::give)) }
}
unsafe extern "system" fn one_text(this: P, out: *mut P) -> Answer {
    unsafe { answer(out, me::<TEXT>(this).span(|w| [0, w.text.len()]).map(Com::give)) }
}
unsafe extern "system" fn how_selected(_: P, out: *mut i32) -> Answer {
    const ONE: i32 = 1;
    unsafe { put(out, ONE) }
}

// -------------------------------------------------------- what they are told
pub struct Adapter {
    seen: Rc<Seen>,
    on: Rc<Cell<bool>>,
}

impl Adapter {
    pub fn new(n: &native::Window) -> Self {
        let nodes = Nodes::from([(WINDOW, Node { role: Role::Window, ..Node::default() })]);
        let (window, id) = (n.handle(), n.id());
        let seen = Rc::new(Seen { window, id, nodes: RefCell::new(nodes), focus: Cell::new(WINDOW) });
        let on = Rc::new(Cell::new(false));
        let (me, listens) = (Rc::downgrade(&seen), on.clone());
        n.on_object(move |word, long| {
            const THE_WINDOW: i32 = -25;
            if long as i32 != THE_WINDOW {
                return None;
            }
            if !listens.replace(true) {
                // From now on what there is in it is told: now, if it can be.
                let _ = super::send(Task::Access(id, Wish::Look));
                native::turn();
            }
            let it = element(&me, WINDOW);
            // SAFETY: the window is alive, and it is one of its own.
            Some(unsafe { UiaReturnRawElementProvider(window, word, long, it.raw()) })
        });
        Self { seen, on }
    }
    pub fn is_on(&self) -> bool {
        self.on.get()
    }

    pub fn focused(&self) {
        self.raise(self.seen.focus.get(), event::FOCUS);
    }
    fn raise(&self, node: u64, what: i32) {
        // SAFETY: it is alive until it answers.
        unsafe {
            if UiaClientsAreListening() != 0 {
                UiaRaiseAutomationEvent(element(&Rc::downgrade(&self.seen), node).raw(), what);
            }
        }
    }

    pub fn tell(&mut self, nodes: Nodes, focus: u64) {
        let old = self.seen.nodes.replace(nodes);
        let was = self.seen.focus.replace(focus);
        // SAFETY: only asks.
        if unsafe { UiaClientsAreListening() } == 0 {
            return;
        }
        // (Who hears it asks at once: nothing is held meanwhile.)
        let mut events = Vec::new();
        for (id, n) in &*self.seen.nodes.borrow() {
            match old.get(id) {
                Some(was) => changed(was, n, |e| events.push((*id, e))),
                None if n.role == Role::Alert => events.push((*id, News::Event(event::NEWS))),
                None => {}
            }
        }
        // Last: who hears it asks about the one that has it.
        if was != focus && self.seen.is_active() {
            events.push((focus, News::Event(event::FOCUS)));
        }
        let me = Rc::downgrade(&self.seen);
        for (id, e) in events {
            let it = element(&me, id);
            // SAFETY: the object and what goes with it are alive until it
            // answers.
            unsafe {
                match e {
                    News::Event(e) => UiaRaiseAutomationEvent(it.raw(), e),
                    News::Children => {
                        const ALL_OF_THEM: i32 = 2;
                        UiaRaiseStructureChangedEvent(it.raw(), ALL_OF_THEM, null_mut(), 0)
                    }
                    News::Property(what, [was, is]) => {
                        let (was, is) = (was.mine(), is.mine());
                        UiaRaiseAutomationPropertyChangedEvent(it.raw(), what, was.0.copy(), is.0.copy())
                    }
                };
            }
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        if self.on.get() {
            // SAFETY: the window is alive; what the system kept of it goes.
            unsafe { UiaReturnRawElementProvider(self.seen.window, 0, 0, null_mut()) };
        }
    }
}

enum News {
    Event(i32),
    Children,
    Property(i32, [Any; 2]),
}

/// What is told of one that was there.
fn changed(was: &Node, n: &Node, mut tell: impl FnMut(News)) {
    let mut property = |what, is: bool, values: [Any; 2]| {
        if is {
            tell(News::Property(what, values));
        } else {
            values.into_iter().for_each(|v| drop(v.mine()));
        }
    };
    let open = |n: &Node| i32::from(n.open == Some(true));
    let on = |n: &Node| i32::from(n.checked == Some(true));
    let now = |n: &Node| n.range.map_or(0.0, |r| r.now);
    property(property::NAME, was.name != n.name, [&*was.name, &*n.name].map(Any::from));
    property(property::ENABLED, was.disabled != n.disabled, [!was.disabled, !n.disabled].map(Any::from));
    property(property::VALUE, value_of(was) != value_of(n), [value_of(was), value_of(n)].map(Any::from));
    property(property::NUMBER, was.range.is_some() && now(was) != now(n), [now(was), now(n)].map(Any::from));
    property(property::OPEN, n.open.is_some() && was.open != n.open, [open(was), open(n)].map(Any::from));
    property(property::CHECKED, has_toggle(n) && was.checked != n.checked, [on(was), on(n)].map(Any::from));
    let (before, chosen) = (is_chosen(was), is_chosen(n));
    let both = [before, chosen].map(|c| Any::from(c == Some(true)));
    property(property::SELECTED, chosen.is_some() && before != chosen, both);
    if chosen == Some(true) && before != chosen {
        tell(News::Event(event::SELECTED));
    }
    if let (Some(a), Some(b)) = (&was.writing, &n.writing) {
        if a.text != b.text {
            tell(News::Event(event::TEXT_CHANGED));
        }
        if a.selected != b.selected {
            tell(News::Event(event::TEXT_SELECTED));
        }
    }
    if was.children != n.children {
        tell(News::Children);
    }
}

/// Does what a reader wants of a window.
pub fn wish(p: &Place, wish: Wish) {
    match wish {
        Wish::Look => p.access.borrow_mut().iter_mut().for_each(access::Access::tell_all),
        Wish::Do(node, ask) => access::act(p, node, ask),
    }
}
