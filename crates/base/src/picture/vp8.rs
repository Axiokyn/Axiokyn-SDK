//! The photographs of WebP: one frame of VP8 (RFC 6386).

mod tables;

use super::{Picture, between, doubled};
use tables::{CHANGES, FIRST_STEPS, SMALL, STEPS, TIMES};

/// Bits that say how likely it was that they were zero.
struct Odds<'a> {
    data: std::slice::Iter<'a, u8>,
    value: u64,
    range: u32,
    /// The bits of `value` below the eight that are looked at.
    have: i32,
}

impl<'a> Odds<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data: data.iter(), value: 0, range: 255, have: -8 }
    }
    #[inline]
    fn bit(&mut self, zero: u8) -> bool {
        if self.have < 0 {
            // Past the end there are zeros.
            while self.have <= 40 {
                self.value = self.value << 8 | *self.data.next().unwrap_or(&0) as u64;
                self.have += 8;
            }
        }
        let split = 1 + (((self.range - 1) * zero as u32) >> 8);
        let one = self.value >> self.have >= split as u64;
        if one {
            self.value -= (split as u64) << self.have;
            self.range -= split;
        } else {
            self.range = split;
        }
        let shift = self.range.leading_zeros() - 24;
        self.range <<= shift;
        self.have -= shift as i32;
        one
    }
    fn flag(&mut self) -> bool {
        self.bit(128)
    }
    fn number(&mut self, n: u32) -> i32 {
        (0..n).fold(0, |v, _| v << 1 | self.flag() as i32)
    }
    /// With its sign after it.
    fn signed(&mut self, n: u32) -> i32 {
        let v = self.number(n);
        if self.flag() { -v } else { v }
    }
    /// The same, or 0 if it is not there.
    fn maybe(&mut self, n: u32) -> i32 {
        if self.flag() { self.signed(n) } else { 0 }
    }
}

/// How a block is guessed from what is around it.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Average,
    Slope,
    Down,
    Across,
    DownLeft,
    DownRight,
    MoreDownRight,
    MoreDownLeft,
    MoreRight,
    Up,
}
const WAYS: [Way; 10] = [
    Way::Average,
    Way::Slope,
    Way::Down,
    Way::Across,
    Way::DownLeft,
    Way::DownRight,
    Way::MoreDownRight,
    Way::MoreDownLeft,
    Way::MoreRight,
    Way::Up,
];

/// A part of the picture, with a line over it and a column at its left.
struct Plane {
    line: usize,
    pixels: Vec<u8>,
}

impl Plane {
    fn new(w: usize, h: usize) -> Self {
        // Four more, that some blocks look at.
        let line = w + 5;
        let mut pixels = vec![129; line * (h + 1)];
        pixels[..line].fill(127);
        Self { line, pixels }
    }
    fn at(&self, x: usize, y: usize) -> usize {
        (y + 1) * self.line + x + 1
    }
    /// A square guessed from the line over it and the column at its left.
    fn guess(&mut self, x: usize, y: usize, size: usize, way: Way) {
        let (at, line) = (self.at(x, y), self.line);
        let p = &mut self.pixels;
        match way {
            Way::Average => {
                let over = (y > 0).then(|| p[at - line..][..size].iter().map(|v| *v as usize).sum::<usize>());
                let left = (x > 0).then(|| (0..size).map(|i| p[at + i * line - 1] as usize).sum::<usize>());
                let v = match (over, left) {
                    (Some(a), Some(b)) => (a + b + size) / (size * 2),
                    (Some(a), None) | (None, Some(a)) => (a + size / 2) / size,
                    _ => 128,
                };
                (0..size).for_each(|i| p[at + i * line..][..size].fill(v as u8));
            }
            Way::Down => (0..size).for_each(|i| p.copy_within(at - line..at - line + size, at + i * line)),
            Way::Across => (0..size).for_each(|i| {
                let v = p[at + i * line - 1];
                p[at + i * line..][..size].fill(v);
            }),
            _ => {
                let corner = p[at - line - 1] as i32;
                for i in 0..size {
                    let by = p[at + i * line - 1] as i32 - corner;
                    (0..size).for_each(|k| p[at + i * line + k] = (p[at - line + k] as i32 + by).clamp(0, 255) as u8);
                }
            }
        }
    }
    /// One of four by four. `right` are the four after those over it.
    fn guess_small(&mut self, x: usize, y: usize, way: Way, right: [u8; 4]) {
        let (at, line) = (self.at(x, y), self.line);
        let p = &mut self.pixels;
        // What is around it, from below at the left to over it at the right.
        let e: [u32; 13] = std::array::from_fn(|i| match i {
            0..=3 => p[at + (3 - i) * line - 1],
            4..=8 => p[at - line + i - 5],
            _ => right[i - 9],
        } as u32);
        let two = |i: usize| (e[i] + e[i + 1] + 1) >> 1;
        let three = |a: usize, b: usize, c: usize| (e[a] + 2 * e[b] + e[c] + 2) >> 2;
        // Around that one.
        let mid = |i: usize| three(i - 1, i, i + 1);
        let one = |x: usize, y: usize| match way {
            Way::Average => (e[..4].iter().chain(&e[5..9]).sum::<u32>() + 4) >> 3,
            Way::Slope => (e[5 + x] as i32 + e[3 - y] as i32 - e[4] as i32).clamp(0, 255) as u32,
            Way::Down => mid(5 + x),
            Way::Across => {
                if y == 3 {
                    three(1, 0, 0)
                } else {
                    mid(3 - y)
                }
            }
            Way::DownLeft => {
                if x + y == 6 {
                    three(11, 12, 12)
                } else {
                    mid(6 + x + y)
                }
            }
            Way::DownRight => mid(4 + x - y),
            Way::MoreDownRight => match (2 * x + 8 - y) as i32 - 8 {
                -3 => mid(2),
                -2 => mid(3),
                -1 => mid(4),
                k if k % 2 == 0 => two(4 + k as usize / 2),
                k => mid(4 + k as usize / 2 + 1),
            },
            Way::MoreDownLeft => match (x, y) {
                (3, 2) => mid(10),
                (3, 3) => mid(11),
                _ if y % 2 == 0 => two(5 + x + y / 2),
                _ => mid(6 + x + y / 2),
            },
            Way::MoreRight => match (2 * y + 8 - x) as i32 - 8 {
                -3 => mid(6),
                -2 => mid(5),
                -1 => mid(4),
                k if k % 2 == 0 => two(3 - k as usize / 2),
                k => mid(3 - k as usize / 2),
            },
            Way::Up => match x + 2 * y {
                k @ (0 | 2 | 4) => two(2 - k / 2),
                k @ (1 | 3) => mid(2 - k / 2),
                5 => three(1, 0, 0),
                _ => e[0],
            },
        };
        let block: [[u8; 4]; 4] = std::array::from_fn(|y| std::array::from_fn(|x| one(x, y) as u8));
        block.iter().enumerate().for_each(|(i, row)| p[at + i * line..][..4].copy_from_slice(row));
    }
    /// What the guess was missing.
    fn add(&mut self, x: usize, y: usize, numbers: &[i32; 16]) {
        if *numbers == [0; 16] {
            return;
        }
        let half = |a: i32, b: i32, c: i32, d: i32| {
            let by = |v: i32| v + (v.wrapping_mul(20091) >> 16);
            let less = |v: i32| v.wrapping_mul(35468) >> 16;
            let (e, f) = (a + c, a - c);
            let (g, h) = (less(b) - by(d), by(b) + less(d));
            [e + h, f + g, f - g, e - h]
        };
        let mut mid = [[0; 4]; 4];
        for i in 0..4 {
            let v = half(numbers[i], numbers[i + 4], numbers[i + 8], numbers[i + 12]);
            (0..4).for_each(|k| mid[k][i] = v[k]);
        }
        for (i, [a, b, c, d]) in mid.into_iter().enumerate() {
            let at = self.at(x, y + i);
            for (p, v) in self.pixels[at..].iter_mut().zip(half(a, b, c, d)) {
                *p = (*p as i32 + ((v + 4) >> 3)).clamp(0, 255) as u8;
            }
        }
    }
}

type Chances = [[[[u8; 11]; 3]; 8]; 4];

/// The numbers of a block, times their steps; how many were written.
fn numbers(
    b: &mut Odds,
    chances: &[[[u8; 11]; 3]; 8],
    from: usize,
    before: u8,
    steps: [i32; 2],
    out: &mut [i32; 16],
) -> usize {
    const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
    const BANDS: [usize; 17] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7, 0];
    const LONG: [&[u8]; 4] = [
        &[173, 148, 140],
        &[176, 155, 140, 135],
        &[180, 157, 141, 134, 130],
        &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129],
    ];
    let mut n = from;
    let mut p = &chances[BANDS[n]][before as usize];
    while n < 16 {
        if !b.bit(p[0]) {
            return n;
        }
        while !b.bit(p[1]) {
            n += 1;
            if n == 16 {
                return 16;
            }
            p = &chances[BANDS[n]][0];
        }
        let v = if !b.bit(p[2]) {
            1
        } else if !b.bit(p[3]) {
            if !b.bit(p[4]) { 2 } else { 3 + b.bit(p[5]) as i32 }
        } else if !b.bit(p[6]) {
            if !b.bit(p[7]) { 5 + b.bit(159) as i32 } else { 7 + 2 * b.bit(165) as i32 + b.bit(145) as i32 }
        } else {
            let high = b.bit(p[8]) as usize;
            let kind = 2 * high + b.bit(p[9 + high]) as usize;
            LONG[kind].iter().fold(0, |v, p| v * 2 + b.bit(*p) as i32) + 3 + (8 << kind)
        };
        let next = if v == 1 { 1 } else { 2 };
        out[ZIGZAG[n]] = (if b.flag() { -v } else { v } * steps[(n > 0) as usize]) as i16 as i32;
        n += 1;
        p = &chances[BANDS[n]][next];
    }
    16
}

/// How much the edges of a square are softened.
#[derive(Clone, Copy, Default)]
struct Soft {
    level: i32,
    inside: bool,
}

/// What a part of the picture has of its own.
#[derive(Clone, Copy, Default)]
struct Area {
    steps: [[i32; 2]; 3],
    level: i32,
}

pub fn read(data: &[u8], most: u64) -> Option<Picture> {
    let &[t0, t1, t2, 0x9d, 1, 0x2a, w0, w1, h0, h1, ref rest @ ..] = data else { return None };
    // (Only a whole picture; which of its ways, two things say later.)
    let first = (t0 as usize | (t1 as usize) << 8 | (t2 as usize) << 16) >> 5;
    let (w, h) = (u16::from_le_bytes([w0, w1 & 63]) as usize, u16::from_le_bytes([h0, h1 & 63]) as usize);
    if t0 & 1 == 1 {
        return None;
    }
    let mut out = Picture::new(w, h, most)?;
    let (head, rest) = rest.split_at_checked(first)?;
    let mut b = Odds::new(head);
    b.number(2);

    let mut areas = [(0, 0); 4];
    let (mut own_areas, mut told, mut which) = (false, false, [255u8; 3]);
    let mut apart = false;
    if b.flag() {
        own_areas = true;
        told = b.flag();
        if b.flag() {
            apart = b.flag();
            areas.iter_mut().for_each(|a| a.0 = b.maybe(7));
            areas.iter_mut().for_each(|a| a.1 = b.maybe(6));
        }
        if told {
            which = [0; 3].map(|_| if b.flag() { b.number(8) as u8 } else { 255 });
        }
    }
    let simple = b.flag();
    let (level, sharp) = (b.number(6), b.number(3));
    let (mut whole_more, mut small_more) = (0, 0);
    if b.flag() && b.flag() {
        let more = [0; 8].map(|_| b.maybe(6));
        (whole_more, small_more) = (more[0], more[0] + more[4]);
    }
    let parts = 1usize << b.number(2);
    let base = b.number(7);
    let [first_y, first_2, rest_2, first_c, rest_c] = [0; 5].map(|_| b.maybe(4));
    let areas = areas.map(|(q, l)| {
        let q = if apart { q } else { base + q };
        let (one, more) = (
            |by: i32| FIRST_STEPS[(q + by).clamp(0, 127) as usize] as i32,
            |by: i32| STEPS[(q + by).clamp(0, 127) as usize] as i32,
        );
        Area {
            steps: [
                [one(first_y), more(0)],
                [one(first_2) * 2, (more(rest_2) * 155 / 100).max(8)],
                [one(first_c).min(132), more(rest_c)],
            ],
            level: if apart { l } else { level + l },
        }
    });
    b.flag();
    let mut chances: Chances = TIMES;
    for (own, changes) in chances.as_flattened_mut().iter_mut().zip(CHANGES.as_flattened()) {
        for (p, change) in own.as_flattened_mut().iter_mut().zip(changes.as_flattened()) {
            if b.bit(*change) {
                *p = b.number(8) as u8;
            }
        }
    }
    let empty = b.flag().then(|| b.number(8) as u8);

    let (across, down) = (w.div_ceil(16), h.div_ceil(16));
    let (sizes, mut data) = rest.split_at_checked(3 * (parts - 1))?;
    let mut streams = Vec::new();
    for s in sizes.as_chunks::<3>().0 {
        let (own, rest) = data.split_at(data.len().min(s[0] as usize | (s[1] as usize) << 8 | (s[2] as usize) << 16));
        streams.push(Odds::new(own));
        data = rest;
    }
    streams.push(Odds::new(data));

    let mut light = Plane::new(across * 16, down * 16);
    let mut colours = [0; 2].map(|_| Plane::new(across * 8, down * 8));
    let mut soft = Vec::with_capacity(across * down);
    // What was over each square: how its small ones were guessed, and which
    // had something written.
    let mut ways_over = vec![[Way::Average; 4]; across];
    let mut full_over = vec![[0u8; 9]; across];
    for y in 0..down {
        let stream = &mut streams[y % parts];
        let (mut ways_left, mut full_left) = ([Way::Average; 4], [0u8; 9]);
        for x in 0..across {
            let area = match told {
                true if b.bit(which[0]) => 2 + b.bit(which[2]) as usize,
                true => b.bit(which[1]) as usize,
                false => 0,
            };
            let area = areas[if own_areas { area } else { 0 }];
            let none = empty.is_some_and(|p| b.bit(p));

            // How it is guessed.
            let mut small = [Way::Average; 16];
            let whole = match b.bit(145) {
                false => None,
                true if b.bit(156) => Some(if b.bit(128) { Way::Slope } else { Way::Across }),
                true => Some(if b.bit(163) { Way::Down } else { Way::Average }),
            };
            let over = &mut ways_over[x];
            if let Some(way) = whole {
                (*over, ways_left) = ([way; 4], [way; 4]);
            } else {
                for (i, to) in small.iter_mut().enumerate() {
                    let p = &SMALL[over[i % 4] as usize][ways_left[i / 4] as usize];
                    let n = if !b.bit(p[0]) {
                        0
                    } else if !b.bit(p[1]) {
                        1
                    } else if !b.bit(p[2]) {
                        2
                    } else if !b.bit(p[3]) {
                        if !b.bit(p[4]) { 3 } else { 5 + b.bit(p[5]) as usize }
                    } else if !b.bit(p[6]) {
                        4
                    } else if !b.bit(p[7]) {
                        7
                    } else {
                        8 + b.bit(p[8]) as usize
                    };
                    *to = WAYS[n];
                    (over[i % 4], ways_left[i / 4]) = (*to, *to);
                }
            }
            let coloured = match b.bit(142) {
                false => Way::Average,
                true if !b.bit(114) => Way::Down,
                true => {
                    if b.bit(183) {
                        Way::Slope
                    } else {
                        Way::Across
                    }
                }
            };

            // What it was missing.
            let mut blocks = [[0; 16]; 24];
            let over = &mut full_over[x];
            let mut something = false;
            if none {
                // (That of the whole square stays when it has none.)
                let keep = if whole.is_some() { 9 } else { 8 };
                over[..keep].fill(0);
                full_left[..keep].fill(0);
            } else {
                let mut from = 0;
                if whole.is_some() {
                    let mut firsts = [0; 16];
                    let n = numbers(stream, &chances[1], 0, over[8] + full_left[8], area.steps[1], &mut firsts);
                    (over[8], full_left[8]) = ((n > 0) as u8, (n > 0) as u8);
                    something = n > 0;
                    spread(&firsts, &mut blocks);
                    from = 1;
                }
                let kind = if from == 1 { 0 } else { 3 };
                for (i, block) in blocks.iter_mut().enumerate() {
                    // Its place in the two lists, for the light and the colours.
                    let (across, down, kind, from, steps) = match i {
                        0..16 => (i % 4, i / 4, kind, from, area.steps[0]),
                        _ => {
                            let own = 4 + (i - 16) / 4 * 2;
                            (own + i % 2, own + i / 2 % 2, 2, 0, area.steps[2])
                        }
                    };
                    let n = numbers(stream, &chances[kind], from, over[across] + full_left[down], steps, block);
                    let full = n > from;
                    (over[across], full_left[down]) = (full as u8, full as u8);
                    something |= full;
                }
            }

            let (px, py) = (x * 16, y * 16);
            if let Some(way) = whole {
                light.guess(px, py, 16, way);
                (0..16).for_each(|i| light.add(px + i % 4 * 4, py + i / 4 * 4, &blocks[i]));
            } else {
                // Those at the right look at the square after the one over it.
                let at = light.at(px + 16, py) - light.line;
                let mut far = [127; 4];
                if y > 0 {
                    far = match x + 1 < across {
                        true => std::array::from_fn(|i| light.pixels[at + i]),
                        false => [light.pixels[at - 1]; 4],
                    };
                }
                for (i, way) in small.into_iter().enumerate() {
                    let (x, y) = (px + i % 4 * 4, py + i / 4 * 4);
                    let at = light.at(x + 4, y) - light.line;
                    let right = if i % 4 == 3 { far } else { std::array::from_fn(|i| light.pixels[at + i]) };
                    light.guess_small(x, y, way, right);
                    light.add(x, y, &blocks[i]);
                }
            }
            for (k, plane) in colours.iter_mut().enumerate() {
                plane.guess(x * 8, y * 8, 8, coloured);
                (0..4).for_each(|i| plane.add(x * 8 + i % 2 * 4, y * 8 + i / 2 * 4, &blocks[16 + k * 4 + i]));
            }
            let more = if whole.is_some() { whole_more } else { small_more };
            soft.push(Soft {
                level: (area.level.clamp(0, 63) + more).clamp(0, 63),
                inside: something || whole.is_none(),
            });
        }
    }

    for (i, s) in soft.iter().enumerate().filter(|s| s.1.level > 0) {
        soften(&mut light, &mut colours, [i % across, i / across], *s, sharp, simple);
    }

    // From light and colours to the pixels.
    let half = [w.div_ceil(2), h.div_ceil(2)];
    let mut lines = [vec![0; w], vec![0; w]];
    for (y, row) in out.rgba.chunks_exact_mut(w * 4).enumerate() {
        for (plane, line) in colours.iter().zip(&mut lines) {
            let [near, far] = between(y, half[1]).map(|y| &plane.pixels[plane.at(0, y)..][..half[0]]);
            doubled(near, far, [8, 8], line);
        }
        let light = &light.pixels[light.at(0, y)..][..w];
        for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let part = |v: u8, by: i32| (v as i32 * by) >> 8;
            let (y, u, v) = (part(light[x], 19077), lines[0][x], lines[1][x]);
            let c = |v: i32| (v >> 6).clamp(0, 255) as u8;
            *to = [
                c(y + part(v, 26149) - 14234),
                c(y - part(u, 6419) - part(v, 13320) + 8708),
                c(y + part(u, 33050) - 17685),
                255,
            ];
        }
    }
    Some(out)
}

/// The first number of each of the sixteen, which come together.
fn spread(firsts: &[i32; 16], blocks: &mut [[i32; 16]; 24]) {
    let half = |a: i32, b: i32, c: i32, d: i32| {
        let (e, f, g, h) = (a + d, b + c, b - c, a - d);
        [e + f, g + h, e - f, h - g]
    };
    let mut mid = [[0; 4]; 4];
    for i in 0..4 {
        let v = half(firsts[i], firsts[i + 4], firsts[i + 8], firsts[i + 12]);
        (0..4).for_each(|k| mid[k][i] = v[k]);
    }
    for (i, [a, b, c, d]) in mid.into_iter().enumerate() {
        for (k, v) in half(a, b, c, d).into_iter().enumerate() {
            blocks[i * 4 + k][0] = ((v + 3) >> 3) as i16 as i32;
        }
    }
}

/// The edges of a square and of those inside it, so that they are not seen.
fn soften(light: &mut Plane, colours: &mut [Plane; 2], [x, y]: [usize; 2], s: Soft, sharp: i32, simple: bool) {
    let mut inner = s.level;
    if sharp > 0 {
        inner = (inner >> if sharp > 4 { 2 } else { 1 }).min(9 - sharp);
    }
    let inner = inner.max(1);
    let edge = Edge {
        most: 0,
        inner,
        high: match s.level {
            40.. => 2,
            15.. => 1,
            _ => 0,
        },
        simple,
    };
    let outside = Edge { most: (s.level + 2) * 2 + inner, ..edge };
    let inside = Edge { most: s.level * 2 + inner, ..edge };
    let mut planes = vec![(light, 16)];
    if !simple {
        planes.extend(colours.iter_mut().map(|c| (c, 8)));
    }
    for (plane, size) in planes {
        let (at, line) = (plane.at(x * size, y * size), plane.line);
        for (step, along, there) in [(1, line, x > 0), (line, 1, y > 0)] {
            if there {
                (0..size).for_each(|i| outside.soften(&mut plane.pixels, at + i * along, step, true));
            }
            if s.inside {
                for k in (4..size).step_by(4) {
                    (0..size).for_each(|i| inside.soften(&mut plane.pixels, at + k * step + i * along, step, false));
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Edge {
    most: i32,
    inner: i32,
    high: i32,
    simple: bool,
}

impl Edge {
    /// The pixels across an edge, `at` the first one after it.
    #[inline]
    fn soften(&self, p: &mut [u8], at: usize, step: usize, wide: bool) {
        let v = |i: isize| p[at.wrapping_add_signed(i * step as isize)] as i32;
        let (p1, p0, q0, q1) = (v(-2), v(-1), v(0), v(1));
        if (p0 - q0).abs() * 4 + (p1 - q1).abs() > self.most * 2 + 1 {
            return;
        }
        let small = |v: i32| v.clamp(-128, 127);
        let to = |v: i32, by: i32| (small(v - 128 + by) + 128) as u8;
        let mut put = |i: isize, v: u8| p[at.wrapping_add_signed(i * step as isize)] = v;
        // How far to move the two in the middle.
        let both = |v: i32| (small(v + 4) >> 3, small(v + 3) >> 3);
        if self.simple {
            let (a, b) = both(small(small(p1 - q1) + 3 * (q0 - p0)));
            put(0, to(q0, -a));
            put(-1, to(p0, b));
            return;
        }
        let (p3, p2, q2, q3) = {
            let v = |i: isize| p[at.wrapping_add_signed(i * step as isize)] as i32;
            (v(-4), v(-3), v(2), v(3))
        };
        if [p3 - p2, p2 - p1, p1 - p0, q1 - q0, q2 - q1, q3 - q2].iter().any(|d| d.abs() > self.inner) {
            return;
        }
        let mut put = |i: isize, v: u8| p[at.wrapping_add_signed(i * step as isize)] = v;
        let high = (p1 - p0).abs() > self.high || (q1 - q0).abs() > self.high;
        if high || !wide {
            let (a, b) = both(small(if high { small(p1 - q1) } else { 0 } + 3 * (q0 - p0)));
            put(0, to(q0, -a));
            put(-1, to(p0, b));
            if !high {
                let a = (a + 1) >> 1;
                put(1, to(q1, -a));
                put(-2, to(p1, a));
            }
        } else {
            let w = small(small(p1 - q1) + 3 * (q0 - p0));
            for (i, (q, p, by)) in (0isize..).zip([(q0, p0, 27), (q1, p1, 18), (q2, p2, 9)]) {
                let a = small((by * w + 63) >> 7);
                put(i, to(q, -a));
                put(-1 - i, to(p, a));
            }
        }
    }
}
