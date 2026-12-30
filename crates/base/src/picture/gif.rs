//! GIF: its first picture.

use super::Picture;

/// (Without what says that it is one.)
pub fn read(data: &[u8], most: u64) -> Option<Picture> {
    let two = |d: &[u8], i: usize| Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize);
    // Its list of colours, when it has one.
    let list = |how: u8, at: &mut usize| {
        let n = if how & 0x80 != 0 { 3 << ((how & 7) + 1) } else { 0 };
        *at += n;
        data.get(*at - n..*at)
    };
    let mut out = Picture::new(two(data, 0)?, two(data, 2)?, most)?;
    let mut at = 7;
    let mut colours = list(*data.get(4)?, &mut at)?;
    let mut clear = None;
    loop {
        let kind = *data.get(at)?;
        at += 1;
        match kind {
            // What is told apart: how it moves, which one is transparent.
            0x21 => {
                if let [0xf9, 4, how, _, _, which, ..] = data.get(at..)? {
                    clear = (how & 1 == 1).then_some(*which);
                }
                at += 1;
                pieces(data, &mut at)?;
            }
            0x2c => break,
            _ => return None,
        }
    }
    let head = data.get(at..at + 9)?;
    let [x, y, w, h] = [0, 2, 4, 6].map(|i| two(head, i).unwrap_or(0));
    at += 9;
    if head[8] & 0x80 != 0 {
        colours = list(head[8], &mut at)?;
    }
    let bits = *data.get(at)?;
    at += 1;
    // (It may say that it is larger than the whole.)
    if w == 0 || h == 0 || w as u64 * h as u64 > most || !(2..=8).contains(&bits) {
        return None;
    }
    let pixels = unpack(&pieces(data, &mut at)?, bits as u32, w * h);
    let (width, height) = (out.width as usize, out.height as usize);
    // Of some, first one line of each eight, then those between.
    let lines = [(0, 8), (4, 8), (2, 4), (1, 2)].into_iter().flat_map(|(from, by)| (from..h).step_by(by));
    let lines: Vec<usize> = if head[8] & 0x40 != 0 { lines.collect() } else { (0..h).collect() };
    for (row, line) in pixels.chunks(w).zip(lines) {
        for (i, v) in row.iter().enumerate() {
            let (x, y) = (x + i, y + line);
            if let Some(&[r, g, b]) = colours.as_chunks().0.get(*v as usize)
                && x < width
                && y < height
                && Some(*v) != clear
            {
                out.rgba[(y * width + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    Some(out)
}

/// What comes in pieces of up to 255 bytes, until an empty one. Of one that is
/// cut, what there is.
fn pieces(data: &[u8], at: &mut usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(&n) = data.get(*at)
        && n > 0
    {
        let piece = &data[*at + 1..];
        out.extend(&piece[..piece.len().min(n as usize)]);
        *at += 1 + n as usize;
    }
    *at += 1;
    Some(out)
}

/// Lempel, Ziv and Welch's, the lowest bit first.
fn unpack(data: &[u8], bits: u32, most: usize) -> Vec<u8> {
    let start = 1u16 << bits;
    // Of each code, the one it goes on from, its last pixel and how many are.
    let mut table: Vec<(u16, u8, u16)> = (0..start + 2).map(|i| (0, i as u8, 1)).collect();
    let mut out: Vec<u8> = Vec::with_capacity(most.min(1 << 24));
    let (mut size, mut last) = (bits + 1, None::<u16>);
    let (mut have, mut n) = (0u32, 0);
    let mut data = data.iter();
    while out.len() < most {
        while n < size {
            let Some(b) = data.next() else { return out };
            have |= (*b as u32) << n;
            n += 8;
        }
        let code = (have & ((1 << size) - 1)) as u16;
        have >>= size;
        n -= size;
        if code == start {
            table.truncate(start as usize + 2);
            (size, last) = (bits + 1, None);
            continue;
        }
        if code == start + 1 || code as usize > table.len() || (last.is_none() && code > start) {
            break;
        }
        // One that is not there yet is the last one and its own beginning.
        let (from, new) = match last {
            Some(l) if code as usize == table.len() => (l, true),
            _ => (code, false),
        };
        let long = table[from as usize].2 as usize;
        let at = out.len();
        out.resize(at + long, 0);
        let mut c = from;
        for to in out[at..].iter_mut().rev() {
            (c, *to) = (table[c as usize].0, table[c as usize].1);
        }
        let first = out[at];
        if new {
            out.push(first);
        }
        if let Some(l) = last
            && table.len() < 4096
        {
            table.push((l, first, table[l as usize].2 + 1));
            if table.len() == 1 << size && size < 12 {
                size += 1;
            }
        }
        last = Some(code);
    }
    out.truncate(most);
    out
}
