//! Packing. What was already there is said by where it was, and what comes
//! often takes few bits. It is quick rather than small: it looks at one place
//! only, and goes faster where it finds nothing.

/// How many things are said with the same codes.
const BLOCK: usize = 1 << 16;
/// Shorter, the bytes themselves take less.
const SHORTEST: usize = 6;
const LONGEST: usize = 258;
const FARTHEST: usize = 1 << 15;
/// Something of before is this bit, its length and how far it is; a byte is
/// only itself.
const BEFORE: u32 = 1 << 31;

/// Packs it, with its zlib header.
pub fn pack(data: &[u8]) -> Vec<u8> {
    let mut out = Writer { out: vec![0x78, 0x01], have: 0, bits: 0 };
    let mut said: Vec<u32> = Vec::with_capacity(BLOCK + 32);
    // Where some bytes were last seen.
    let mut seen = vec![0u32; 1 << 15];
    let (mut i, mut misses) = (0, 0);
    while i < data.len() {
        let found = find(data, i, &mut seen);
        if let Some((long, back)) = found {
            said.push(BEFORE | (long as u32 - 3) << 16 | (back as u32 - 1));
            (i, misses) = (i + long, 0);
        } else {
            let end = data.len().min(i + 1 + (misses >> 5).min(16));
            said.extend(data[i..end].iter().map(|b| *b as u32));
            (i, misses) = (end, misses + 1);
        }
        if said.len() >= BLOCK {
            block(&mut out, &said, false);
            said.clear();
        }
    }
    block(&mut out, &said, true);
    let mut out = out.end();
    out.extend(adler(data).to_be_bytes());
    out
}

/// How long is what was already before here, and how far back.
#[inline]
fn find(data: &[u8], at: usize, seen: &mut [u32]) -> Option<(usize, usize)> {
    let place = |at: usize| {
        let v = u32::from_le_bytes(*data.get(at..)?.first_chunk()?);
        Some((v.wrapping_mul(0x9e37_79b1) >> 17) as usize)
    };
    let last = std::mem::replace(&mut seen[place(at)?], at as u32);
    // (Only what is near is taken, so half of the number is enough.)
    let back = (at as u32).wrapping_sub(last) as usize;
    // The same byte over and over is the most common in a picture.
    let run = if at > 0 { same(data, at - 1, at) } else { 0 };
    let (long, back) = if run >= SHORTEST || !(1..=FARTHEST.min(at)).contains(&back) {
        (run, 1)
    } else {
        (same(data, at - back, at), back)
    };
    if long < SHORTEST {
        return None;
    }
    // Some of what is jumped over is remembered too.
    for at in [at + 2, at + long / 2, at + long - 2] {
        if let Some(p) = place(at) {
            seen[p] = at as u32;
        }
    }
    Some((long, back))
}

/// How many bytes are the same from two places on.
#[inline]
fn same(data: &[u8], from: usize, at: usize) -> usize {
    let (a, b) = (&data[from..], &data[at..]);
    let most = b.len().min(LONGEST);
    let (a, b) = (&a[..most], &b[..most]);
    let mut n = 0;
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        let other = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if other != 0 {
            return n + other.trailing_zeros() as usize / 8;
        }
        n += 8;
    }
    while n < most && a[n] == b[n] {
        n += 1;
    }
    n
}

/// The symbol of a length less three, and the bits that go after it.
#[inline]
fn length(l: u32) -> (usize, u32) {
    match l {
        0..8 => (257 + l as usize, 0),
        255 => (285, 0),
        _ => {
            let extra = l.ilog2() - 2;
            ((261 + 4 * extra + (l >> extra & 3)) as usize, extra)
        }
    }
}
/// The one of how far back less one.
#[inline]
fn distance(d: u32) -> (usize, u32) {
    if d < 4 {
        return (d as usize, 0);
    }
    let extra = d.ilog2() - 1;
    ((2 + 2 * extra + (d >> extra & 1)) as usize, extra)
}

/// Writes what is said, with codes made for it.
fn block(out: &mut Writer, said: &[u32], last: bool) {
    let (mut lengths, mut distances) = ([0u32; 286], [0u32; 30]);
    lengths[256] = 1;
    for &s in said {
        if s & BEFORE == 0 {
            lengths[s as usize] += 1;
        } else {
            lengths[length(s >> 16 & 255).0] += 1;
            distances[distance(s & 0xffff).0] += 1;
        }
    }
    let (l, d) = (sizes(&lengths, 15), sizes(&distances, 15));
    let end = |of: &[u8], least: usize| of.iter().rposition(|n| *n > 0).map_or(least, |i| least.max(i + 1));
    let (ends_l, ends_d) = (end(&l, 257), end(&d, 1));
    let runs = runs(&[&l[..ends_l], &d[..ends_d]].concat());
    let mut counts = [0u32; 19];
    runs.iter().for_each(|r| counts[r.0 as usize] += 1);
    let r = sizes(&counts, 7);
    let ends_r = super::ORDER.iter().rposition(|i| r[*i] > 0).map_or(4, |i| 4.max(i + 1));

    // The codes everyone knows are enough for a few.
    let (known_l, known_d) = super::known();
    let bits = |counts: &[u32], sizes: &[u8]| -> usize {
        counts.iter().zip(sizes).map(|(c, s)| *c as usize * *s as usize).sum()
    };
    let told: usize = 14 + 3 * ends_r + runs.iter().map(|x| (r[x.0 as usize] as u32 + x.2) as usize).sum::<usize>();
    let own = told + bits(&lengths, &l) + bits(&distances, &d);
    let known = bits(&lengths, &known_l) + bits(&distances, &known_d);

    out.put(last as u32, 1);
    let (l, d) = if known <= own {
        out.put(1, 2);
        (codes(&known_l), codes(&known_d))
    } else {
        out.put(2, 2);
        out.put(ends_l as u32 - 257, 5);
        out.put(ends_d as u32 - 1, 5);
        out.put(ends_r as u32 - 4, 4);
        super::ORDER[..ends_r].iter().for_each(|i| out.put(r[*i] as u32, 3));
        let r = codes(&r);
        for (symbol, more, bits) in runs {
            out.code(r[symbol as usize]);
            out.put(more, bits);
        }
        (codes(&l), codes(&d))
    };
    for &s in said {
        if s & BEFORE == 0 {
            out.code(l[s as usize]);
        } else {
            let (long, back) = (s >> 16 & 255, s & 0xffff);
            let (symbol, extra) = length(long);
            out.code(l[symbol]);
            out.put(long & ((1 << extra) - 1), extra);
            let (symbol, extra) = distance(back);
            out.code(d[symbol]);
            out.put(back & ((1 << extra) - 1), extra);
        }
    }
    out.code(l[256]);
}

/// How long the code of each is, by how many times it comes: together they
/// take the fewest bits there can be, or nearly when `most` is not enough.
fn sizes(counts: &[u32], most: usize) -> Vec<u8> {
    let mut used: Vec<(u32, usize)> = counts.iter().zip(0..).filter(|x| *x.0 > 0).map(|(c, i)| (*c, i)).collect();
    // One alone would leave codes that mean nothing.
    for i in (0..).take_while(|i| *i < 2) {
        if used.len() < 2 && counts[i] == 0 {
            used.push((1, i));
        }
    }
    used.sort_unstable();
    // The two that come least are put together, again and again: what is made
    // so comes in order too, after them. For each, how many times and in what.
    let n = used.len();
    let mut tree: Vec<(u32, usize)> = used.iter().map(|u| (u.0, 0)).collect();
    let (mut one, mut made) = (0, n);
    while tree.len() < 2 * n - 1 {
        let to = tree.len();
        let mut both = 0;
        for _ in 0..2 {
            let least = if one < n && (made >= to || tree[one].0 <= tree[made].0) { &mut one } else { &mut made };
            tree[*least].1 = to;
            both += tree[*least].0;
            *least += 1;
        }
        tree.push((both, 0));
    }
    let mut deep = vec![0; tree.len()];
    let mut of = vec![0u32; most + 1];
    for i in (0..tree.len() - 1).rev() {
        deep[i] = deep[tree[i].1] + 1;
        if i < n {
            of[deep[i].min(most)] += 1;
        }
    }
    // The ones that were cut take more room than there is: others grow.
    let mut room: u32 = (1..=most).map(|b| of[b] << (most - b)).sum();
    while room > 1 << most {
        of[most] -= 1;
        if let Some(b) = (1..most).rev().find(|b| of[*b] > 0) {
            of[b] -= 1;
            of[b + 1] += 2;
        }
        room -= 1;
    }
    let mut out = vec![0; counts.len()];
    let longest_first = (1..=most).rev().flat_map(|b| std::iter::repeat_n(b as u8, of[b] as usize));
    used.iter().zip(longest_first).for_each(|(u, b)| out[u.1] = b);
    out
}

/// The code of each, its first bit first, and how long it is.
fn codes(sizes: &[u8]) -> Vec<(u16, u8)> {
    let mut next = [0u16; 17];
    sizes.iter().filter(|s| **s > 0).for_each(|s| next[*s as usize + 1] += 1);
    (1..17).for_each(|i| next[i] = (next[i] + next[i - 1]) << 1);
    let code = |s: &u8| {
        let n = &mut next[*s as usize];
        *n += (*s > 0) as u16;
        (if *s > 0 { (*n - 1).reverse_bits() >> (16 - s) } else { 0 }, *s)
    };
    sizes.iter().map(code).collect()
}

/// The sizes as they are told: a symbol, what goes after it and its bits.
fn runs(sizes: &[u8]) -> Vec<(u8, u32, u32)> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i < sizes.len() {
        let one = sizes[i];
        let n = sizes[i..].iter().take_while(|s| **s == one).count();
        let (n, run) = match n {
            11.. if one == 0 => (n.min(138), (18, n.min(138) as u32 - 11, 7)),
            3.. if one == 0 => (n, (17, n as u32 - 3, 3)),
            3.. if i > 0 && sizes[i - 1] == one => (n.min(6), (16, n.min(6) as u32 - 3, 2)),
            _ => (1, (one, 0, 0)),
        };
        out.push(run);
        i += n;
    }
    out
}

struct Writer {
    out: Vec<u8>,
    have: u32,
    bits: u64,
}

impl Writer {
    #[inline]
    fn put(&mut self, v: u32, n: u32) {
        self.bits |= (v as u64) << self.have;
        self.have += n;
        if self.have >= 32 {
            self.out.extend_from_slice(&(self.bits as u32).to_le_bytes());
            self.bits >>= 32;
            self.have -= 32;
        }
    }
    #[inline]
    fn code(&mut self, (code, size): (u16, u8)) {
        self.put(code as u32, size as u32);
    }
    fn end(mut self) -> Vec<u8> {
        let left = self.have.div_ceil(8) as usize;
        self.out.extend_from_slice(&self.bits.to_le_bytes()[..left]);
        self.out
    }
}

fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // As many as there can be before the sums do not fit.
    for part in data.chunks(5552) {
        let (some, rest) = part.as_chunks::<16>();
        for all in some {
            let (mut sum, mut steps) = (0, 0);
            for (v, i) in all.iter().zip(0..) {
                sum += *v as u32;
                steps += *v as u32 * (16 - i);
            }
            b += 16 * a + steps;
            a += sum;
        }
        for v in rest {
            a += *v as u32;
            b += a;
        }
        (a, b) = (a % 65521, b % 65521);
    }
    b << 16 | a
}
