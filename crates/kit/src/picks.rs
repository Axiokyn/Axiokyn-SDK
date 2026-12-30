// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rows of a list are picked: what the mouse and the keyboard do to
//! them, and rows that go somewhere else. `glue/panes.rs` puts it in the
//! design.

use std::ops::Range;

/// The rows picked, and the one the keyboard is at.
#[derive(Clone, Debug, PartialEq)]
pub struct Picks {
    count: usize,
    /// Rows side by side: more than one in a grid.
    across: usize,
    /// More than one can be picked.
    many: bool,
    /// In order, none touching the next.
    ranges: Vec<Range<usize>>,
    current: Option<usize>,
    /// Where what Shift picks starts.
    anchor: usize,
    /// Pressed while picked: the others are let go with the button, unless
    /// they were carried.
    waiting: Option<usize>,
}

impl Default for Picks {
    fn default() -> Self {
        Picks { count: 0, across: 1, many: true, ranges: Vec::new(), current: None, anchor: 0, waiting: None }
    }
}

/// Where the keyboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
    First,
    Last,
    PageUp,
    PageDown,
}

/// The keys held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub control: bool,
    pub shift: bool,
}

impl Picks {
    /// How many rows there are, how many side by side, and whether more than
    /// one can be picked. With fewer rows than before, nothing stays picked:
    /// the ones there are now are others.
    pub fn shape(&mut self, count: usize, across: usize, many: bool) {
        if count < self.count {
            self.ranges.clear();
            self.current = self.current.filter(|_| count > 0).map(|c| c.min(count - 1));
            self.anchor = self.current.unwrap_or(0);
        }
        (self.count, self.across, self.many, self.waiting) = (count, across.max(1), many, None);
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn across(&self) -> usize {
        self.across
    }

    pub fn many(&self) -> bool {
        self.many
    }

    /// The same rows are picked in both.
    pub fn same_rows(&self, other: &Picks) -> bool {
        self.ranges == other.ranges
    }

    pub fn has(&self, row: usize) -> bool {
        let at = self.ranges.partition_point(|r| r.end <= row);
        self.ranges.get(at).is_some_and(|r| r.start <= row)
    }

    /// The rows picked, in order.
    pub fn rows(&self) -> Vec<usize> {
        self.ranges.iter().cloned().flatten().collect()
    }

    pub fn len(&self) -> usize {
        self.ranges.iter().map(Range::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// Exactly these.
    pub fn pick(&mut self, rows: &[usize]) {
        let mut rows: Vec<usize> = rows.iter().copied().filter(|r| *r < self.count).collect();
        rows.sort_unstable();
        rows.truncate(if self.many { usize::MAX } else { 1 });
        self.ranges.clear();
        rows.iter().for_each(|r| self.add(*r..*r + 1));
        if let Some(first) = rows.first() {
            (self.current, self.anchor) = (Some(*first), *first);
        }
        self.waiting = None;
    }

    pub fn clear(&mut self) {
        self.ranges.clear();
        self.waiting = None;
    }

    pub fn all(&mut self) {
        if self.many && self.count > 0 {
            self.ranges = vec![Range { start: 0, end: self.count }];
            self.current = self.current.or(Some(0));
        }
    }

    fn add(&mut self, new: Range<usize>) {
        let from = self.ranges.partition_point(|r| r.end < new.start);
        let to = self.ranges.partition_point(|r| r.start <= new.end);
        let joined = match self.ranges.get(from..to) {
            Some([first, .., last]) => first.start.min(new.start)..last.end.max(new.end),
            Some([one]) => one.start.min(new.start)..one.end.max(new.end),
            _ => new,
        };
        self.ranges.splice(from..to, [joined]);
    }

    fn remove(&mut self, row: usize) {
        let Some(at) = self.ranges.iter().position(|r| r.contains(&row)) else { return };
        let r = self.ranges[at].clone();
        let rest = [r.start..row, row + 1..r.end];
        self.ranges.splice(at..=at, rest.into_iter().filter(|r| !r.is_empty()));
    }

    fn only(&mut self, row: usize) {
        self.ranges = vec![Range { start: row, end: row + 1 }];
        self.anchor = row;
    }

    fn up_to(&mut self, row: usize, add: bool) {
        if !add {
            self.ranges.clear();
        }
        self.anchor = self.anchor.min(self.count - 1);
        self.add(self.anchor.min(row)..self.anchor.max(row) + 1);
    }

    /// A button goes down on a row, or where there is none. `right`: the one
    /// of the menu, which is about all of them when it is over one picked.
    pub fn press(&mut self, row: Option<usize>, held: Held, right: bool) {
        self.waiting = None;
        let held = if self.many && !right { held } else { Held::default() };
        let Some(row) = row.filter(|r| *r < self.count) else {
            if !held.control && !held.shift {
                self.ranges.clear();
            }
            return;
        };
        self.current = Some(row);
        match (held.shift, held.control) {
            (true, add) => self.up_to(row, add),
            (false, true) => self.toggle(row),
            _ if self.has(row) => self.waiting = Some(row).filter(|_| !right),
            _ => self.only(row),
        }
    }

    /// It goes up, and nothing was carried.
    pub fn let_go(&mut self) {
        if let Some(row) = self.waiting.take() {
            self.only(row);
        }
    }

    /// Picks the row, or lets it go.
    pub fn toggle(&mut self, row: usize) {
        if self.has(row) {
            self.remove(row);
        } else if self.many {
            self.add(row..row + 1);
        } else {
            self.only(row);
        }
        (self.anchor, self.current) = (row, Some(row));
    }

    /// The row there is that way, with `page` rows in sight.
    pub fn next(&self, step: Step, page: usize) -> Option<usize> {
        let last = self.count.checked_sub(1)?;
        let Some(at) = self.current else {
            return Some(if matches!(step, Step::Last) { last } else { 0 });
        };
        let at = at.min(last);
        let page = (page / self.across).saturating_sub(1).max(1) * self.across;
        let up = |by: usize| if at >= by { at - by } else { at % self.across };
        let down = |by: usize| {
            // From the last row but one, a shorter one: its last.
            let same_line = at / self.across == last / self.across;
            if same_line { at } else { (at + by).min(last) }
        };
        Some(match step {
            Step::Up => up(self.across),
            Step::Down => down(self.across),
            Step::Left => at.saturating_sub(1),
            Step::Right => (at + 1).min(last),
            Step::First => 0,
            Step::Last => last,
            Step::PageUp => up(page),
            Step::PageDown => down(page),
        })
    }

    /// The keyboard goes to a row and picks it; with Shift, all those up to
    /// it; with Control, none.
    pub fn go(&mut self, row: usize, held: Held) {
        if row >= self.count {
            return;
        }
        (self.current, self.waiting) = (Some(row), None);
        match held {
            Held { shift: true, control } if self.many => self.up_to(row, control),
            Held { control: true, .. } if self.many => {}
            _ => self.only(row),
        }
    }

    /// The keyboard comes to the list: it is at some row.
    pub fn enter(&mut self) {
        if self.current.is_none() && self.count > 0 {
            self.current = Some(self.ranges.first().map_or(0, |r| r.start));
        }
    }
}

/// Moves some rows of a list, together, to before the one that was in `to`
/// (its length: to the end). Where they are now.
pub fn reorder<T>(all: &mut Vec<T>, rows: &[usize], to: usize) -> Range<usize> {
    let mut rows: Vec<usize> = rows.iter().copied().filter(|r| *r < all.len()).collect();
    rows.sort_unstable();
    rows.dedup();
    let to = to.min(all.len());
    let start = to - rows.partition_point(|r| *r < to);
    let mut moved = Vec::with_capacity(rows.len());
    for r in rows.iter().rev() {
        moved.push(all.remove(*r));
    }
    let end = start + moved.len();
    all.splice(start..start, moved.into_iter().rev());
    start..end
}

/// The first row from `from` on, around the end, whose name starts with what
/// is typed.
pub fn starts_with(count: usize, from: usize, typed: &str, name: impl Fn(usize) -> String) -> Option<usize> {
    let typed = typed.to_lowercase();
    (0..count).map(|k| (from + k) % count).find(|&row| name(row).to_lowercase().starts_with(&typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Held = Held { control: false, shift: false };
    const CTRL: Held = Held { control: true, shift: false };
    const SHIFT: Held = Held { control: false, shift: true };

    fn picks(count: usize, across: usize) -> Picks {
        let mut p = Picks::default();
        p.shape(count, across, true);
        p
    }

    #[test]
    fn the_mouse_picks() {
        let mut p = picks(10, 1);
        p.press(Some(3), NONE, false);
        assert_eq!(p.rows(), [3]);
        p.press(Some(6), SHIFT, false);
        assert_eq!(p.rows(), [3, 4, 5, 6]);
        p.press(Some(1), SHIFT, false);
        assert_eq!(p.rows(), [1, 2, 3], "from where it started");
        p.press(Some(8), CTRL, false);
        p.press(Some(2), CTRL, false);
        assert_eq!(p.rows(), [1, 3, 8]);
        // On one that is picked: the rest stays until the button is let go.
        p.press(Some(3), NONE, false);
        assert_eq!(p.rows(), [1, 3, 8]);
        p.let_go();
        assert_eq!(p.rows(), [3]);
        p.press(None, NONE, false);
        assert!(p.is_empty());
    }

    #[test]
    fn a_menu_is_about_all_of_them() {
        let mut p = picks(10, 1);
        p.pick(&[2, 3]);
        p.press(Some(3), NONE, true);
        p.let_go();
        assert_eq!(p.rows(), [2, 3]);
        p.press(Some(5), NONE, true);
        assert_eq!(p.rows(), [5]);
    }

    #[test]
    fn the_keyboard_picks() {
        let mut p = picks(5, 1);
        let go = |p: &mut Picks, step, held| {
            let row = p.next(step, 3).unwrap();
            p.go(row, held);
            (p.current().unwrap(), p.rows())
        };
        assert_eq!(go(&mut p, Step::Down, NONE), (0, vec![0]), "the first time, the first one");
        assert_eq!(go(&mut p, Step::Down, SHIFT), (1, vec![0, 1]));
        assert_eq!(go(&mut p, Step::Down, CTRL), (2, vec![0, 1]));
        p.toggle(2);
        assert_eq!(go(&mut p, Step::Last, NONE), (4, vec![4]));
        assert_eq!(go(&mut p, Step::Down, NONE), (4, vec![4]));
        assert_eq!(go(&mut p, Step::PageUp, NONE), (2, vec![2]));
        p.all();
        assert_eq!(p.len(), 5);
        assert_eq!(picks(0, 1).next(Step::Down, 3), None);
    }

    #[test]
    fn a_grid_goes_both_ways() {
        // 0 1 2 / 3 4 5 / 6 7
        let mut p = picks(8, 3);
        let mut at = |from: usize, step| {
            p.go(from, NONE);
            p.next(step, 6).unwrap()
        };
        assert_eq!(at(1, Step::Down), 4);
        assert_eq!(at(5, Step::Down), 7, "the last of a shorter one");
        assert_eq!(at(6, Step::Down), 6);
        assert_eq!(at(4, Step::Up), 1);
        assert_eq!(at(1, Step::Up), 1);
        assert_eq!(at(2, Step::Right), 3);
        assert_eq!(at(0, Step::Left), 0);
    }

    #[test]
    fn one_alone() {
        let mut p = Picks::default();
        p.shape(5, 1, false);
        p.press(Some(1), NONE, false);
        p.press(Some(3), SHIFT, false);
        assert_eq!(p.rows(), [3]);
        p.all();
        p.go(4, SHIFT);
        assert_eq!(p.rows(), [4]);
        p.toggle(4);
        assert!(p.is_empty());
    }

    #[test]
    fn fewer_rows_are_others() {
        let mut p = picks(5, 1);
        p.pick(&[3, 4]);
        p.shape(8, 1, true);
        assert_eq!(p.rows(), [3, 4]);
        p.shape(2, 1, true);
        assert_eq!((p.rows(), p.current()), (vec![], Some(1)));
        p.shape(0, 1, true);
        assert_eq!(p.current(), None);
        p.press(Some(0), SHIFT, false);
        assert!(p.is_empty());
    }

    /// Against a list of yes and no, whatever the order.
    #[test]
    fn ranges_join_and_part() {
        let (mut p, mut plain) = (picks(40, 1), [false; 40]);
        let mut seed = 7u32;
        for _ in 0..2000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let row = (seed >> 16) as usize % 40;
            p.toggle(row);
            plain[row] = !plain[row];
            let rows: Vec<usize> = (0..40).filter(|r| plain[*r]).collect();
            assert_eq!(p.rows(), rows);
            assert!((0..40).all(|r| p.has(r) == plain[r]));
            assert!(p.ranges.windows(2).all(|w| w[0].end < w[1].start), "{:?}", p.ranges);
        }
    }

    #[test]
    fn rows_go_together() {
        let go = |rows: &[usize], to| {
            let mut all: Vec<char> = "abcdef".chars().collect();
            let now = reorder(&mut all, rows, to);
            (all.iter().collect::<String>(), now)
        };
        assert_eq!(go(&[1], 4), ("acdbef".into(), 3..4));
        assert_eq!(go(&[4, 1], 0), ("beacdf".into(), 0..2));
        assert_eq!(go(&[0, 2], 6), ("bdefac".into(), 4..6));
        assert_eq!(go(&[2, 3], 3), ("abcdef".into(), 2..4), "where they were");
        assert_eq!(go(&[9], 2), ("abcdef".into(), 2..2));
    }

    #[test]
    fn a_name_that_starts_so() {
        let names = ["Alpha", "beta", "Bravo", "Álamo"];
        let find = |from, typed| starts_with(4, from, typed, |r| names[r].into());
        assert_eq!(find(0, "b"), Some(1));
        assert_eq!(find(2, "B"), Some(2));
        assert_eq!(find(3, "be"), Some(1));
        assert_eq!(find(0, "ál"), Some(3));
        assert_eq!(find(0, "z"), None);
        assert_eq!(starts_with(0, 0, "a", |_| String::new()), None);
    }
}
