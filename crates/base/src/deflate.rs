//! Deflate, what is inside a zlib stream (RFC 1950 and 1951), both ways; and
//! inside a gzip file (RFC 1952), to read.

mod pack;

pub use pack::pack;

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
    #[inline]
    fn fill(&mut self) {
        // As many as there is room for; the ones that are left over are written
        // again, the same, the next time.
        if let Some(next) = self.data.get(self.at..).and_then(|d| d.first_chunk()) {
            self.bits |= u64::from_le_bytes(*next) << self.have;
            self.at += (63 - self.have as usize) / 8;
            self.have |= 56;
            return;
        }
        while self.have <= 48 {
            // Past the end there are zeros: `take` tells when they are used.
            self.bits |= (self.data.get(self.at).copied().unwrap_or(0) as u64) << self.have;
            self.at += 1;
            self.have += 8;
        }
    }
    #[inline]
    pub(crate) fn take(&mut self, n: u32) -> Option<u32> {
        if self.have < n {
            self.fill();
        }
        let v = self.bits & ((1 << n) - 1);
        self.drop(n)?;
        Some(v as u32)
    }
    #[inline]
    fn drop(&mut self, n: u32) -> Option<()> {
        self.bits >>= n;
        self.have -= n;
        // The bytes taken that were not there.
        (self.at <= self.data.len() || self.at <= self.data.len() + self.have as usize / 8).then_some(())
    }
    /// So many whole bytes, from the next one that begins.
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let from = self.at - self.have as usize / 8;
        let own = self.data.get(from..from + n)?;
        *self = Self { data: self.data, at: from + n, have: 0, bits: 0 };
        Some(own)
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

    #[inline(always)]
    pub(crate) fn next(&self, b: &mut Bits) -> Option<u16> {
        if b.have < 15 {
            b.fill();
        }
        let (symbol, bits) = self.fast[b.bits as usize & ((1 << self.quick) - 1)];
        if bits > 0 {
            b.drop(bits as u32)?;
            return Some(symbol);
        }
        self.long(b)
    }

    #[inline(never)]
    fn long(&self, b: &mut Bits) -> Option<u16> {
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
    inflate(rest, most)
}

/// The same, of a gzip file.
pub fn unzip(file: &[u8], most: usize) -> Option<Vec<u8>> {
    let [0x1f, 0x8b, 8, flags, _, _, _, _, _, _, rest @ ..] = file else { return None };
    let mut rest = rest;
    if flags & 4 != 0 {
        let [a, b, more @ ..] = rest else { return None };
        rest = more.get(u16::from_le_bytes([*a, *b]) as usize..)?;
    }
    // Its name, and a note.
    for flag in [8, 16] {
        if flags & flag != 0 {
            rest = &rest[rest.iter().position(|b| *b == 0)? + 1..];
        }
    }
    inflate(if flags & 2 != 0 { rest.get(2..)? } else { rest }, most)
}

fn inflate(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let mut bits = Bits::new(data);
    let mut out: Vec<u8> = Vec::with_capacity(most.min(1 << 24));
    loop {
        let b = &mut bits;
        let last = b.take(1)?;
        let (lengths, distances) = match b.take(2)? {
            0 => {
                b.drop(b.have % 8)?;
                let n = b.take(16)?;
                if b.take(16)? != !n & 0xffff || out.len() + n as usize > most {
                    return None;
                }
                out.extend_from_slice(b.bytes(n as usize)?);
                if last == 1 {
                    return Some(out);
                }
                continue;
            }
            1 => fixed(),
            2 => written(b)?,
            _ => return None,
        };
        // (Of its own, for it to be in the processor and not in memory.)
        let mut b = Bits { ..bits };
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
                    if back == 1 {
                        out.resize(out.len() + n, out[at]);
                        continue;
                    }
                    // It may repeat what it is writing.
                    let mut left = n;
                    while left > 0 {
                        let now = left.min(back);
                        out.extend_from_within(at..at + now);
                        left -= now;
                    }
                }
                _ => return None,
            }
        }
        bits = b;
        if last == 1 {
            return Some(out);
        }
    }
}

/// How long the codes everyone knows are.
fn known() -> ([u8; 288], [u8; 30]) {
    let mut lengths = [8u8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    (lengths, [5; 30])
}

/// In what order the lengths of the codes of the lengths come.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn fixed() -> (Codes, Codes) {
    let (lengths, distances) = known();
    (Codes::new(&lengths, FAST).unwrap(), Codes::new(&distances, FAST).unwrap())
}

fn written(b: &mut Bits) -> Option<(Codes, Codes)> {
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
        // Each byte as many times as the two before it: codes that would be of
        // more than fifteen bits. And more than one block of it.
        let (mut rare, mut some, mut more) = (Vec::new(), 1, 1);
        for byte in 0..24 {
            rare.extend(std::iter::repeat_n(byte, some));
            (some, more) = (more, some + more);
        }
        let n = rare.len();
        (0..n).for_each(|i| rare.swap(i, i.wrapping_mul(7919 * 7907) % n));
        let all = [&b""[..], b"a", b"aaaaaaaaaaaaaaaaaaaaaaaaaaaa", &vec![0; 100_000], &noisy, text.as_bytes(), &rare];
        for data in all {
            assert!(unpack(&pack(data), data.len()).as_deref() == Some(data), "{}", data.len());
        }
        assert!(pack(text.as_bytes()).len() < text.len() / 20);
    }

    #[test]
    fn a_gzip_file() {
        let text = b"some words to pack, some words to pack";
        let whole = pack(text);
        let inside = &whole[2..whole.len() - 4];
        let head = |flags| [0x1f, 0x8b, 8, flags, 0, 0, 0, 0, 0, 3];
        assert_eq!(unzip(&[&head(0)[..], inside, &[0; 8]].concat(), 100).as_deref(), Some(&text[..]));
        let all = [&head(2 | 4 | 8 | 16)[..], &[2, 0, 7, 7], b"name\0", b"note\0", &[1, 2], inside].concat();
        assert_eq!(unzip(&all, 100).as_deref(), Some(&text[..]));
        (0..all.len() - 1).for_each(|n| assert!(unzip(&all[..n], 100).is_none(), "cut at {n}"));
        assert!(unzip(&whole, 100).is_none());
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
