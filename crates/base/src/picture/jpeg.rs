//! Photographs in JPEG (ITU T.81): in one pass or progressive, gray, coloured
//! or for printing. Of one that is cut or damaged, what can be read.

use super::{Picture, Small, between, doubled, spare};
use std::num::Wrapping;

/// Where each number of a block goes.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];

/// The first bit first; past the end, or a marker, zeros.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    bits: u64,
    have: u32,
    /// The bits given that were not there.
    made_up: u32,
}

impl Bits<'_> {
    #[inline]
    fn fill(&mut self) {
        while self.have <= 56 {
            let b = match (self.data.get(self.at), self.data.get(self.at + 1)) {
                (Some(0xff), Some(0)) => {
                    self.at += 2;
                    0xff
                }
                (Some(&b), _) if b != 0xff => {
                    self.at += 1;
                    b
                }
                _ => {
                    self.made_up = self.made_up.saturating_add(8);
                    0
                }
            };
            self.bits |= (b as u64) << (56 - self.have);
            self.have += 8;
        }
    }
    #[inline]
    fn take(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        if self.have < n {
            self.fill();
        }
        let v = (self.bits >> (64 - n)) as u32;
        self.bits <<= n;
        self.have -= n;
        v
    }
    /// A number of so many bits; the lower half of them are the negative ones.
    #[inline]
    fn number(&mut self, n: u32) -> i32 {
        let v = self.take(n) as i32;
        if n > 0 && v < 1 << (n - 1) { v - (1 << n) + 1 } else { v }
    }
    fn ended(&self) -> bool {
        self.made_up > self.have
    }
    /// After the next marker that says where to go on, if that is what comes.
    fn restart(&mut self) -> bool {
        let next = self.data[self.at..].windows(2).position(|m| m[0] == 0xff && !matches!(m[1], 0 | 0xff));
        let Some(i) = next.map(|i| self.at + i).filter(|i| matches!(self.data[i + 1], 0xd0..=0xd7)) else {
            return false;
        };
        *self = Self { data: self.data, at: i + 2, bits: 0, have: 0, made_up: 0 };
        true
    }
}

const FAST: u32 = 9;

#[derive(Clone)]
struct Codes {
    /// What a short one means, and its bits.
    fast: Vec<(u8, u8)>,
    /// For each number of bits, one more than its last code, and how far the
    /// place of its values is from the code.
    ends: [(i32, i32); 17],
    values: Vec<u8>,
}

impl Codes {
    fn new(counts: &[u8; 16], values: &[u8]) -> Option<Self> {
        let mut out = Self { fast: vec![(0, 0); 1 << FAST], ends: [(0, 0); 17], values: values.to_vec() };
        let (mut code, mut at) = (0u32, 0usize);
        for (bits, &n) in (1u32..).zip(counts) {
            out.ends[bits as usize] = ((code + n as u32) as i32, at as i32 - code as i32);
            for _ in 0..n {
                if code >> bits != 0 {
                    return None;
                }
                if bits <= FAST {
                    let first = (code << (FAST - bits)) as usize;
                    out.fast[first..first + (1 << (FAST - bits))].fill((values[at], bits as u8));
                }
                code += 1;
                at += 1;
            }
            code <<= 1;
        }
        Some(out)
    }
    #[inline]
    fn next(&self, b: &mut Bits) -> Option<u8> {
        if b.have < 16 {
            b.fill();
        }
        let (value, bits) = self.fast[(b.bits >> (64 - FAST)) as usize];
        if bits > 0 {
            b.take(bits as u32);
            return Some(value);
        }
        for bits in FAST + 1..17 {
            let code = (b.bits >> (64 - bits)) as i32;
            let (end, to_place) = self.ends[bits as usize];
            if code < end {
                b.take(bits);
                return self.values.get((code + to_place) as usize).copied();
            }
        }
        None
    }
}

/// One of the pictures it is made of: how light it is, and its colours.
struct Part {
    name: u8,
    /// How many blocks of it are in a group, across and down.
    h: usize,
    v: usize,
    quant: usize,
    steps: Option<[u16; 64]>,
    /// Its own size in pixels, and the one it is painted in.
    size: [usize; 2],
    small: [usize; 2],
    /// Blocks in a line, with those that only fill the last group.
    stride: usize,
    /// All its numbers, when they come in several passes: of each block the 64
    /// of them, or only the first one if the others are not going to be seen.
    numbers: Vec<i16>,
    each: usize,
    pixels: Vec<u8>,
    /// The pixels of a block across and down: eight, or fewer if it is read
    /// smaller than it is.
    side: usize,
    codes: [usize; 2],
    last: i32,
}

/// What a pass brings.
struct Pass {
    from: usize,
    to: usize,
    /// The bits they had already, and the ones that are left for later.
    had: u8,
    left: u8,
    /// Blocks that have nothing more.
    empty: u32,
}

#[derive(Default)]
struct File {
    most_pixels: u64,
    fit: Option<[u32; 2]>,
    /// How many pixels across and down are one: 1, 2, 4 or 8.
    by: usize,
    size: [usize; 2],
    progressive: bool,
    parts: Vec<Part>,
    quants: [Option<[u16; 64]>; 4],
    codes: [[Option<Codes>; 4]; 2],
    restart: usize,
    adobe: Option<u8>,
    held: u8,
    passes: usize,
}

pub fn read(file: &[u8], most: u64) -> Option<Picture> {
    let p = read_small(file, None, most)?;
    Some(p.picture.upright(p.held))
}

/// Its pixels, or fewer of them if it is going to fit in a size that is much
/// smaller.
pub fn read_small(file: &[u8], fit: Option<[u32; 2]>, most: u64) -> Option<Small> {
    let mut f = File { most_pixels: most, fit, by: 1, ..File::default() };
    let mut at = 2;
    // Until its end or, if it is cut, where it can.
    while f.segment(file, &mut at)? {}
    if f.passes == 0 {
        return None;
    }
    let (size, by) = (f.size.map(|v| v as u32), f.by as u32);
    let held = if (1..=8).contains(&f.held) { f.held } else { 1 };
    Some(Small { picture: f.paint()?, size, by, held })
}

impl File {
    /// What comes next, up to the end.
    fn segment(&mut self, file: &[u8], at: &mut usize) -> Option<bool> {
        let cut = if self.passes > 0 { Some(false) } else { None };
        let Some(i) = file[*at..].windows(2).position(|m| m[0] == 0xff && !matches!(m[1], 0 | 0xff)) else {
            return cut;
        };
        let kind = file[*at + i + 1];
        *at += i + 2;
        if matches!(kind, 1 | 0xd0..=0xd8) {
            return Some(true);
        }
        let rest = &file[*at..];
        let size = rest.first_chunk().map_or(0, |n| u16::from_be_bytes(*n) as usize);
        let Some(data) = rest.get(2..size).filter(|_| kind != 0xd9) else { return cut };
        *at += size;
        match kind {
            0xc0..=0xc2 => self.frame(data, kind == 0xc2, file.len())?,
            // Kinds that nobody writes.
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return None,
            0xc4 => self.read_codes(data)?,
            0xdb => self.read_steps(data)?,
            0xdd => self.restart = u16::from_be_bytes(*data.first_chunk()?) as usize,
            0xda => {
                self.passes += 1;
                // (No photograph has so many.)
                if self.passes > 256 || self.parts.is_empty() {
                    return cut;
                }
                let mut bits = Bits { data: file, at: *at, bits: 0, have: 0, made_up: 0 };
                if self.pass(data, &mut bits).is_none() && self.passes == 1 {
                    return None;
                }
                *at = bits.at;
            }
            0xe1 => self.held = data.strip_prefix(b"Exif\0\0").and_then(held).unwrap_or(self.held),
            0xee if data.starts_with(b"Adobe") => self.adobe = data.get(11).copied(),
            _ => {}
        }
        Some(true)
    }

    fn frame(&mut self, data: &[u8], progressive: bool, file: usize) -> Option<()> {
        let &[8, h0, h1, w0, w1, n @ (1 | 3 | 4), ref parts @ ..] = data else { return None };
        let (w, h) = (u16::from_be_bytes([w0, w1]) as usize, u16::from_be_bytes([h0, h1]) as usize);
        let n_pixels = w as u64 * h as u64;
        // Not one that says it is enormous and has nothing: with one bit for
        // each block, and most of it lost, there would be more.
        let limit = self.most_pixels.min((file as u64 * 4096).max(1 << 22));
        if !self.parts.is_empty() || n_pixels == 0 || n_pixels > limit {
            return None;
        }
        (self.size, self.progressive) = ([w, h], progressive);
        if let Some(fit) = self.fit {
            // Nobody may have said yet how it was held.
            let [w, h] = [w as u32, h as u32];
            self.by = 1 << spare([w, h], fit).min(spare([h, w], fit)).min(8).ilog2();
        }
        for p in parts.as_chunks::<3>().0.get(..n as usize)? {
            let (h, v) = ((p[1] >> 4) as usize, (p[1] & 15) as usize);
            if !(1..=4).contains(&h) || !(1..=4).contains(&v) || p[2] > 3 {
                return None;
            }
            self.parts.push(Part {
                name: p[0],
                h,
                v,
                quant: p[2] as usize,
                steps: None,
                size: [0; 2],
                small: [0; 2],
                stride: 0,
                numbers: Vec::new(),
                each: if self.by == 8 { 1 } else { 64 },
                pixels: Vec::new(),
                side: 8 / self.by,
                codes: [0; 2],
                last: 0,
            });
        }
        let most = self.most();
        let groups = self.groups();
        for p in &mut self.parts {
            p.size = [(w * p.h).div_ceil(most[0]), (h * p.v).div_ceil(most[1])];
            p.small = p.size.map(|v| v.div_ceil(self.by));
            p.stride = groups[0] * p.h;
            let blocks = p.stride * groups[1] * p.v;
            p.numbers = vec![0; if progressive { blocks * p.each } else { 0 }];
            // What does not come is gray.
            p.pixels = vec![128; blocks * p.side * p.side];
        }
        Some(())
    }
    fn most(&self) -> [usize; 2] {
        let most = |f: fn(&Part) -> usize| self.parts.iter().map(f).max().unwrap_or(1);
        [most(|p| p.h), most(|p| p.v)]
    }
    fn groups(&self) -> [usize; 2] {
        let [h, v] = self.most();
        [self.size[0].div_ceil(h * 8), self.size[1].div_ceil(v * 8)]
    }

    fn read_steps(&mut self, mut data: &[u8]) -> Option<()> {
        while let [head, rest @ ..] = data {
            let two = head >> 4 != 0;
            let (own, rest) = rest.split_at_checked(if two { 128 } else { 64 })?;
            let mut steps = [0; 64];
            for (i, to) in ZIGZAG.iter().enumerate() {
                steps[*to as usize] =
                    if two { u16::from_be_bytes([own[i * 2], own[i * 2 + 1]]) } else { own[i] as u16 };
            }
            *self.quants.get_mut((head & 15) as usize)? = Some(steps);
            data = rest;
        }
        Some(())
    }
    fn read_codes(&mut self, mut data: &[u8]) -> Option<()> {
        while let [head, rest @ ..] = data {
            let (counts, rest) = rest.split_first_chunk()?;
            let (values, rest) = rest.split_at_checked(counts.iter().map(|&n| n as usize).sum())?;
            let to = self.codes.get_mut((head >> 4) as usize)?.get_mut((head & 15) as usize)?;
            *to = Some(Codes::new(counts, values)?);
            data = rest;
        }
        Some(())
    }

    fn pass(&mut self, head: &[u8], b: &mut Bits) -> Option<()> {
        let (&n, rest) = head.split_first()?;
        let (names, rest) = rest.split_at_checked(n as usize * 2)?;
        let &[from, to, how, ..] = rest else { return None };
        let mut all = Vec::new();
        for &[name, codes] in names.as_chunks().0 {
            let i = self.parts.iter().position(|p| p.name == name).filter(|i| !all.contains(i))?;
            let part = &mut self.parts[i];
            part.codes = [(codes >> 4) as usize & 3, (codes & 15) as usize & 3];
            part.steps = part.steps.or(self.quants[part.quant]);
            part.last = 0;
            all.push(i);
        }
        let mut pass = match self.progressive {
            true => Pass { from: from as usize, to: to as usize, had: how >> 4, left: how & 15, empty: 0 },
            false => Pass { from: 0, to: 63, had: 0, left: 0, empty: 0 },
        };
        let one = all.len() == 1;
        // In several passes, how light each block is comes apart from the rest.
        let mixed = self.progressive && pass.from == 0 && pass.to > 0;
        if pass.to > 63 || pass.from > pass.to || pass.left > 13 || all.is_empty() || (pass.from > 0 && !one) || mixed {
            return None;
        }
        // Alone it comes block by block, and only the ones that are seen.
        let groups = match one {
            true => self.parts[all[0]].size.map(|v| v.div_ceil(8)),
            false => self.groups(),
        };
        // Of each block only how light it is: the rest is not even looked at.
        if self.progressive && self.by == 8 && pass.from > 0 {
            return Some(());
        }
        let mut skip = false;
        for i in 0..groups[0] * groups[1] {
            if self.restart > 0 && i > 0 && i.is_multiple_of(self.restart) {
                if !b.restart() {
                    return Some(());
                }
                self.parts.iter_mut().for_each(|p| p.last = 0);
                (pass.empty, skip) = (0, false);
            }
            if skip {
                continue;
            }
            let (x, y) = (i % groups[0], i / groups[0]);
            for &at in &all {
                let part = &mut self.parts[at];
                let (h, v) = if one { (1, 1) } else { (part.h, part.v) };
                for k in 0..h * v {
                    let block = (y * v + k / h) * part.stride + x * h + k % h;
                    skip |= part.block(block, &self.codes, b, &mut pass, self.progressive).is_none() || b.ended();
                }
            }
            // It is damaged: up to where it can go on, if it says.
            if skip && self.restart == 0 {
                break;
            }
        }
        Some(())
    }
}

impl Part {
    fn block(
        &mut self,
        i: usize,
        codes: &[[Option<Codes>; 4]; 2],
        b: &mut Bits,
        pass: &mut Pass,
        later: bool,
    ) -> Option<()> {
        let mut own = [0; 64];
        let to = if later { self.numbers.get_mut(i * self.each..(i + 1) * self.each)? } else { &mut own[..] };
        let [first, others] = [0, 1].map(|k| codes[k][self.codes[k]].as_ref());
        let one = 1i16 << pass.left;
        if pass.from == 0 {
            if pass.had == 0 {
                let n = first?.next(b)?.min(16);
                self.last = self.last.wrapping_add(b.number(n as u32));
                to[0] = (self.last << pass.left) as i16;
            } else if b.take(1) == 1 {
                to[0] |= one;
            }
        }
        let mut k = pass.from.max(1);
        if pass.had == 0 {
            if pass.empty > 0 {
                pass.empty -= 1;
                return Some(());
            }
            while k <= pass.to {
                let v = others?.next(b)?;
                let (zeros, n) = ((v >> 4) as usize, (v & 15) as u32);
                match (zeros, n) {
                    (15, 0) => k += 16,
                    (_, 0) => {
                        pass.empty = (1 << zeros) - 1 + b.take(zeros as u32);
                        break;
                    }
                    _ => {
                        k += zeros;
                        *to.get_mut(*ZIGZAG.get(k)? as usize)? = (b.number(n) << pass.left) as i16;
                        k += 1;
                    }
                }
            }
        } else if k <= pass.to {
            // One more bit of the ones that are, and the ones that begin.
            let more = |v: &mut i16, b: &mut Bits| {
                if b.take(1) == 1 && *v & one == 0 {
                    *v = v.wrapping_add(if *v > 0 { one } else { -one });
                }
            };
            while pass.empty == 0 && k <= pass.to {
                let v = others?.next(b)?;
                let (mut zeros, n) = (v >> 4, v & 15);
                let new = match n {
                    0 if zeros < 15 => {
                        pass.empty = (1 << zeros) + b.take(zeros as u32);
                        break;
                    }
                    0 => 0,
                    _ => {
                        if b.take(1) == 1 {
                            one
                        } else {
                            -one
                        }
                    }
                };
                while k <= pass.to {
                    let v = &mut to[ZIGZAG[k] as usize];
                    k += 1;
                    if *v != 0 {
                        more(v, b);
                    } else if zeros == 0 {
                        *v = new;
                        break;
                    } else {
                        zeros -= 1;
                    }
                }
            }
            if pass.empty > 0 {
                pass.empty -= 1;
                for i in &ZIGZAG[k..=pass.to] {
                    if to[*i as usize] != 0 {
                        more(&mut to[*i as usize], b);
                    }
                }
            }
        }
        if !later {
            self.put(i, &own);
        }
        Some(())
    }

    /// A block of pixels from its numbers.
    fn put(&mut self, i: usize, numbers: &[i16; 64]) {
        let Some(steps) = &self.steps else { return };
        let (side, line) = (self.side, self.stride * self.side);
        let at = i / self.stride * line * side + i % self.stride * side;
        if side == 1 {
            self.pixels[at] = middle(numbers[0], steps);
            return;
        }
        let block = waves(numbers, steps);
        if side == 8 {
            for (y, row) in block.as_chunks::<8>().0.iter().enumerate() {
                self.pixels[at + y * line..][..8].copy_from_slice(row);
            }
            return;
        }
        let by = 8 / side;
        for (y, rows) in block.chunks_exact(by * 8).enumerate() {
            for (x, to) in self.pixels[at + y * line..][..side].iter_mut().enumerate() {
                let sum = rows.chunks_exact(8).flat_map(|r| &r[x * by..(x + 1) * by]).map(|v| *v as usize);
                *to = ((sum.sum::<usize>() + by * by / 2) / (by * by)) as u8;
            }
        }
    }

    /// The line `y` of the whole picture, of this part.
    fn line(&self, y: usize, most: [usize; 2], out: &mut [u8]) {
        let [w, h] = self.small;
        let row = |y: usize| &self.pixels[y * self.stride * self.side..][..w];
        match (most[0] as f32 / self.h as f32, most[1] as f32 / self.v as f32) {
            (1.0, 1.0) => out.copy_from_slice(row(y)),
            (2.0, 1.0) => doubled(row(y), row(y), [4, 8], out),
            (2.0, 2.0) => {
                let [near, far] = between(y, h).map(row);
                doubled(near, far, [8, 7], out);
            }
            (1.0, 2.0) => {
                let [near, far] = between(y, h).map(row);
                let round = 1 + y as u16 % 2;
                for (to, (a, b)) in out.iter_mut().zip(near.iter().zip(far)) {
                    *to = ((*a as u16 * 3 + *b as u16 + round) >> 2) as u8;
                }
            }
            _ => {
                let row = row(y * self.v / most[1]);
                out.iter_mut().enumerate().for_each(|(x, to)| *to = row[x * self.h / most[0]]);
            }
        }
    }
}

/// How light a whole block is, from the first of its numbers.
fn middle(first: i16, steps: &[u16; 64]) -> u8 {
    let v = Wrapping(first as i32 * steps[0] as i32) << 2;
    (((v + Wrapping(16)) >> 5).0 + 128).clamp(0, 255) as u8
}

/// The pixels of a block, from its waves: each step of Loeffler, Ligtenberg
/// and Moschytz's, across and down.
fn waves(numbers: &[i16; 64], steps: &[u16; 64]) -> [u8; 64] {
    type N = Wrapping<i32>;
    #[inline]
    fn half(v: [N; 8]) -> [N; 8] {
        let by = |v: N, n: i32| v * Wrapping(n);
        let z = by(v[2] + v[6], 4433);
        let (even, odd) = (z - by(v[6], 15137), z + by(v[2], 6270));
        let (sum, rest) = ((v[0] + v[4]) << 13, (v[0] - v[4]) << 13);
        let a = [sum + odd, rest + even, rest - even, sum - odd];
        let z = by(v[7] + v[3] + v[5] + v[1], 9633);
        let (z1, z2) = (by(v[7] + v[1], -7373), by(v[5] + v[3], -20995));
        let (z3, z4) = (by(v[7] + v[3], -16069) + z, by(v[5] + v[1], -3196) + z);
        let b =
            [by(v[1], 12299) + z1 + z4, by(v[3], 25172) + z2 + z3, by(v[5], 16819) + z2 + z4, by(v[7], 2446) + z1 + z3];
        [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3], a[3] - b[3], a[2] - b[2], a[1] - b[1], a[0] - b[0]]
    }
    let mut out = [0; 64];
    let pixel = |v: N| (v.0 + 128).clamp(0, 255) as u8;
    if numbers[1..].iter().all(|v| *v == 0) {
        return [middle(numbers[0], steps); 64];
    }
    let mut mid = [Wrapping(0); 64];
    for x in 0..8 {
        let v = half(std::array::from_fn(|y| Wrapping(numbers[y * 8 + x] as i32) * Wrapping(steps[y * 8 + x] as i32)));
        (0..8).for_each(|y| mid[y * 8 + x] = (v[y] + Wrapping(1 << 10)) >> 11);
    }
    for (row, to) in mid.as_chunks().0.iter().zip(out.as_chunks_mut::<8>().0) {
        *to = half(*row).map(|v| pixel((v + Wrapping(1 << 17)) >> 18));
    }
    out
}

impl File {
    fn paint(mut self) -> Option<Picture> {
        for p in &mut self.parts {
            for (i, own) in std::mem::take(&mut p.numbers).chunks_exact(p.each).enumerate() {
                let mut numbers = [0; 64];
                numbers[..own.len()].copy_from_slice(own);
                p.put(i, &numbers);
            }
        }
        let [w, h] = self.size.map(|v| v.div_ceil(self.by));
        let most = self.most();
        let mut out = Picture::new(w, h, self.most_pixels)?;
        let mut lines = vec![vec![0; w]; self.parts.len()];
        let names: Vec<_> = self.parts.iter().map(|p| p.name).collect();
        // As they are, or how light and which colour.
        let plain = match self.adobe {
            Some(how) => how == 0,
            None => names == *b"RGB" || names.len() == 4,
        };
        for (y, row) in out.rgba.chunks_exact_mut(w * 4).enumerate() {
            for (p, line) in self.parts.iter().zip(&mut lines) {
                p.line(y, most, line);
            }
            for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let mut c = [lines[0][x]; 3];
                if lines.len() > 1 {
                    c = [lines[0][x], lines[1][x], lines[2][x]];
                    if !plain {
                        c = colour(c);
                    }
                }
                if let Some(black) = lines.get(3) {
                    // Inks. Adobe writes them the other way round.
                    let black = if self.adobe.is_some() { black[x] } else { 255 - black[x] };
                    c = c.map(|v| {
                        let v = if self.adobe.is_some() { v } else { 255 - v };
                        ((v as u16 * black as u16 + 127) / 255) as u8
                    });
                }
                *to = [c[0], c[1], c[2], 255];
            }
        }
        Some(out)
    }
}

#[inline]
fn colour([y, blue, red]: [u8; 3]) -> [u8; 3] {
    let (y, b, r) = (y as i32, blue as i32 - 128, red as i32 - 128);
    let part = |v: i32| (y + ((v + (1 << 15)) >> 16)).clamp(0, 255) as u8;
    [part(91881 * r), part(-22554 * b - 46802 * r), part(116130 * b)]
}

/// How the camera was held.
fn held(tiff: &[u8]) -> Option<u8> {
    let small_first = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let two = |at: usize| {
        let v = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if small_first { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) } as usize)
    };
    let (a, b) = (two(4)?, two(6)?);
    let list = if small_first { a | b << 16 } else { a << 16 | b };
    let entry = (0..two(list)?).map(|i| list + 2 + i * 12).find(|at| two(*at) == Some(0x112))?;
    u8::try_from(two(entry + 8)?).ok()
}
