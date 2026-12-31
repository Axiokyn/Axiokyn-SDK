//! ICO, the icons of Windows and of the websites: the same picture in some
//! sizes, each one a PNG or a BMP without how its file begins.

use super::{Picture, bmp};
use crate::png;

/// The largest of the ones that can be read.
pub fn read(file: &[u8], most: u64) -> Option<Picture> {
    let two = |at: usize| Some(u16::from_le_bytes(*file.get(at..)?.first_chunk()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?) as usize);
    let mut all = Vec::new();
    for i in 0..two(4)?.min(64) {
        let at = 6 + i * 16;
        let (Some(long), Some(from)) = (four(at + 8), four(at + 12)) else { break };
        let Some(own) = file.get(from..).map(|f| &f[..long.min(f.len())]) else { continue };
        // (0 is 256.)
        let side = |at: usize| file[at].wrapping_sub(1) as u32 + 1;
        all.push((side(at) * side(at + 1), two(at + 6).unwrap_or(0), own));
    }
    all.sort_by_key(|&(size, bits, _)| std::cmp::Reverse((size, bits)));
    all.into_iter().find_map(|(.., own)| match own {
        [0x89, b'P', b'N', b'G', ..] => png::read_within(own, most),
        _ => without_head(own, most),
    })
}

/// A BMP that begins where its file would say how it is: it says twice its
/// height, because after its colours comes where it is seen, a bit for each.
fn without_head(own: &[u8], most: u64) -> Option<Picture> {
    let four = |at: usize| Some(u32::from_le_bytes(*own.get(at..)?.first_chunk()?));
    let (head, bits, named) = (four(0)? as usize, four(12)? >> 16, four(32)? as usize);
    let height = i32::try_from(four(8)?).ok()? / 2;
    let colours = match bits {
        1 | 4 | 8 if named == 0 => 1 << bits,
        1 | 4 | 8 => named.min(256),
        _ => 0,
    };
    let from = head.checked_add(colours * 4)?;
    let mut file = b"BM\0\0\0\0\0\0\0\0".to_vec();
    file.extend(u32::try_from(from + 14).ok()?.to_le_bytes());
    file.extend(own);
    file[22..26].copy_from_slice(&height.to_le_bytes());
    let mut out = bmp::read(&file, most)?;

    let (w, h) = (out.width as usize, out.height as usize);
    let line = |bits: usize| (w * bits).div_ceil(32) * 4;
    let data = own.get(from..)?;
    let pixels = out.rgba.as_chunks_mut::<4>().0;
    let opaque = |x: usize, y: usize| data.get((h - 1 - y) * line(32) + x * 4 + 3).copied().unwrap_or(0);
    if bits == 32 && (0..w * h).any(|i| opaque(i % w, i / w) > 0) {
        (0..w * h).for_each(|i| pixels[i][3] = opaque(i % w, i / w));
        return Some(out);
    }
    let seen = data.get(line(bits as usize) * h..).unwrap_or_default();
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (i % w, h - 1 - i / w);
        if seen.get(y * line(1) + x / 8).is_some_and(|v| v >> (7 - x % 8) & 1 == 1) {
            *pixel = [0; 4];
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon with these pictures in it: its side, its bits and its data.
    fn icon(all: &[(u8, u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0, 0, 1, 0, all.len() as u8, 0];
        let mut from = 6 + all.len() * 16;
        for (side, bits, data) in all {
            out.extend([*side, *side, 0, 0, 1, 0]);
            out.extend(bits.to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((from as u32).to_le_bytes());
            from += data.len();
        }
        all.iter().for_each(|(.., data)| out.extend(data));
        out
    }

    fn head(side: u32, bits: u32) -> Vec<u8> {
        let mut out = Vec::new();
        [40, side, side * 2, 1 | bits << 16, 0, 0, 0, 0, 0, 0].iter().for_each(|v: &u32| out.extend(v.to_le_bytes()));
        out
    }

    #[test]
    fn the_largest_and_what_is_seen_of_it() {
        // Two by two, the lowest line first; the last bits say what is not seen.
        let mut small = head(2, 24);
        small.extend([1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0]);
        small.extend([0x40, 0, 0, 0, 0, 0, 0, 0]);
        let of = |rgba: &[u8]| Picture { width: 2, height: 2, rgba: rgba.to_vec() };
        let first = of(&[9, 8, 7, 255, 12, 11, 10, 255, 3, 2, 1, 255, 0, 0, 0, 0]);
        assert_eq!(read(&icon(&[(2, 24, small.clone())]), 4), Some(first.clone()));

        // One that says how opaque each pixel is.
        let mut soft = head(2, 32);
        (1..17).for_each(|v| soft.push(v * 10));
        assert_eq!(
            read(&icon(&[(2, 24, small.clone()), (2, 32, soft)]), 4),
            Some(of(&[110, 100, 90, 120, 150, 140, 130, 160, 30, 20, 10, 40, 70, 60, 50, 80]))
        );

        // A PNG of 256, that is a 0; if it is more than what can be read, the next.
        let whole = png::write(256, 256, &[5; 256 * 256 * 4]);
        let file = icon(&[(2, 24, small), (0, 32, whole)]);
        assert_eq!(read(&file, 1 << 16).map(|p| p.width), Some(256));
        assert_eq!(read(&file, 4), Some(first));
        // Cut anywhere, or with any byte wrong: no panic, whatever comes out.
        for n in 0..90 {
            read(&file[..n], 1 << 16);
            for by in [1, 0x80, 0xff] {
                let mut wrong = file.clone();
                wrong[n] ^= by;
                read(&wrong, 1 << 16);
            }
        }
    }

    #[test]
    fn with_a_list_of_colours() {
        let mut own = head(2, 1);
        own.extend([1, 2, 3, 0, 4, 5, 6, 0]);
        own.extend([0x40, 0, 0, 0, 0x80, 0, 0, 0]);
        own.extend([0; 8]);
        let p = read(&icon(&[(2, 1, own)]), 4).expect("a picture");
        assert_eq!(p.rgba, [6, 5, 4, 255, 3, 2, 1, 255, 3, 2, 1, 255, 6, 5, 4, 255]);
    }
}
