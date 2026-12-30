//! WebP: the box around the two kinds of picture it has, and how opaque each
//! pixel is when that comes apart.

use super::{Picture, vp8, vp8l};

fn three(b: &[u8]) -> usize {
    b[0] as usize | (b[1] as usize) << 8 | (b[2] as usize) << 16
}

/// The name of each part and what it has.
fn parts(mut data: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let (name, rest) = data.split_first_chunk::<4>()?;
        let (size, rest) = rest.split_first_chunk()?;
        let size = u32::from_le_bytes(*size) as usize;
        let own = rest.get(..size)?;
        // (They begin at an even place.)
        data = rest.get(size + size % 2..).unwrap_or_default();
        Some((name, own))
    })
}

pub fn read(data: &[u8], most: u64) -> Option<Picture> {
    let whole = parts(data).find(|p| p.0 == b"VP8X").and_then(|p| p.1.get(4..10));
    if let Some((_, first)) = parts(data).find(|p| p.0 == b"ANMF") {
        let (head, inside) = first.split_at_checked(16)?;
        let whole = whole?;
        let picture = still(inside, most)?;
        let mut out = Picture::new(three(whole) + 1, three(&whole[3..]) + 1, most)?;
        let (x, y) = (three(head) * 2, three(&head[3..]) * 2);
        let (w, line) = (picture.width as usize, out.width as usize);
        if x + w > line || y + picture.height as usize > out.height as usize {
            return None;
        }
        for (i, row) in picture.rgba.chunks_exact(w * 4).enumerate() {
            out.rgba[((y + i) * line + x) * 4..][..w * 4].copy_from_slice(row);
        }
        return Some(out);
    }
    still(data, most)
}

fn still(data: &[u8], most: u64) -> Option<Picture> {
    let mut clear = None;
    for (name, own) in parts(data) {
        match name {
            b"ALPH" => clear = Some(own),
            b"VP8L" => return vp8l::read(own, most),
            b"VP8 " => {
                let mut out = vp8::read(own, most)?;
                if let Some(clear) = clear {
                    set_clear(&mut out, clear)?;
                }
                return Some(out);
            }
            _ => {}
        }
    }
    None
}

fn set_clear(p: &mut Picture, data: &[u8]) -> Option<()> {
    let (&head, data) = data.split_first()?;
    let (w, n) = (p.width as usize, p.rgba.len() / 4);
    let mut all = match head & 3 {
        0 => data.get(..n)?.to_vec(),
        1 => vp8l::plain(data, w, p.height as usize)?.iter().map(|v| (v >> 8) as u8).collect(),
        _ => return None,
    };
    let from = head >> 2 & 3;
    for i in 0..n {
        let left = if i % w > 0 { all[i - 1] } else { 0 };
        let up = if i >= w { all[i - w] } else { 0 };
        let guess = match from {
            0 => 0,
            _ if i < w => left,
            _ if i % w == 0 => up,
            1 => left,
            2 => up,
            _ => (left as i16 + up as i16 - all[i - w - 1] as i16).clamp(0, 255) as u8,
        };
        all[i] = all[i].wrapping_add(guess);
        p.rgba[i * 4 + 3] = all[i];
    }
    Some(())
}
