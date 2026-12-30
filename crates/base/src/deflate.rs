//! Deflate, what is inside a zlib stream (RFC 1950 and 1951), both ways.

/// The number of bits after each code of a length or a distance, and where it
/// begins.
const LENGTHS: [(u16, u8); 29] =
    steps([0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0]);
const DISTANCES: [(u16, u8); 30] = distances();

const fn steps(extra: [u8; 29]) -> [(u16, u8); 29] {
    let mut out = [(0, 0); 29];
    let (mut i, mut at) = (0, 3);
    while i < 28 {
        out[i] = (at, extra[i]);
        at += 1 << extra[i];
        i += 1;
    }
    out[28] = (258, 0);
    out
}

const fn distances() -> [(u16, u8); 30] {
    let mut out = [(0, 0); 30];
    let (mut i, mut at) = (0, 1u32);
    while i < 30 {
        let extra = if i < 4 { 0 } else { (i / 2 - 1) as u8 };
        out[i] = (at as u16, extra);
        at += 1 << extra;
        i += 1;
    }
    out
}

/// The lowest bit first.
pub(crate) struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    have: u32,
    bits: u64,
}

impl<'a> Bits<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0, have: 0, bits: 0 }
    }
    fn fill(&mut self) {
        while self.have <= 48 {
            // Past the end there are zeros: `take` tells when they are used.
            self.bits |= (self.data.get(self.at).copied().unwrap_or(0) as u64) << self.have;
            self.at += 1;
            self.have += 8;
        }
    }
    pub(crate) fn take(&mut self, n: u32) -> Option<u32> {
        if self.have < n {
            self.fill();
        }
        let v = self.bits & ((1 << n) - 1);
        self.drop(n)?;
        Some(v as u32)
    }
    fn drop(&mut self, n: u32) -> Option<()> {
        self.bits >>= n;
        self.have -= n;
        // The bytes taken that were not there.
        (self.at <= self.data.len() + self.have as usize / 8).then_some(())
    }
}

/// The codes of up to 15 bits. Those of up to `quick` are found at once.
pub(crate) struct Codes {
    quick: u32,
    /// The symbol and its bits, or 0 bits for a longer one.
    fast: Vec<(u16, u8)>,
    counts: [u16; 16],
    symbols: Vec<u16>,
}

const FAST: u32 = 10;

impl Codes {
    pub(crate) fn new(lengths: &[u8], quick: u32) -> Option<Self> {
        let quick = lengths.iter().max().map_or(1, |n| (*n as u32).clamp(1, quick));
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|&l| counts[l as usize] += 1);
        counts[0] = 0;
        // More codes than there is room for.
        let mut left = 1i32;
        for n in &counts[1..] {
            left = left * 2 - *n as i32;
            if left < 0 {
                return None;
            }
        }
        let mut starts = [0u16; 17];
        (1..16).for_each(|i| starts[i + 1] = starts[i] + counts[i]);
        let mut symbols = vec![0; lengths.len()];
        for (symbol, &l) in lengths.iter().enumerate().filter(|x| *x.1 > 0) {
            symbols[starts[l as usize] as usize] = symbol as u16;
            starts[l as usize] += 1;
        }
        let mut fast = vec![(0, 0); 1 << quick];
        let (mut code, mut at) = (0u32, 0);
        for bits in 1..=quick {
            for _ in 0..counts[bits as usize] {
                // Codes come with their first bit first.
                let first = code.reverse_bits() >> (32 - bits);
                (first..1 << quick).step_by(1 << bits).for_each(|i| fast[i as usize] = (symbols[at], bits as u8));
                at += 1;
                code += 1;
            }
            code <<= 1;
        }
        Some(Self { quick, fast, counts, symbols })
    }

    pub(crate) fn next(&self, b: &mut Bits) -> Option<u16> {
        if b.have < 15 {
            b.fill();
        }
        let (symbol, bits) = self.fast[b.bits as usize & ((1 << self.quick) - 1)];
        if bits > 0 {
            b.drop(bits as u32)?;
            return Some(symbol);
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for bits in 1..16 {
            code |= (b.bits >> (bits - 1)) as i32 & 1;
            let count = self.counts[bits as usize] as i32;
            if code - count < first {
                b.drop(bits)?;
                return Some(self.symbols[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// What was packed, when it is no longer than `most`.
pub fn unpack(data: &[u8], most: usize) -> Option<Vec<u8>> {
    // A zlib header, without a dictionary.
    let [method, flags, rest @ ..] = data else { return None };
    if method & 15 != 8 || !(*method as u32 * 256 + *flags as u32).is_multiple_of(31) || flags & 32 != 0 {
        return None;
    }
    let mut b = Bits::new(rest);
    let mut out: Vec<u8> = Vec::with_capacity(most.min(1 << 24));
    loop {
        let last = b.take(1)?;
        let (lengths, distances) = match b.take(2)? {
            0 => {
                b.drop(b.have % 8)?;
                let n = b.take(16)?;
                if b.take(16)? != !n & 0xffff || out.len() + n as usize > most {
                    return None;
                }
                for _ in 0..n {
                    out.push(b.take(8)? as u8);
                }
                if last == 1 {
                    return Some(out);
                }
                continue;
            }
            1 => fixed(),
            2 => written(&mut b)?,
            _ => return None,
        };
        loop {
            let symbol = lengths.next(&mut b)?;
            match symbol {
                0..=255 if out.len() < most => out.push(symbol as u8),
                256 => break,
                257..=285 => {
                    let (from, extra) = LENGTHS[symbol as usize - 257];
                    let n = from as usize + b.take(extra as u32)? as usize;
                    let (from, extra) = *DISTANCES.get(distances.next(&mut b)? as usize)?;
                    let back = from as usize + b.take(extra as u32)? as usize;
                    if back > out.len() || out.len() + n > most {
                        return None;
                    }
                    let at = out.len() - back;
                    if back >= n {
                        out.extend_from_within(at..at + n);
                    } else {
                        // It repeats what it is writing.
                        (at..at + n).for_each(|i| out.push(out[i]));
                    }
                }
                _ => return None,
            }
        }
        if last == 1 {
            return Some(out);
        }
    }
}

fn fixed() -> (Codes, Codes) {
    let mut lengths = [8u8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    (Codes::new(&lengths, FAST).unwrap(), Codes::new(&[5; 30], FAST).unwrap())
}

fn written(b: &mut Bits) -> Option<(Codes, Codes)> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let (n, d, c) = (b.take(5)? as usize + 257, b.take(5)? as usize + 1, b.take(4)? as usize + 4);
    let mut lengths = [0; 19];
    for i in &ORDER[..c] {
        lengths[*i] = b.take(3)? as u8;
    }
    let codes = Codes::new(&lengths, FAST)?;
    let mut all = Vec::with_capacity(n + d);
    while all.len() < n + d {
        let (value, times) = match codes.next(b)? {
            16 => (*all.last()?, 3 + b.take(2)?),
            17 => (0, 3 + b.take(3)?),
            18 => (0, 11 + b.take(7)?),
            v => (v as u8, 1),
        };
        all.extend(std::iter::repeat_n(value, times as usize));
    }
    if n > 286 || all.len() > n + d {
        return None;
    }
    Some((Codes::new(&all[..n], FAST)?, Codes::new(&all[n..], FAST)?))
}

/// Packs it, with its zlib header: with the codes everyone knows, which is
/// quick and enough for a picture of a window.
pub fn pack(data: &[u8]) -> Vec<u8> {
    let mut out = Writer { out: vec![0x78, 0x01], have: 0, bits: 0 };
    out.put(1, 1);
    out.put(1, 2);
    let symbol = |out: &mut Writer, s: u32| match s {
        0..=143 => out.code(0x30 + s, 8),
        144..=255 => out.code(0x190 + s - 144, 9),
        256..=279 => out.code(s - 256, 7),
        _ => out.code(0xc0 + s - 280, 8),
    };
    let find = |table: &[(u16, u8)], v: usize| table.partition_point(|x| x.0 as usize <= v) - 1;
    // Where these four bytes were last seen.
    let mut seen = vec![usize::MAX; 1 << 15];
    let place = |i: usize| {
        let v = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        (v.wrapping_mul(0x9e37_79b1) >> 17) as usize
    };
    let mut i = 0;
    while i < data.len() {
        let mut n = 0;
        if i + 4 <= data.len() {
            let from = std::mem::replace(&mut seen[place(i)], i);
            if from < i && i - from <= 32768 {
                let most = (data.len() - i).min(258);
                n = (0..most).take_while(|&k| data[from + k] == data[i + k]).count();
                if n >= 4 {
                    let l = if n == 258 { 28 } else { find(&LENGTHS[..28], n) };
                    symbol(&mut out, 257 + l as u32);
                    out.put((n - LENGTHS[l].0 as usize) as u32, LENGTHS[l].1 as u32);
                    let d = find(&DISTANCES, i - from);
                    out.code(d as u32, 5);
                    out.put((i - from - DISTANCES[d].0 as usize) as u32, DISTANCES[d].1 as u32);
                }
            }
        }
        if n < 4 {
            symbol(&mut out, data[i] as u32);
            n = 1;
        }
        // (Some of what is jumped over is remembered too.)
        let next = i + n;
        for k in (i + 1..next).step_by(4).filter(|k| k + 4 <= data.len()) {
            seen[place(k)] = k;
        }
        i = next;
    }
    symbol(&mut out, 256);
    out.put(0, (8 - out.have % 8) % 8);
    let mut out = out.out;
    out.extend(adler(data).to_be_bytes());
    out
}

struct Writer {
    out: Vec<u8>,
    have: u32,
    bits: u64,
}

impl Writer {
    fn put(&mut self, v: u32, n: u32) {
        self.bits |= (v as u64) << self.have;
        self.have += n;
        while self.have >= 8 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.have -= 8;
        }
    }
    fn code(&mut self, v: u32, n: u32) {
        self.put(v.reverse_bits() >> (32 - n), n);
    }
}

fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in data.chunks(5552) {
        for v in part {
            a += *v as u32;
            b += a;
        }
        (a, b) = (a % 65521, b % 65521);
    }
    b << 16 | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let mut noise = 1u32;
        let noisy: Vec<u8> = std::iter::repeat_with(|| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 24) as u8
        })
        .take(70_000)
        .collect();
        let text = "the same words, the same words again, and once more the same words".repeat(400);
        for data in [&b""[..], b"a", b"aaaaaaaaaaaaaaaaaaaaaaaaaaaa", &vec![0; 100_000], &noisy, text.as_bytes()] {
            assert!(unpack(&pack(data), data.len()).as_deref() == Some(data), "{}", data.len());
        }
        assert!(pack(text.as_bytes()).len() < text.len() / 20);
    }

    #[test]
    fn what_is_wrong_is_refused() {
        let whole = pack(&b"some words to pack, some words to pack".repeat(9));
        for n in 0..whole.len() - 4 {
            assert!(unpack(&whole[..n], 1000).is_none(), "cut at {n}");
        }
        assert!(unpack(&whole, 100).is_none(), "longer than it should");
        // Anything at all: no panic, whatever it says.
        for at in 0..whole.len() {
            for v in 0..=255 {
                let mut wrong = whole.clone();
                wrong[at] = v;
                unpack(&wrong, 1000);
            }
        }
    }
}
