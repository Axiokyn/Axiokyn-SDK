//! Where every element goes: rows and columns that share what is left
//! (flexbox), things one under the other, and simple grids.
//!
//! The sizes written by the app are first taken to whole pixels of the screen,
//! so equal things are equal wherever they end up.

use crate::element::{AnyElement, Kind, Node};
use crate::geometry::{Corners, Edges, Length};
use crate::style::{Align, Direction, Display, Overflow, StyleRefinement};
use crate::text::Texts;

/// The room there is for something.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Room {
    Of(f32),
    /// As little as it can do with.
    Least,
    /// As much as it wants.
    Any,
}

impl Room {
    fn less(self, by: f32) -> Self {
        match self {
            Self::Of(v) => Self::Of((v - by).max(0.0)),
            r => r,
        }
    }
    fn within(self, min: Option<f32>, max: Option<f32>) -> Self {
        match self {
            Self::Of(v) => Self::Of(clamp(v, min, max)),
            r => r,
        }
    }
    pub fn known(self) -> Option<f32> {
        match self {
            Self::Of(v) => Some(v),
            _ => None,
        }
    }
}

type Known = [Option<f32>; 2];

#[derive(Clone, Copy, PartialEq)]
struct Ask {
    /// Width and height, if someone has decided them.
    known: Known,
    /// The inside of the one around it, for the sizes that are a part of it.
    around: Known,
    room: [Room; 2],
    /// Its own width (0) or height (1) says nothing: the one of its content.
    content: Option<usize>,
}

/// What comes out of all this for an element.
#[derive(Clone, Default)]
pub(crate) struct Flow {
    /// From the corner of the one it is in.
    pub at: [f32; 2],
    pub size: [f32; 2],
    /// In the window, on whole pixels.
    pub rect: [f32; 4],
    asked: Vec<(Ask, [f32; 2])>,
    /// What its style says, and with what around it.
    said: Option<(Known, Shape)>,
}

pub(crate) struct Layout<'a> {
    texts: &'a mut Texts,
    /// Pixels of the screen in a unit.
    scale: f32,
    /// To use again: there is one for each row that is being done.
    spare: Vec<Vec<Item>>,
}

/// `ceil`, that not every processor has: it would be a call each time.
#[inline]
pub(crate) fn up(v: f32) -> f32 {
    // From here on there are no fractions (and what is no number stays so).
    if v.abs() < 8_388_608.0 {
        let whole = v as i32 as f32;
        if whole < v { whole + 1.0 } else { whole }
    } else {
        v
    }
}

/// To the closest pixel; the ones in the middle, to zero.
#[inline]
pub(crate) fn snap(v: f32, scale: f32) -> f32 {
    let p = v * scale;
    up(p.abs() - 0.5).max(0.0).copysign(p) / scale
}

/// The same for lines, that never disappear.
pub(crate) fn snap_line(v: f32, scale: f32) -> f32 {
    if v <= 0.0 { 0.0 } else { snap(v, scale).max(1.0 / scale) }
}

fn clamp(v: f32, min: Option<f32>, max: Option<f32>) -> f32 {
    let v = max.map_or(v, |m| v.min(m));
    min.map_or(v, |m| v.max(m))
}

/// The start and the end of each direction.
type Sides = [[f32; 2]; 2];

fn both(s: &Sides, axis: usize) -> f32 {
    s[axis][0] + s[axis][1]
}

/// What a style says once it is known what is around.
#[derive(Clone, Copy)]
struct Shape {
    size: Known,
    min: Known,
    max: Known,
    margin: Sides,
    /// Padding and border.
    edges: Sides,
    /// Nothing in it is a part of what is around.
    fixed: bool,
}

impl Shape {
    /// The sizes that are said: by whoever asks, or by itself.
    fn known(&self, ask: &Ask) -> Known {
        let own = |axis: usize| {
            let v = self.size[axis].filter(|_| ask.content != Some(axis))?;
            Some(clamp(v, self.min[axis], self.max[axis]).max(both(&self.edges, axis)))
        };
        [0, 1].map(|a| ask.known[a].or_else(|| own(a)))
    }
}

/// Things that go together, when they do not all fit in one line.
struct Line {
    items: std::ops::Range<usize>,
    height: f32,
    /// Of what the letters stand on, from its top.
    base: f32,
}

impl Line {
    fn of(items: std::ops::Range<usize>) -> Self {
        Self { items, height: 0.0, base: 0.0 }
    }
}

struct Item {
    index: usize,
    shape: Shape,
    /// Padding and border, along the line.
    edge: f32,
    align: Align,
    grow: f32,
    shrink: f32,
    basis: f32,
    /// The least it can be along the line.
    least: f32,
    /// It is not known yet: only that it is not more than its basis, which is
    /// enough unless it has to shrink.
    unsure: bool,
    scrolls: bool,
    /// Along the line, and across it.
    size: [f32; 2],
    at: [f32; 2],
    settled: bool,
    /// How far from what it wanted it was stopped.
    stopped: f32,
}

impl Item {
    fn margin(&self, axis: usize) -> f32 {
        both(&self.shape.margin, axis)
    }
}

/// It depends on what is around.
fn is_part(l: &crate::DefiniteLength) -> bool {
    !matches!(l, crate::DefiniteLength::Px(_))
}

pub(crate) fn children(kind: &mut Kind) -> Option<&mut Vec<AnyElement>> {
    match kind {
        Kind::Box(c) | Kind::Anchored { children: c, .. } => Some(c),
        _ => None,
    }
}

impl<'a> Layout<'a> {
    pub fn new(texts: &'a mut Texts, scale: f32) -> Self {
        Self { texts, scale, spare: Vec::new() }
    }

    fn length(&self, l: Option<Length>, whole: Option<f32>) -> Option<f32> {
        match l? {
            Length::Definite(crate::DefiniteLength::Px(v)) => Some(snap(v, self.scale)),
            l => l.of(whole),
        }
    }

    pub fn borders(&self, s: &StyleRefinement) -> Sides {
        let Edges { top, right, bottom, left } = s.border;
        let v = |v: Option<f32>| snap_line(v.unwrap_or(0.0), self.scale);
        [[v(left), v(right)], [v(top), v(bottom)]]
    }
    pub fn paddings(&self, s: &StyleRefinement, width: Option<f32>) -> Sides {
        let Edges { top, right, bottom, left } = s.padding;
        let v = |v: Option<crate::DefiniteLength>| {
            self.length(v.map(Length::Definite), Some(width.unwrap_or(0.0))).unwrap_or(0.0)
        };
        [[v(left), v(right)], [v(top), v(bottom)]]
    }
    fn shape(&self, n: &mut Node, around: Known) -> Shape {
        if let Some((known, shape)) = &n.flow.said
            && (shape.fixed || *known == around)
        {
            return *shape;
        }
        let shape = self.shape_of(&n.style, around);
        n.flow.said = Some((around, shape));
        shape
    }
    fn shape_of(&self, s: &StyleRefinement, around: Known) -> Shape {
        let (b, p) = (self.borders(s), self.paddings(s, around[0]));
        let each = |l: [Option<Length>; 2]| [self.length(l[0], around[0]), self.length(l[1], around[1])];
        let Edges { top, right, bottom, left } = s.margin;
        let m = |v| self.length(v, Some(around[0].unwrap_or(0.0))).unwrap_or(0.0);
        let lengths = [s.size[0], s.size[1], s.min[0], s.min[1], s.max[0], s.max[1], top, right, bottom, left];
        let pads = [s.padding.top, s.padding.right, s.padding.bottom, s.padding.left];
        Shape {
            size: each(s.size),
            min: each(s.min),
            max: each(s.max),
            margin: [[m(left), m(right)], [m(top), m(bottom)]],
            edges: [0, 1].map(|a| [b[a][0] + p[a][0], b[a][1] + p[a][1]]),
            fixed: !lengths.into_iter().flatten().any(|l| matches!(l, Length::Definite(l) if is_part(&l)))
                && !pads.into_iter().flatten().any(|l| is_part(&l)),
        }
    }

    /// The size of something with nothing around it but this room.
    pub fn measure(&mut self, n: &mut Node, room: [Room; 2]) -> [f32; 2] {
        let around = room.map(Room::known);
        let mut known = [None; 2];
        // One that is no row nor column takes all the width there is.
        if n.style.display.unwrap_or_default() == Display::Block && !matches!(n.kind, Kind::Text { .. }) {
            let s = self.shape(n, around);
            let all = around[0].map(|w| w - both(&s.margin, 0));
            known[0] = s.size[0].or(all).map(|w| clamp(w, s.min[0], s.max[0]).max(0.0));
        }
        self.ask(n, Ask { known, around, room, content: None })
    }

    /// Puts everything that is in it, now that its size is known.
    pub fn lay(&mut self, n: &mut Node, size: [f32; 2], around: Known) {
        n.flow.size = size;
        let ask = Ask { known: size.map(Some), around, room: size.map(Room::Of), content: None };
        self.run(n, &ask, true);
    }

    fn ask(&mut self, n: &mut Node, mut ask: Ask) -> [f32; 2] {
        if let [Some(w), Some(h)] = ask.known {
            return [w, h];
        }
        // The same thing is asked in many ways: what makes no difference here
        // is taken off, so what was found out is found again.
        let is_text = matches!(n.kind, Kind::Text { .. });
        if is_text {
            (ask.around, ask.content) = ([None; 2], None);
        } else {
            let shape = self.shape(n, ask.around);
            ask.known = shape.known(&ask);
            if let [Some(w), Some(h)] = ask.known {
                return [w, h];
            }
            if shape.fixed {
                ask.around = [None; 2];
            }
            // (it had said none)
            ask.content = ask.content.filter(|a| shape.size[*a].is_some());
        }
        for a in 0..2 {
            if ask.known[a].is_some() || (a == 1 && is_text) {
                ask.room[a] = Room::Any;
            }
        }
        if let Some((_, size)) = n.flow.asked.iter().find(|(a, _)| *a == ask) {
            return *size;
        }
        let size = self.run(n, &ask, false);
        n.flow.asked.push((ask, size));
        size
    }

    fn run(&mut self, n: &mut Node, ask: &Ask, lay: bool) -> [f32; 2] {
        if let Kind::Text { text, .. } = &n.kind {
            return match ask.known {
                [Some(w), Some(h)] => [w, h],
                [w, h] => {
                    let size = self.texts.measure(text, &n.text, w.or(ask.room[0].known()), self.scale);
                    [w.unwrap_or(size[0]), h.unwrap_or(size[1])]
                }
            };
        }
        let shape = self.shape(n, ask.around);
        let edges = shape.edges;
        let Node { style, kind, .. } = n;
        let known = shape.known(ask);
        if let ([Some(w), Some(h)], false) = (known, lay) {
            return [w, h];
        }
        let room = [0, 1].map(|a| ask.room[a].within(shape.min[a], shape.max[a]).less(both(&edges, a)));
        let content = match kind {
            Kind::Box(_) | Kind::Anchored { .. } => {
                let mut frame = Frame { style, known, edges, room, limits: [shape.min, shape.max] };
                let Some(children) = children(kind) else { return [0.0; 2] };
                match frame.style.display.unwrap_or_default() {
                    Display::Flex => self.flex(&frame, children, lay),
                    Display::Block => self.block(&frame, children, lay),
                    Display::Grid => {
                        // The columns need to know how wide all of it is.
                        frame.known[0] = known[0].or(ask.room[0].known());
                        self.grid(&frame, children, lay)
                    }
                }
            }
            Kind::Img { source, .. } => crate::picture::natural_size(source).map(|v| v / self.scale.max(1.0)),
            _ => [0.0; 2],
        };
        [0, 1].map(|a| {
            let v = content[a] + both(&edges, a);
            known[a].unwrap_or_else(|| clamp(v, shape.min[a], shape.max[a]).max(both(&edges, a)))
        })
    }

    /// Things in a line, or in some. The size of the content.
    fn flex(&mut self, f: &Frame, children: &mut [AnyElement], lay: bool) -> [f32; 2] {
        let mut items = self.spare.pop().unwrap_or_default();
        let size = self.flex_with(&mut items, f, children, lay);
        items.clear();
        self.spare.push(items);
        size
    }

    fn flex_with(&mut self, items: &mut Vec<Item>, f: &Frame, children: &mut [AnyElement], lay: bool) -> [f32; 2] {
        let main = if f.style.direction == Some(Direction::Column) { 1 } else { 0 };
        let cross = 1 - main;
        let wraps = f.style.wrap == Some(true);
        let inner = f.inner();
        let gap = [0, 1].map(|a| self.length(f.style.gap[a].map(Length::Definite), inner[a]).unwrap_or(0.0));
        let room = [0, 1].map(|a| inner[a].map_or(f.room[a], Room::Of));

        for (index, c) in children.iter_mut().enumerate() {
            if c.0.style.absolute != Some(true) {
                items.push(self.item((index, &mut c.0), f, inner, room, main, false));
            }
        }

        // The lines.
        let (mut one, mut some) = ([Line::of(0..items.len())], Vec::new());
        let outer = |i: &Item| clamp(i.basis, Some(i.least), i.shape.max[main]).max(i.edge) + i.margin(main);
        let lines: &mut [Line] = match room[main] {
            Room::Of(most) if wraps => {
                let (mut from, mut length) = (0, 0.0);
                for (i, item) in items.iter().enumerate() {
                    let own = outer(item);
                    if i > from && length + gap[main] + own > most + 0.01 {
                        some.push(Line::of(from..i));
                        (from, length) = (i, own);
                    } else {
                        length += own + if i > from { gap[main] } else { 0.0 };
                    }
                }
                some.push(Line::of(from..items.len()));
                &mut some
            }
            Room::Least if wraps => {
                some.extend((0..items.len()).map(|i| Line::of(i..i + 1)));
                &mut some
            }
            _ => &mut one,
        };

        let gaps = |n: usize, g: f32| g * n.saturating_sub(1) as f32;
        let length = match inner[main] {
            Some(v) => v,
            None => {
                let mut longest = 0.0f32;
                for l in lines.iter() {
                    let mut sum = gaps(l.items.len(), gap[main]);
                    for item in &items[l.items.clone()] {
                        sum += match room[main] {
                            Room::Of(_) => self.fitting(item, main),
                            Room::Least if wraps => self.fitting(item, main),
                            _ => self.contribution(item, &mut children[item.index].0, f, inner, room, main),
                        };
                    }
                    longest = longest.max(sum);
                }
                if let (true, Room::Of(v)) = (lines.len() > 1, room[main]) {
                    longest = longest.max(v);
                }
                let edges = both(&f.edges, main);
                (clamp(longest + edges, f.limits[0][main], f.limits[1][main]) - edges).max(0.0)
            }
        };
        for l in lines.iter() {
            let (line, room_for_all) = (&mut items[l.items.clone()], length - gaps(l.items.len(), gap[main]));
            if line.iter().map(|i| i.size[0] + i.margin(main)).sum::<f32>() > room_for_all {
                for i in line.iter_mut().filter(|i| i.unsure && i.shrink > 0.0) {
                    *i = self.item((i.index, &mut children[i.index].0), f, inner, room, main, true);
                }
            }
            stretch_line(line, room_for_all, main);
        }
        let inner = if main == 0 { [Some(length), inner[1]] } else { [inner[0], Some(length)] };

        // Across: each one, and then the lines.
        for item in items.iter_mut() {
            let s = &item.shape;
            let own = s.size[cross].map(|v| clamp(v, s.min[cross], s.max[cross]));
            item.size[1] = match own {
                Some(v) => v,
                None => {
                    let mut known = [None; 2];
                    known[main] = Some(item.size[0]);
                    let mut r = room;
                    r[main] = Room::Of(length);
                    r[cross] = room[cross].less(item.margin(cross)).within(s.min[cross], s.max[cross]);
                    let ask = Ask { known, around: inner, room: r, content: None };
                    clamp(self.ask(&mut children[item.index].0, ask)[cross], s.min[cross], s.max[cross])
                }
            };
        }
        for l in lines.iter_mut() {
            let mut height = 0.0f32;
            let (mut above, mut below) = (0.0f32, 0.0f32);
            for item in &items[l.items.clone()] {
                let all = item.size[1] + item.margin(cross);
                if item.align == Align::Baseline && main == 0 {
                    let up = baseline(&children[item.index].0, item.size[1]) + item.shape.margin[cross][0];
                    (above, below) = (above.max(up), below.max(all - up));
                } else {
                    height = height.max(all);
                }
            }
            (l.height, l.base) = (height.max(above + below), above);
        }
        let content = lines.iter().map(|l| l.height).sum::<f32>() + gaps(lines.len(), gap[cross]);
        let across = inner[cross].unwrap_or_else(|| {
            let edges = both(&f.edges, cross);
            (clamp(content + edges, f.limits[0][cross], f.limits[1][cross]) - edges).max(0.0)
        });
        if !wraps {
            // There is only one, and it takes everything.
            lines.iter_mut().for_each(|l| l.height = across);
        } else if !lines.is_empty() && across > content {
            let more = (across - content) / lines.len() as f32;
            lines.iter_mut().for_each(|l| l.height += more);
        }

        if !lay {
            let used = if inner[cross].is_some() || !wraps { across } else { content };
            return if main == 0 { [length, used] } else { [used, length] };
        }

        let start = [f.edges[0][0], f.edges[1][0]];
        let justify = f.style.justify.unwrap_or(Align::Start);
        let mut down = start[cross];
        for Line { items: l, height, base } in lines.iter() {
            let line = &mut items[l.clone()];
            let used: f32 = line.iter().map(|i| i.size[0] + i.margin(main)).sum::<f32>() + gaps(line.len(), gap[main]);
            let left = length - used;
            let (mut at, between) = match justify {
                Align::Center => (left / 2.0, 0.0),
                Align::End => (left, 0.0),
                Align::Between if line.len() > 1 => (0.0, left.max(0.0) / (line.len() - 1) as f32),
                _ => (0.0, 0.0),
            };
            at += start[main];
            for item in line {
                let s = &item.shape;
                let margins = item.margin(cross);
                if item.align == Align::Stretch && s.size[cross].is_none() {
                    item.size[1] = clamp((height - margins).max(0.0), s.min[cross], s.max[cross]);
                }
                let free = height - item.size[1] - margins;
                let off = match item.align {
                    Align::Center => free / 2.0,
                    Align::End => free,
                    Align::Baseline if main == 0 => {
                        base - baseline(&children[item.index].0, item.size[1]) - s.margin[cross][0]
                    }
                    _ => 0.0,
                };
                item.at = [at + s.margin[main][0], down + off + s.margin[cross][0]];
                at += item.size[0] + item.margin(main) + gap[main] + between;
            }
            down += height + gap[cross];
        }
        for item in items.iter() {
            let n = &mut children[item.index].0;
            let turn = |v: [f32; 2]| if main == 0 { v } else { [v[1], v[0]] };
            self.put(n, turn(item.at), turn(item.size), inner);
        }

        // The ones that are out of the line go where they say, or where they
        // would be if they were alone in it.
        let size = [0, 1].map(|a| inner[a].unwrap_or(across));
        let along = |align: Align, axis: usize, own: f32| match align {
            Align::Center => (size[axis] - own) / 2.0,
            Align::End => size[axis] - own,
            _ => 0.0,
        };
        for c in children.iter_mut().filter(|c| c.0.style.absolute == Some(true)) {
            let align = c.0.style.own.or(f.style.items).unwrap_or(Align::Stretch);
            self.put_absolute(&mut c.0, f, size, |axis, own| {
                start[axis] + if axis == main { along(justify, axis, own) } else { along(align, axis, own) }
            });
        }
        size
    }

    /// `certain`: the least it can be has to be known.
    fn item(
        &mut self,
        (index, n): (usize, &mut Node),
        f: &Frame,
        inner: Known,
        room: [Room; 2],
        main: usize,
        certain: bool,
    ) -> Item {
        let cross = 1 - main;
        let shape = self.shape(n, inner);
        let align = n.style.own.or(f.style.items).unwrap_or(Align::Stretch);
        let edge = both(&shape.edges, main);
        let (min, max) = (shape.min[main], shape.max[main]);
        let across = room[cross].less(both(&shape.margin, cross));
        let ask = |along: Room| {
            let mut ask = Ask { known: [None; 2], around: inner, room, content: Some(main) };
            ask.known[cross] = match shape.size[cross] {
                Some(v) => Some(clamp(v, shape.min[cross], shape.max[cross])),
                None if align == Align::Stretch => across.known().map(|v| clamp(v, shape.min[cross], shape.max[cross])),
                None => None,
            };
            ask.room[cross] = across.within(shape.min[cross], shape.max[cross]);
            ask.room[main] = along;
            ask
        };

        let said = match n.style.basis {
            Some(b @ Length::Definite(_)) => self.length(Some(b), inner[main]),
            _ => shape.size[main],
        };
        let basis = said.unwrap_or_else(|| {
            let along = if room[main] == Room::Least { Room::Least } else { Room::Any };
            self.ask(n, ask(along))[main]
        });
        let scrolls = n.overflow()[main] != Overflow::Visible;
        let as_it_says = matches!(n.style.basis, Some(Length::Definite(_)));
        let unsure = !certain && min.is_none() && max.is_none() && !scrolls && !as_it_says;
        let least = match min {
            Some(v) => v,
            None if scrolls || unsure => 0.0,
            None => {
                let least = self.ask(n, ask(Room::Least))[main];
                least.min(shape.size[main].unwrap_or(f32::MAX)).min(max.unwrap_or(f32::MAX))
            }
        };
        let basis = basis.max(edge);
        Item {
            index,
            edge,
            align,
            grow: n.style.grow.unwrap_or(0.0),
            shrink: n.style.shrink.unwrap_or(1.0),
            basis,
            least: least.max(edge),
            unsure,
            scrolls,
            size: [clamp(basis, Some(least), max).max(edge), 0.0],
            at: [0.0; 2],
            settled: false,
            stopped: 0.0,
            shape,
        }
    }

    /// What it adds to a line that can be this long at most.
    fn fitting(&self, i: &Item, main: usize) -> f32 {
        (clamp(i.basis, i.shape.min[main], None) + i.margin(main)).max(i.edge)
    }

    /// What it adds to a line that is as long as its things want.
    fn contribution(&mut self, i: &Item, n: &mut Node, f: &Frame, inner: Known, room: [Room; 2], main: usize) -> f32 {
        let cross = 1 - main;
        let s = &i.shape;
        let wanted = if main == 0 { i.basis.max(s.size[0].unwrap_or(0.0)) } else { i.basis };
        let mut min = i.least;
        if i.shrink == 0.0 {
            min = min.max(wanted);
        }
        let max = s.max[main].unwrap_or(f32::MAX).min(if i.grow == 0.0 { wanted } else { f32::MAX });
        let margin = i.margin(main);
        if let Some(size) = s.size[main].filter(|v| max <= min || max <= *v) {
            return size.min(max).max(min) + margin;
        }
        if max <= min {
            return min + margin;
        }
        if i.scrolls {
            return i.basis + margin;
        }
        if let Some(size) = s.size[main] {
            return clamp(size.max(i.edge) + margin, s.min[main], s.max[main]);
        }
        let mut ask = Ask { known: [None; 2], around: inner, room, content: None };
        let across = room[cross].less(i.margin(cross));
        ask.known[cross] = match s.size[cross] {
            Some(v) => Some(clamp(v, s.min[cross], s.max[cross])),
            None if i.align == Align::Stretch && inner[cross].is_some() => {
                across.known().map(|v| clamp(v, s.min[cross], s.max[cross]))
            }
            None => None,
        };
        ask.room[cross] = across.within(s.min[cross], s.max[cross]);
        let _ = f;
        let own = self.ask(n, ask)[main].max(i.basis);
        clamp(own + margin, s.min[main], s.max[main])
    }

    /// One under the other.
    fn block(&mut self, f: &Frame, children: &mut [AnyElement], lay: bool) -> [f32; 2] {
        let mut inner = f.inner();
        let width = match inner[0] {
            Some(w) => w,
            None => {
                let mut widest = 0.0f32;
                for c in children.iter_mut().filter(|c| c.0.style.absolute != Some(true)) {
                    let s = self.shape(&mut c.0, inner);
                    let margins = both(&s.margin, 0);
                    let own = match s.size[0] {
                        Some(w) => clamp(w, s.min[0], s.max[0]),
                        None => {
                            let room = [f.room[0].less(margins), Room::Any];
                            let ask = Ask { known: [None; 2], around: inner, room, content: None };
                            clamp(self.ask(&mut c.0, ask)[0], s.min[0], s.max[0])
                        }
                    };
                    widest = widest.max(own + margins);
                }
                let edges = both(&f.edges, 0);
                (clamp(widest + edges, f.limits[0][0], f.limits[1][0]) - edges).max(0.0)
            }
        };
        inner[0] = Some(width);
        let start = [f.edges[0][0], f.edges[1][0]];
        let mut down = start[1];
        let mut alone = Vec::new();
        for (i, c) in children.iter_mut().enumerate() {
            if c.0.style.absolute == Some(true) {
                alone.push((i, down));
                continue;
            }
            let s = self.shape(&mut c.0, inner);
            let w = clamp(s.size[0].unwrap_or(width - both(&s.margin, 0)), s.min[0], s.max[0]).max(0.0);
            let known = [Some(w), s.size[1].map(|h| clamp(h, s.min[1], s.max[1]))];
            let ask = Ask { known, around: inner, room: [Room::Of(w), Room::Any], content: None };
            let h = clamp(self.ask(&mut c.0, ask)[1], s.min[1], s.max[1]);
            if lay {
                self.put(&mut c.0, [start[0] + s.margin[0][0], down + s.margin[1][0]], [w, h], inner);
            }
            down += h + both(&s.margin, 1);
        }
        let size = [width, inner[1].unwrap_or(down - start[1])];
        if lay {
            for (i, down) in alone {
                self.put_absolute(&mut children[i].0, f, size, |axis, _| if axis == 0 { start[0] } else { down });
            }
        }
        size
    }

    /// Columns that are all the same.
    fn grid(&mut self, f: &Frame, children: &mut [AnyElement], lay: bool) -> [f32; 2] {
        let mut inner = f.inner();
        let columns = f.style.columns.unwrap_or(1).max(1) as usize;
        let gap = [0, 1].map(|a| self.length(f.style.gap[a].map(Length::Definite), inner[a]).unwrap_or(0.0));
        let width = inner[0].unwrap_or(0.0);
        inner[0] = Some(width);
        let each = ((width - gap[0] * (columns - 1) as f32) / columns as f32).max(0.0);
        let own: Vec<usize> = (0..children.len()).filter(|i| children[*i].0.style.absolute != Some(true)).collect();
        let mut heights = Vec::new();
        for row in own.chunks(columns) {
            let mut height = 0.0f32;
            for i in row {
                let n = &mut children[*i].0;
                let s = self.shape(n, [Some(each), None]);
                let w = clamp(s.size[0].unwrap_or(each - both(&s.margin, 0)), s.min[0], s.max[0]);
                let known = [Some(w), s.size[1].map(|h| clamp(h, s.min[1], s.max[1]))];
                let ask = Ask { known, around: [Some(each), None], room: [Room::Of(w), Room::Any], content: None };
                height = height.max(clamp(self.ask(n, ask)[1], s.min[1], s.max[1]) + both(&s.margin, 1));
            }
            heights.push(height);
        }
        let content = heights.iter().sum::<f32>() + gap[1] * heights.len().saturating_sub(1) as f32;
        if let Some(h) = inner[1].filter(|h| *h > content && !heights.is_empty()) {
            let more = (h - content) / heights.len() as f32;
            heights.iter_mut().for_each(|v| *v += more);
        }
        let size = [width, inner[1].unwrap_or(content)];
        if !lay {
            return size;
        }
        let start = [f.edges[0][0], f.edges[1][0]];
        let mut down = start[1];
        for (row, height) in own.chunks(columns).zip(&heights) {
            for (k, i) in row.iter().enumerate() {
                let n = &mut children[*i].0;
                let around = [Some(each), Some(*height)];
                let s = self.shape(n, around);
                let own = [each, *height];
                let size = [0, 1]
                    .map(|a| clamp(s.size[a].unwrap_or(own[a] - both(&s.margin, a)), s.min[a], s.max[a]).max(0.0));
                let at = [start[0] + (each + gap[0]) * k as f32 + s.margin[0][0], down + s.margin[1][0]];
                self.put(n, at, size, around);
            }
            down += height + gap[1];
        }
        for c in children.iter_mut().filter(|c| c.0.style.absolute == Some(true)) {
            self.put_absolute(&mut c.0, f, size, |axis, _| start[axis]);
        }
        size
    }

    /// In its place, moved by what it says.
    fn put(&mut self, n: &mut Node, at: [f32; 2], size: [f32; 2], around: Known) {
        self.lay(n, size, around);
        let Edges { top, right, bottom, left } = n.style.inset;
        let by =
            |from, to, whole| self.length(from, whole).or_else(|| self.length(to, whole).map(|v| -v)).unwrap_or(0.0);
        n.flow.at = [at[0] + by(left, right, around[0]), at[1] + by(top, bottom, around[1])];
    }

    /// Out of the line, from the borders of the one it is in.
    fn put_absolute(&mut self, n: &mut Node, f: &Frame, size: [f32; 2], alone: impl Fn(usize, f32) -> f32) {
        let border = self.borders(f.style);
        let area = [0, 1].map(|a| size[a] + both(&f.edges, a) - both(&border, a));
        let around = area.map(Some);
        let s = self.shape(n, around);
        let Edges { top, right, bottom, left } = n.style.inset;
        let inset = [
            [self.length(left, around[0]), self.length(right, around[0])],
            [self.length(top, around[1]), self.length(bottom, around[1])],
        ];
        let known = [0, 1].map(|a| {
            let between = match inset[a] {
                [Some(from), Some(to)] => Some((area[a] - from - to - both(&s.margin, a)).max(0.0)),
                _ => None,
            };
            s.size[a].or(between).map(|v| clamp(v, s.min[a], s.max[a]))
        });
        let room = [0, 1].map(|a| Room::Of(clamp(area[a], s.min[a], s.max[a])));
        let own = self.ask(n, Ask { known, around, room, content: None });
        let own = [0, 1].map(|a| clamp(own[a], s.min[a], s.max[a]));
        self.lay(n, own, around);
        n.flow.at = [0, 1].map(|a| match inset[a] {
            [Some(from), _] => border[a][0] + from + s.margin[a][0],
            [_, Some(to)] => border[a][0] + area[a] - to - own[a] - s.margin[a][1],
            _ => alone(a, own[a] + both(&s.margin, a)) + s.margin[a][0],
        });
    }
}

/// The one things are being put in.
struct Frame<'a> {
    style: &'a StyleRefinement,
    known: Known,
    edges: Sides,
    /// For its content.
    room: [Room; 2],
    /// The least and the most it can be.
    limits: [Known; 2],
}

impl Frame<'_> {
    fn inner(&self) -> Known {
        [0, 1].map(|a| self.known[a].map(|v| (v - both(&self.edges, a)).max(0.0)))
    }
}

/// Shares what is left of a line, or what is missing, between its items.
fn stretch_line(items: &mut [Item], room: f32, main: usize) {
    let outer = |i: &Item| i.size[0] + i.margin(main);
    let grows = items.iter().map(outer).sum::<f32>() < room;
    for i in items.iter_mut() {
        let factor = if grows { i.grow } else { i.shrink };
        i.settled = factor == 0.0 || (grows && i.basis > i.size[0]) || (!grows && i.basis < i.size[0]);
    }
    let taken = |items: &[Item]| -> f32 {
        items.iter().map(|i| if i.settled { i.size[0] } else { i.basis } + i.margin(main)).sum()
    };
    let first = room - taken(items);
    loop {
        if items.iter().all(|i| i.settled) {
            return;
        }
        let mut free = room - taken(items);
        let loose = || items.iter().filter(|i| !i.settled);
        let factors: f32 = loose().map(|i| if grows { i.grow } else { i.shrink }).sum();
        if factors < 1.0 && (first * factors).abs() < free.abs() {
            free = first * factors;
        }
        let weight: f32 = loose().map(|i| if grows { i.grow } else { i.shrink * i.basis }).sum();
        let mut off = 0.0;
        for i in items.iter_mut() {
            i.stopped = 0.0;
            if i.settled {
                continue;
            }
            let part = if grows { i.grow } else { i.shrink * i.basis };
            let wanted = if weight > 0.0 { i.basis + free * part / weight } else { i.basis };
            i.size[0] = clamp(wanted, Some(i.least), i.shape.max[main]).max(0.0);
            i.stopped = i.size[0] - wanted;
            off += i.stopped;
        }
        for i in items.iter_mut() {
            // The ones that were stopped too soon first, or too late.
            i.settled |= off == 0.0 || (off > 0.0 && i.stopped > 0.0) || (off < 0.0 && i.stopped < 0.0);
        }
    }
}

/// How far down the line things stand on is: the bottom of the first one inside.
fn baseline(n: &Node, height: f32) -> f32 {
    match &n.kind {
        Kind::Box(c) if n.style.display == Some(Display::Flex) => match c.first() {
            Some(c) if c.0.flow.size != [0.0; 2] => c.0.flow.at[1] + baseline(&c.0, c.0.flow.size[1]),
            _ => height,
        },
        _ => height,
    }
}

/// Never rounder than half of it.
pub(crate) fn fit_radii(r: &Corners<Option<f32>>, [w, h]: [f32; 2]) -> [f32; 4] {
    let most = w.min(h) / 2.0;
    [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|v| v.unwrap_or(0.0).min(most).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    type Rects = Vec<[f32; 4]>;

    /// Where everything goes in a window of that size: each element before
    /// what is in it.
    fn places(e: impl IntoElement, room: [f32; 2]) -> Rects {
        fn add(n: &mut Node, at: [f32; 2], out: &mut Rects) {
            let at = [at[0] + n.flow.at[0], at[1] + n.flow.at[1]];
            out.push([at[0], at[1], n.flow.size[0], n.flow.size[1]]);
            children(&mut n.kind).into_iter().flatten().for_each(|c| add(&mut c.0, at, out));
        }
        let mut n = e.into_any_element().0;
        let mut texts = Texts::default();
        let mut l = Layout::new(&mut texts, 1.0);
        let size = l.measure(&mut n, room.map(Room::Of));
        l.lay(&mut n, size, room.map(Some));
        let mut out = Vec::new();
        add(&mut n, [0.0; 2], &mut out);
        out
    }
    fn b(w: f32, h: f32) -> Div {
        div().w(px(w)).h(px(h))
    }

    #[test]
    fn a_row_shares_what_is_left() {
        let row = div().flex().w(px(300.)).h(px(50.)).gap(px(10.)).p(px(5.));
        let all = places(row.child(b(40., 20.).flex_none()).child(div().flex_1()).child(div().flex_1()), [500., 500.]);
        assert_eq!(all, [[0., 0., 300., 50.], [5., 5., 40., 20.], [55., 5., 115., 40.], [180., 5., 115., 40.]]);
    }

    #[test]
    fn things_shrink_but_not_under_what_they_need() {
        let row = div().flex().w(px(100.)).child(b(80., 10.)).child(div().w(px(80.)).h(px(10.)).child(b(60., 5.)));
        let all = places(row, [500., 500.]);
        assert_eq!(all[1], [0., 0., 40., 10.]);
        assert_eq!(all[2], [40., 0., 60., 10.]);
        let row = div().flex().w(px(100.)).child(b(80., 10.).flex_none()).child(b(80., 10.).overflow_hidden());
        assert_eq!(places(row, [500., 500.])[2], [80., 0., 20., 10.]);
    }

    #[test]
    fn a_column_is_as_wide_as_all_or_as_its_content() {
        let column = div().flex().flex_col().child(b(30., 10.)).child(div().h(px(10.))).child(b(50., 10.));
        let all = places(div().size_full().child(column), [200., 100.]);
        assert_eq!(all[1], [0., 0., 200., 30.]);
        assert_eq!(all[3], [0., 10., 200., 10.]);
        let column = div().flex().flex_col().items_end().child(b(30., 10.)).child(b(50., 10.));
        let all = places(div().size_full().flex().items_start().child(column), [200., 100.]);
        assert_eq!(all[1..], [[0., 0., 50., 20.], [20., 0., 30., 10.], [0., 10., 50., 10.]]);
    }

    #[test]
    fn in_the_middle_and_at_the_ends() {
        let row = div().flex().size_full().items_center().justify_between();
        let all = places(row.child(b(10., 10.)).child(b(20., 20.)).child(b(10., 30.)), [100., 50.]);
        assert_eq!(all[1..], [[0., 20., 10., 10.], [40., 15., 20., 20.], [90., 10., 10., 30.]]);
        let row = div().flex().size_full().items_end().justify_center();
        assert_eq!(places(row.child(b(10., 10.)), [100., 50.])[1], [45., 40., 10., 10.]);
    }

    #[test]
    fn a_row_that_does_not_fit_goes_on_below() {
        let row = div().flex().flex_wrap().w(px(100.)).gap(px(10.));
        let all = places(row.children((0..5).map(|_| b(30., 10.))), [500., 500.]);
        assert_eq!(all[0], [0., 0., 100., 50.]);
        assert_eq!(all[3..], [[0., 20., 30., 10.], [40., 20., 30., 10.], [0., 40., 30., 10.]]);
    }

    #[test]
    fn out_of_the_line() {
        let around = div().relative().w(px(100.)).h(px(60.)).border_1().p(px(10.)).child(b(10., 10.));
        let around = around.child(div().absolute().right_0().top(px(-3.)).size(px(8.)));
        let around = around.child(div().absolute().inset_0());
        let around = around.child(div().absolute().left(relative(0.5)).w(relative(0.25)).h(px(4.)));
        let all = places(around, [500., 500.]);
        assert_eq!(all[2], [91., -2., 8., 8.]);
        assert_eq!(all[3], [1., 1., 98., 58.]);
        assert_eq!(all[4], [50., 21., 24.5, 4.]);
        let middle = div().size_full().flex().items_center().justify_center().child(b(20., 10.).absolute());
        assert_eq!(places(middle, [100., 50.])[1], [40., 20., 20., 10.]);
    }

    #[test]
    fn columns_that_are_the_same() {
        let grid = div().grid().grid_cols(2).gap(px(10.)).w_full();
        let all = places(grid.child(div().h(px(10.))).child(div().h(px(20.))).child(div().h(px(5.))), [110., 500.]);
        assert_eq!(all, [[0., 0., 110., 35.], [0., 0., 50., 10.], [60., 0., 50., 20.], [0., 30., 50., 5.]]);
    }

    #[test]
    fn limits_and_growing() {
        let row = div().flex().w(px(300.)).child(div().flex_1().max_w(px(50.))).child(div().flex_1());
        let all = places(row, [500., 500.]);
        assert_eq!((all[1][2], all[2][2]), (50., 250.));
        let row = div().flex().w(px(100.)).child(div().flex_1().min_w(px(80.))).child(div().flex_1());
        let all = places(row, [500., 500.]);
        assert_eq!((all[1][2], all[2][2]), (80., 20.));
    }

    #[test]
    fn whole_pixels() {
        assert_eq!(snap(1.0, 1.5), 1.0 / 1.5);
        assert_eq!(snap(1.2, 1.0), 1.0);
        assert_eq!(snap(0.5, 1.0), 0.0);
        assert_eq!(snap(-0.6, 1.0), -1.0);
        assert_eq!(snap(1.5, 2.0), 1.5);
        assert_eq!(snap_line(0.3, 1.0), 1.0);
        for v in [-3.5, -3.0, -0.2, 0.0, 0.2, 7.0, 7.001, 8_388_607.5, 1e20, f32::INFINITY, -1e20] {
            assert_eq!(up(v), v.ceil());
        }
        assert!(up(f32::NAN).is_nan());
    }
}
