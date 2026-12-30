//! Shapes made of lines and curves, and the way they are written in an SVG.

pub type Point = [f32; 2];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Start(Point),
    Line(Point),
    Quadratic(Point, Point),
    Cubic(Point, Point, Point),
    /// Back to where it started.
    Close,
}

impl Step {
    #[inline]
    pub fn map(self, f: impl Fn(Point) -> Point) -> Self {
        match self {
            Self::Start(p) => Self::Start(f(p)),
            Self::Line(p) => Self::Line(f(p)),
            Self::Quadratic(a, p) => Self::Quadratic(f(a), f(p)),
            Self::Cubic(a, b, p) => Self::Cubic(f(a), f(b), f(p)),
            Self::Close => Self::Close,
        }
    }
}

/// Moves, sizes and turns: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Transform(pub [f32; 6]);

impl Default for Transform {
    fn default() -> Self {
        Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    }
}

impl Transform {
    pub fn moved(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn sized(x: f32, y: f32) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    pub fn turned(degrees: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self([cos, sin, -sin, cos, 0.0, 0.0])
    }
    #[inline]
    pub fn of(&self, [x, y]: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }
    /// This one, and then the other.
    pub fn then(&self, next: &Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let turn = |x, y| [next.0[0] * x + next.0[2] * y, next.0[1] * x + next.0[3] * y];
        let ([a, b], [c, d], [e, f]) = (turn(a, b), turn(c, d), next.of([e, f]));
        Self([a, b, c, d, e, f])
    }
    pub fn back(&self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let area = a * d - b * c;
        (area.is_finite() && area.abs() > 1e-12).then(|| {
            let [a, b, c, d] = [d / area, -b / area, -c / area, a / area];
            Self([a, b, c, d, -(a * e + c * f), -(b * e + d * f)])
        })
    }
    /// How much bigger it makes things, more or less.
    pub fn scale(&self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}

/// Makes a shape step by step.
#[derive(Clone, Default)]
pub struct Builder {
    steps: Vec<Step>,
    start: Point,
    last: Point,
    open: bool,
}

impl Builder {
    fn add(&mut self, step: Step, last: Point) {
        if !self.open {
            // After a close it goes on from where that one started.
            self.start = self.last;
            self.steps.push(Step::Start(self.last));
            self.open = true;
        }
        self.steps.push(step);
        self.last = last;
    }
    pub fn start(&mut self, x: f32, y: f32) {
        (self.start, self.last, self.open) = ([x, y], [x, y], true);
        self.steps.push(Step::Start([x, y]));
    }
    pub fn line(&mut self, x: f32, y: f32) {
        self.add(Step::Line([x, y]), [x, y]);
    }
    pub fn quadratic(&mut self, [cx, cy, x, y]: [f32; 4]) {
        self.add(Step::Quadratic([cx, cy], [x, y]), [x, y]);
    }
    pub fn cubic(&mut self, [ax, ay, bx, by, x, y]: [f32; 6]) {
        self.add(Step::Cubic([ax, ay], [bx, by], [x, y]), [x, y]);
    }
    /// A piece of an ellipse, turned some degrees, as an SVG says it: of the
    /// four there are, the large one or not, and in which direction.
    pub fn arc(&mut self, [rx, ry]: [f32; 2], turn: f32, large: bool, sweep: bool, x: f32, y: f32) {
        let [x0, y0] = self.last;
        let (rx, ry) = (rx.abs() as f64, ry.abs() as f64);
        if rx < 1e-6 || ry < 1e-6 || [x0, y0] == [x, y] {
            return self.line(x, y);
        }
        let (sin, cos) = (turn as f64).to_radians().sin_cos();
        let (hx, hy) = ((x0 - x) as f64 / 2.0, (y0 - y) as f64 / 2.0);
        let (px, py) = ((cos * hx + sin * hy) / rx, (cos * hy - sin * hx) / ry);
        // When it does not reach, it is made bigger.
        let grow = (px * px + py * py).max(1.0);
        let far = (grow / (px * px + py * py) - 1.0).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
        let (rx, ry, px, py) = (rx * grow.sqrt(), ry * grow.sqrt(), px / grow.sqrt(), py / grow.sqrt());
        // The middle, in circles of 1.
        let (cx, cy) = (far * py, -far * px);
        let from = (py - cy).atan2(px - cx);
        let mut round = (-py - cy).atan2(-px - cx) - from;
        let turns = std::f64::consts::TAU;
        if sweep && round < 0.0 {
            round += turns;
        } else if !sweep && round > 0.0 {
            round -= turns;
        }
        let (mx, my) = ((x0 + x) as f64 / 2.0, (y0 + y) as f64 / 2.0);
        let place = |u: f64, v: f64| {
            let (u, v) = ((u + cx) * rx, (v + cy) * ry);
            [(cos * u - sin * v + mx) as f32, (sin * u + cos * v + my) as f32]
        };
        let n = (round.abs() / (turns / 4.0) - 1e-3).ceil().max(1.0);
        let step = round / n;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..n as usize {
            let ((s0, c0), (s1, c1)) = ((from + step * i as f64).sin_cos(), (from + step * (i + 1) as f64).sin_cos());
            let ([ax, ay], [bx, by]) = (place(c0 - k * s0, s0 + k * c0), place(c1 + k * s1, s1 - k * c1));
            let [ex, ey] = if i + 1 == n as usize { [x, y] } else { place(c1, s1) };
            self.cubic([ax, ay, bx, by, ex, ey]);
        }
    }
    pub fn close(&mut self) {
        if self.open {
            self.steps.push(Step::Close);
            (self.last, self.open) = (self.start, false);
        }
    }
    pub fn build(self) -> Vec<Step> {
        self.steps
    }

    pub fn rect(&mut self, [x, y, w, h]: [f32; 4], [rx, ry]: [f32; 2]) {
        let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
        if rx <= 0.0 || ry <= 0.0 {
            self.start(x, y);
            self.line(x + w, y);
            self.line(x + w, y + h);
            self.line(x, y + h);
            return self.close();
        }
        let mut corner = |x: f32, y: f32, to_x: f32, to_y: f32, first: bool| {
            if first {
                self.start(x, y)
            } else {
                self.line(x, y)
            }
            self.arc([rx, ry], 0.0, false, true, to_x, to_y);
        };
        corner(x + w - rx, y, x + w, y + ry, true);
        corner(x + w, y + h - ry, x + w - rx, y + h, false);
        corner(x + rx, y + h, x, y + h - ry, false);
        corner(x, y + ry, x + rx, y, false);
        self.close();
    }
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) {
        self.start(cx + rx, cy);
        self.arc([rx, ry], 0.0, false, true, cx - rx, cy);
        self.arc([rx, ry], 0.0, false, true, cx + rx, cy);
        self.close();
    }
}

/// Reads numbers one after another, as an SVG has them: "1.5.5-3e2".
pub struct Numbers<'a>(pub &'a [u8]);

impl Numbers<'_> {
    pub fn skip(&mut self) {
        let n = self.0.iter().take_while(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b',')).count();
        self.0 = &self.0[n..];
    }
    pub fn next(&mut self) -> Option<f32> {
        self.skip();
        let s = self.0;
        let digits = |from: usize| s[from.min(s.len())..].iter().take_while(|b| b.is_ascii_digit()).count();
        let sign = |at: usize| matches!(s.get(at), Some(b'+' | b'-')) as usize;
        let mut n = sign(0);
        let whole = digits(n);
        n += whole;
        let mut part = 0;
        if s.get(n) == Some(&b'.') {
            part = digits(n + 1);
            n += 1 + part;
        }
        if whole + part == 0 {
            return None;
        }
        if matches!(s.get(n), Some(b'e' | b'E')) {
            let at = n + 1 + sign(n + 1);
            if digits(at) > 0 {
                n = at + digits(at);
            }
        }
        let v = std::str::from_utf8(&s[..n]).ok()?.parse::<f32>().ok()?;
        self.0 = &s[n..];
        v.is_finite().then_some(v)
    }
    /// A 0 or a 1, which may have the next number stuck to it.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        matches!(first, b'0' | b'1').then_some(*first == b'1')
    }
}

/// The "d" of an SVG: its steps up to a mistake, and if there was none.
pub fn parse(text: &str) -> (Vec<Step>, bool) {
    let mut b = Builder::default();
    let mut s = Numbers(text.as_bytes());
    let whole = read(&mut b, &mut s).is_some();
    (b.build(), whole)
}

fn read(b: &mut Builder, s: &mut Numbers) -> Option<()> {
    let mut command = 0u8;
    // The second handle of the last curve, for the smooth ones, and if it was
    // of three points.
    let mut handle: Option<(Point, bool)> = None;
    loop {
        s.skip();
        let Some(&next) = s.0.first() else { return Some(()) };
        if next.is_ascii_alphabetic() {
            s.0 = &s.0[1..];
            if command == 0 && !matches!(next, b'M' | b'm') {
                return None;
            }
            command = next;
        } else if matches!(command, 0 | b'Z' | b'z') {
            return None;
        }
        let [x0, y0] = b.last;
        let (ox, oy) = if command.is_ascii_lowercase() { (x0, y0) } else { (0.0, 0.0) };
        let mut point = || Some([s.next()? + ox, s.next()? + oy]);
        let mirrored = |cubic: bool| match handle {
            Some(([x, y], c)) if c == cubic => [2.0 * x0 - x, 2.0 * y0 - y],
            _ => [x0, y0],
        };
        let mut new_handle = None;
        match command.to_ascii_uppercase() {
            b'M' => {
                let [x, y] = point()?;
                b.start(x, y);
                // More points after the first one are lines.
                command = if command == b'M' { b'L' } else { b'l' };
            }
            b'L' => point().map(|[x, y]| b.line(x, y))?,
            b'H' => {
                let x = s.next()? + ox;
                b.line(x, y0);
            }
            b'V' => {
                let y = s.next()? + oy;
                b.line(x0, y);
            }
            b'C' | b'S' => {
                let first = if command.eq_ignore_ascii_case(&b'C') { point()? } else { mirrored(true) };
                let (second, [x, y]) = (point()?, point()?);
                b.cubic([first[0], first[1], second[0], second[1], x, y]);
                new_handle = Some((second, true));
            }
            b'Q' | b'T' => {
                let first = if command.eq_ignore_ascii_case(&b'Q') { point()? } else { mirrored(false) };
                let [x, y] = point()?;
                b.quadratic([first[0], first[1], x, y]);
                new_handle = Some((first, false));
            }
            b'A' => {
                let (radii, turn) = ([s.next()?, s.next()?], s.next()?);
                let (large, sweep) = (s.flag()?, s.flag()?);
                let [x, y] = [s.next()? + ox, s.next()? + oy];
                b.arc(radii, turn, large, sweep, x, y);
            }
            b'Z' => b.close(),
            _ => return None,
        }
        handle = new_handle;
    }
}

/// The place it takes: its smallest and its biggest x and y.
pub fn bounds(steps: &[Step]) -> Option<[f32; 4]> {
    let mut all: Option<[f32; 4]> = None;
    let mut add = |[x, y]: Point| {
        let [x0, y0, x1, y1] = all.unwrap_or([x, y, x, y]);
        all = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    };
    let mut last = [0.0; 2];
    for step in steps {
        let mut inside = |curve: &dyn Fn(f32) -> Point, t: f32| {
            if t > 0.0 && t < 1.0 {
                add(curve(t));
            }
        };
        let end = match *step {
            Step::Start(p) | Step::Line(p) => p,
            Step::Quadratic(a, p) => {
                for i in 0..2 {
                    inside(&|t| quadratic(last, a, p, t), (last[i] - a[i]) / (last[i] - 2.0 * a[i] + p[i]));
                }
                p
            }
            Step::Cubic(a, b, p) => {
                for i in 0..2 {
                    // Where it stops going that way: a t² + b t + c = 0.
                    let (p0, p1, p2, p3) = (last[i], a[i], b[i], p[i]);
                    let (qa, qb, qc) = (3.0 * (p1 - p2) + p3 - p0, 2.0 * (p0 - 2.0 * p1 + p2), p1 - p0);
                    if qa.abs() < 1e-6 {
                        inside(&|t| cubic(last, a, b, p, t), -qc / qb);
                    } else {
                        let root = (qb * qb - 4.0 * qa * qc).sqrt();
                        inside(&|t| cubic(last, a, b, p, t), (-qb + root) / (2.0 * qa));
                        inside(&|t| cubic(last, a, b, p, t), (-qb - root) / (2.0 * qa));
                    }
                }
                p
            }
            Step::Close => continue,
        };
        add(end);
        last = end;
    }
    all
}

pub fn quadratic(p0: Point, a: Point, p: Point, t: f32) -> Point {
    let u = 1.0 - t;
    [0, 1].map(|i| u * u * p0[i] + 2.0 * u * t * a[i] + t * t * p[i])
}

pub fn cubic(p0: Point, a: Point, b: Point, p: Point, t: f32) -> Point {
    let u = 1.0 - t;
    [0, 1].map(|i| u * u * u * p0[i] + 3.0 * u * u * t * a[i] + 3.0 * u * t * t * b[i] + t * t * t * p[i])
}

#[cfg(test)]
mod tests {
    use super::*;
    use Step::*;

    #[test]
    fn everything_an_svg_writes() {
        let same = |a: &str, b: &str| assert_eq!(parse(a), parse(b), "{a} | {b}");
        assert_eq!(parse("M1 2h3v4z").0, [Start([1.0, 2.0]), Line([4.0, 2.0]), Line([4.0, 6.0]), Close]);
        same("M1.5.5-3-4e0", "M 1.5,0.5 L -3,-4");
        same("m1 1 2 2z l1 0", "M1 1L3 3Z M1 1L2 1");
        same("M0 0c1 1 2 1 3 0s2-1 3 0", "M0 0C1 1 2 1 3 0C4-1 5-1 6 0");
        same("M0 0q1 1 2 0t2 0", "M0 0Q1 1 2 0Q3-1 4 0");
        same("M0 0a1 1 0 012 0", "M0 0A1 1 0 0 1 2 0");
        for (wrong, steps) in [("L1 1", 0), ("M1 1 L2", 1), ("M1 1 x", 1), ("M1 1Z2", 2), ("M1 1a1 1 0 2 0 1 1", 1)] {
            let (made, whole) = parse(wrong);
            assert!(!whole && made.len() == steps, "{wrong}: {made:?}");
        }
    }

    #[test]
    fn arcs_and_bounds() {
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
        let b = |text: &str| bounds(&parse(text).0).unwrap();
        assert!(near(b("M0 0A5 5 0 0 1 10 0"), [0.0, -5.0, 10.0, 0.0]));
        assert!(near(b("M0 0A5 5 0 0 0 10 0"), [0.0, 0.0, 10.0, 5.0]));
        assert!(
            near(b("M5 0A5 5 0 1 1 0 5"), [0.0, 0.0, 10.0, 10.0])
                || near(b("M5 0A5 5 0 1 1 0 5"), [0.0, 0.0, 10.0, 10.0])
        );
        // Too short to reach: as wide as it has to be.
        assert!(near(b("M0 0A1 1 0 0 1 10 0"), [0.0, -5.0, 10.0, 0.0]));
        assert!(near(b("M0 0Q5 10 10 0"), [0.0, 0.0, 10.0, 5.0]));
        let mut c = Builder::default();
        c.ellipse(1.0, 2.0, 3.0, 4.0);
        assert!(near(bounds(&c.build()).unwrap(), [-2.0, -2.0, 4.0, 6.0]));
    }

    #[test]
    fn there_and_back() {
        let t = Transform::sized(2.0, 3.0).then(&Transform::turned(30.0)).then(&Transform::moved(5.0, 7.0));
        let [x, y] = t.back().unwrap().of(t.of([1.5, -2.5]));
        assert!((x - 1.5).abs() < 1e-5 && (y + 2.5).abs() < 1e-5);
        let [x, y] = Transform::turned(90.0).of([1.0, 0.0]);
        assert!(x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6, "clockwise, with y down");
    }
}
