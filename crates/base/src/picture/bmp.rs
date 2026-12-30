//! BMP, the pictures of Windows: with a list of colours, packed or not, or
//! with each colour in its own bits.

use super::Picture;

pub fn read(file: &[u8], most: u64) -> Option<Picture> {
    let two = |at: usize| Some(u16::from_le_bytes(*file.get(at..)?.first_chunk()?));
    let four = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?));
    let (from, head) = (four(10)? as usize, four(14)? as usize);
    let old = head == 12;
    if !old && head < 40 {
        return None;
    }
    let (w, h, bits) = match old {
        true => (two(18)? as i32, two(20)? as i32, two(24)?),
        false => (four(18)? as i32, four(22)? as i32, two(28)?),
    };
    let packed = if old { 0 } else { four(30)? };
    let mut out = Picture::new(usize::try_from(w).ok()?, h.unsigned_abs() as usize, most)?;
    let (w, lines) = (out.width as usize, out.height as usize);
    let line_of = |y: usize| if h > 0 { lines - 1 - y } else { y };
    let list = file.get(14 + head..).unwrap_or_default();
    let colour = |i: usize| {
        let size = if old { 3 } else { 4 };
        let c = list.get(i * size..i * size + 3)?;
        Some([c[2], c[1], c[0], 255])
    };
    if let (8, 1) | (4, 2) = (bits, packed) {
        let mut data = file.get(from..)?.iter().copied();
        let (mut x, mut y) = (0, 0);
        let mut put = |x: &mut usize, y: usize, i: u8| {
            if *x < w && y < lines {
                out.rgba[(line_of(y) * w + *x) * 4..][..4].copy_from_slice(&colour(i as usize).unwrap_or_default());
            }
            *x += 1;
        };
        // One of two in a byte, or the byte.
        let which = |v: u8, i: usize| match bits {
            8 => v,
            _ => v >> (4 * (1 - i % 2)) & 15,
        };
        while let (Some(n), Some(v)) = (data.next(), data.next()) {
            match (n, v) {
                (0, 0) => (x, y) = (0, y + 1),
                (0, 1) => break,
                (0, 2) => {
                    x += data.next()? as usize;
                    y += data.next()? as usize;
                }
                (0, n) => {
                    let bytes = if bits == 8 { n as usize } else { (n as usize).div_ceil(2) };
                    let own: Vec<u8> = data.by_ref().take(bytes + bytes % 2).collect();
                    (0..n as usize)
                        .for_each(|i| put(&mut x, y, which(*own.get(i * bits as usize / 8).unwrap_or(&0), i)));
                }
                (n, v) => (0..n as usize).for_each(|i| put(&mut x, y, which(v, i))),
            }
        }
        return Some(out);
    }
    // The bits of each colour; the ones that are not said are whole bytes.
    let masks = match (packed, bits) {
        (0, 16) => [0x7c00, 0x3e0, 0x1f, 0],
        (0, 32) => [0xff_0000, 0xff00, 0xff, 0],
        // (Only the longer heads say how opaque.)
        (3 | 6, 16 | 32) => [four(54)?, four(58)?, four(62)?, if head >= 56 || packed == 6 { four(66)? } else { 0 }],
        (0, 1 | 4 | 8 | 24) => [0; 4],
        _ => return None,
    };
    let part = |v: u32, mask: u32| {
        let of = mask >> mask.trailing_zeros().min(31);
        (((v & mask) >> mask.trailing_zeros().min(31)) as u64 * 255).checked_div(of as u64).unwrap_or(0) as u8
    };
    let line = (w * bits as usize).div_ceil(32) * 4;
    // (Of one that is cut, the lines there are.)
    for (y, row) in file.get(from..)?.chunks_exact(line).take(lines).enumerate() {
        let to = &mut out.rgba[line_of(y) * w * 4..][..w * 4];
        for (x, to) in to.as_chunks_mut().0.iter_mut().enumerate() {
            *to = match bits {
                1 | 4 | 8 => {
                    let bits = bits as usize;
                    let v = row[x * bits / 8] >> (8 - bits - x * bits % 8);
                    colour(v as usize & ((1 << bits) - 1)).unwrap_or_default()
                }
                24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                _ => {
                    let v = match bits {
                        16 => u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32,
                        _ => u32::from_le_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]]),
                    };
                    let [r, g, b, a] = masks.map(|m| part(v, m));
                    [r, g, b, if masks[3] == 0 { 255 } else { a }]
                }
            };
        }
    }
    Some(out)
}
