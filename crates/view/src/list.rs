//! What scrolls: the place of anything that does, long lists whose rows are
//! all as tall (`uniform_list`), and lists of rows of any height (`list`).
//! Only the rows in sight are made.

use crate::app::App;
use crate::element::{AnyElement, ElementId, InteractiveElement, IntoElement, Kind, Node, elements};
use crate::geometry::{Bounds, Pixels, Point, point, px};
use crate::style::{StyleRefinement, Styled};
use crate::window::Window;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// In how many milliseconds a step of the wheel does two thirds of what is
/// left: as everything of the engine that moves by itself.
const PACE: f32 = 55.0;
const THERE: f32 = 0.5;

/// What is left of the steps of a wheel.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    whole: [f32; 2],
    since: u64,
    gone: [f32; 2],
}

impl Glide {
    /// How far it has to go since the last time, and whether it is over.
    fn step(&mut self, now: u64) -> ([f32; 2], bool) {
        let time = now.saturating_sub(self.since) as f32 / 1e6;
        let left = self.whole.map(|w| w * (-time / PACE).exp());
        let over = left.iter().all(|l| l.abs() < THERE);
        let gone = if over { self.whole } else { [self.whole[0] - left[0], self.whole[1] - left[1]] };
        let by = [gone[0] - self.gone[0], gone[1] - self.gone[1]];
        self.gone = gone;
        (by, over)
    }
}

/// Adds a step to the ones that are being done.
pub(crate) fn push(glide: &mut Option<Glide>, by: [f32; 2], now: u64) {
    let left = glide.map_or([0.0; 2], |g| [g.whole[0] - g.gone[0], g.whole[1] - g.gone[1]]);
    // The other way: what was left does not count.
    let left = [0, 1].map(|i| if left[i] * by[i] < 0.0 { 0.0 } else { left[i] });
    *glide = Some(Glide { whole: [left[0] + by[0], left[1] + by[1]], since: now, gone: [0.0; 2] });
}

#[derive(Debug, Default)]
pub(crate) struct Scroll {
    /// Never above zero.
    pub offset: [f32; 2],
    /// How far it can go.
    pub most: [f32; 2],
    pub rect: [f32; 4],
    /// Its children, where they would be without moving.
    pub children: Vec<[f32; 4]>,
    wanted: Option<(usize, bool)>,
    pub glide: Option<Glide>,
}

impl Scroll {
    pub fn clamp(&mut self) {
        self.offset = [0, 1].map(|i| self.offset[i].min(0.0).max(-self.most[i]));
    }

    /// What it has to move before it is painted. Whether it goes on.
    pub fn advance(&mut self, now: u64) -> bool {
        if let Some((i, top)) = self.wanted.take() {
            if let Some([x, y, w, h]) = self.children.get(i).copied() {
                let near = |axis: usize, from: f32, size: f32| {
                    let (start, all) = (self.rect[axis], self.rect[axis + 2]);
                    let (from, to) = (from - start, from + size - start);
                    let now = -self.offset[axis];
                    if from < now || (top && axis == 1) {
                        -from
                    } else if to > now + all {
                        all - to
                    } else {
                        -now
                    }
                };
                self.offset = [near(0, x, w), near(1, y, h)];
                self.glide = None;
            }
        }
        let goes = match &mut self.glide {
            None => false,
            Some(g) => {
                let (by, over) = g.step(now);
                self.offset = [self.offset[0] + by[0], self.offset[1] + by[1]];
                !over
            }
        };
        self.clamp();
        let stuck = |i: usize| self.offset[i] == 0.0 || self.offset[i] == -self.most[i];
        let goes = goes && !(0..2).all(stuck);
        if !goes {
            self.glide = None;
        }
        goes
    }

    /// Whether there is something that way.
    pub fn can_move(&self, by: [f32; 2]) -> bool {
        let left = self.glide.map_or([0.0; 2], |g| [g.whole[0] - g.gone[0], g.whole[1] - g.gone[1]]);
        (0..2).any(|i| {
            let at = self.offset[i] + left[i];
            (by[i] > 0.0 && at < 0.0) || (by[i] < 0.0 && at > -self.most[i])
        })
    }
}

/// The place of something that scrolls, to know it and to change it.
#[derive(Clone, Default, Debug)]
pub struct ScrollHandle(pub(crate) Rc<RefCell<Scroll>>);

impl ScrollHandle {
    pub fn new() -> Self {
        Self::default()
    }
    /// Zero at the start, and less from there on.
    pub fn offset(&self) -> Point<Pixels> {
        let [x, y] = self.0.borrow().offset;
        point(px(x), px(y))
    }
    pub fn set_offset(&self, to: Point<Pixels>) {
        let mut s = self.0.borrow_mut();
        s.offset = [to.x.0, to.y.0];
        (s.glide, s.wanted) = (None, None);
    }
    pub fn max_offset(&self) -> Point<Pixels> {
        let [x, y] = self.0.borrow().most;
        point(px(x), px(y))
    }
    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds::of(self.0.borrow().rect)
    }
    pub fn children_count(&self) -> usize {
        self.0.borrow().children.len()
    }
    pub fn bounds_for_item(&self, i: usize) -> Option<Bounds<Pixels>> {
        let s = self.0.borrow();
        let [x, y, w, h] = *s.children.get(i)?;
        Some(Bounds::of([x + s.offset[0], y + s.offset[1], w, h]))
    }
    /// Its child number `i` is seen whole.
    pub fn scroll_to_item(&self, i: usize) {
        self.0.borrow_mut().wanted = Some((i, false));
    }
    /// At the top, if there is enough after it.
    pub fn scroll_to_top_of_item(&self, i: usize) {
        self.0.borrow_mut().wanted = Some((i, true));
    }
}

/// Something a scroll bar can be put to.
pub trait Scrollable: Clone + 'static {
    /// How far it is from the start, how much is seen, and how much there is.
    fn extent(&self) -> [f32; 3];
    fn go(&self, to: f32);
}

impl Scrollable for ScrollHandle {
    fn extent(&self) -> [f32; 3] {
        let s = self.0.borrow();
        [-s.offset[1], s.rect[3], s.rect[3] + s.most[1]]
    }
    fn go(&self, to: f32) {
        let x = self.offset().x;
        self.set_offset(point(x, px(-to)));
    }
}

// ---------------------------------------------------------------- rows of one height

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollStrategy {
    Top,
    Center,
    Bottom,
    /// As little as it takes to see it whole.
    Nearest,
}

#[derive(Default, Debug)]
pub struct UniformListScrollState {
    pub base_handle: ScrollHandle,
    pub(crate) wanted: Option<(usize, Option<ScrollStrategy>)>,
}

#[derive(Clone, Default, Debug)]
pub struct UniformListScrollHandle(pub Rc<RefCell<UniformListScrollState>>);

impl UniformListScrollHandle {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn scroll_to_item(&self, i: usize, how: ScrollStrategy) {
        self.0.borrow_mut().wanted = Some((i, Some(how)));
    }
}

impl Scrollable for UniformListScrollHandle {
    fn extent(&self) -> [f32; 3] {
        self.0.borrow().base_handle.extent()
    }
    fn go(&self, to: f32) {
        self.0.borrow().base_handle.go(to);
    }
}

impl UniformListScrollState {
    /// Moves to the row that was asked for, now that everything is known.
    pub(crate) fn settle(&mut self, count: usize, row: f32) {
        let Some((i, Some(how))) = self.wanted.take() else { return };
        let mut s = self.base_handle.0.borrow_mut();
        let page = s.rect[3];
        let (top, now) = (row * i.min(count.saturating_sub(1)) as f32, -s.offset[1]);
        let (above, below) = (top < now, top + row > now + page);
        if !above && !below {
            return;
        }
        let to = match how {
            ScrollStrategy::Top => top,
            ScrollStrategy::Center => top + (row - page) / 2.0,
            ScrollStrategy::Bottom => top + row - page,
            ScrollStrategy::Nearest if above => top,
            ScrollStrategy::Nearest => top + row - page,
        };
        s.offset[1] = -to.max(0.0);
        s.glide = None;
        s.clamp();
    }
}

type MakeRows = Rc<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

pub(crate) struct RowsSpec {
    pub count: usize,
    pub make: MakeRows,
    pub handle: Option<UniformListScrollHandle>,
    pub over: Vec<Box<dyn UniformListDecoration>>,
    // Known while it is drawn.
    pub first: usize,
    pub rows: Vec<AnyElement>,
}

/// A list of any length, of rows that are as tall as the first one.
pub struct UniformList(pub(crate) Box<Node>);

pub fn uniform_list<R: IntoElement>(
    id: impl Into<ElementId>,
    count: usize,
    make: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<R> + 'static,
) -> UniformList {
    let make: MakeRows =
        Rc::new(move |r, w, cx| make(r, w, cx).into_iter().map(IntoElement::into_any_element).collect());
    let spec = RowsSpec { count, make, handle: None, over: Vec::new(), first: 0, rows: Vec::new() };
    let mut n = Node::new(Kind::Rows(Box::new(spec)));
    n.id = Some(id.into());
    n.act().scrolls = true;
    n.style.overflow = [None, Some(crate::style::Overflow::Scroll)];
    UniformList(n)
}

elements!(UniformList, List);

impl UniformList {
    fn spec(&mut self) -> &mut RowsSpec {
        match &mut self.0.kind {
            Kind::Rows(s) => s,
            _ => unreachable!("it is made with one"),
        }
    }
    pub fn track_scroll(mut self, handle: &UniformListScrollHandle) -> Self {
        self.0.act().scroll = Some(handle.0.borrow().base_handle.clone());
        self.spec().handle = Some(handle.clone());
        self
    }
    /// Something painted over the rows, that moves with them.
    pub fn with_decoration(mut self, d: impl UniformListDecoration + 'static) -> Self {
        self.spec().over.push(Box::new(d));
        self
    }
}

pub trait UniformListDecoration {
    /// `visible`: the rows in sight; `bounds`: the list's, moved with them.
    #[allow(clippy::too_many_arguments)]
    fn compute(
        &self,
        visible: Range<usize>,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        row_height: Pixels,
        count: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement;
}

// ---------------------------------------------------------------- rows of any height

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ListAlignment {
    #[default]
    Top,
    /// The end is what is seen first.
    Bottom,
}

/// The first row that is seen, and how much of it is not.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct ListOffset {
    pub item_ix: usize,
    pub offset_in_item: Pixels,
}

#[derive(Default)]
pub(crate) struct ListInner {
    heights: Vec<Option<f32>>,
    pub top: ListOffset,
    pub rect: [f32; 4],
    /// Above and below the rows.
    pub pads: [f32; 2],
    /// How far from the edges rows are made too.
    pub more: f32,
    width: f32,
    /// The rows that were made, and where they are.
    pub shown: Vec<(usize, [f32; 4])>,
    pub glide: Option<Glide>,
    alignment: ListAlignment,
}

impl ListInner {
    pub fn count(&self) -> usize {
        self.heights.len()
    }
    /// What the rows nobody has seen are expected to have.
    fn usual(&self) -> f32 {
        let (n, sum) = self.heights.iter().flatten().fold((0, 0.0), |(n, sum), h| (n + 1, sum + h));
        if n == 0 { 24.0 } else { sum / n as f32 }
    }
    pub fn known(&self, i: usize) -> Option<f32> {
        self.heights.get(i).copied().flatten()
    }
    pub fn learn(&mut self, i: usize, h: f32) {
        if let Some(x) = self.heights.get_mut(i) {
            *x = Some(h);
        }
    }
    /// With another width everything may be as tall as it was or not.
    pub fn set_width(&mut self, w: f32) {
        if (self.width - w).abs() > 0.01 {
            self.width = w;
            self.heights.fill(None);
        }
    }
    fn sum(&self, r: Range<usize>, usual: f32) -> f32 {
        self.heights[r].iter().map(|h| h.unwrap_or(usual)).sum()
    }
    /// From the start, how much is there, and how far it can go.
    pub fn extent(&self) -> [f32; 3] {
        let usual = self.usual();
        let i = self.top.item_ix.min(self.count());
        let at = self.sum(0..i, usual) + self.top.offset_in_item.0;
        let all = self.sum(0..self.count(), usual) + self.pads[0] + self.pads[1];
        [at, self.rect[3], all.max(self.rect[3])]
    }
    /// So far from the start.
    pub fn go(&mut self, to: f32) {
        let [_, page, all] = self.extent();
        let mut left = to.min(all - page).max(0.0);
        let usual = self.usual();
        for (i, h) in self.heights.iter().enumerate() {
            let h = h.unwrap_or(usual);
            if left < h || i + 1 == self.heights.len() {
                self.top = ListOffset { item_ix: i, offset_in_item: px(left) };
                return;
            }
            left -= h;
        }
        self.top = ListOffset::default();
    }
    pub fn scroll_by(&mut self, by: f32) {
        // Only what is close counts: what is far is a guess.
        let usual = self.usual();
        let (mut i, mut off) = (self.top.item_ix.min(self.count()), self.top.offset_in_item.0 + by);
        while off < 0.0 && i > 0 {
            i -= 1;
            off += self.heights[i].unwrap_or(usual);
        }
        while i + 1 < self.count() && off >= self.heights[i].unwrap_or(usual) {
            off -= self.heights[i].unwrap_or(usual);
            i += 1;
        }
        self.top = ListOffset { item_ix: i, offset_in_item: px(off.max(0.0)) };
        let [at, page, all] = self.extent();
        if at > all - page {
            self.go(all - page);
        }
    }
    pub fn advance(&mut self, now: u64) -> bool {
        let Some(g) = &mut self.glide else { return false };
        let (by, over) = g.step(now);
        self.scroll_by(-by[1]);
        let [at, page, all] = self.extent();
        let end = if by[1] > 0.0 { at <= 0.0 } else { at >= all - page - 0.01 };
        if over || (end && by[1] != 0.0) {
            self.glide = None;
        }
        self.glide.is_some()
    }
    pub fn can_move(&self, by: f32) -> bool {
        let [at, page, all] = self.extent();
        (by > 0.0 && at > 0.0) || (by < 0.0 && at < all - page - 0.01)
    }
}

#[derive(Clone)]
pub struct ListState(pub(crate) Rc<RefCell<ListInner>>);

impl ListState {
    /// `more`: how far from the edges rows are made too.
    pub fn new(count: usize, alignment: ListAlignment, more: Pixels) -> Self {
        let me = Self(Rc::new(RefCell::new(ListInner { alignment, more: more.0, ..ListInner::default() })));
        me.reset(count);
        me
    }
    /// Everything is new.
    pub fn reset(&self, count: usize) {
        let mut s = self.0.borrow_mut();
        s.heights = vec![None; count];
        s.top = match s.alignment {
            ListAlignment::Top => ListOffset::default(),
            ListAlignment::Bottom => ListOffset { item_ix: count, offset_in_item: px(0.0) },
        };
        s.shown.clear();
        s.glide = None;
    }
    /// Other rows instead of some.
    pub fn splice(&self, old: Range<usize>, count: usize) {
        let mut s = self.0.borrow_mut();
        let old = old.start.min(s.count())..old.end.min(s.count());
        s.heights.splice(old.clone(), std::iter::repeat_n(None, count));
        let top = &mut s.top;
        if top.item_ix >= old.end {
            top.item_ix = top.item_ix - old.len() + count;
        } else if top.item_ix >= old.start {
            *top = ListOffset { item_ix: old.start, offset_in_item: px(0.0) };
        }
        s.shown.clear();
    }
    /// These may have another height.
    pub fn remeasure_items(&self, r: Range<usize>) {
        let mut s = self.0.borrow_mut();
        let to = r.end.min(s.count());
        s.heights[r.start.min(to)..to].fill(None);
    }
    pub fn item_count(&self) -> usize {
        self.0.borrow().count()
    }
    pub fn logical_scroll_top(&self) -> ListOffset {
        self.0.borrow().top
    }
    pub fn scroll_to(&self, to: ListOffset) {
        let mut s = self.0.borrow_mut();
        let last = s.count();
        s.top = if to.item_ix >= last { ListOffset { item_ix: last, offset_in_item: px(0.0) } } else { to };
        s.glide = None;
    }
    /// More than zero, towards the end.
    pub fn scroll_by(&self, by: Pixels) {
        self.0.borrow_mut().scroll_by(by.0);
    }
    /// As little as it takes to see it whole.
    pub fn scroll_to_reveal_item(&self, i: usize) {
        let mut s = self.0.borrow_mut();
        let usual = s.usual();
        let i = i.min(s.count().saturating_sub(1));
        let from = s.sum(0..i, usual);
        let to = from + s.known(i).unwrap_or(usual);
        let [at, page, _] = s.extent();
        if from < at {
            s.go(from);
        } else if to > at + page {
            s.go(to - page);
        }
    }
    pub fn viewport_bounds(&self) -> Bounds<Pixels> {
        Bounds::of(self.0.borrow().rect)
    }
    /// Where a row is, if it was made.
    pub fn bounds_for_item(&self, i: usize) -> Option<Bounds<Pixels>> {
        let s = self.0.borrow();
        s.shown.iter().find(|x| x.0 == i).map(|x| Bounds::of(x.1))
    }
    pub fn item_is_above_viewport(&self, i: usize) -> Option<bool> {
        let s = self.0.borrow();
        if s.shown.is_empty() {
            return None;
        }
        Some(match s.shown.iter().find(|x| x.0 == i) {
            Some((_, [_, y, _, h])) => y + h <= s.rect[1],
            None => i < s.top.item_ix,
        })
    }
}

impl Scrollable for ListState {
    fn extent(&self) -> [f32; 3] {
        self.0.borrow().extent()
    }
    fn go(&self, to: f32) {
        let mut s = self.0.borrow_mut();
        s.glide = None;
        s.go(to);
    }
}

type MakeRow = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

pub(crate) struct ListSpec {
    pub state: ListState,
    pub make: MakeRow,
    pub rows: Vec<AnyElement>,
}

/// A list of rows of any height.
pub struct List(pub(crate) Box<Node>);

pub fn list(state: ListState, make: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static) -> List {
    let spec = ListSpec { state, make: Rc::new(make), rows: Vec::new() };
    let mut n = Node::new(Kind::List(Box::new(spec)));
    n.act().scrolls = true;
    n.style.overflow = [None, Some(crate::style::Overflow::Scroll)];
    List(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(heights: &[f32]) -> ListInner {
        let mut s = ListInner { rect: [0.0, 0.0, 100.0, 50.0], ..ListInner::default() };
        s.heights = heights.iter().map(|h| Some(*h)).collect();
        s
    }

    #[test]
    fn a_list_moves_by_what_its_rows_have() {
        let mut s = known(&[20.0, 30.0, 40.0, 10.0]);
        assert_eq!(s.extent(), [0.0, 50.0, 100.0]);
        s.scroll_by(35.0);
        assert_eq!(s.top, ListOffset { item_ix: 1, offset_in_item: px(15.0) });
        s.scroll_by(-20.0);
        assert_eq!(s.top, ListOffset { item_ix: 0, offset_in_item: px(15.0) });
        s.scroll_by(500.0);
        assert_eq!(s.extent()[0], 50.0);
        assert!(!s.can_move(-1.0) && s.can_move(1.0));
        s.scroll_by(-500.0);
        assert_eq!(s.top, ListOffset::default());
    }

    #[test]
    fn the_wheel_adds_up() {
        let mut s = Scroll { most: [0.0, 500.0], rect: [0.0, 0.0, 10.0, 10.0], ..Scroll::default() };
        push(&mut s.glide, [0.0, -100.0], 0);
        assert!(s.advance(20_000_000));
        let there = s.offset[1];
        assert!(there < -20.0 && there > -100.0, "{there}");
        push(&mut s.glide, [0.0, -100.0], 20_000_000);
        while s.advance(900_000_000) {}
        assert!((s.offset[1] + 200.0).abs() < 0.01, "{}", s.offset[1]);
        // Nothing past the end.
        push(&mut s.glide, [0.0, -1000.0], 0);
        while s.advance(900_000_000) {}
        assert_eq!(s.offset[1], -500.0);
        assert!(!s.can_move([0.0, -1.0]) && s.can_move([0.0, 1.0]));
    }

    #[test]
    fn a_row_is_brought_into_sight() {
        let mut s = UniformListScrollState::default();
        {
            let mut b = s.base_handle.0.borrow_mut();
            (b.rect, b.most) = ([0.0, 0.0, 10.0, 100.0], [0.0, 900.0]);
        }
        let mut go = |i, how| {
            s.wanted = Some((i, Some(how)));
            s.settle(100, 10.0);
            -s.base_handle.0.borrow().offset[1]
        };
        assert_eq!(go(5, ScrollStrategy::Top), 0.0, "it is seen already");
        assert_eq!(go(20, ScrollStrategy::Nearest), 110.0);
        assert_eq!(go(3, ScrollStrategy::Nearest), 30.0);
        assert_eq!(go(50, ScrollStrategy::Top), 500.0);
        assert_eq!(go(99, ScrollStrategy::Top), 900.0);
        assert_eq!(go(50, ScrollStrategy::Center), 455.0);
    }
}
