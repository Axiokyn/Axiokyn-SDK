//! The shapes of PostScript: little programs that draw them.

use super::var::Changes;
use super::{Data, Font};
use crate::path::Step;

/// Many things of any size, one after the other.
#[derive(Clone, Copy, Default)]
struct List<'a> {
    data: Data<'a>,
    many: usize,
    size: usize,
    /// Where the list of places starts.
    places: usize,
}

impl<'a> List<'a> {
    /// `long`: how many bytes its count has. The list and what is after it.
    fn read(data: Data<'a>, long: usize) -> Option<(Self, Data<'a>)> {
        let many = if long == 4 { data.u32(0)? as usize } else { data.u16(0)? as usize };
        if many == 0 {
            return Some((Self::default(), data.from(long)?));
        }
        let size = data.u8(long)? as usize;
        let list = Self { data, many, size, places: long + 1 };
        (1..=4).contains(&size).then_some(())?;
        Some((list, data.from(list.start()?.checked_add(list.offset(many)?)?)?))
    }
    /// Before the first one.
    fn start(&self) -> Option<usize> {
        (self.many + 1).checked_mul(self.size)?.checked_add(self.places - 1)
    }
    fn offset(&self, i: usize) -> Option<usize> {
        let at = self.places + i * self.size;
        Some(self.data.0.get(at..at + self.size)?.iter().fold(0, |v, b| v << 8 | *b as usize))
    }
    fn get(&self, i: usize) -> Option<&'a [u8]> {
        if i >= self.many {
            return None;
        }
        let start = self.start()?;
        self.data.0.get(start.checked_add(self.offset(i)?)?..start.checked_add(self.offset(i + 1)?)?)
    }
}

/// The numbers before an operator of a dictionary. The ones with two bytes are
/// 12 and the second one, times 256.
fn said(dict: &[u8], what: u16) -> Option<Vec<f64>> {
    let mut found = None;
    let mut numbers = Vec::new();
    let mut d = dict.iter().copied();
    while let Some(b) = d.next() {
        let mut byte = || d.next().map(i32::from);
        let v = match b as i32 {
            b @ 0..=24 => {
                let op = if b == 12 { (byte()? as u16) << 8 | 12 } else { b as u16 };
                if op == what {
                    found = Some(std::mem::take(&mut numbers));
                }
                numbers.clear();
                continue;
            }
            28 => ((byte()? << 8 | byte()?) as i16) as f64,
            29 => (byte()? << 24 | byte()? << 16 | byte()? << 8 | byte()?) as f64,
            30 => {
                let mut text = String::new();
                'all: loop {
                    let b = byte()?;
                    for n in [b >> 4, b & 15] {
                        match n {
                            0..=9 => text.push((b'0' + n as u8) as char),
                            10 => text.push('.'),
                            11 => text.push('e'),
                            12 => text.push_str("e-"),
                            14 => text.push('-'),
                            _ => break 'all,
                        }
                    }
                }
                text.parse().unwrap_or(0.0)
            }
            b @ 32..=246 => (b - 139) as f64,
            b @ 247..=250 => ((b - 247) * 256 + byte()? + 108) as f64,
            b @ 251..=254 => (-(b - 251) * 256 - byte()? - 108) as f64,
            _ => continue,
        };
        numbers.push(v);
    }
    found
}

/// What the glyphs that go together have.
#[derive(Default)]
struct Private<'a> {
    own: List<'a>,
    /// Which changes the numbers have.
    changes: u16,
    matrix: Option<[f64; 6]>,
}

struct Whole<'a> {
    data: Data<'a>,
    shapes: List<'a>,
    every: List<'a>,
    /// The version whose numbers change with the weight.
    second: bool,
    changes: Option<Changes<'a>>,
    top: &'a [u8],
}

const SHAPES: u16 = 17;
const PRIVATE: u16 = 18;
const OWN: u16 = 19;
const CHOSEN: u16 = 22;
const CHANGES: u16 = 24;
const MATRIX: u16 = 7 << 8 | 12;
const GROUPS: u16 = 36 << 8 | 12;
const GROUP_OF: u16 = 37 << 8 | 12;

impl<'a> Whole<'a> {
    fn read(f: &Font<'a>) -> Option<Self> {
        let (data, second) = match f.table(b"CFF ") {
            Some(t) => (t, false),
            None => (f.table(b"CFF2")?, true),
        };
        let start = data.u8(2)? as usize;
        let (top, every) = if second {
            let long = data.u16(3)? as usize;
            (data.0.get(start..start + long)?, List::read(data.from(start + long)?, 4)?.0)
        } else {
            let (_, rest) = List::read(data.from(start)?, 2)?;
            let (tops, rest) = List::read(rest, 2)?;
            let (_, rest) = List::read(rest, 2)?;
            (tops.get(0)?, List::read(rest, 2)?.0)
        };
        let place = |what| Some(*said(top, what)?.last()? as usize);
        let shapes = List::read(data.from(place(SHAPES)?)?, if second { 4 } else { 2 })?.0;
        let changes = match place(CHANGES) {
            Some(at) if second => Changes::read(data.from(at + 2)?),
            _ => None,
        };
        Some(Self { data, shapes, every, second, changes, top })
    }

    fn private(&self, glyph: u16) -> Option<Private<'a>> {
        let place = |what| Some(*said(self.top, what)?.last()? as usize);
        let count = if self.second { 4 } else { 2 };
        let dict = match place(GROUPS) {
            Some(at) => {
                let of = place(GROUP_OF).and_then(|at| self.data.from(at));
                let group = of.map_or(Some(0), |t| group(t, glyph))?;
                List::read(self.data.from(at)?, count)?.0.get(group)?
            }
            None => self.top,
        };
        let matrix = |d| said(d, MATRIX).and_then(|m| <[f64; 6]>::try_from(m).ok());
        let mut out = Private::default();
        out.matrix = match (matrix(self.top), matrix(dict)) {
            (Some(a), Some(b)) if !std::ptr::eq(self.top, dict) => Some(times(b, a)),
            (a, b) => a.or(b),
        };
        if let Some([size, at]) = said(dict, PRIVATE).and_then(|p| <[f64; 2]>::try_from(p).ok()) {
            let (size, at) = (size as usize, at as usize);
            let private = self.data.0.get(at..at.checked_add(size)?)?;
            if let Some(from) = said(private, OWN).and_then(|v| v.last().copied()) {
                out.own = List::read(self.data.from(at + from as usize)?, count)?.0;
            }
            out.changes = said(private, CHOSEN).and_then(|v| v.last().copied()).unwrap_or(0.0) as u16;
        }
        Some(out)
    }
}

fn times(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

/// The group a glyph is of.
fn group(t: Data, glyph: u16) -> Option<usize> {
    match t.u8(0)? {
        0 => t.u8(1 + glyph as usize).map(usize::from),
        3 => {
            let n = t.u16(1)? as usize;
            let i = super::first(n, |i| t.u16(3 + (i + 1) * 3).is_none_or(|next| next > glyph))?;
            t.u8(3 + i * 3 + 2).map(usize::from)
        }
        4 => {
            let n = t.u32(1)? as usize;
            let i = super::first(n, |i| t.u32(5 + (i + 1) * 6).is_none_or(|next| next > glyph as u32))?;
            t.u16(5 + i * 6 + 4).map(usize::from)
        }
        _ => None,
    }
}

impl Font<'_> {
    pub(super) fn post_script(&self, glyph: u16, place: &[i16]) -> Option<Vec<Step>> {
        let whole = Whole::read(self)?;
        let private = whole.private(glyph)?;
        let mut run = Run {
            whole: &whole,
            own: private.own,
            place,
            stack: Vec::with_capacity(48),
            parts: None,
            changes: private.changes,
            stems: 0,
            started: whole.second,
            at: [0.0; 2],
            open: false,
            out: Vec::new(),
            steps: 0,
        };
        run.go(whole.shapes.get(glyph as usize)?, 0)?;
        run.close();
        let mut out = run.out;
        // Its own size, if it is not the usual one.
        let units = self.units as f64;
        let m = private.matrix.map(|m| m.map(|v| v * units));
        if let Some(m) = m.filter(|m| [1.0, 0.0, 0.0, 1.0, 0.0, 0.0].iter().zip(m).any(|(a, b)| (a - b).abs() > 1e-6)) {
            let m = crate::path::Transform(m.map(|v| v as f32));
            out.iter_mut().for_each(|s| *s = s.map(|p| m.of(p)));
        }
        Some(out)
    }
}

struct Run<'a, 'b> {
    whole: &'b Whole<'a>,
    own: List<'a>,
    place: &'b [i16],
    stack: Vec<f32>,
    /// How much each change counts here.
    parts: Option<Vec<f32>>,
    changes: u16,
    stems: usize,
    /// What could be the width at the start is behind.
    started: bool,
    at: [f32; 2],
    open: bool,
    out: Vec<Step>,
    steps: u32,
}

impl<'a> Run<'a, '_> {
    fn close(&mut self) {
        if std::mem::take(&mut self.open) {
            self.out.push(Step::Close);
        }
    }
    fn start(&mut self, x: f32, y: f32) {
        self.close();
        self.at = [self.at[0] + x, self.at[1] + y];
        self.open = true;
        self.out.push(Step::Start(self.at));
    }
    fn line(&mut self, x: f32, y: f32) {
        self.at = [self.at[0] + x, self.at[1] + y];
        self.out.push(Step::Line(self.at));
    }
    fn curve(&mut self, v: [f32; 6]) {
        let a = [self.at[0] + v[0], self.at[1] + v[1]];
        let b = [a[0] + v[2], a[1] + v[3]];
        self.at = [b[0] + v[4], b[1] + v[5]];
        self.out.push(Step::Cubic(a, b, self.at));
    }
    /// The first program can have the width of the glyph before what it needs.
    fn width(&mut self, needs: impl Fn(usize) -> bool) {
        if !std::mem::replace(&mut self.started, true) && !needs(self.stack.len()) && !self.stack.is_empty() {
            self.stack.remove(0);
        }
    }
    fn hints(&mut self) {
        self.width(|n| n % 2 == 0);
        self.stems += self.stack.len() / 2;
        self.stack.clear();
    }

    /// `Some(true)`: the glyph ended.
    fn go(&mut self, code: &[u8], deep: u32) -> Option<bool> {
        let mut d = Data(code);
        if deep > 10 {
            return None;
        }
        while let Some(op) = d.u8(0) {
            self.steps += 1;
            if self.steps > 1 << 20 {
                return None;
            }
            d = d.from(1)?;
            let v = match op {
                28 => {
                    let v = d.i16(0)?;
                    d = d.from(2)?;
                    v as f32
                }
                32..=246 => op as f32 - 139.0,
                247..=254 => {
                    let low = d.u8(0)? as i32;
                    d = d.from(1)?;
                    let high = op as i32;
                    (if high < 251 { (high - 247) * 256 + low + 108 } else { -(high - 251) * 256 - low - 108 }) as f32
                }
                255 => {
                    let v = d.u32(0)? as i32;
                    d = d.from(4)?;
                    v as f32 / 65536.0
                }
                _ => {
                    let op = match op {
                        12 => {
                            let more = d.u8(0)?;
                            d = d.from(1)?;
                            100 + more as u32
                        }
                        op => op as u32,
                    };
                    match op {
                        10 | 29 => {
                            let list = if op == 10 { self.own } else { self.whole.every };
                            let more = match list.many {
                                0..1240 => 107,
                                1240..33900 => 1131,
                                _ => 32768,
                            };
                            let i = self.stack.pop()? as i32 + more;
                            if self.go(list.get(usize::try_from(i).ok()?)?, deep + 1)? {
                                return Some(true);
                            }
                        }
                        11 => return Some(false),
                        14 => {
                            self.width(|n| n == 0 || n == 4);
                            return Some(true);
                        }
                        19 | 20 => {
                            self.hints();
                            d = d.from(self.stems.div_ceil(8))?;
                        }
                        op => self.draw(op)?,
                    }
                    continue;
                }
            };
            if self.stack.len() >= 513 {
                return None;
            }
            self.stack.push(v);
        }
        Some(false)
    }

    /// The number of each thing this version of the numbers has.
    fn blend(&mut self) -> Option<()> {
        if self.parts.is_none() {
            let parts = match self.whole.changes {
                Some(c) => c.parts(self.changes, self.place)?,
                None => Vec::new(),
            };
            self.parts = Some(parts);
        }
        let parts = self.parts.as_ref()?;
        let n = self.stack.pop()? as usize;
        let base = self.stack.len().checked_sub(n.checked_mul(parts.len() + 1)?)?;
        for i in 0..n {
            let from = base + n + i * parts.len();
            let more: f32 = self.stack[from..from + parts.len()].iter().zip(parts).map(|(v, by)| v * by).sum();
            self.stack[base + i] += more;
        }
        self.stack.truncate(base + n);
        Some(())
    }

    fn draw(&mut self, op: u32) -> Option<()> {
        match op {
            1 | 3 | 18 | 23 => return Some(self.hints()),
            15 => {
                self.changes = self.stack.pop()? as u16;
                self.parts = None;
                return Some(());
            }
            16 => return self.blend(),
            4 | 22 => self.width(|n| n == 1),
            21 => self.width(|n| n == 2),
            _ => {}
        }
        let s = std::mem::take(&mut self.stack);
        let s = &s[..];
        match op {
            21 => self.start(*s.first()?, *s.get(1)?),
            22 => self.start(*s.first()?, 0.0),
            4 => self.start(0.0, *s.first()?),
            5 => s.as_chunks().0.iter().for_each(|[x, y]| self.line(*x, *y)),
            6 | 7 => {
                for (i, v) in s.iter().enumerate() {
                    if (i % 2 == 0) == (op == 6) { self.line(*v, 0.0) } else { self.line(0.0, *v) }
                }
            }
            8 => s.as_chunks().0.iter().for_each(|v| self.curve(*v)),
            24 => {
                let n = s.len().checked_sub(2)?;
                s[..n].as_chunks().0.iter().for_each(|v| self.curve(*v));
                self.line(s[n], s[n + 1]);
            }
            25 => {
                let (lines, curve) = s.split_at(s.len().checked_sub(6)?);
                lines.as_chunks().0.iter().for_each(|[x, y]| self.line(*x, *y));
                self.curve(*curve.first_chunk()?);
            }
            26 | 27 => {
                let odd = s.len() % 4;
                let mut first = if odd > 0 { s[0] } else { 0.0 };
                for [a, b, c, d] in s[odd.min(1)..].as_chunks().0 {
                    let first = std::mem::take(&mut first);
                    self.curve(if op == 26 { [first, *a, *b, *c, 0.0, *d] } else { [*a, first, *b, *c, *d, 0.0] });
                }
            }
            30 | 31 => {
                let (all, rest) = s.as_chunks::<4>();
                for (i, [a, b, c, d]) in all.iter().enumerate() {
                    let last = if i + 1 == all.len() { rest.first().copied().unwrap_or(0.0) } else { 0.0 };
                    match (i % 2 == 0) == (op == 31) {
                        true => self.curve([*a, 0.0, *b, *c, last, *d]),
                        false => self.curve([0.0, *a, *b, *c, *d, last]),
                    }
                }
            }
            134 => {
                let [a, b, c, d, e, f, g] = *s.first_chunk()?;
                self.curve([a, 0.0, b, c, d, 0.0]);
                self.curve([e, 0.0, f, -c, g, 0.0]);
            }
            135 => {
                self.curve(*s.first_chunk()?);
                self.curve(*s.get(6..)?.first_chunk()?);
            }
            136 => {
                let [a, b, c, d, e, f, g, h, i] = *s.first_chunk()?;
                self.curve([a, b, c, d, e, 0.0]);
                self.curve([f, 0.0, g, h, i, -(b + d + h)]);
            }
            137 => {
                let v: [f32; 11] = *s.first_chunk()?;
                let sum = |k: usize| v[k] + v[k + 2] + v[k + 4] + v[k + 6] + v[k + 8];
                let (x, y) = (sum(0), sum(1));
                let end = if x.abs() > y.abs() { [v[10], -y] } else { [-x, v[10]] };
                self.curve([v[0], v[1], v[2], v[3], v[4], v[5]]);
                self.curve([v[6], v[7], v[8], v[9], end[0], end[1]]);
            }
            _ => {}
        }
        Some(())
    }
}
