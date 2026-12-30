//! The shapes of TrueType.

use super::var::part;
use super::{Data, Font};
use crate::path::{Point, Step};

/// How many glyphs can be inside of others.
const DEEPEST: u32 = 16;

/// A glyph with its points, and four more that say where it starts and ends.
#[derive(Default)]
struct Points {
    at: Vec<Point>,
    /// Those the shape goes through.
    on: Vec<bool>,
    /// The last one of each closed line.
    ends: Vec<usize>,
    edges: [Point; 4],
}

impl<'a> Font<'a> {
    fn glyf(&self, glyph: u16) -> Option<Data<'a>> {
        let places = self.table(b"loca")?;
        let i = glyph as usize;
        let (from, to) = match self.table(b"head")?.u16(50)? {
            0 => (places.u16(i * 2)? as usize * 2, places.u16(i * 2 + 2)? as usize * 2),
            _ => (places.u32(i * 4)? as usize, places.u32(i * 4 + 4)? as usize),
        };
        let all = self.table(b"glyf")?.0;
        Some(Data(all.get(from..to.min(all.len())).unwrap_or(&[])))
    }

    pub(super) fn true_type(&self, glyph: u16, place: &[i16]) -> Option<Vec<Step>> {
        let p = self.points(glyph, place, 0)?;
        // Where the letter starts is not always where the drawing says 0 is.
        let away = p.edges[0][0];
        let mut out = Vec::with_capacity(p.at.len() + p.ends.len() * 2);
        let mut from = 0;
        for &end in &p.ends {
            let line = p.at.get(from..=end)?;
            contour(line, &p.on[from..=end], away, &mut out);
            from = end + 1;
        }
        Some(out)
    }

    /// How much wider its own changes make a glyph.
    pub(super) fn width_in_shape(&self, glyph: u16, place: &[i16]) -> Option<f32> {
        let e = self.points(glyph, place, 0)?.edges;
        Some(e[1][0] - e[0][0])
    }

    fn points(&self, glyph: u16, place: &[i16], deep: u32) -> Option<Points> {
        let g = self.glyf(glyph)?;
        let width = self.width(glyph) as f32;
        let side = self.side(glyph) as f32;
        if g.0.is_empty() {
            let mut p = Points { edges: [[0.0; 2], [width, 0.0], [0.0; 2], [0.0; 2]], ..Points::default() };
            self.vary(glyph, place, &mut p, true);
            return Some(p);
        }
        let start = g.i16(2)? as f32 - side;
        let edges = [[start, 0.0], [start + width, 0.0], [0.0; 2], [0.0; 2]];
        match g.i16(0)? {
            n if n >= 0 => {
                let mut p = simple(g, n as usize)?;
                p.edges = edges;
                self.vary(glyph, place, &mut p, true);
                Some(p)
            }
            _ if deep >= DEEPEST => None,
            _ => self.composite(glyph, g, edges, place, deep),
        }
    }

    fn composite(&self, glyph: u16, g: Data, edges: [Point; 4], place: &[i16], deep: u32) -> Option<Points> {
        struct Part {
            flags: u16,
            glyph: u16,
            args: [i32; 2],
            matrix: [f32; 4],
        }
        let mut parts = Vec::new();
        let mut at = 10;
        loop {
            let (flags, glyph) = (g.u16(at)?, g.u16(at + 2)?);
            at += 4;
            let args = match (flags & 1 != 0, flags & 2 != 0) {
                (true, true) => [g.i16(at)? as i32, g.i16(at + 2)? as i32],
                (true, false) => [g.u16(at)? as i32, g.u16(at + 2)? as i32],
                (false, true) => [g.u8(at)? as i8 as i32, g.u8(at + 1)? as i8 as i32],
                (false, false) => [g.u8(at)? as i32, g.u8(at + 1)? as i32],
            };
            at += if flags & 1 != 0 { 4 } else { 2 };
            let mut number = || {
                at += 2;
                g.i16(at - 2).map(|v| v as f32 / 16384.0)
            };
            let matrix = if flags & 8 != 0 {
                let s = number()?;
                [s, 0.0, 0.0, s]
            } else if flags & 0x40 != 0 {
                [number()?, 0.0, 0.0, number()?]
            } else if flags & 0x80 != 0 {
                [number()?, number()?, number()?, number()?]
            } else {
                [1.0, 0.0, 0.0, 1.0]
            };
            parts.push(Part { flags, glyph, args, matrix });
            if flags & 0x20 == 0 {
                break;
            }
        }
        // Where each part goes can change too.
        let moved = |p: &Part| if p.flags & 2 != 0 { p.args.map(|v| v as f32) } else { [0.0; 2] };
        let mut own = Points { at: parts.iter().map(moved).collect(), edges, ..Points::default() };
        self.vary(glyph, place, &mut own, false);
        let mut out = Points { edges: own.edges, ..Points::default() };
        for (p, by) in parts.iter().zip(own.at) {
            let mut part = self.points(p.glyph, place, deep + 1)?;
            let [a, b, c, d] = p.matrix;
            if p.flags & 0xc8 != 0 {
                part.at.iter_mut().for_each(|p| *p = [p[0] * a + p[1] * c, p[0] * b + p[1] * d]);
            }
            let mut by = by;
            if p.flags & 2 == 0 {
                let (to, from) = (out.at.get(p.args[0] as usize)?, part.at.get(p.args[1] as usize)?);
                by = [to[0] - from[0], to[1] - from[1]];
            } else if p.flags & 0x800 != 0 && p.flags & 0x1000 == 0 {
                by = [by[0] * (a * a + b * b).sqrt(), by[1] * (c * c + d * d).sqrt()];
            }
            if p.flags & 0x200 != 0 {
                out.edges = part.edges;
            }
            let n = out.at.len();
            out.at.extend(part.at.iter().map(|p| [p[0] + by[0], p[1] + by[1]]));
            out.on.extend(part.on);
            out.ends.extend(part.ends.iter().map(|e| e + n));
            if out.at.len() > 1 << 16 {
                return None;
            }
        }
        Some(out)
    }

    /// Moves the points as the place in the font says. `between`: the ones that
    /// are not said go with the ones around.
    fn vary(&self, glyph: u16, place: &[i16], p: &mut Points, between: bool) {
        if place.is_empty() {
            return;
        }
        let n = p.at.len();
        let Some(moves) = self.moves(glyph, place, p, between) else { return };
        for (p, m) in p.at.iter_mut().chain(&mut p.edges).zip(&moves) {
            *p = [p[0] + m[0], p[1] + m[1]];
        }
        debug_assert_eq!(moves.len(), n + 4);
    }

    fn moves(&self, glyph: u16, place: &[i16], p: &Points, between: bool) -> Option<Vec<Point>> {
        let t = self.table(b"gvar")?;
        let axes = t.u16(4)? as usize;
        let i = glyph as usize;
        if glyph >= t.u16(12)? {
            return None;
        }
        let (from, to) = match t.u16(14)? & 1 {
            0 => (t.u16(20 + i * 2)? as usize * 2, t.u16(22 + i * 2)? as usize * 2),
            _ => (t.u32(20 + i * 4)? as usize, t.u32(24 + i * 4)? as usize),
        };
        let start = t.u32(16)? as usize;
        let g = Data(t.0.get(start + from..start + to)?);
        let shared = t.from(t.u32(8)? as usize)?;
        let all = p.at.len() + 4;
        let mut out = vec![[0.0f32; 2]; all];
        let (count, data) = (g.u16(0)?, g.u16(2)? as usize);
        let mut data = Packed(g.from(data)?);
        let everywhere = if count & 0x8000 != 0 { data.points()? } else { None };
        let mut at = 4;
        let mut own = vec![[0.0f32; 2]; all];
        let mut said = vec![false; all];
        for _ in 0..count & 0xfff {
            let (size, index) = (g.u16(at)? as usize, g.u16(at + 2)?);
            at += 4;
            let most = match index & 0x8000 != 0 {
                true => {
                    at += axes * 2;
                    g.from(at - axes * 2)?
                }
                false => shared.from((index & 0xfff) as usize * axes * 2)?,
            };
            let ends = (index & 0x4000 != 0).then_some(at);
            if ends.is_some() {
                at += axes * 4;
            }
            let mut by = 1.0;
            for a in 0..axes {
                let most = most.i16(a * 2)?;
                let region = match ends {
                    Some(at) => [g.i16(at + a * 2)?, most, g.i16(at + (axes + a) * 2)?],
                    None => [most.min(0), most, most.max(0)],
                };
                by *= part(place.get(a).copied().unwrap_or(0), region);
            }
            let mut one = Packed(Data(data.0.0.get(..size)?));
            data = Packed(data.0.from(size)?);
            if by == 0.0 {
                continue;
            }
            let some = if index & 0x2000 != 0 { one.points()? } else { everywhere.clone() };
            let Some(points) = some else {
                let (x, y) = (one.numbers(all)?, one.numbers(all)?);
                for (o, (x, y)) in out.iter_mut().zip(x.into_iter().zip(y)) {
                    *o = [o[0] + x * by, o[1] + y * by];
                }
                continue;
            };
            let (x, y) = (one.numbers(points.len())?, one.numbers(points.len())?);
            own.fill([0.0; 2]);
            said.fill(false);
            for (i, (x, y)) in points.iter().zip(x.into_iter().zip(y)) {
                if let Some(o) = own.get_mut(*i as usize) {
                    *o = [x, y];
                    said[*i as usize] = true;
                }
            }
            if between {
                let mut from = 0;
                for &end in &p.ends {
                    if end < from || end >= p.at.len() {
                        return None;
                    }
                    spread(&p.at[from..=end], &said[from..=end], &mut own[from..=end]);
                    from = end + 1;
                }
            }
            for (o, m) in out.iter_mut().zip(&own) {
                *o = [o[0] + m[0] * by, o[1] + m[1] * by];
            }
        }
        Some(out)
    }
}

/// The points of a closed line that nobody moved go with the two around them.
fn spread(at: &[Point], said: &[bool], moves: &mut [Point]) {
    let known: Vec<usize> = (0..at.len()).filter(|i| said[*i]).collect();
    for (k, &a) in known.iter().enumerate() {
        let b = known[(k + 1) % known.len()];
        let n = (b + at.len() - a - 1) % at.len();
        for i in (0..n).map(|i| (a + 1 + i) % at.len()) {
            for axis in 0..2 {
                let (v, mut p, mut q) = (at[i][axis], (at[a][axis], moves[a][axis]), (at[b][axis], moves[b][axis]));
                if p.0 > q.0 {
                    (p, q) = (q, p);
                }
                moves[i][axis] = if p.0 == q.0 {
                    if p.1 == q.1 { p.1 } else { 0.0 }
                } else if v <= p.0 {
                    p.1
                } else if v >= q.0 {
                    q.1
                } else {
                    p.1 + (v - p.0) * (q.1 - p.1) / (q.0 - p.0)
                };
            }
        }
    }
}

/// Numbers written in as few bytes as they can.
struct Packed<'a>(Data<'a>);

impl Packed<'_> {
    #[inline]
    fn byte(&mut self) -> Option<u8> {
        let b = self.0.u8(0)?;
        self.0 = self.0.from(1)?;
        Some(b)
    }
    #[inline]
    fn word(&mut self) -> Option<u16> {
        Some((self.byte()? as u16) << 8 | self.byte()? as u16)
    }

    /// `Some(None)`: all of them.
    fn points(&mut self) -> Option<Option<Vec<u16>>> {
        let n = match self.byte()? {
            0 => return Some(None),
            b if b & 0x80 != 0 => (b as usize & 0x7f) << 8 | self.byte()? as usize,
            b => b as usize,
        };
        let (mut out, mut last) = (Vec::with_capacity(n), 0u16);
        while out.len() < n {
            let b = self.byte()?;
            for _ in 0..(b & 0x7f) + 1 {
                last = last.wrapping_add(if b & 0x80 != 0 { self.word()? } else { self.byte()? as u16 });
                out.push(last);
            }
        }
        out.truncate(n);
        Some(Some(out))
    }

    fn numbers(&mut self, n: usize) -> Option<Vec<f32>> {
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            let b = self.byte()?;
            for _ in 0..(b & 0x3f) + 1 {
                out.push(match b & 0xc0 {
                    0x80 => 0.0,
                    0x40 => self.word()? as i16 as f32,
                    0xc0 => ((self.word()? as u32) << 16 | self.word()? as u32) as i32 as f32,
                    _ => self.byte()? as i8 as f32,
                });
            }
        }
        out.truncate(n);
        Some(out)
    }
}

fn simple(g: Data, contours: usize) -> Option<Points> {
    let mut p = Points::default();
    for i in 0..contours {
        let end = g.u16(10 + i * 2)? as usize;
        if p.ends.last().is_some_and(|l| *l > end) {
            return None;
        }
        p.ends.push(end);
    }
    let n = p.ends.last().map_or(0, |e| e + 1);
    let mut at = 10 + contours * 2;
    if n == 0 {
        return Some(p);
    }
    at += 2 + g.u16(at)? as usize;
    let mut flags = Vec::with_capacity(n);
    while flags.len() < n {
        let f = g.u8(at)?;
        at += 1;
        let times = if f & 8 != 0 { g.u8(at)? as usize + 1 } else { 1 };
        at += (f & 8 != 0) as usize;
        flags.extend(std::iter::repeat_n(f, times));
    }
    flags.truncate(n);
    // `short`: it takes a byte, and `same` says if it is positive; if it does
    // not and `same` is there, it did not move.
    let mut numbers = |short: u8, same: u8| -> Option<Vec<f32>> {
        let mut last = 0i32;
        let one = |f: &u8| {
            if f & short != 0 {
                let v = g.u8(at)? as i32;
                at += 1;
                last += if f & same != 0 { v } else { -v };
            } else if f & same == 0 {
                last += g.i16(at)? as i32;
                at += 2;
            }
            Some(last as f32)
        };
        flags.iter().map(one).collect()
    };
    let (x, y) = (numbers(2, 16)?, numbers(4, 32)?);
    p.at = x.into_iter().zip(y).map(|(x, y)| [x, y]).collect();
    p.on = flags.iter().map(|f| f & 1 != 0).collect();
    Some(p)
}

/// A closed line: between two points it does not go through there is one it
/// does.
fn contour(at: &[Point], on: &[bool], away: f32, out: &mut Vec<Step>) {
    let n = at.len();
    if n == 0 {
        return;
    }
    let at = |i: usize| [at[i % n][0] - away, at[i % n][1]];
    let half = |a: Point, b: Point| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let first = (0..n).find(|i| on[*i]);
    let start = first.map_or_else(|| half(at(n - 1), at(0)), at);
    let from = first.map_or(0, |f| f + 1);
    out.push(Step::Start(start));
    let mut waiting: Option<Point> = None;
    for i in from..from + n - first.is_some() as usize {
        let p = at(i);
        match (waiting, on[i % n]) {
            (None, true) => out.push(Step::Line(p)),
            (Some(c), true) => {
                out.push(Step::Quadratic(c, p));
                waiting = None;
            }
            (None, false) => waiting = Some(p),
            (Some(c), false) => {
                out.push(Step::Quadratic(c, half(c, p)));
                waiting = Some(p);
            }
        }
    }
    if let Some(c) = waiting {
        out.push(Step::Quadratic(c, start));
    }
    out.push(Step::Close);
}
