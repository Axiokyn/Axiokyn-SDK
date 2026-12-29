// SPDX-License-Identifier: GPL-3.0-or-later
//! The menus and the questions in the window: laid out here, drawn by
//! ui/overlay.ui.

use std::rc::Rc;

use axiokyn_kit::metrics;
use gui::platform::Key;
use gui::{Image, SharedText};

use super::frame::{Frame, KitWindow, View, size};
use super::{Kit, gui, rows, tr};
use crate::MenuEntry;

type Action = Rc<dyn Fn(&Kit)>;
/// Makes a menu each time it is asked for, told what it is about.
pub(super) type Maker = Rc<dyn Fn(&Kit, &str) -> Menu>;
/// What a question does with its answer.
pub(super) type Answer = Rc<dyn Fn(&Kit, String)>;

/// A row of a menu.
#[derive(Clone, Default)]
pub struct Item {
    text: String,
    hint: String,
    icon: Option<Image>,
    line: bool,
    checked: Option<bool>,
    disabled: bool,
    danger: bool,
    menu: Option<Menu>,
    action: Option<Action>,
}

impl Item {
    pub fn new(text: impl Into<String>, action: impl Fn(&Kit) + 'static) -> Item {
        Item { text: text.into(), action: Some(Rc::new(action)), ..Item::default() }
    }

    /// One that is on or off.
    pub fn check(text: impl Into<String>, on: bool, action: impl Fn(&Kit) + 'static) -> Item {
        Item { checked: Some(on), ..Item::new(text, action) }
    }

    /// One that opens another menu at its side.
    pub fn menu(text: impl Into<String>, menu: Menu) -> Item {
        Item { text: text.into(), menu: Some(menu), ..Item::default() }
    }

    /// One of `Icons`: `kit.window().global::<Icons>().get_trash()`.
    pub fn icon(mut self, icon: Image) -> Item {
        self.icon = Some(icon);
        self
    }

    /// Its shortcut, at the right ("Ctrl+N"). Only written: the window's
    /// `typed` is what answers to it.
    pub fn hint(mut self, hint: impl Into<String>) -> Item {
        self.hint = hint.into();
        self
    }

    /// It destroys something: in red.
    pub fn danger(mut self) -> Item {
        self.danger = true;
        self
    }

    pub fn enabled(mut self, on: bool) -> Item {
        self.disabled = !on;
        self
    }

    fn live(&self) -> bool {
        !self.line && !self.disabled
    }
}

/// The rows of a menu: `Menu::new().add(Item::new(…)).line().add(…)`.
#[derive(Clone, Default)]
pub struct Menu(Vec<Item>);

impl Menu {
    pub fn new() -> Menu {
        Menu::default()
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, item: Item) -> Menu {
        self.0.push(item);
        self
    }

    /// A line between two groups.
    pub fn line(self) -> Menu {
        self.add(Item { line: true, ..Item::default() })
    }

    pub fn push(&mut self, item: Item) {
        self.0.push(item);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Where a menu opens, in logical window coordinates. It moves to where it
/// fits when it does not there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Its corner at the pointer.
    Pointer(f32, f32),
    /// Under what is at (x, y) with that width and height, or over it.
    Under(f32, f32, f32, f32),
}

/// What is asked for in the window.
#[derive(Clone, Debug, Default)]
pub struct Question {
    pub title: String,
    pub text: String,
    /// The button that says yes ("Delete"); "" is "Accept".
    pub accept: String,
    /// It destroys something: that button is red.
    pub danger: bool,
    /// Of a name: what it is to begin with, what the empty field says, and a
    /// line under it.
    pub value: String,
    pub placeholder: String,
    pub note: String,
}

/// The menu open in a window.
#[derive(Default)]
pub(super) struct Open {
    menu: Menu,
    x: f32,
    y: f32,
    width: f32,
    window: (f32, f32),
    row: f32,
}

// The menus' measurements, those of overlay.ui.
const PADDING: f32 = 5.0;
const SIDE: f32 = 10.0;
const COLUMN: f32 = 24.0;
const ARROW: f32 = 20.0;
const HINT: f32 = 24.0;
const LINE: f32 = 9.0;
const LEAST: f32 = 180.0;

/// A menu's width and height with rows `row` high.
fn measure(items: &[Item], row: f32) -> (f32, f32) {
    let column = items.iter().any(|i| i.icon.is_some() || i.checked.is_some());
    let mut width = LEAST;
    for i in items.iter().filter(|i| !i.line) {
        let weight = if i.checked == Some(true) { 600 } else { 400 };
        let mut w = 2.0 * SIDE + metrics::hinted_width(&i.text, 13.0, weight, 0.0).ceil() + 1.0;
        if column {
            w += COLUMN;
        }
        if i.menu.is_some() {
            w += ARROW;
        }
        if !i.hint.is_empty() {
            w += HINT + metrics::hinted_width(&i.hint, 11.0, 400, 0.0).ceil();
        }
        width = width.max(w + 2.0 * PADDING);
    }
    (width, 2.0 * PADDING + top_of(items, items.len(), row))
}

/// How far down the row `index` starts, from the first one.
fn top_of(items: &[Item], index: usize, row: f32) -> f32 {
    items[..index].iter().map(|i| if i.line { LINE } else { row }).sum()
}

/// Where a menu of that size goes in a window of that other.
fn place(at: Place, (w, h): (f32, f32), (win_w, win_h): (f32, f32)) -> (f32, f32) {
    let (x, y) = match at {
        Place::Pointer(x, y) => {
            (if x + w > win_w && x >= w { x - w } else { x }, if y + h > win_h && y >= h { y - h } else { y })
        }
        Place::Under(x, y, bw, bh) => {
            let below = y + bh + 4.0;
            let above = y - 4.0 - h;
            (if x + w > win_w { x + bw - w } else { x }, if below + h > win_h && above >= 0.0 { above } else { below })
        }
    };
    (x.min(win_w - w).max(0.0).round(), y.min(win_h - h).max(0.0).round())
}

/// The next row that can be chosen from `from` (-1: none yet), downwards or
/// upwards, around the ends.
fn next(items: &[Item], from: i32, down: bool) -> i32 {
    let n = items.len() as i32;
    let from = if from < 0 && !down { n } else { from };
    let step = |k: i32| if down { (from + k).rem_euclid(n) } else { (from - k).rem_euclid(n) };
    (1..=n).map(step).find(|&i| items[i as usize].live()).unwrap_or(-1)
}

fn entries(items: &[Item], prefix: &str) -> Vec<MenuEntry> {
    let entry = |(n, i): (usize, &Item)| MenuEntry {
        id: format!("{prefix}{n}").into(),
        text: i.text.as_str().into(),
        hint: i.hint.as_str().into(),
        icon: i.icon.clone().unwrap_or_default(),
        has_icon: i.icon.is_some(),
        separator: i.line,
        checkable: i.checked.is_some(),
        checked: i.checked == Some(true),
        enabled: !i.disabled,
        danger: i.danger,
        submenu: i.menu.is_some(),
    };
    items.iter().enumerate().map(entry).collect()
}

/// Opens the sub-menu of the row `index` at its side (or closes the one open,
/// when it has none); with its first row lit when the keyboard opened it.
fn open_sub(open: &Open, v: &View, index: i32, lit: bool) {
    let sub = usize::try_from(index).ok().and_then(|i| open.menu.0.get(i)).filter(|i| !i.disabled);
    let Some(Menu(items)) = sub.and_then(|i| i.menu.as_ref()) else {
        v.menus.set_sub_of(-1);
        v.menus.set_sub_items(Default::default());
        return;
    };
    let (w, h) = measure(items, open.row);
    // Its first row level with the row that opens it.
    let top = open.y + top_of(&open.menu.0, index as usize, open.row);
    let right = open.x + open.width - 2.0 * PADDING;
    let x = if right + w > open.window.0 { open.x - w + 2.0 * PADDING } else { right };
    v.menus.set_sub_x(x.max(0.0));
    v.menus.set_sub_y(top.min(open.window.1 - h).max(0.0));
    v.menus.set_sub_width(w);
    v.menus.set_sub_items(rows(entries(items, &format!("{index}."))));
    v.menus.set_sub_hot(if lit { next(items, -1, true) } else { -1 });
    v.menus.set_sub_of(index);
}

/// The item an entry's id is of ("3", "3.1").
fn item_of(menu: &Menu, id: &str) -> Option<Item> {
    let mut items = &menu.0;
    let mut parts = id.split('.').peekable();
    loop {
        let item = items.get(parts.next()?.parse::<usize>().ok()?)?;
        if parts.peek().is_none() {
            return Some(item.clone());
        }
        items = &item.menu.as_ref()?.0;
    }
}

fn close(v: &View) {
    v.menus.set_open(false);
    v.menus.set_sub_of(-1);
    v.menus.set_items(Default::default());
    v.menus.set_sub_items(Default::default());
    // The menu had the keyboard: back to the window's shortcuts.
    restore_keys(v);
}

fn restore_keys(v: &View) {
    v.shell.set_focus_request(v.shell.get_focus_request().wrapping_add(1));
}

impl Kit {
    /// The menu the design calls `id` (a `ContextArea`, an `IconButton`'s
    /// `menu`…): made each time it is asked for, told what it is about.
    pub fn on_menu(&self, id: &str, make: impl Fn(&Kit, &str) -> Menu + 'static) {
        self.0.menus.borrow_mut().insert(id.to_owned(), Rc::new(make));
    }

    /// Opens a menu in the window last pressed.
    pub fn show_menu(&self, menu: Menu, at: Place) {
        self.open_menu(&self.current_frame(), menu, at);
    }

    fn open_menu(&self, frame: &Frame, menu: Menu, at: Place) {
        if menu.is_empty() {
            return;
        }
        frame.with(|v| {
            let row = v.theme.get_menu_row_height();
            let (w, h) = size(v.window);
            let window = (w as f32, h as f32);
            let (width, height) = measure(&menu.0, row);
            let (x, y) = place(at, (width, height), window);
            v.menus.set_x(x);
            v.menus.set_y(y);
            v.menus.set_width(width);
            v.menus.set_hot(-1);
            v.menus.set_sub_of(-1);
            v.menus.set_items(rows(entries(&menu.0, "")));
            *frame.menu.borrow_mut() = Open { menu, x, y, width, window, row };
            v.menus.set_open(true);
        });
    }

    fn picked(&self, frame: &Frame, id: &str) {
        let item = item_of(&frame.menu.borrow().menu, id);
        let Some(item) = item.filter(Item::live) else { return };
        if item.menu.is_some() {
            // A click on it, as the pointer over it.
            if let Ok(index) = id.parse() {
                frame.with(|v| open_sub(&frame.menu.borrow(), v, index, false));
            }
            return;
        }
        frame.with(close);
        *frame.menu.borrow_mut() = Open::default();
        if let Some(action) = item.action {
            action(self);
        }
    }

    /// A key while a menu is open.
    fn menu_key(&self, frame: &Frame, text: &str) {
        let is = |key: Key| text == SharedText::from(key).as_str();
        let chosen = frame.with(|v| {
            let open = frame.menu.borrow();
            let (hot, sub_of) = (v.menus.get_hot(), v.menus.get_sub_of());
            let sub_hot = if sub_of >= 0 { v.menus.get_sub_hot() } else { -1 };
            // The keys go through the sub-menu once one of its rows is lit.
            let in_sub = sub_hot >= 0;
            let sub = usize::try_from(sub_of).ok().and_then(|i| open.menu.0[i].menu.as_ref());
            let (items, at) = if in_sub { (&sub?.0, sub_hot) } else { (&open.menu.0, if sub_of >= 0 { sub_of } else { hot }) };
            let lit = |i: i32| {
                if in_sub {
                    v.menus.set_sub_hot(i);
                } else {
                    v.menus.set_hot(i);
                    v.menus.set_sub_of(-1);
                }
            };
            if is(Key::Down) || is(Key::Tab) {
                lit(next(items, at, true));
            } else if is(Key::Up) {
                lit(next(items, at, false));
            } else if is(Key::Home) || is(Key::PageUp) {
                lit(next(items, -1, true));
            } else if is(Key::End) || is(Key::PageDown) {
                lit(next(items, -1, false));
            } else if is(Key::Left) {
                // Out of the sub-menu, its row stays lit.
                v.menus.set_hot(if in_sub { sub_of } else { at });
                v.menus.set_sub_of(-1);
            } else if is(Key::Right) && !in_sub {
                open_sub(&open, v, at, true);
            } else if is(Key::Return) || text == " " {
                let item = usize::try_from(at).ok().and_then(|i| items.get(i))?;
                if item.menu.is_some() {
                    open_sub(&open, v, at, true);
                } else {
                    return Some(if in_sub { format!("{sub_of}.{at}") } else { at.to_string() });
                }
            } else if let Some(letter) = text.chars().next().filter(|c| c.is_alphanumeric()) {
                // The next one that starts with that letter.
                let starts = |i: &Item| i.text.to_lowercase().starts_with(&letter.to_lowercase().to_string());
                let n = items.len() as i32;
                let found = (1..=n).map(|k| (at + k).rem_euclid(n)).find(|&i| {
                    let item = &items[i as usize];
                    item.live() && starts(item)
                });
                if let Some(i) = found {
                    lit(i);
                }
            }
            None
        });
        if let Some(Some(id)) = chosen {
            self.picked(frame, &id);
        }
    }

    // --- Questions ----------------------------------------------------------------------

    /// Asks for a name; `done` gets what was typed, trimmed and never empty.
    pub fn ask_name(&self, question: Question, done: impl Fn(&Kit, &str) + 'static) {
        self.ask("name", question, Rc::new(move |kit, name| done(kit, &name)));
    }

    /// Asks whether to go on; `done` when it is yes.
    pub fn confirm(&self, question: Question, done: impl Fn(&Kit) + 'static) {
        self.ask("confirm", question, Rc::new(move |kit, _| done(kit)));
    }

    /// Says something that has to be read before going on.
    pub fn alert(&self, title: &str, text: &str) {
        let question = Question { title: title.to_owned(), text: text.to_owned(), ..Question::default() };
        self.ask("alert", question, Rc::new(|_, _| {}));
    }

    fn ask(&self, kind: &str, q: Question, done: Answer) {
        let frame = self.current_frame();
        *frame.answer.borrow_mut() = Some(done);
        let accept = match (q.accept.is_empty(), kind) {
            (false, _) => q.accept,
            (true, "alert") => tr("Kit", "Close"),
            (true, _) => tr("Kit", "Accept"),
        };
        frame.with(|v| {
            let d = &v.dialogs;
            d.set_title(q.title.into());
            d.set_text(q.text.into());
            d.set_placeholder(q.placeholder.into());
            d.set_value(q.value.into());
            d.set_note(q.note.into());
            d.set_accept_text(accept.into());
            d.set_danger(q.danger);
            d.set_kind(kind.into());
        });
    }

    /// The answer, None when it was cancelled.
    fn answered(&self, frame: &Frame, text: Option<String>) {
        let done = frame.answer.take();
        frame.with(|v| {
            v.dialogs.set_kind(Default::default());
            restore_keys(v);
        });
        if let (Some(text), Some(done)) = (text, done) {
            done(self, text.trim().to_owned());
        }
    }

    pub(super) fn connect_menus<C: KitWindow>(&self, window: &C, index: usize) {
        let menus = window.menus();
        let f = self.hook(move |kit, (id, about): (SharedText, SharedText)| {
            kit.0.current.set(index);
            let make = kit.0.menus.borrow().get(id.as_str()).cloned();
            let Some(make) = make else { return eprintln!("{}: no menu {id:?}", kit.info().binary) };
            let menu = make(kit, &about);
            let frame = kit.frame(index);
            let at = frame.with(|v| {
                let m = &v.menus;
                let (x, y) = (m.get_anchor_x(), m.get_anchor_y());
                match (m.get_anchor_width(), m.get_anchor_height()) {
                    (0.0, 0.0) => Place::Pointer(x, y),
                    (w, h) => Place::Under(x, y, w, h),
                }
            });
            if let Some(at) = at {
                kit.open_menu(&frame, menu, at);
            }
        });
        menus.on_wanted(move |id, about| f((id, about)));
        let f = self.hook(move |kit, id: SharedText| kit.picked(&kit.frame(index), &id));
        menus.on_activated(f);
        let f = self.hook(move |kit, row: i32| {
            let frame = kit.frame(index);
            frame.with(|v| {
                v.menus.set_hot(row);
                if v.menus.get_sub_of() != row {
                    open_sub(&frame.menu.borrow(), v, row, false);
                }
                v.menus.set_sub_hot(-1);
            });
        });
        menus.on_pointed(f);
        let f = self.hook(move |kit, ()| {
            let frame = kit.frame(index);
            frame.with(close);
            *frame.menu.borrow_mut() = Open::default();
        });
        menus.on_dismissed(move || f(()));
        let f = self.hook(move |kit, text: SharedText| kit.menu_key(&kit.frame(index), &text));
        menus.on_typed(move |text| {
            f(text);
            true
        });
        let dialogs = window.dialogs();
        dialogs.on_valid(|text| !text.trim().is_empty());
        let f = self.hook(move |kit, text: SharedText| kit.answered(&kit.frame(index), Some(text.to_string())));
        dialogs.on_accepted(f);
        let f = self.hook(move |kit, ()| kit.answered(&kit.frame(index), None));
        dialogs.on_cancelled(move || f(()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(text: &str) -> Item {
        Item::new(text, |_| {})
    }

    #[test]
    fn a_menu_stays_in_the_window() {
        let (menu, window) = ((200.0, 100.0), (800.0, 600.0));
        assert_eq!(place(Place::Pointer(10.0, 20.0), menu, window), (10.0, 20.0));
        assert_eq!(place(Place::Pointer(700.0, 550.0), menu, window), (500.0, 450.0), "to the other side");
        assert_eq!(place(Place::Under(10.0, 20.0, 40.0, 34.0), menu, window), (10.0, 58.0));
        assert_eq!(place(Place::Under(740.0, 560.0, 40.0, 34.0), menu, window), (580.0, 456.0), "its right, over it");
        assert_eq!(place(Place::Pointer(50.0, 50.0), (900.0, 700.0), window), (0.0, 0.0), "larger than the window");
    }

    #[test]
    fn the_arrows_skip_what_cannot_be_chosen() {
        let menu = Menu::new().add(item("a")).line().add(item("b").enabled(false)).add(item("c"));
        assert_eq!(next(&menu.0, -1, true), 0);
        assert_eq!(next(&menu.0, 0, true), 3);
        assert_eq!(next(&menu.0, 3, true), 0, "around");
        assert_eq!(next(&menu.0, -1, false), 3);
        assert_eq!(next(&menu.0, 0, false), 3);
        assert_eq!(next(&Menu::new().line().0, -1, true), -1);
    }

    #[test]
    fn an_id_is_the_place_of_its_item() {
        let menu = Menu::new().add(item("a")).add(Item::menu("b", Menu::new().add(item("c")).add(item("d"))));
        assert_eq!(item_of(&menu, "0").unwrap().text, "a");
        assert_eq!(item_of(&menu, "1.1").unwrap().text, "d");
        for none in ["", "2", "0.0", "1.2", "x"] {
            assert!(item_of(&menu, none).is_none(), "{none:?}");
        }
    }

    #[test]
    fn wide_enough_for_what_it_says() {
        let one = measure(&Menu::new().add(item("Open")).0, 32.0);
        assert_eq!(one, (LEAST, 42.0));
        let long = "A rather long text for a row of a menu, longer than most";
        let plain = measure(&Menu::new().add(item(long)).0, 32.0).0;
        assert!(plain > LEAST);
        assert_eq!(measure(&Menu::new().add(item(long)).add(Item::check("x", true, |_| {})).0, 32.0).0, plain + COLUMN);
        assert!(measure(&Menu::new().add(item(long).hint("Ctrl+N")).0, 32.0).0 > plain + HINT);
    }
}
