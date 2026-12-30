//! Pictures in PNG files.

use crate::deflate;
use crate::picture::{MOST, Picture, Small, Squares, spare};

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Of any kind: gray, coloured or with a palette, of 1 to 16 bits (the last
/// eight of sixteen are lost), interlaced or not.
pub fn read(file: &[u8]) -> Option<Picture> {
    read_within(file, MOST)
}

/// The same, if it has at most so many pixels.
pub(crate) fn read_within(file: &[u8], most: u64) -> Option<Picture> {
    Some(read_small(file, None, most)?.picture)
}

/// The texts a file has with its picture: what each one is, and what it says.
pub fn texts(file: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = file.strip_prefix(SIGNATURE).unwrap_or_default();
    let text = |own: &[u8]| own.iter().map(|b| *b as char).collect();
    while let Some((kind, data, after)) = chunk(rest) {
        if let Some(i) = data.iter().position(|b| *b == 0).filter(|_| kind == b"tEXt") {
            out.push((text(&data[..i]), text(&data[i + 1..])));
        }
        rest = after;
    }
    out
}

/// The next part of a file: which one it is, what it has and what is after it.
/// (What it adds up to is not looked at.)
fn chunk(rest: &[u8]) -> Option<(&[u8; 4], &[u8], &[u8])> {
    let (n, after) = rest.split_first_chunk()?;
    let (kind, after) = after.split_first_chunk::<4>()?;
    let (data, after) = after.split_at_checked(u32::from_be_bytes(*n) as usize)?;
    Some((kind, data, after.get(4..).unwrap_or_default()))
}

/// Its pixels, or fewer of them if it is going to fit in a size that is much
/// smaller.
pub(crate) fn read_small(file: &[u8], fit: Option<[u32; 2]>, most: u64) -> Option<Small> {
    let mut rest = file.strip_prefix(SIGNATURE)?;
    let (mut head, mut palette, mut clear, mut packed) = (None, &[][..], &[][..], Vec::new());
    loop {
        let (kind, data, after) = chunk(rest)?;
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
        rest = after;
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

    let by = fit.filter(|_| interlaced == 0).map_or(1, |fit| spare([width, height], fit));
    if by > 1 {
        unfilter(&mut data, line(width as usize), bits.div_ceil(8))?;
        let mut out = Squares::new([width, height], by);
        let mut pixels = vec![[0; 4]; width as usize];
        for row in data.chunks_exact(line(width as usize) + 1) {
            read_line(&row[1..], depth, colour, palette, clear, &mut pixels)?;
            out.line(&pixels);
        }
        return Some(out.done());
    }
    let mut rgba = vec![0; width as usize * height as usize * 4];
    let mut data = &mut data[..];
    for pass in passes {
        let (w, h) = size(pass);
        let (own, rest) = data.split_at_mut((line(w) + 1) * h);
        data = rest;
        unfilter(own, line(w), bits.div_ceil(8))?;
        for (y, row) in own.chunks_exact(line(w) + 1).enumerate() {
            if interlaced == 0 {
                let to = &mut rgba[y * w * 4..][..w * 4];
                read_line(&row[1..], depth, colour, palette, clear, to.as_chunks_mut().0)?;
                continue;
            }
            let at = |x: usize| {
                let [x0, y0, by_x, by_y] = *pass;
                ((y0 as usize + y * by_y as usize) * width as usize + x0 as usize + x * by_x as usize) * 4
            };
            for x in 0..w {
                rgba[at(x)..][..4].copy_from_slice(&pixel(&row[1..], x, depth, colour, palette, clear)?);
            }
        }
    }
    Some(Small::whole(Picture { width, height, rgba }))
}

/// The pixels of a line that is no longer packed.
fn read_line(row: &[u8], depth: u8, colour: u8, palette: &[u8], clear: &[u8], to: &mut [[u8; 4]]) -> Option<()> {
    match (colour, depth) {
        // Nearly all of them.
        (6, 8) => to.copy_from_slice(row.as_chunks().0),
        (2, 8) if clear.is_empty() => {
            to.iter_mut().zip(row.as_chunks().0).for_each(|(to, &[r, g, b])| *to = [r, g, b, 255]);
        }
        _ => {
            for (x, to) in to.iter_mut().enumerate() {
                *to = pixel(row, x, depth, colour, palette, clear)?;
            }
        }
    }
    Some(())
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
    let first = vec![0; line];
    let mut above = &first[..];
    for row in data.chunks_exact_mut(line + 1) {
        let (kind, row) = row.split_first_mut()?;
        match step {
            3 => unfilter_line::<3, 4>(*kind, row, above)?,
            4 => unfilter_line::<4, 4>(*kind, row, above)?,
            6 => unfilter_line::<6, 8>(*kind, row, above)?,
            8 => unfilter_line::<8, 8>(*kind, row, above)?,
            2 => unfilter_line::<2, 4>(*kind, row, above)?,
            _ => unfilter_line::<1, 4>(*kind, row, above)?,
        }
        above = row;
    }
    Some(())
}

/// `N`: the bytes of a pixel; `W`: how many numbers are worked out at once.
fn unfilter_line<const N: usize, const W: usize>(kind: u8, row: &mut [u8], above: &[u8]) -> Option<()> {
    let mut left = [0u8; N];
    let pixels = row.as_chunks_mut::<N>().0;
    let above = above.as_chunks::<N>().0;
    match kind {
        0 => {}
        1 => {
            for own in pixels {
                (0..N).for_each(|i| own[i] = own[i].wrapping_add(left[i]));
                left = *own;
            }
        }
        2 => {
            let all = pixels.as_flattened_mut().iter_mut().zip(above.as_flattened());
            all.for_each(|(v, up)| *v = v.wrapping_add(*up));
        }
        3 => {
            for (own, up) in pixels.iter_mut().zip(above) {
                (0..N).for_each(|i| own[i] = own[i].wrapping_add(((left[i] as u16 + up[i] as u16) / 2) as u8));
                left = *own;
            }
        }
        4 => {
            let (mut left, mut corner) = ([0i16; W], [0i16; W]);
            for (own, up) in pixels.iter_mut().zip(above) {
                let up = wide::<N, W>(up);
                let (guess, new) = (nearest(&left, &up, &corner), wide::<N, W>(own));
                left = std::array::from_fn(|i| (guess[i] + new[i]) & 0xff);
                (0..N).for_each(|i| own[i] = left[i] as u8);
                corner = up;
            }
        }
        _ => return None,
    }
    Some(())
}

#[inline(always)]
fn wide<const N: usize, const W: usize>(pixel: &[u8; N]) -> [i16; W] {
    let mut out = [0; W];
    out.iter_mut().zip(pixel).for_each(|(to, v)| *to = *v as i16);
    out
}

/// Paeth's: of the three, the nearest to left + up - corner. (Step by step for
/// all of them: this way the processor does them at once.)
#[inline(always)]
fn nearest<const W: usize>(a: &[i16; W], b: &[i16; W], c: &[i16; W]) -> [i16; W] {
    let far_a: [i16; W] = std::array::from_fn(|i| b[i] - c[i]);
    let far_b: [i16; W] = std::array::from_fn(|i| a[i] - c[i]);
    let far_c: [i16; W] = std::array::from_fn(|i| (far_a[i] + far_b[i]).abs());
    let (far_a, far_b) = (far_a.map(i16::abs), far_b.map(i16::abs));
    let two: [i16; W] = std::array::from_fn(|i| if far_b[i] <= far_c[i] { b[i] } else { c[i] });
    let least: [i16; W] = std::array::from_fn(|i| far_b[i].min(far_c[i]));
    std::array::from_fn(|i| if far_a[i] <= least[i] { a[i] } else { two[i] })
}

/// The file of a picture, from its pixels of four bytes.
pub fn write(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    write_of(width, height, 4, rgba, &[])
}
/// The same, with some texts: what each one is, and what it says.
pub fn write_with(width: u32, height: u32, rgba: &[u8], texts: &[(&str, &str)]) -> Vec<u8> {
    write_of(width, height, 4, rgba, texts)
}
/// The one of a picture that is all opaque, from its pixels of three.
pub fn write_rgb(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    write_of(width, height, 3, rgb, &[])
}

fn write_of(width: u32, height: u32, bytes: usize, pixels: &[u8], texts: &[(&str, &str)]) -> Vec<u8> {
    let line = width as usize * bytes;
    assert_eq!(pixels.len(), line * height as usize);
    let mut data = Vec::with_capacity(pixels.len() + height as usize);
    let less = |to: &mut [u8], row: &[u8], other: &[u8]| {
        to.iter_mut().zip(row).zip(other).for_each(|((to, v), o)| *to = v.wrapping_sub(*o));
    };
    let weight = |row: &[u8]| row.iter().map(|v| (*v as i8).unsigned_abs() as u32).sum::<u32>();
    let (none, mut left, mut up) = (vec![0; line], vec![0; line], vec![0; line]);
    let mut before = &none[..];
    for row in pixels.chunks_exact(line.max(1)) {
        less(&mut up, row, before);
        less(&mut left, row, &none);
        less(&mut left[bytes..], &row[bytes..], row);
        // The one with the smallest numbers is the one that packs best.
        let tries = [(2, &up[..]), (1, &left), (0, row)];
        if let Some((kind, best)) = tries.into_iter().min_by_key(|t| weight(t.1)) {
            data.push(kind);
            data.extend_from_slice(best);
        }
        before = row;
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
    chunk(b"IHDR", &[w[0], w[1], w[2], w[3], h[0], h[1], h[2], h[3], 8, if bytes == 4 { 6 } else { 2 }, 0, 0, 0]);
    // Of these only the letters of the first languages computers knew are good.
    let text = |own: &str| own.chars().map(|c| u8::try_from(c).ok().filter(|b| *b > 0).unwrap_or(b'?')).collect();
    for (what, says) in texts {
        chunk(b"tEXt", &[text(what), vec![0], text(says)].concat());
    }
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
        let rgb: Vec<u8> = (0..37 * 23 * 3).map(|i| (i / 40 * 9) as u8).collect();
        let back = read(&write_rgb(37, 23, &rgb)).unwrap().rgba;
        assert!(back.chunks(4).eq(rgb.chunks(3).map(|c| [c[0], c[1], c[2], 255])));
    }

    #[test]
    fn with_texts() {
        let own = [("Software", "x"), ("Comment", "Añ 漢"), ("Empty", "")];
        let file = write_with(1, 1, &[1, 2, 3, 255], &own);
        assert_eq!(read(&file).unwrap().rgba, [1, 2, 3, 255]);
        let back = texts(&file);
        let back: Vec<_> = back.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(back, [("Software", "x"), ("Comment", "Añ ?"), ("Empty", "")]);
        (0..file.len()).for_each(|n| _ = texts(&file[..n]));
        assert!(texts(b"nothing").is_empty());
    }
}
