// SPDX-License-Identifier: GPL-3.0-or-later
//! The lists, tables and grids with a name (`ListPane { name: "songs"; … }`):
//! which rows are picked, what is done to them and how a table's columns were
//! left.
//!
//! ```ignore
//! kit.pane("songs").on_open(|kit, row| play(kit, row));
//! kit.pane("songs").on_delete(|kit, rows| remove(kit, &rows));
//! ```

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use axiokyn_kit::columns::{Columns, Wanted};
use axiokyn_kit::picks::{Held, Picks, Step, starts_with};
use gui::platform::Key;
use gui::{AnyRows, Color, Image, Model, RowList, SharedText};

use super::frame::KitWindow;
use super::{Item, Kit, Menu, Place, gui, tr};
use crate::{GridTile, TableCell, TableColumn, TableRow};

type Do<A> = Rc<dyn Fn(&Kit, A)>;
type Say<A> = Rc<dyn Fn(&Kit, A) -> String>;
type Files = Rc<dyn Fn(&Kit, &[usize]) -> Vec<PathBuf>>;

/// What is known of each list by its name.
#[derive(Default)]
pub(super) struct Pane {
    picks: Picks,
    typed: String,
    typed_at: Option<Instant>,
    table: Table,
    on_pick: Option<Do<()>>,
    on_open: Option<Do<usize>>,
    on_delete: Option<Do<Vec<usize>>>,
    on_move: Option<Do<(Vec<usize>, usize)>>,
    on_drop: Option<Do<(Vec<usize>, String)>>,
    on_drag_out: Option<Files>,
    on_sort: Option<Do<(String, bool)>>,
    name: Option<Say<usize>>,
}

#[derive(Default)]
struct Table {
    wanted: Vec<TableColumn>,
    columns: Columns,
    room: f32,
    /// What the design draws, always the same list: a column being dragged
    /// is still the one it was.
    shown: Rc<RowList<TableColumn>>,
    sorted: Option<(String, bool)>,
    /// The order it has when nobody has asked for one.
    order: String,
}

impl Table {
    fn lay_out(&self) {
        let rows: Vec<TableColumn> = (self.columns.lay_out(self.room).iter())
            .map(|c| TableColumn { at: c.at as i32, x: c.x, width: c.width, ..self.wanted[c.at].clone() })
            .collect();
        while self.shown.row_count() > rows.len() {
            self.shown.remove(self.shown.row_count() - 1);
        }
        let had = self.shown.row_count();
        for (i, row) in rows.into_iter().enumerate() {
            if i >= had {
                self.shown.push(row);
            } else if self.shown.row_at(i).as_ref() != Some(&row) {
                self.shown.put_row(i, row);
            }
        }
    }
}

/// An order as it is kept: "size", "-size" from the last to the first.
fn order_of(text: &str) -> (String, bool) {
    text.strip_prefix('-').map_or((text.to_owned(), false), |id| (id.to_owned(), true))
}

/// The order after a click on the title of `id`: up, down and, when it has
/// none to begin with, none again.
fn next_order(now: &(String, bool), id: &str, first: &str) -> (String, bool) {
    match now {
        (sorted, false) if sorted == id => (id.to_owned(), true),
        (sorted, true) if sorted == id && first.is_empty() => (String::new(), false),
        _ => (id.to_owned(), false),
    }
}

pub(super) type All = HashMap<String, Pane>;

/// A list, a table or a grid by its name. What it is told to do is done once
/// for the app: at the start, whether its page is open or not.
pub struct PaneOf<'a> {
    kit: &'a Kit,
    name: String,
}

impl Kit {
    /// The `ListPane`, `TablePane` or `GridPane` with that `name`.
    pub fn pane(&self, name: &str) -> PaneOf<'_> {
        PaneOf { kit: self, name: name.to_owned() }
    }
}

impl PaneOf<'_> {
    fn with<R>(&self, f: impl FnOnce(&mut Pane) -> R) -> R {
        let mut all = self.kit.0.panes.borrow_mut();
        if !all.contains_key(&self.name) {
            all.insert(self.name.clone(), Pane::default());
        }
        f(all.get_mut(&self.name).expect("it was just put there"))
    }

    /// Does something to what is picked; every window shows it and the app
    /// is told when it is something else.
    fn change(&self, f: impl FnOnce(&mut Picks)) {
        let (rows, current) = self.with(|p| {
            let before = p.picks.clone();
            f(&mut p.picks);
            (!before.same_rows(&p.picks), before.current() != p.picks.current())
        });
        if rows || current {
            self.kit.show_panes();
        }
        if rows && let Some(f) = self.with(|p| p.on_pick.clone()) {
            f(self.kit, ());
        }
    }

    /// The rows picked, in order.
    pub fn picked(&self) -> Vec<usize> {
        self.with(|p| p.picks.rows())
    }

    /// Picks exactly these. After a list is filled with others, that is
    /// `pick(&[])`: only the app knows that they are not the same.
    pub fn pick(&self, rows: &[usize]) {
        self.change(|p| p.pick(rows));
    }

    /// The row the keyboard is at.
    pub fn current(&self) -> Option<usize> {
        self.with(|p| p.picks.current())
    }

    /// Scrolls until the row is in sight.
    pub fn reveal(&self, row: usize) {
        for frame in self.kit.0.frames.borrow().iter() {
            frame.with(|v| {
                v.panes.set_asked(self.name.as_str().into());
                v.panes.set_asked_row(row as i32);
                v.panes.set_asked_serial(v.panes.get_asked_serial().wrapping_add(1));
            });
        }
    }

    /// Other rows are picked.
    pub fn on_pick(&self, f: impl Fn(&Kit) + 'static) {
        self.with(|p| p.on_pick = Some(Rc::new(move |kit, ()| f(kit))));
    }

    /// A double click on a row, or Enter.
    pub fn on_open(&self, f: impl Fn(&Kit, usize) + 'static) {
        self.with(|p| p.on_open = Some(Rc::new(f)));
    }

    /// The Delete key, with the rows picked.
    pub fn on_delete(&self, f: impl Fn(&Kit, Vec<usize>) + 'static) {
        self.with(|p| p.on_delete = Some(Rc::new(f)));
    }

    /// Rows of a `movable` one were carried to before the row in `to` (as
    /// many as there are: to the end). `kit::reorder(&mut all, &rows, to)`
    /// moves them; they stay picked.
    pub fn on_move(&self, f: impl Fn(&Kit, &[usize], usize) + 'static) {
        self.with(|p| p.on_move = Some(Rc::new(move |kit, (rows, to): (Vec<usize>, _)| f(kit, &rows, to))));
    }

    /// Rows were carried to a `DropTarget` that takes them: its `id`.
    pub fn on_drop(&self, f: impl Fn(&Kit, &[usize], &str) + 'static) {
        self.with(|p| p.on_drop = Some(Rc::new(move |kit, (rows, id): (Vec<usize>, String)| f(kit, &rows, &id))));
    }

    /// Rows were carried out of the window: the files that they are, which go
    /// on to other programs.
    pub fn on_drag_out(&self, f: impl Fn(&Kit, &[usize]) -> Vec<PathBuf> + 'static) {
        self.with(|p| p.on_drag_out = Some(Rc::new(f)));
    }

    /// The name of a row: typing goes to the one that starts that way, and it
    /// goes by the pointer while it is carried.
    pub fn names(&self, f: impl Fn(&Kit, usize) -> String + 'static) {
        self.with(|p| p.name = Some(Rc::new(f)));
    }

    /// A table is sorted: by which column ("": in the app's own order) and
    /// whether from the last to the first. `first` is the order it has until
    /// someone clicks on a title ("name", "-date"). It is called now too, with
    /// the order it was left with: the rows are filled there. Nothing is
    /// picked then.
    pub fn on_sort(&self, first: &str, f: impl Fn(&Kit, &str, bool) + 'static) {
        self.with(|p| {
            p.table.order = first.to_owned();
            p.on_sort = Some(Rc::new(move |kit, (id, down): (String, bool)| f(kit, &id, down)));
        });
        self.sort(self.sorted());
    }

    /// The column a table is sorted by, and whether from the last to the
    /// first.
    pub fn sorted(&self) -> (String, bool) {
        let (sorted, first) = self.with(|p| (p.table.sorted.clone(), p.table.order.clone()));
        sorted.unwrap_or_else(|| {
            let kept = self.kit.0.settings.borrow().text(&format!("tables/{}.sort", self.name), &first);
            let sorted = order_of(&kept);
            self.with(|p| p.table.sorted = Some(sorted.clone()));
            sorted
        })
    }

    fn sort(&self, by: (String, bool)) {
        self.with(|p| p.table.sorted = Some(by.clone()));
        self.pick(&[]);
        if let Some(f) = self.with(|p| p.on_sort.clone()) {
            f(self.kit, by);
        }
        self.kit.show_panes();
    }

    // --- What the design says ---------------------------------------------------------

    fn go(&self, row: usize, held: Held) {
        self.change(|p| p.go(row, held));
        self.kit.panes_by_keys(true);
        self.reveal(row);
    }

    fn open(&self, row: usize) {
        if let Some(f) = self.with(|p| p.on_open.clone()) {
            f(self.kit, row);
        }
    }

    /// A key: whether it was for the list.
    fn key(&self, text: &str, held: Held, page: usize) -> bool {
        let is = |key: Key| text == SharedText::from(key).as_str();
        let grid = self.with(|p| p.picks.across() > 1);
        let step = match () {
            _ if is(Key::Up) => Some(Step::Up),
            _ if is(Key::Down) => Some(Step::Down),
            _ if is(Key::Left) && grid => Some(Step::Left),
            _ if is(Key::Right) && grid => Some(Step::Right),
            _ if is(Key::Home) => Some(Step::First),
            _ if is(Key::End) => Some(Step::Last),
            _ if is(Key::PageUp) => Some(Step::PageUp),
            _ if is(Key::PageDown) => Some(Step::PageDown),
            _ => None,
        };
        if let Some(step) = step {
            let next = self.with(|p| p.picks.next(step, page));
            next.into_iter().for_each(|row| self.go(row, held));
            return next.is_some();
        }
        let current = self.current();
        if held.control {
            return match (text, current) {
                ("a" | "A", _) if self.with(|p| p.picks.many() && p.picks.count() > 0) => {
                    self.change(Picks::all);
                    true
                }
                (" ", Some(row)) => {
                    self.change(|p| p.toggle(row));
                    true
                }
                _ => false,
            };
        }
        if is(Key::Escape) {
            let any = self.with(|p| !p.picks.is_empty());
            self.pick(&[]);
            return any;
        }
        if is(Key::Delete) {
            let rows = self.picked();
            let f = self.with(|p| p.on_delete.clone()).filter(|_| !rows.is_empty());
            return f.map(|f| f(self.kit, rows)).is_some();
        }
        self.find(text)
    }

    /// Goes to the row whose name starts with what is being typed. A space
    /// alone is not a name: it may be for the window (play and pause).
    fn find(&self, text: &str) -> bool {
        // (The keys that write nothing are private characters.)
        let writes = |c: char| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c);
        let Some(name) = self.with(|p| p.name.clone()) else { return false };
        if text.is_empty() || !text.chars().all(writes) {
            return false;
        }
        let (typed, more) = self.with(|p| {
            let more = p.typed_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) && !p.typed.is_empty();
            if !more {
                p.typed.clear();
            }
            if more || text != " " {
                p.typed.push_str(text);
                p.typed_at = Some(Instant::now());
            }
            (p.typed.clone(), more)
        });
        if typed.is_empty() {
            return false;
        }
        let (count, at) = self.with(|p| (p.picks.count(), p.picks.current().unwrap_or(p.picks.count())));
        let look = |from, typed: &str| starts_with(count, from, typed, |row| name(self.kit, row));
        // The same letter again: the next one that starts with it.
        let mut letters = typed.chars();
        let first = letters.next().map(String::from).unwrap_or_default();
        let same = letters.all(|c| first.starts_with(c));
        let found = look(if more { at } else { at + 1 }, &typed);
        if let Some(row) = found.or_else(|| look(at + 1, &first).filter(|_| same)) {
            self.go(row, Held::default());
        }
        true
    }

    /// What is said by the pointer while the rows picked are carried; empty
    /// when they go nowhere.
    fn carried(&self, inside: bool) -> String {
        let (rows, name) = self.with(|p| {
            let goes = inside && p.on_move.is_some() || p.on_drop.is_some() || p.on_drag_out.is_some();
            (if goes { p.picks.rows() } else { Vec::new() }, p.name.clone())
        });
        match (rows.as_slice(), name) {
            ([], _) => String::new(),
            ([row], Some(name)) => name(self.kit, *row),
            ([row, rest @ ..], Some(name)) => format!("{}  +{}", name(self.kit, *row), rest.len()),
            (rows, None) => rows.len().to_string(),
        }
    }

    /// Those carried leave the window, `out`, or have nowhere to go in it:
    /// whether they go on as files.
    fn goes_out(&self, inside: bool, out: bool) -> bool {
        let f = self.with(|p| {
            let stays = inside && p.on_move.is_some() || p.on_drop.is_some();
            p.on_drag_out.clone().filter(|_| out || !stays)
        });
        let files = f.map(|f| f(self.kit, &self.picked())).unwrap_or_default();
        let any = !files.is_empty();
        if any {
            self.kit.drag_files(files, |_, _| {});
        }
        any
    }

    fn dropped(&self, place: Option<usize>, over: &str) {
        let rows = self.picked();
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
        if !over.is_empty() {
            if let Some(f) = self.with(|p| p.on_drop.clone()) {
                f(self.kit, (rows, over.to_owned()));
            }
            return;
        }
        let Some(to) = place else { return };
        // Where they are already.
        if last - first + 1 == rows.len() && (*first..=last + 1).contains(&to) {
            return;
        }
        if let Some(f) = self.with(|p| p.on_move.clone()) {
            let start = to - rows.partition_point(|r| *r < to);
            let now: Vec<usize> = (start..start + rows.len()).collect();
            f(self.kit, (rows, to));
            self.pick(&now);
        }
    }

    // --- Its columns -------------------------------------------------------------------

    fn declare(&self, columns: Vec<TableColumn>) {
        let kept = self.kit.0.settings.borrow().list(&format!("tables/{}", self.name));
        let one = |c: &TableColumn| Wanted {
            id: c.id.to_string(),
            width: c.width,
            least: c.least.max(40.0),
            fills: c.fills,
            hidden: c.hidden,
        };
        self.with(|p| {
            p.table.columns = Columns::new(columns.iter().map(one).collect(), &kept);
            p.table.wanted = columns;
            p.table.lay_out();
        });
    }

    fn arrange(&self, f: impl FnOnce(&mut Columns)) {
        let kept = self.with(|p| {
            f(&mut p.table.columns);
            p.table.lay_out();
            p.table.columns.kept()
        });
        self.kit.0.settings.borrow_mut().set_list(&format!("tables/{}", self.name), &kept);
        self.kit.save_soon();
    }

    fn column_menu(&self, x: f32, y: f32) {
        let all: Vec<(usize, String, bool)> = self.with(|p| {
            let title = |at: usize| p.table.wanted[at].title.to_string();
            p.table.columns.all().map(|(at, shown)| (at, title(at), shown)).collect()
        });
        let mut menu = Menu::new();
        for (at, title, shown) in all.into_iter().filter(|(_, title, _)| !title.is_empty()) {
            let name = self.name.clone();
            menu.push(Item::check(title, shown, move |kit| kit.pane(&name).arrange(|c| c.toggle(at))));
        }
        let name = self.name.clone();
        let reset = Item::new(tr("Kit", "Reset the columns"), move |kit| kit.pane(&name).arrange(Columns::reset));
        self.kit.show_menu(menu.line().add(reset), Place::Pointer(x, y));
    }
}

fn row_of(row: i32) -> Option<usize> {
    usize::try_from(row).ok()
}

impl Kit {
    /// Every window asks again what is picked.
    fn show_panes(&self) {
        for frame in self.0.frames.borrow().iter() {
            frame.with(|v| v.panes.set_revision(v.panes.get_revision().wrapping_add(1)));
        }
    }

    fn panes_by_keys(&self, on: bool) {
        for frame in self.0.frames.borrow().iter() {
            frame.with(|v| v.panes.set_by_keys(on));
        }
    }

    pub(super) fn connect_panes<C: KitWindow>(&self, window: &C) {
        /// `$body` with the list by its name; what is read there is read again
        /// when the revision changes.
        macro_rules! read {
            (|$pane:ident $(, $arg:ident)*| $body:expr) => {{
                let (kit, window) = (self.weak(), window.weak());
                move |name: SharedText $(, $arg)*| {
                    if let Some(w) = window.upgrade() {
                        let _ = w.panes().get_revision();
                    }
                    let kit = kit.upgrade().map(Kit);
                    kit.map(|kit| { let $pane = kit.pane(&name); $body }).unwrap_or_default()
                }
            }};
        }
        macro_rules! does {
            (|$pane:ident $(, $arg:ident)*| $body:expr) => {{
                let kit = self.weak();
                move |name: SharedText $(, $arg)*| {
                    let kit = kit.upgrade().map(Kit);
                    kit.map(|kit| { let $pane = kit.pane(&name); $body }).unwrap_or_default()
                }
            }};
        }
        let panes = window.panes();
        panes.on_picked(read!(|pane, row| row_of(row).is_some_and(|r| pane.with(|p| p.picks.has(r)))));
        panes.on_current(read!(|pane| pane.current().map_or(-1, |r| r as i32)));
        panes.on_shape(does!(|pane, count, across, many| {
            let (count, across) = (row_of(count).unwrap_or(0), row_of(across).unwrap_or(1));
            pane.change(|p| p.shape(count, across, many))
        }));
        panes.on_entered(does!(|pane| {
            pane.change(Picks::enter);
            pane.kit.panes_by_keys(true)
        }));
        panes.on_pressed(does!(|pane, row, control, shift, right| {
            pane.kit.panes_by_keys(false);
            pane.change(|p| p.press(row_of(row), Held { control, shift }, right))
        }));
        panes.on_let_go(does!(|pane| pane.change(Picks::let_go)));
        panes.on_opened(does!(|pane, row| row_of(row).into_iter().for_each(|r| pane.open(r))));
        panes.on_typed(does!(|pane, text, control, shift, page| {
            pane.key(&text, Held { control, shift }, row_of(page).unwrap_or(1))
        }));
        panes.on_carry(does!(|pane, inside| SharedText::from(pane.carried(inside).as_str())));
        let weak = window.weak();
        panes.on_goes_out(does!(|pane, inside, x, y| {
            let size = weak.upgrade().map(|w| w.window().size().to_logical(w.window().scale_factor()));
            let out = size.is_some_and(|s| x < 0.0 || y < 0.0 || x >= s.width || y >= s.height);
            pane.goes_out(inside, out)
        }));
        panes.on_dropped(does!(|pane, place, over| pane.dropped(row_of(place), &over)));

        panes.on_declare(does!(|pane, columns| pane.declare(AnyRows::iter(&columns).collect())));
        panes.on_fit(does!(|pane, room| pane.with(|p| {
            p.table.room = room;
            p.table.lay_out()
        })));
        // (Nothing to read again: it is always the same list.)
        panes.on_columns(does!(|pane| pane.with(|p| AnyRows::from(p.table.shown.clone()))));
        panes.on_sorted_by(read!(|pane| SharedText::from(pane.sorted().0.as_str())));
        panes.on_descending(read!(|pane| pane.sorted().1));
        panes.on_sort(does!(|pane, id| {
            let by = next_order(&pane.sorted(), &id, &pane.with(|p| p.table.order.clone()));
            let kept = format!("{}{}", if by.1 { "-" } else { "" }, by.0);
            pane.kit.0.settings.borrow_mut().set_text(&format!("tables/{}.sort", pane.name), kept);
            pane.kit.save_soon();
            pane.sort(by)
        }));
        panes.on_resize_column(does!(|pane, place, width| {
            let place = row_of(place).unwrap_or(usize::MAX);
            pane.arrange(|c| c.resize(place, Some(width).filter(|w| *w >= 0.0)))
        }));
        panes.on_move_column(does!(|pane, from, to| {
            if let (Some(from), Some(to)) = (row_of(from), row_of(to)) {
                pane.arrange(|c| c.go(from, to))
            }
        }));
        panes.on_column_place(does!(|pane, x| {
            pane.with(|p| Columns::place(&p.table.columns.lay_out(p.table.room), x) as i32)
        }));
        panes.on_column_menu(does!(|pane, x, y| pane.column_menu(x, y)));
    }
}

// --- The rows -------------------------------------------------------------------------

/// Rows made when they come into sight: for the ones that are many or take
/// work. `make` is told which one.
pub fn rows_made<T: 'static>(count: usize, make: impl Fn(usize) -> T + 'static) -> AnyRows<T> {
    struct Made<F>(usize, F);
    impl<T, F: Fn(usize) -> T> Model for Made<F> {
        type Data = T;
        fn row_count(&self) -> usize {
            self.0
        }
        fn row_at(&self, row: usize) -> Option<T> {
            (row < self.0).then(|| (self.1)(row))
        }
        fn watched(&self) -> &dyn gui::Watched {
            &()
        }
    }
    AnyRows::new(Made(count, make))
}

impl TableRow {
    /// Its cells, in the order of the columns of the design.
    pub fn new(cells: impl IntoIterator<Item = TableCell>) -> TableRow {
        TableRow { cells: super::rows(cells.into_iter().collect()), dimmed: false }
    }

    /// What is not there any more, what cannot be used.
    pub fn dimmed(mut self, dimmed: bool) -> TableRow {
        self.dimmed = dimmed;
        self
    }
}

impl TableCell {
    pub fn new(text: impl Into<SharedText>) -> TableCell {
        TableCell { text: text.into(), ..TableCell::default() }
    }

    /// Under the text: the table's `row-height` has to have room for it.
    pub fn detail(mut self, detail: impl Into<SharedText>) -> TableCell {
        self.detail = detail.into();
        self
    }

    /// One of `Icons`.
    pub fn icon(mut self, icon: Image) -> TableCell {
        (self.icon, self.has_icon) = (icon, true);
        self
    }

    pub fn badge(mut self) -> TableCell {
        self.badge = true;
        self
    }

    /// One of `Theme`'s.
    pub fn tone(mut self, tone: Color) -> TableCell {
        self.tone = tone;
        self
    }
}

impl GridTile {
    pub fn new(text: impl Into<SharedText>, detail: impl Into<SharedText>) -> GridTile {
        GridTile { text: text.into(), detail: detail.into(), ..GridTile::default() }
    }

    pub fn picture(mut self, picture: Image) -> GridTile {
        (self.picture, self.has_picture) = (picture, true);
        self
    }

    /// Without a picture, one of `Icons`.
    pub fn icon(mut self, icon: Image) -> GridTile {
        self.icon = icon;
        self
    }

    /// In the corner of the picture.
    pub fn badge(mut self, badge: impl Into<SharedText>) -> GridTile {
        self.badge = badge.into();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_a_title() {
        let by = |id: &str, down| (id.to_owned(), down);
        assert_eq!(next_order(&by("name", false), "size", "name"), by("size", false));
        assert_eq!(next_order(&by("size", false), "size", "name"), by("size", true));
        assert_eq!(next_order(&by("size", true), "size", "name"), by("size", false));
        // Its rows have an order of their own: back to it.
        assert_eq!(next_order(&by("size", true), "size", ""), by("", false));
        assert_eq!(order_of("-size"), by("size", true));
    }
}
