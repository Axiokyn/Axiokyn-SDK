//! Pictures in PNG files.

use crate::deflate;
use crate::picture::{MOST, Picture};

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Of any kind: gray, coloured or with a palette, of 1 to 16 bits (the last
/// eight of sixteen are lost), interlaced or not.
pub fn read(file: &[u8]) -> Option<Picture> {
    read_within(file, MOST)
}

/// The same, if it has at most so many pixels.
pub(crate) fn read_within(file: &[u8], most: u64) -> Option<Picture> {
    let mut rest = file.strip_prefix(SIGNATURE)?;
    let (mut head, mut palette, mut clear, mut packed) = (None, &[][..], &[][..], Vec::new());
    loop {
        let (n, after) = rest.split_first_chunk()?;
        let (kind, after) = after.split_first_chunk::<4>()?;
        let (data, after) = after.split_at_checked(u32::from_be_bytes(*n) as usize)?;
        match kind {
            b"IHDR" => head = Some(<&[u8; 13]>::try_from(data).ok()?),
            b"PLTE" => palette = data,
            b"tRNS" => clear = data,
            b"IDAT" => packed.extend_from_slice(data),
            b"IEND" => break,
            // One that has to be understood.
            [first, ..] if first.is_ascii_uppercase() => return None,
            _ => {}
        }
        // (What it adds up to is not looked at.)
        rest = after.get(4..)?;
    }
    let &[w0, w1, w2, w3, h0, h1, h2, h3, depth, colour, 0, 0, interlaced @ 0..=1] = head? else { return None };
    let (width, height) = (u32::from_be_bytes([w0, w1, w2, w3]), u32::from_be_bytes([h0, h1, h2, h3]));
    if width == 0 || height == 0 || width as u64 * height as u64 > most {
        return None;
    }
    let channels = match (colour, depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return None,
    };
    let bits = channels * depth as usize;
    let line = |w: usize| (w * bits).div_ceil(8);

    // Where each of the passes of an interlaced one begins, and its steps.
    const PASSES: [[u32; 4]; 7] =
        [[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]];
    let passes = if interlaced == 1 { &PASSES[..] } else { &[[0, 0, 1, 1]] };
    let size = |&[x, y, by_x, by_y]: &[u32; 4]| {
        let (w, h) = (width.saturating_sub(x).div_ceil(by_x), height.saturating_sub(y).div_ceil(by_y));
        if w == 0 { (0, 0) } else { (w as usize, h as usize) }
    };
    let total = passes.iter().map(size).map(|(w, h)| (line(w) + 1) * h).sum();
    let mut data = deflate::unpack(&packed, total)?;
    if data.len() != total {
        return None;
    }

    let mut rgba = vec![0; width as usize * height as usize * 4];
    let mut data = &mut data[..];
    for pass in passes {
        let (w, h) = size(pass);
        let (own, rest) = data.split_at_mut((line(w) + 1) * h);
        data = rest;
        unfilter(own, line(w), bits.div_ceil(8))?;
        for (y, row) in own.chunks_exact(line(w) + 1).enumerate() {
            let at = |x: usize| {
                let [x0, y0, by_x, by_y] = *pass;
                ((y0 as usize + y * by_y as usize) * width as usize + x0 as usize + x * by_x as usize) * 4
            };
            for x in 0..w {
                rgba[at(x)..][..4].copy_from_slice(&pixel(&row[1..], x, depth, colour, palette, clear)?);
            }
        }
    }
    Some(Picture { width, height, rgba })
}

fn pixel(row: &[u8], x: usize, depth: u8, colour: u8, palette: &[u8], clear: &[u8]) -> Option<[u8; 4]> {
    // One of its numbers, as it is written.
    let raw = |i: usize| match depth {
        16 => u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]),
        8 => row[i] as u16,
        _ => (row[i * depth as usize / 8] >> (8 - depth as usize - i * depth as usize % 8)) as u16 & ((1 << depth) - 1),
    };
    // From 0 to 255.
    let full = |v: u16| match depth {
        16 => (v >> 8) as u8,
        _ => (v as u32 * 255 / ((1 << depth) - 1)) as u8,
    };
    // The one colour that is transparent.
    let is_clear =
        |i: usize, v: u16| clear.get(i * 2..i * 2 + 2).is_some_and(|c| u16::from_be_bytes([c[0], c[1]]) == v);
    Some(match colour {
        0 => {
            let v = raw(x);
            let g = full(v);
            [g, g, g, if is_clear(0, v) { 0 } else { 255 }]
        }
        2 => {
            let c = [0, 1, 2].map(|i| raw(x * 3 + i));
            let clear = (0..3).all(|i| is_clear(i, c[i]));
            [full(c[0]), full(c[1]), full(c[2]), if clear { 0 } else { 255 }]
        }
        3 => {
            let i = raw(x) as usize;
            let c = palette.get(i * 3..i * 3 + 3)?;
            [c[0], c[1], c[2], clear.get(i).copied().unwrap_or(255)]
        }
        4 => {
            let g = full(raw(x * 2));
            [g, g, g, full(raw(x * 2 + 1))]
        }
        _ => [0, 1, 2, 3].map(|i| full(raw(x * 4 + i))),
    })
}

/// Each line says how it was written: what it differs from the pixel at its
/// left, over it, or both.
fn unfilter(data: &mut [u8], line: usize, step: usize) -> Option<()> {
    let mut above = vec![0; line];
    for row in data.chunks_exact_mut(line + 1) {
        let (kind, row) = row.split_first_mut()?;
        match kind {
            0 => {}
            1 => (step..line).for_each(|i| row[i] = row[i].wrapping_add(row[i - step])),
            2 => row.iter_mut().zip(&above).for_each(|(v, up)| *v = v.wrapping_add(*up)),
            3 => {
                for i in 0..line {
                    let left = if i >= step { row[i - step] } else { 0 };
                    row[i] = row[i].wrapping_add(((left as u16 + above[i] as u16) / 2) as u8);
                }
            }
            4 => {
                for i in 0..line {
                    let (left, corner) = if i >= step { (row[i - step], above[i - step]) } else { (0, 0) };
                    row[i] = row[i].wrapping_add(nearest(left, above[i], corner));
                }
            }
            _ => return None,
        }
        above.copy_from_slice(row);
    }
    Some(())
}

/// Paeth's: of the three, the nearest to left + up - corner.
fn nearest(left: u8, up: u8, corner: u8) -> u8 {
    let (a, b, c) = (left as i16, up as i16, corner as i16);
    let (from_a, from_b, from_c) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
    match () {
        _ if from_a <= from_b && from_a <= from_c => left,
        _ if from_b <= from_c => up,
        _ => corner,
    }
}

/// The file of a picture, from its pixels of four bytes.
pub fn write(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let line = width as usize * 4;
    assert_eq!(rgba.len(), line * height as usize);
    let mut data = Vec::with_capacity(rgba.len() + height as usize);
    let mut tries = [vec![0; line], vec![0; line], vec![0; line]];
    for y in 0..height as usize {
        let row = &rgba[y * line..][..line];
        let up = |i: usize| if y > 0 { rgba[(y - 1) * line + i] } else { 0 };
        for i in 0..line {
            tries[0][i] = row[i];
            tries[1][i] = row[i].wrapping_sub(if i >= 4 { row[i - 4] } else { 0 });
            tries[2][i] = row[i].wrapping_sub(up(i));
        }
        // The one with the smallest numbers is the one that packs best.
        let weight = |t: &[u8]| t.iter().map(|v| (*v as i8).unsigned_abs() as u32).sum::<u32>();
        let best = (0..3).min_by_key(|i| weight(&tries[*i])).unwrap_or(0);
        data.push(best as u8);
        data.extend_from_slice(&tries[best]);
    }
    let mut out = SIGNATURE.to_vec();
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        let sum = crc(&out[from..]);
        out.extend(sum.to_be_bytes());
    };
    let [w, h] = [width, height].map(u32::to_be_bytes);
    chunk(b"IHDR", &[w[0], w[1], w[2], w[3], h[0], h[1], h[2], h[3], 8, 6, 0, 0, 0]);
    chunk(b"IDAT", &deflate::pack(&data));
    chunk(b"IEND", &[]);
    out
}

pub(crate) fn crc(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0; 256];
        let mut i = 0;
        while i < 256 {
            let (mut v, mut k) = (i as u32, 0);
            while k < 8 {
                v = if v & 1 == 1 { v >> 1 ^ 0xedb8_8320 } else { v >> 1 };
                k += 1;
            }
            t[i] = v;
            i += 1;
        }
        t
    };
    !data.iter().fold(!0, |sum, b| TABLE[(sum as u8 ^ b) as usize] ^ sum >> 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let rgba: Vec<u8> = (0..37 * 23 * 4).map(|i| (i * i / 7) as u8).collect();
        let file = write(37, 23, &rgba);
        assert_eq!(crc(b"IEND"), 0xae42_6082);
        assert_eq!(read(&file), Some(Picture { width: 37, height: 23, rgba }));
        (0..file.len() - 12).for_each(|n| assert!(read(&file[..n]).is_none()));
    }
}
