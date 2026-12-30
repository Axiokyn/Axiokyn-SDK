//! The pictures of WebP that lose nothing (RFC 9649).

use super::Picture;
use crate::deflate::{Bits, Codes};

/// Alpha, red, green and blue, from the highest byte down.
type Pixel = u32;

const BLACK: Pixel = 0xff00_0000;

enum Change {
    /// Each block says how it guesses its pixels.
    Guess(u32, Vec<Pixel>),
    /// Each block says how much of a colour is in the others.
    Mix(u32, Vec<Pixel>),
    Green,
    /// The pixels are places in this list, as many in each one as it says.
    List(u32, Vec<Pixel>),
}

enum Code {
    One(u16),
    Many(Codes),
}

impl Code {
    fn next(&self, b: &mut Bits) -> Option<u16> {
        match self {
            Self::One(v) => Some(*v),
            Self::Many(codes) => codes.next(b),
        }
    }
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut used = lengths.iter().enumerate().filter(|l| *l.1 > 0);
        match (used.next(), used.next()) {
            (None, _) => None,
            (Some((i, _)), None) => Some(Self::One(i as u16)),
            _ => Codes::new(lengths, 8).map(Self::Many),
        }
    }
}

pub fn read(data: &[u8], most: u64) -> Option<Picture> {
    let mut b = Bits::new(data.strip_prefix(&[0x2f])?);
    let (w, h) = (b.take(14)? as usize + 1, b.take(14)? as usize + 1);
    let clear = b.take(1)? == 1;
    if b.take(3)? != 0 {
        return None;
    }
    let mut out = Picture::new(w, h, most)?;
    let pixels = whole(&mut b, w, h)?;
    for (to, v) in out.rgba.as_chunks_mut().0.iter_mut().zip(pixels) {
        let [a, r, g, b] = v.to_be_bytes();
        *to = [r, g, b, if clear { a } else { 255 }];
    }
    Some(out)
}

/// One without the size in front.
pub fn plain(data: &[u8], w: usize, h: usize) -> Option<Vec<Pixel>> {
    whole(&mut Bits::new(data), w, h)
}

fn whole(b: &mut Bits, width: usize, h: usize) -> Option<Vec<Pixel>> {
    let mut changes = Vec::new();
    let mut w = width;
    while b.take(1)? == 1 {
        let kind = b.take(2)?;
        let blocks = |b: &mut Bits| {
            let bits = b.take(3)? + 2;
            Some((bits, pixels(b, w.div_ceil(1 << bits), h.div_ceil(1 << bits), false)?))
        };
        // (Each kind once at most.)
        if changes.len() == 4 {
            return None;
        }
        changes.push(match kind {
            0 => blocks(b).map(|(n, p)| Change::Guess(n, p))?,
            1 => blocks(b).map(|(n, p)| Change::Mix(n, p))?,
            2 => Change::Green,
            _ => {
                let n = b.take(8)? as usize + 1;
                let mut list = pixels(b, n, 1, false)?;
                (1..n).for_each(|i| list[i] = add(list[i], list[i - 1]));
                let bits = match n {
                    0..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                w = w.div_ceil(1 << bits);
                Change::List(bits, list)
            }
        });
    }
    let mut all = pixels(b, w, h, true)?;
    for change in changes.iter().rev() {
        match change {
            Change::Guess(bits, blocks) => guess(&mut all, w, *bits, blocks),
            Change::Mix(bits, blocks) => {
                let line = w.div_ceil(1 << bits);
                for (i, v) in all.iter_mut().enumerate() {
                    let [_, red_blue, green_blue, green_red] =
                        blocks[(i / w >> bits) * line + (i % w >> bits)].to_be_bytes().map(|v| v as i8);
                    let part = |by: i8, of: u8| ((by as i32 * (of as i8) as i32) >> 5) as u8;
                    let [a, mut r, g, mut b] = v.to_be_bytes();
                    r = r.wrapping_add(part(green_red, g));
                    b = b.wrapping_add(part(green_blue, g)).wrapping_add(part(red_blue, r));
                    *v = u32::from_be_bytes([a, r, g, b]);
                }
            }
            Change::Green => all.iter_mut().for_each(|v| {
                let g = *v >> 8 & 255;
                *v = add(*v, g << 16 | g);
            }),
            Change::List(bits, list) => {
                let (n, size) = (1 << bits, 8 >> bits);
                let mut out = Vec::with_capacity(width * h);
                for row in all.chunks_exact(w) {
                    out.extend((0..width).map(|x| {
                        let i = row[x / n] >> 8 >> (x % n * size) & ((1 << size) - 1);
                        list.get(i as usize).copied().unwrap_or(0)
                    }));
                }
                (all, w) = (out, width);
            }
        }
    }
    Some(all)
}

/// Each of the four on its own.
fn add(a: Pixel, b: Pixel) -> Pixel {
    ((a & 0xff00_ff00).wrapping_add(b & 0xff00_ff00) & 0xff00_ff00)
        | ((a & 0x00ff_00ff).wrapping_add(b & 0x00ff_00ff) & 0x00ff_00ff)
}
fn half(a: Pixel, b: Pixel) -> Pixel {
    (a & b) + (((a ^ b) & 0xfefe_fefe) >> 1)
}

fn guess(all: &mut [Pixel], w: usize, bits: u32, blocks: &[Pixel]) {
    let line = w.div_ceil(1 << bits);
    let each = |f: &dyn Fn(usize) -> i32| u32::from_be_bytes(std::array::from_fn(|i| f(i).clamp(0, 255) as u8));
    for i in 0..all.len() {
        let (x, y) = (i % w, i / w);
        let g = match (x, y) {
            (0, 0) => BLACK,
            (_, 0) => all[i - 1],
            (0, _) => all[i - w],
            _ => {
                let (l, t, tl, tr) = (all[i - 1], all[i - w], all[i - w - 1], all[i - w + 1]);
                match blocks[(y >> bits) * line + (x >> bits)] >> 8 & 15 {
                    1 => l,
                    2 => t,
                    3 => tr,
                    4 => tl,
                    5 => half(half(l, tr), t),
                    6 => half(l, tl),
                    7 => half(l, t),
                    8 => half(tl, t),
                    9 => half(t, tr),
                    10 => half(half(l, tl), half(t, tr)),
                    11 => {
                        let far = |a: Pixel| {
                            a.to_be_bytes().iter().zip(tl.to_be_bytes()).map(|(a, b)| a.abs_diff(b) as u32).sum::<u32>()
                        };
                        if far(t) < far(l) { l } else { t }
                    }
                    12 => {
                        let [l, t, tl] = [l, t, tl].map(|v| v.to_be_bytes().map(i32::from));
                        each(&|k| l[k] + t[k] - tl[k])
                    }
                    13 => {
                        let [m, tl] = [half(l, t), tl].map(|v| v.to_be_bytes().map(i32::from));
                        each(&|k| m[k] + (m[k] - tl[k]) / 2)
                    }
                    _ => BLACK,
                }
            }
        };
        all[i] = add(all[i], g);
    }
}

/// How far a repeated piece is, when it is near: across and down, the nearest
/// first. (Across, from eight on: 7 is one to the left.)
const NEAR: [u8; 120] = [
    0x18, 0x07, 0x17, 0x19, 0x28, 0x06, 0x27, 0x29, 0x16, 0x1a, 0x26, 0x2a, 0x38, 0x05, 0x37, 0x39, 0x15, 0x1b, 0x36,
    0x3a, 0x25, 0x2b, 0x48, 0x04, 0x47, 0x49, 0x14, 0x1c, 0x35, 0x3b, 0x46, 0x4a, 0x24, 0x2c, 0x58, 0x45, 0x4b, 0x34,
    0x3c, 0x03, 0x57, 0x59, 0x13, 0x1d, 0x56, 0x5a, 0x23, 0x2d, 0x44, 0x4c, 0x55, 0x5b, 0x33, 0x3d, 0x68, 0x02, 0x67,
    0x69, 0x12, 0x1e, 0x66, 0x6a, 0x22, 0x2e, 0x54, 0x5c, 0x43, 0x4d, 0x65, 0x6b, 0x32, 0x3e, 0x78, 0x01, 0x77, 0x79,
    0x53, 0x5d, 0x11, 0x1f, 0x64, 0x6c, 0x42, 0x4e, 0x76, 0x7a, 0x21, 0x2f, 0x75, 0x7b, 0x31, 0x3f, 0x63, 0x6d, 0x52,
    0x5e, 0x00, 0x74, 0x7c, 0x41, 0x4f, 0x10, 0x20, 0x62, 0x6e, 0x30, 0x73, 0x7d, 0x51, 0x5f, 0x40, 0x72, 0x7e, 0x61,
    0x6f, 0x50, 0x71, 0x7f, 0x60, 0x70,
];

/// A picture as it is written, of the main one or of those that say how it is.
fn pixels(b: &mut Bits, w: usize, h: usize, main: bool) -> Option<Vec<Pixel>> {
    let kept = if b.take(1)? == 1 { b.take(4)? } else { 0 };
    if kept > 11 {
        return None;
    }
    // Which codes each block uses.
    let (mut bits, mut blocks, mut groups) = (0, Vec::new(), 1);
    if main && b.take(1)? == 1 {
        bits = b.take(3)? + 2;
        blocks = pixels(b, w.div_ceil(1 << bits), h.div_ceil(1 << bits), false)?;
        blocks.iter_mut().for_each(|v| *v = *v >> 8 & 0xffff);
        groups = *blocks.iter().max()? as usize + 1;
    }
    let mut all = Vec::new();
    for _ in 0..groups {
        let green = 256 + 24 + if kept > 0 { 1 << kept } else { 0 };
        all.push([codes(b, green)?, codes(b, 256)?, codes(b, 256)?, codes(b, 256)?, codes(b, 40)?]);
    }
    let line = w.div_ceil(1 << bits);
    let mut memory = vec![0; if kept > 0 { 1 << kept } else { 0 }];
    let place = |v: Pixel| (v.wrapping_mul(0x1e35_a7bd) >> (32 - kept)) as usize;
    let mut out: Vec<Pixel> = Vec::with_capacity(w * h);
    while out.len() < w * h {
        let i = out.len();
        let which = if blocks.is_empty() { 0 } else { blocks[(i / w >> bits) * line + (i % w >> bits)] as usize };
        let [green, red, blue, alpha, far] = &all[which];
        match green.next(b)? as u32 {
            g @ 0..=255 => {
                let (r, bl, a) = (red.next(b)? as u32, blue.next(b)? as u32, alpha.next(b)? as u32);
                out.push(a << 24 | r << 16 | g << 8 | bl);
            }
            v @ 256..=279 => {
                let n = number(b, v - 256)?;
                let far = far.next(b)? as u32;
                let far = number(b, far)?;
                let back = match NEAR.get(far - 1) {
                    Some(at) => ((at >> 4) as usize * w + 8).saturating_sub((at & 15) as usize).max(1),
                    None => far - 120,
                };
                let from = i.checked_sub(back)?;
                if i + n > w * h {
                    return None;
                }
                (from..from + n).for_each(|k| out.push(out[k]));
            }
            v => out.push(*memory.get(v as usize - 280)?),
        }
        if kept > 0 {
            out[i..].iter().for_each(|v| memory[place(*v)] = *v);
        }
    }
    Some(out)
}

/// A length or a distance.
fn number(b: &mut Bits, v: u32) -> Option<usize> {
    if v < 4 {
        return Some(v as usize + 1);
    }
    let more = (v - 2) >> 1;
    Some((((2 + (v & 1)) << more) + b.take(more)?) as usize + 1)
}

fn codes(b: &mut Bits, n: usize) -> Option<Code> {
    let mut lengths = vec![0u8; n];
    if b.take(1)? == 1 {
        // One or two.
        let two = b.take(1)? == 1;
        let size = if b.take(1)? == 1 { 8 } else { 1 };
        *lengths.get_mut(b.take(size)? as usize)? = 1;
        if two {
            *lengths.get_mut(b.take(8)? as usize)? = 1;
        }
        return Code::new(&lengths);
    }
    const ORDER: [usize; 19] = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut own = [0; 19];
    for i in &ORDER[..4 + b.take(4)? as usize] {
        own[*i] = b.take(3)? as u8;
    }
    let own = Code::new(&own)?;
    let mut left = n;
    if b.take(1)? == 1 {
        let bits = 2 + 2 * b.take(3)?;
        left = 2 + b.take(bits)? as usize;
    }
    let (mut at, mut last) = (0, 8);
    while at < n && left > 0 {
        left -= 1;
        let (value, times) = match own.next(b)? {
            16 => (last, 3 + b.take(2)?),
            17 => (0, 3 + b.take(3)?),
            18 => (0, 11 + b.take(7)?),
            v => (v as u8, 1),
        };
        if value > 0 {
            last = value;
        }
        lengths.get_mut(at..at + times as usize)?.fill(value);
        at += times as usize;
    }
    Code::new(&lengths)
}
