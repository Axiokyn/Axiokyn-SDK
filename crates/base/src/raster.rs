//! Shapes turned into pixels: how much of each one they cover.
//!
//! Each edge adds, in the pixels it crosses, the exact area at its right; a
//! sum along the row then says what is inside.

use crate::path::{self, Point, Step, Transform};

/// What is inside of a shape that crosses itself.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Rule {
    #[default]
    NonZero,
    EvenOdd,
}

impl Rule {
    /// Goes past an edge from left to right, being in the shape so many times: 1
    /// if it goes in, -1 if it goes out and 0 if it goes on as it was.
    #[inline]
    fn passes(self, turns: &mut i32, sign: i32) -> i32 {
        let is_in = |turns: i32| i32::from(if self == Self::EvenOdd { turns % 2 != 0 } else { turns != 0 });
        let was = is_in(*turns);
        *turns += sign;
        is_in(*turns) - was
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Cap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Join {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// A line along a shape.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stroke {
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    /// How many times its width a corner can stick out.
    pub miter: f32,
}

impl Default for Stroke {
    fn default() -> Self {
        Self { width: 1.0, cap: Cap::Butt, join: Join::Miter, miter: 4.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    Fill(Rule),
    Stroke(Stroke),
}

/// How far from a curve the lines that stand for it can be, in pixels.
const NEAR: f32 = 0.01;

/// How much of each pixel a shape covers, from 0 to 255. `place` puts the
/// shape in the picture.
pub fn mask(steps: &[Step], style: Style, place: &Transform, width: u32, height: u32) -> Vec<u8> {
    let mut m = Mask::new(width, height);
    match style {
        Style::Fill(_) => m.fill(steps.iter().map(|s| s.map(|p| place.of(p)))),
        Style::Stroke(s) => m.stroke(steps, &s, place),
    }
    m.done(if style == Style::Fill(Rule::EvenOdd) { Rule::EvenOdd } else { Rule::NonZero })
}

/// How much of each pixel a shape covers, only where it is.
#[derive(Clone, PartialEq, Debug)]
pub struct Cover {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub of: Vec<u8>,
}

/// The same as [`mask`], of the place that the shape takes inside of `within`:
/// its smallest and its biggest x and y.
pub fn cover(steps: &[Step], style: Style, place: &Transform, [x0, y0, x1, y1]: [i32; 4]) -> Option<Cover> {
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let mut m = Mask::new(x0.abs_diff(x1), y0.abs_diff(y1));
    let place = place.then(&Transform::moved(-x0 as f32, -y0 as f32));
    match style {
        Style::Fill(_) => m.fill(steps.iter().map(|s| s.map(|p| place.of(p)))),
        Style::Stroke(s) => m.stroke(steps, &s, &place),
    }
    let [x, y] = m.cut()?;
    let (width, height) = (m.width as u32, m.height as u32);
    let of = m.done(if style == Style::Fill(Rule::EvenOdd) { Rule::EvenOdd } else { Rule::NonZero });
    Some(Cover { x: x0 + x as i32, y: y0 + y as i32, width, height, of })
}

pub struct Mask {
    width: usize,
    height: usize,
    edges: Vec<Edge>,
    /// Which way the last edge went, where it ended and its side.
    last: (i32, f32, u32),
}

/// It goes down from `a` to `b`; `sign` says if the shape did.
#[derive(Clone, Copy)]
struct Edge {
    a: Point,
    b: Point,
    slope: f32,
    sign: i32,
    /// Which side of the shape it is part of: the ones of the same go one after
    /// the other, always down or always up.
    side: u32,
}

impl Edge {
    #[inline]
    fn x(&self, y: f32) -> f32 {
        (self.a[0] + (y - self.a[1]) * self.slope).clamp(self.a[0].min(self.b[0]), self.a[0].max(self.b[0]))
    }
}

/// With more edges than these in a row of pixels, what they cover twice may
/// count twice at the borders.
const MANY: usize = 64;

impl Mask {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width: width as usize, height: height as usize, edges: Vec::new(), last: (0, 0.0, 0) }
    }

    pub fn fill(&mut self, steps: impl Iterator<Item = Step>) {
        let (mut start, mut last) = ([0.0; 2], [0.0; 2]);
        for step in steps {
            match step {
                Step::Start(p) => {
                    self.line(last, start);
                    (start, last) = (p, p);
                }
                Step::Line(p) => {
                    self.line(last, p);
                    last = p;
                }
                Step::Quadratic(a, p) => {
                    let bend = far([last[0] - 2.0 * a[0] + p[0], last[1] - 2.0 * a[1] + p[1]]);
                    let n = pieces(bend / 4.0);
                    self.curve(last, n, |t| path::quadratic(last, a, p, t));
                    last = p;
                }
                Step::Cubic(a, b, p) => {
                    let bend = far([last[0] - 2.0 * a[0] + b[0], last[1] - 2.0 * a[1] + b[1]])
                        .max(far([a[0] - 2.0 * b[0] + p[0], a[1] - 2.0 * b[1] + p[1]]));
                    let n = pieces(bend * 0.75);
                    self.curve(last, n, |t| path::cubic(last, a, b, p, t));
                    last = p;
                }
                Step::Close => {
                    self.line(last, start);
                    last = start;
                }
            }
        }
        self.line(last, start);
    }

    fn curve(&mut self, mut from: Point, n: u32, at: impl Fn(f32) -> Point) {
        for i in 1..=n {
            let to = at(i as f32 / n as f32);
            self.line(from, to);
            from = to;
        }
    }

    #[inline]
    fn line(&mut self, a: Point, b: Point) {
        if a[1] == b[1] || !(a[0] + a[1] + b[0] + b[1]).is_finite() {
            return;
        }
        let (y, end) = (a[1], b[1]);
        let (sign, a, b) = if y < end { (1, a, b) } else { (-1, b, a) };
        if b[1] > 0.0 && a[1] < self.height as f32 {
            let goes_on = self.last.0 == sign && self.last.1 == y;
            let side = if goes_on { self.last.2 } else { self.last.2 + 1 };
            self.last = (sign, end, side);
            self.edges.push(Edge { a, b, slope: (b[0] - a[0]) / (b[1] - a[1]), sign, side });
        }
    }

    /// Leaves only the pixels that something may cover, and says which is the
    /// first one.
    fn cut(&mut self) -> Option<[usize; 2]> {
        let first = self.edges.first()?;
        let start = [first.a[0], first.a[1], first.a[0], first.a[1]];
        let [x0, y0, x1, y1] = self.edges.iter().fold(start, |[x0, y0, x1, y1], e| {
            let (left, right) = if e.a[0] < e.b[0] { (e.a[0], e.b[0]) } else { (e.b[0], e.a[0]) };
            [x0.min(left), y0.min(e.a[1]), x1.max(right), y1.max(e.b[1])]
        });
        // (Less than nothing is nothing.)
        let (left, top) = (x0 as usize, y0 as usize);
        let (right, bottom) = ((x1.ceil() as usize).min(self.width), (y1.ceil() as usize).min(self.height));
        if left >= right || top >= bottom {
            return None;
        }
        (self.width, self.height) = (right - left, bottom - top);
        for p in self.edges.iter_mut().flat_map(|e| [&mut e.a, &mut e.b]) {
            *p = [p[0] - left as f32, p[1] - top as f32];
        }
        Some([left, top])
    }

    pub fn done(mut self, rule: Rule) -> Vec<u8> {
        let mut out = vec![0; self.width * self.height];
        if out.is_empty() {
            return out;
        }
        self.edges.sort_unstable_by(|a, b| a.a[1].total_cmp(&b.a[1]));
        let mut row = Row { sums: vec![0.0; self.width + 1], from: self.width, ..Row::default() };
        let mut next = 0;
        for (y, out) in out.chunks_exact_mut(self.width).enumerate() {
            let (top, bottom) = (y as f32, y as f32 + 1.0);
            row.here.retain(|e| e.b[1] > top);
            let new = self.edges[next..].iter().take_while(|e| e.a[1] < bottom).count();
            row.here.extend(self.edges[next..next + new].iter().filter(|e| e.b[1] > top));
            next += new;
            if row.here.is_empty() {
                continue;
            }
            let exact = row.here.len() <= MANY;
            if exact {
                row.bands(top, bottom, rule);
            } else {
                for i in 0..row.here.len() {
                    let e = row.here[i];
                    row.add(&e, e.a[1].max(top), e.b[1].min(bottom), e.sign as f32);
                }
            }
            // Where nothing changes it is as the one before, and the rest of
            // the row as the last one.
            let (mut sum, mut level) = (0.0f32, 0);
            let (changed, rest) = out.split_at_mut(row.to.min(self.width));
            let from = row.from.min(changed.len());
            for (out, v) in changed[from..].iter_mut().zip(&row.sums[from..]) {
                if *v != 0.0 {
                    sum += v;
                    let v = match rule {
                        Rule::EvenOdd if !exact => (sum - 2.0 * (sum / 2.0).round()).abs(),
                        _ => sum.abs().min(1.0),
                    };
                    level = (v * 255.0 + 0.5) as u8;
                }
                *out = level;
            }
            rest.fill(level);
            row.clean();
        }
        out
    }
}

/// A row of pixels.
#[derive(Default)]
struct Row {
    /// The edges in it.
    here: Vec<Edge>,
    /// What changes at each pixel, with one more at the end.
    sums: Vec<f32>,
    /// Of `sums`, the ones that may not be zero.
    from: usize,
    to: usize,
    cuts: Vec<f32>,
    order: Vec<(f32, u32)>,
    sides: Vec<Side>,
}

/// What a side of the shape takes of a row.
struct Side {
    which: u32,
    /// From where to where.
    x: [f32; 2],
    y: [f32; 2],
    sign: i32,
}

impl Row {
    fn clean(&mut self) {
        if self.from < self.to {
            self.sums[self.from..self.to].fill(0.0);
        }
        (self.from, self.to) = (self.sums.len(), 0);
    }

    /// Cut where an edge begins, ends or crosses another, in each band they
    /// are one after the other: only those that go in or out count.
    fn bands(&mut self, top: f32, bottom: f32, rule: Rule) {
        if self.apart(top, bottom, rule) {
            return;
        }
        if self.is_one_band(top, bottom) {
            let mut turns = 0;
            for i in 0..self.here.len() {
                self.pass(i, top, bottom, rule, &mut turns);
            }
            return;
        }
        let mut cuts = std::mem::take(&mut self.cuts);
        cuts.clear();
        cuts.extend([top, bottom]);
        for (i, e) in self.here.iter().enumerate() {
            cuts.extend([e.a[1], e.b[1]].into_iter().filter(|y| *y > top && *y < bottom));
            for o in &self.here[..i] {
                let (from, to) = (e.a[1].max(o.a[1]).max(top), e.b[1].min(o.b[1]).min(bottom));
                if from < to {
                    let (before, after) = (e.x(from) - o.x(from), e.x(to) - o.x(to));
                    if before * after < 0.0 {
                        cuts.push(from + (to - from) * before / (before - after));
                    }
                }
            }
        }
        cuts.sort_unstable_by(f32::total_cmp);
        cuts.dedup();
        for w in cuts.windows(2) {
            let (from, to) = (w[0], w[1]);
            let middle = (from + to) / 2.0;
            let mut order = std::mem::take(&mut self.order);
            order.clear();
            let across = self.here.iter().enumerate().filter(|(_, e)| e.a[1] <= from && e.b[1] >= to);
            order.extend(across.map(|(i, e)| (e.x(middle), i as u32)));
            order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut turns = 0;
            for (_, i) in &order {
                self.pass(*i as usize, from, to, rule, &mut turns);
            }
            self.order = order;
        }
        self.cuts = cuts;
    }

    /// The usual row, where the sides go all along and each one is at the right of
    /// another: there is no need to look at its edges against the others.
    fn apart(&mut self, top: f32, bottom: f32, rule: Rule) -> bool {
        let mut sides = std::mem::take(&mut self.sides);
        sides.clear();
        for e in &self.here {
            let y = [e.a[1].max(top), e.b[1].min(bottom)];
            let ends = [e.x(y[0]), e.x(y[1])];
            let x = [ends[0].min(ends[1]), ends[0].max(ends[1])];
            match sides.iter_mut().find(|s| s.which == e.side) {
                Some(s) => {
                    s.x = [s.x[0].min(x[0]), s.x[1].max(x[1])];
                    s.y = [s.y[0].min(y[0]), s.y[1].max(y[1])];
                }
                None => {
                    // In their place among the others.
                    let to = sides.iter().rposition(|s| s.x[0] <= x[0]).map_or(0, |i| i + 1);
                    sides.insert(to, Side { which: e.side, x, y, sign: e.sign });
                }
            }
        }
        let apart =
            sides.iter().all(|s| s.y[0] <= top && s.y[1] >= bottom) && sides.windows(2).all(|w| w[0].x[1] <= w[1].x[0]);
        if apart {
            let mut turns = 0;
            for s in &mut sides {
                s.sign = rule.passes(&mut turns, s.sign);
            }
            for i in 0..self.here.len() {
                let e = self.here[i];
                let sign = sides.iter().find(|s| s.which == e.side).map_or(0, |s| s.sign);
                if sign != 0 {
                    self.add(&e, e.a[1].max(top), e.b[1].min(bottom), sign as f32);
                }
            }
        }
        self.sides = sides;
        apart
    }

    /// If the edges go all along the row and none crosses another. It leaves them
    /// in order, and the next row finds them so.
    fn is_one_band(&mut self, top: f32, bottom: f32) -> bool {
        if self.here.iter().any(|e| e.a[1] > top || e.b[1] < bottom) {
            return false;
        }
        let middle = (top + bottom) / 2.0;
        for i in 1..self.here.len() {
            let e = self.here[i];
            let x = e.x(middle);
            let to = self.here[..i].iter().rposition(|o| o.x(middle) <= x).map_or(0, |k| k + 1);
            if to < i {
                self.here.copy_within(to..i, to + 1);
                self.here[to] = e;
            }
        }
        self.here.windows(2).all(|w| w[0].x(top) <= w[1].x(top) && w[0].x(bottom) <= w[1].x(bottom))
    }

    /// Counts an edge if the shape begins or ends at it.
    #[inline]
    fn pass(&mut self, i: usize, top: f32, bottom: f32, rule: Rule, turns: &mut i32) {
        let e = self.here[i];
        let sign = rule.passes(turns, e.sign);
        if sign != 0 {
            self.add(&e, top, bottom, sign as f32);
        }
    }

    /// A part of an edge, inside of this row: what is at its right is in.
    #[inline]
    fn add(&mut self, e: &Edge, top: f32, bottom: f32, sign: f32) {
        let right = (self.sums.len() - 1) as f32;
        let (x0, x1) = (e.x(top), e.x(bottom));
        if x0.min(x1) >= 0.0 && x0.max(x1) <= right {
            return self.cover(x0, x1, (bottom - top) * sign);
        }
        // The parts at the left count whole, and those at the right not at all.
        let mut cuts = [top, bottom, bottom, bottom];
        let mut n = 1;
        if e.slope != 0.0 {
            let mut at = [e.a[1] - e.a[0] / e.slope, e.a[1] + (right - e.a[0]) / e.slope];
            at.sort_unstable_by(f32::total_cmp);
            for y in at {
                if y > cuts[n - 1] && y < bottom {
                    cuts[n] = y;
                    n += 1;
                }
            }
        }
        cuts[n] = bottom;
        for w in cuts[..=n].windows(2) {
            let tall = (w[1] - w[0]) * sign;
            let middle = e.x((w[0] + w[1]) / 2.0);
            if middle <= 0.0 {
                self.sums[0] += tall;
                (self.from, self.to) = (0, self.to.max(1));
            } else if middle < right {
                self.cover(e.x(w[0]).clamp(0.0, right), e.x(w[1]).clamp(0.0, right), tall);
            }
        }
    }

    #[inline]
    fn cover(&mut self, from: f32, to: f32, tall: f32) {
        let sums = &mut self.sums;
        let (x0, x1) = if from < to { (from, to) } else { (to, from) };
        let first = (x0 as usize).min(sums.len() - 2);
        let end = x1.ceil() as usize;
        (self.from, self.to) = (self.from.min(first), self.to.max(end.max(first + 1) + 1));
        if end <= first + 1 {
            // In one pixel: what is at its right, in the middle.
            let part = tall * ((x0 + x1) / 2.0 - first as f32);
            sums[first] += tall - part;
            sums[first + 1] += part;
            return;
        }
        let by = tall / (x1 - x0);
        // The area at the right of the edge, up to the end of a pixel.
        let up_to = |x: usize| {
            let (w, past) = ((x as f32 + 1.0 - x0).max(0.0), (x as f32 + 1.0 - x1).max(0.0));
            (w * w - past * past) / 2.0 * by
        };
        let (mut last, mut covered) = (0.0, 0.0);
        for (i, sum) in sums[first..end].iter_mut().enumerate() {
            let all = up_to(first + i);
            let own = all - last;
            *sum += own - covered;
            (last, covered) = (all, own);
        }
        sums[end] += tall - covered;
    }
}

fn far([x, y]: Point) -> f32 {
    (x * x + y * y).sqrt()
}

/// In how many lines a curve goes, from how far it gets from one.
fn pieces(bend: f32) -> u32 {
    if !bend.is_finite() {
        return 1;
    }
    (bend / NEAR).sqrt().ceil().clamp(1.0, 200.0) as u32
}

/// A place of the shape, and which way it goes there.
type Place = (Point, Point);

impl Mask {
    /// The outline of the line: up one of its sides and down the other.
    pub fn stroke(&mut self, steps: &[Step], style: &Stroke, place: &Transform) {
        let half = style.width / 2.0;
        // Everything is done in the size of the shape, then put in its place.
        let near = NEAR / place.scale().max(1e-6);
        if half.is_nan() || half <= 0.0 {
            return;
        }
        let mut all: Vec<Vec<Place>> = Vec::new();
        let (mut start, mut last) = ([0.0; 2], [0.0; 2]);
        for (i, step) in steps.iter().enumerate() {
            let from = last;
            match *step {
                Step::Start(p) => (start, last) = (p, p),
                Step::Line(p) => {
                    all.extend(straight(from, p));
                    last = p;
                }
                Step::Quadratic(a, p) => {
                    let third = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
                    let (b, c) = ([0, 1].map(|i| third(from[i], a[i])), [0, 1].map(|i| third(p[i], a[i])));
                    all.extend(bent(from, b, c, p, half, near));
                    last = p;
                }
                Step::Cubic(a, b, p) => {
                    all.extend(bent(from, a, b, p, half, near));
                    last = p;
                }
                Step::Close => {
                    all.extend(straight(from, start));
                    last = start;
                }
            }
            let closed = *step == Step::Close;
            if closed || i + 1 == steps.len() || matches!(steps[i + 1], Step::Start(_)) {
                if all.is_empty() && !matches!(step, Step::Start(_)) && style.cap != Cap::Butt {
                    // A dot.
                    all.push(vec![(last, [1.0, 0.0]); 2]);
                    self.outline(&all, false, style, half, near, place);
                } else if !all.is_empty() {
                    self.outline(&all, closed, style, half, near, place);
                }
                all.clear();
            }
        }
    }

    fn outline(&mut self, all: &[Vec<Place>], closed: bool, style: &Stroke, half: f32, near: f32, place: &Transform) {
        let left = side(all, closed, style, half, near);
        let mut right = side(all, closed, style, -half, near);
        right.reverse();
        if closed {
            self.ring(&left, place);
            self.ring(&right, place);
            return;
        }
        let (first, last) = (all[0][0], all[all.len() - 1][all[all.len() - 1].len() - 1]);
        let mut out = left;
        cap(&mut out, last.0, last.1, style.cap, half, near);
        out.extend(right);
        cap(&mut out, first.0, [-first.1[0], -first.1[1]], style.cap, half, near);
        self.ring(&out, place);
    }

    fn ring(&mut self, points: &[Point], place: &Transform) {
        let Some(last) = points.last() else { return };
        let mut from = place.of(*last);
        for p in points {
            let to = place.of(*p);
            self.line(from, to);
            from = to;
        }
    }
}

fn direction(a: Point, b: Point) -> Option<Point> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long = far(d);
    (long > 1e-6 && long.is_finite()).then(|| [d[0] / long, d[1] / long])
}

fn straight(a: Point, b: Point) -> Option<Vec<Place>> {
    direction(a, b).map(|d| vec![(a, d), (b, d)])
}

fn beside((p, d): Place, by: f32) -> Point {
    [p[0] - d[1] * by, p[1] + d[0] * by]
}

/// A curve in places near enough for the line at both of its sides.
fn bent(p0: Point, a: Point, b: Point, p: Point, half: f32, near: f32) -> Option<Vec<Place>> {
    let at = |t: f32| -> Option<Place> {
        let u = 1.0 - t;
        let d = [0, 1].map(|i| u * u * (a[i] - p0[i]) + 2.0 * u * t * (b[i] - a[i]) + t * t * (p[i] - b[i]));
        let here = path::cubic(p0, a, b, p, t);
        let way = direction([0.0; 2], d).or_else(|| match t {
            // A handle that is where its end is.
            0.0 => direction(p0, b).or_else(|| direction(p0, p)),
            1.0 => direction(a, p).or_else(|| direction(p0, p)),
            _ => direction(path::cubic(p0, a, b, p, t - 0.01), path::cubic(p0, a, b, p, t + 0.01)),
        })?;
        Some((here, way))
    };
    let mut out = vec![at(0.0)?];
    let mut todo: Vec<(f32, Place, u32)> = vec![(1.0, at(1.0)?, 0)];
    let mut from = 0.0;
    while let Some(&(t, end, depth)) = todo.last() {
        let start = out[out.len() - 1];
        let half_way = (from + t) / 2.0;
        let split = depth < 2 || {
            let middle = at(half_way)?;
            depth < 10
                && [half, -half].iter().any(|by| {
                    let (a, b, m) = (beside(start, *by), beside(end, *by), beside(middle, *by));
                    far([m[0] - (a[0] + b[0]) / 2.0, m[1] - (a[1] + b[1]) / 2.0]) > near && {
                        // Only what it is away from the line counts, unless it
                        // goes back.
                        let d = direction(a, b).unwrap_or([0.0; 2]);
                        let v = [m[0] - a[0], m[1] - a[1]];
                        let along = v[0] * d[0] + v[1] * d[1];
                        (v[0] * d[1] - v[1] * d[0]).abs() > near
                            || along < 0.0
                            || along > far([b[0] - a[0], b[1] - a[1]])
                    }
                })
        };
        if split {
            let i = todo.len() - 1;
            todo[i].2 += 1;
            todo.push((half_way, at(half_way)?, depth + 1));
        } else {
            out.push(end);
            from = t;
            todo.pop();
        }
    }
    Some(out)
}

/// One of the sides of the line, corners included.
fn side(all: &[Vec<Place>], closed: bool, style: &Stroke, by: f32, near: f32) -> Vec<Point> {
    let mut out = Vec::new();
    let mut one = false;
    for (i, piece) in all.iter().enumerate() {
        // The corner may already have where it starts.
        out.extend(piece[usize::from(one)..].iter().map(|p| beside(*p, by)));
        let next = match all.get(i + 1) {
            Some(n) => n,
            None if closed => &all[0],
            None => break,
        };
        let long = |a: Place, b: Place| far([b.0[0] - a.0[0], b.0[1] - a.0[1]]);
        let (before, last) = (piece[piece.len() - 2], piece[piece.len() - 1]);
        let room = long(before, last).min(long(next[0], next[1])) / 2.0;
        one = corner(&mut out, last, next[0], style, by, near, room);
    }
    if closed && one {
        out.swap_remove(0);
    }
    out
}

/// Between a piece that ends and the one that begins there. If their sides meet
/// at one place it is there instead of the end of the first one, and `true`:
/// the start of the second one is not needed either. `room`: how far from the
/// corner they can meet.
fn corner(out: &mut Vec<Point>, a: Place, b: Place, style: &Stroke, by: f32, near: f32, room: f32) -> bool {
    let (da, db, p) = (a.1, b.1, b.0);
    let cross = da[0] * db[1] - da[1] * db[0];
    let dot = da[0] * db[0] + da[1] * db[1];
    if dot > 0.0 && cross.abs() < 1e-3 {
        return false;
    }
    let mut meet = || {
        let k = by / (1.0 + dot);
        out.pop();
        out.push([p[0] - (da[1] + db[1]) * k, p[1] + (da[0] + db[0]) * k]);
        true
    };
    if cross * by > 0.0 {
        // The inner side.
        if cross.abs() * by.abs() < room * (1.0 + dot) {
            return meet();
        }
        // By the middle, so that short pieces leave no hole.
        out.push(p);
        return false;
    }
    match style.join {
        Join::Bevel => {}
        Join::Miter => {
            // One over the cosine of half the turn.
            let half = ((1.0 + dot) / 2.0).max(0.0).sqrt();
            if half > 1e-3 && 1.0 / half <= style.miter {
                return meet();
            }
        }
        Join::Round => {
            let from = if by > 0.0 { [-da[1], da[0]] } else { [da[1], -da[0]] };
            // (A turn all the way back is a half circle ahead.)
            let turn =
                if cross.abs() < 1e-6 { -std::f32::consts::PI * by.signum() } else { crate::maths::angle(dot, cross) };
            round(out, p, from, turn, by.abs(), near);
        }
    }
    false
}

/// An arc from beside a place, without its ends.
fn round(out: &mut Vec<Point>, p: Point, from: Point, turn: f32, radius: f32, near: f32) {
    let step = (8.0 * near / radius).sqrt().min(1.0);
    // (One larger than any screen is not worth more parts.)
    let n = (turn.abs() / step).ceil().clamp(1.0, 1000.0) as u32;
    for i in 1..n {
        let (sin, cos) = (turn * i as f32 / n as f32).sin_cos();
        out.push([p[0] + (from[0] * cos - from[1] * sin) * radius, p[1] + (from[0] * sin + from[1] * cos) * radius]);
    }
}

/// The end of a line that goes in a direction, from its left to its right.
fn cap(out: &mut Vec<Point>, p: Point, d: Point, cap: Cap, half: f32, near: f32) {
    match cap {
        Cap::Butt => {}
        Cap::Square => {
            let ahead = [p[0] + d[0] * half, p[1] + d[1] * half];
            out.push(beside((ahead, d), half));
            out.push(beside((ahead, d), -half));
        }
        Cap::Round => round(out, p, [-d[1], d[0]], -std::f32::consts::PI, half, near),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(text: &str, style: Style) -> f32 {
        let m = mask(&path::parse(text).0, style, &Transform::default(), 40, 40);
        m.iter().map(|v| *v as f32 / 255.0).sum()
    }
    fn is(got: f32, want: f32) {
        assert!((got - want).abs() < 0.02 * want.max(5.0), "{got} for {want}");
    }
    const FILL: Style = Style::Fill(Rule::NonZero);

    #[test]
    fn areas() {
        is(area("M10 10h7.5v5.25h-7.5z", FILL), 7.5 * 5.25);
        is(area("M5 5L35 12L8 33z", FILL), 409.5);
        is(area("M10 20a10 10 0 0 1 20 0a10 10 0 0 1-20 0", FILL), 314.16);
        // Half of it is out of the picture, at each of its sides.
        for (x, y) in [(-10, 20), (30, 20), (10, 0), (10, 40)] {
            is(area(&format!("M{x} {y}a10 10 0 0 1 20 0a10 10 0 0 1-20 0"), FILL), 157.08);
        }
        is(area("M-50 -50h200v200h-200z", FILL), 1600.0);
        let two = "M5 5h20v20h-20z M10 10h20v20h-20z";
        is(area(two, FILL), 400.0 + 400.0 - 225.0);
        is(area(two, Style::Fill(Rule::EvenOdd)), 400.0 + 400.0 - 450.0);
        // The same half of a pixel twice, and one inside of the other the other
        // way round.
        assert_eq!(area("M3.5 3h1v1h-1z M3.5 3h1v1h-1z", FILL), 1.0 + 1.0 / 255.0);
        is(area("M5 5h20v20h-20z M10 10v10h10v-10z", FILL), 300.0);
        // Two crossed lines, in as few pixels as they are.
        is(area("M10 10L30 30v-1L11 10z M30 10L10 30v-1L29 10z", FILL), 38.0);
    }

    #[test]
    fn a_line_as_wide_as_can_be() {
        for join in [Join::Miter, Join::Round, Join::Bevel] {
            let s = Style::Stroke(Stroke { width: 1e30, cap: Cap::Round, join, miter: 4.0 });
            assert_eq!(area("M10 10h20v20", s), 1600.0);
        }
    }

    /// Many short pieces that close: a ring, however wide.
    #[test]
    fn a_ring_of_pieces() {
        for n in [5, 24, 200] {
            let turn = std::f32::consts::TAU / n as f32;
            let at = |i: u32| {
                let (sin, cos) = (i as f32 * turn).sin_cos();
                format!("L{} {}", 20.0 + 10.0 * cos, 20.0 + 10.0 * sin)
            };
            let ring = format!("M{}z", &(0..n).map(at).collect::<String>()[1..]);
            for width in [1.0, 4.0, 14.0] {
                for join in [Join::Miter, Join::Round, Join::Bevel] {
                    let s = Style::Stroke(Stroke { width, cap: Cap::Butt, join, miter: 4.0 });
                    // Along the middle it is as long as its pieces; the corners
                    // that a join cuts are small with many of them.
                    let want = width * 20.0 * (turn / 2.0).sin() * n as f32;
                    if n > 5 || join == Join::Miter {
                        is(area(&ring, s), want);
                    }
                }
            }
        }
    }

    #[test]
    fn lines() {
        let s = |width, cap, join| Style::Stroke(Stroke { width, cap, join, miter: 4.0 });
        let line = "M10 20H30";
        is(area(line, s(4.0, Cap::Butt, Join::Miter)), 80.0);
        is(area(line, s(4.0, Cap::Square, Join::Miter)), 96.0);
        is(area(line, s(4.0, Cap::Round, Join::Miter)), 80.0 + 12.57);
        is(area("M10 20h0", s(4.0, Cap::Round, Join::Miter)), 12.57);
        is(area("M10 20h0", s(4.0, Cap::Butt, Join::Miter)), 0.0);
        let square = "M10 10h20v20h-20z";
        is(area(square, s(4.0, Cap::Butt, Join::Miter)), 24.0 * 24.0 - 16.0 * 16.0);
        is(area(square, s(4.0, Cap::Butt, Join::Bevel)), 24.0 * 24.0 - 16.0 * 16.0 - 8.0);
        is(area(square, s(4.0, Cap::Butt, Join::Round)), 24.0 * 24.0 - 16.0 * 16.0 - 16.0 + 12.57);
        // The same whichever way it goes, and a circle with a line as wide.
        is(area("M10 10v20h20v-20z", s(4.0, Cap::Butt, Join::Miter)), 24.0 * 24.0 - 16.0 * 16.0);
        is(area("M10 20a10 10 0 0 1 20 0a10 10 0 0 1-20 0z", s(2.0, Cap::Butt, Join::Miter)), 125.66);
        is(area("M10 20a10 10 0 0 1 20 0a10 10 0 0 1-20 0z", s(8.0, Cap::Butt, Join::Miter)), 502.6);
        // There and back: a round end where it turns.
        is(area("M10 20H30H10", s(4.0, Cap::Butt, Join::Round)), 80.0 + std::f32::consts::TAU);
    }

    #[test]
    fn nothing_breaks_it() {
        for text in ["M1e30 1e30L-1e30 5z", "M0 0C1e20 0 0 1e20 9 9", "M3 3L3 3C3 3 3 3 3 3z", "M-9e9 3h1e10v1h-2e10"] {
            for style in [FILL, Style::Stroke(Stroke { width: 3.0, ..Stroke::default() })] {
                let m = mask(&path::parse(text).0, style, &Transform::default(), 40, 40);
                assert_eq!(m.len(), 1600);
            }
        }
        assert!(mask(&path::parse("M0 0h9v9").0, FILL, &Transform::default(), 0, 9).is_empty());
    }
}
