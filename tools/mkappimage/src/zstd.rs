//! Packs bytes as Zstandard (RFC 8878), looking for the smallest way to say
//! them: it takes its time, as what is packed once is unpacked many times.

/// What a block of a frame can have.
const MOST: usize = 1 << 17;
/// How many places are looked at for each one, and how long a match has to be
/// for what it covers not to be looked at.
const DEEP: usize = 1500;
const LONG: usize = 1024;
/// Costs are in parts of a bit.
const BIT: f32 = 256.0;

/// The codes of a length: where each one starts and how many bits follow.
const LITERALS: [(u32, u32); 36] = [
    (0, 0),
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 0),
    (12, 0),
    (13, 0),
    (14, 0),
    (15, 0),
    (16, 1),
    (18, 1),
    (20, 1),
    (22, 1),
    (24, 2),
    (28, 2),
    (32, 3),
    (40, 3),
    (48, 4),
    (64, 6),
    (128, 7),
    (256, 8),
    (512, 9),
    (1024, 10),
    (2048, 11),
    (4096, 12),
    (8192, 13),
    (16384, 14),
    (32768, 15),
    (65536, 16),
];
const MATCHES: [(u32, u32); 21] = [
    (35, 1),
    (37, 1),
    (39, 1),
    (41, 1),
    (43, 2),
    (47, 2),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 5),
    (131, 7),
    (259, 8),
    (515, 9),
    (1027, 10),
    (2051, 11),
    (4099, 12),
    (8195, 13),
    (16387, 14),
    (32771, 15),
    (65539, 16),
];

fn literal_code(n: u32) -> (usize, u32, u32) {
    let i = LITERALS.partition_point(|c| c.0 <= n) - 1;
    (i, n - LITERALS[i].0, LITERALS[i].1)
}

fn match_code(n: u32) -> (usize, u32, u32) {
    if n < 35 {
        return (n as usize - 3, 0, 0);
    }
    let i = MATCHES.partition_point(|c| c.0 <= n) - 1;
    (32 + i, n - MATCHES[i].0, MATCHES[i].1)
}

/// `v`: how far it is and 3, or which of the last ones.
fn far_code(v: u32) -> (usize, u32, u32) {
    let n = v.ilog2();
    (n as usize, v - (1 << n), n)
}

/// Bits, from the lowest of each byte.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    have: u32,
    bits: u64,
}

impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.bits |= (v as u64 & ((1 << n) - 1)) << self.have;
        self.have += n;
        while self.have >= 8 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.have -= 8;
        }
    }
    fn done(mut self) -> Vec<u8> {
        if self.have > 0 {
            self.out.push(self.bits as u8);
        }
        self.out
    }
    /// Read from the end: a one says where that is.
    fn closed(mut self) -> Vec<u8> {
        self.put(1, 1);
        self.done()
    }
}

// Numbers with a part of a bit each ("FSE").

/// How often each symbol is, in parts of a power of two.
#[derive(Clone, PartialEq)]
struct Shares {
    log: u32,
    parts: Vec<u32>,
}

impl Shares {
    /// The ones that take least, with what it takes to say them.
    fn best(counts: &[u32], most: u32) -> Self {
        let used = counts.iter().filter(|c| **c > 0).count() as u32;
        let least = used.next_power_of_two().ilog2().max(5);
        let all = (least..=most).map(|log| Self::of(counts, log));
        all.min_by_key(|s| s.said().len() * 8 * BIT as usize + s.cost(counts).unwrap_or(0) as usize).unwrap()
    }

    fn of(counts: &[u32], log: u32) -> Self {
        let last = counts.iter().rposition(|c| *c > 0).unwrap_or(0) + 1;
        let (size, total) = (1u32 << log, counts.iter().sum::<u32>() as f64);
        let share = |c: u32| if c == 0 { 0 } else { ((c as f64 * size as f64 / total) as u32).max(1) };
        let mut parts: Vec<u32> = counts[..last].iter().map(|c| share(*c)).collect();
        // What one more or one less changes.
        let gain = |c: u32, n: u32| c as f64 * ((n + 1) as f64 / n as f64).ln();
        loop {
            let sum: u32 = parts.iter().sum();
            let all = (0..last).filter(|i| parts[*i] > 0);
            if sum < size {
                let one = |i: &usize| gain(counts[*i], parts[*i]);
                let i = all.max_by(|a, b| one(a).total_cmp(&one(b))).unwrap();
                parts[i] += 1;
            } else if sum > size {
                let one = |i: &usize| gain(counts[*i], parts[*i] - 1);
                let i = all.filter(|i| parts[*i] > 1).min_by(|a, b| one(a).total_cmp(&one(b))).unwrap();
                parts[i] -= 1;
            } else {
                return Self { log, parts };
            }
        }
    }

    /// `None` if one of them has no share.
    fn cost(&self, counts: &[u32]) -> Option<u32> {
        let one = |(i, c): (usize, &u32)| match self.parts.get(i) {
            _ if *c == 0 => Some(0.0),
            Some(n) if *n > 0 => Some(*c as f32 * (self.log as f32 - (*n as f32).log2())),
            _ => None,
        };
        counts.iter().enumerate().map(one).sum::<Option<f32>>().map(|b| (b * BIT) as u32)
    }

    fn said(&self) -> Vec<u8> {
        let mut out = Bits::default();
        out.put(self.log - 5, 4);
        let (mut left, mut limit, mut bits) = ((1i32 << self.log) + 1, 1i32 << self.log, self.log + 1);
        let (mut i, mut none) = (0, false);
        while i < self.parts.len() && left > 1 {
            if none {
                let mut n = self.parts[i..].iter().take_while(|p| **p == 0).count();
                i += n;
                while n >= 3 {
                    out.put(3, 2);
                    n -= 3;
                }
                out.put(n as u32, 2);
            }
            let part = self.parts[i] as i32;
            i += 1;
            let most = 2 * limit - 1 - left;
            left -= part;
            let mut v = part + 1;
            if v >= limit {
                v += most;
            }
            out.put(v as u32, bits - (v < most) as u32);
            none = part == 0;
            while left < limit {
                bits -= 1;
                limit >>= 1;
            }
        }
        out.done()
    }
}

/// How to write symbols that have a share.
struct Coder {
    log: u32,
    next: Vec<u16>,
    /// Of each symbol: how many bits it writes, and where its places start.
    symbols: Vec<(u32, i32)>,
}

impl Coder {
    fn new(s: &Shares) -> Self {
        let size = 1usize << s.log;
        let step = (size >> 1) + (size >> 3) + 3;
        let (mut at, mut table) = (0, vec![0; size]);
        for (i, n) in s.parts.iter().enumerate() {
            for _ in 0..*n {
                table[at] = i;
                at = (at + step) & (size - 1);
            }
        }
        let mut starts: Vec<usize> =
            s.parts.iter().scan(0, |t, n| Some(std::mem::replace(t, *t + *n as usize))).collect();
        let symbols = s.parts.iter().zip(&starts).map(|(n, start)| match *n {
            0 => (0, 0),
            1 => ((s.log << 16) - (1 << s.log), *start as i32 - 1),
            n => {
                let bits = s.log - (n - 1).ilog2();
                ((bits << 16) - (n << bits), *start as i32 - n as i32)
            }
        });
        let symbols = symbols.collect();
        let mut next = vec![0; size];
        for (u, i) in table.into_iter().enumerate() {
            next[starts[i]] = (size + u) as u16;
            starts[i] += 1;
        }
        Self { log: s.log, next, symbols }
    }

    /// Where it is after the first one, which writes nothing.
    fn start(&self, symbol: usize) -> u32 {
        let (by, from) = self.symbols[symbol];
        let bits = (by + (1 << 15)) >> 16;
        self.next[((((bits << 16) - by) >> bits) as i32 + from) as usize] as u32
    }

    fn put(&self, out: &mut Bits, state: &mut u32, symbol: usize) {
        let (by, from) = self.symbols[symbol];
        let bits = (*state + by) >> 16;
        out.put(*state, bits);
        *state = self.next[((*state >> bits) as i32 + from) as usize] as u32;
    }
}

// Whole bits for each literal ("Huffman").

/// How many bits each one has, 11 at most, so that all of them take least.
fn lengths(counts: &[u32; 256]) -> [u8; 256] {
    let mut one: Vec<(u64, Vec<u8>)> =
        (0..=255u8).filter(|b| counts[*b as usize] > 0).map(|b| (counts[b as usize] as u64, vec![b])).collect();
    one.sort_by_key(|p| p.0);
    let mut all = one.clone();
    for _ in 1..11 {
        let pairs = all.as_chunks::<2>().0.iter().map(|[a, b]| (a.0 + b.0, [&a.1[..], &b.1].concat()));
        let mut both: Vec<_> = pairs.chain(one.iter().cloned()).collect();
        both.sort_by_key(|p| p.0);
        all = both;
    }
    let mut out = [0; 256];
    all.iter().take(2 * one.len() - 2).flat_map(|p| &p.1).for_each(|b| out[*b as usize] += 1);
    out
}

#[derive(Clone)]
struct Tree {
    /// The code of each byte and its bits.
    codes: Vec<(u32, u32)>,
    said: Vec<u8>,
}

impl Tree {
    fn new(counts: &[u32; 256]) -> Option<Self> {
        let lengths = lengths(counts);
        let most = *lengths.iter().max()? as u32;
        let last = lengths.iter().rposition(|n| *n > 0)?;
        let mut codes = vec![(0, 0); 256];
        let mut from = 0;
        for bits in (1..=most).rev() {
            for (_, code) in lengths.iter().zip(&mut codes).filter(|(n, _)| **n as u32 == bits) {
                *code = (from, bits);
                from += 1;
            }
            from >>= 1;
        }
        // The last one is what is left.
        let weights: Vec<u8> = lengths[..last].iter().map(|n| if *n == 0 { 0 } else { most as u8 + 1 - n }).collect();
        let mut said = Vec::new();
        if last <= 128 {
            said.push(127 + last as u8);
            said.extend(weights.chunks(2).map(|w| w[0] << 4 | w.get(1).unwrap_or(&0)));
        }
        let mut counts = [0; 12];
        weights.iter().for_each(|w| counts[*w as usize] += 1);
        if weights.len() > 2 && counts.iter().filter(|c| **c > 0).count() > 1 {
            let shares = Shares::best(&counts, 6);
            let (coder, mut out) = (Coder::new(&shares), Bits::default());
            // Two take turns.
            let mut states = [None; 2];
            for (i, w) in weights.iter().enumerate().rev() {
                match &mut states[i & 1] {
                    Some(s) => coder.put(&mut out, s, *w as usize),
                    s => *s = Some(coder.start(*w as usize)),
                }
            }
            states.iter().rev().flatten().for_each(|s| out.put(*s, coder.log));
            let all = [shares.said(), out.closed()].concat();
            if all.len() < 128 && (said.is_empty() || all.len() + 1 < said.len()) {
                said = [&[all.len() as u8][..], &all].concat();
            }
        }
        (!said.is_empty()).then_some(Self { codes, said })
    }

    /// In bits. `None` if one of them has no code.
    fn cost(&self, counts: &[u32; 256]) -> Option<usize> {
        let one = |(c, code): (&u32, &(u32, u32))| (*c == 0 || code.1 > 0).then_some(*c as usize * code.1 as usize);
        counts.iter().zip(&self.codes).map(one).sum()
    }

    fn write(&self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Bits::default();
        bytes.iter().rev().for_each(|b| out.put(self.codes[*b as usize].0, self.codes[*b as usize].1));
        out.closed()
    }
}

/// Some literals, and then what was already there.
#[derive(Clone, Copy)]
struct Step {
    literals: u32,
    long: u32,
    far: u32,
}

impl Step {
    fn codes(&self) -> [(usize, u32, u32); 3] {
        [literal_code(self.literals), far_code(self.far), match_code(self.long)]
    }
}

/// What the blocks before said, that can be used again.
#[derive(Clone, Default)]
struct Known {
    tree: Option<Tree>,
    shares: [Option<Shares>; 3],
}

const KINDS: [(usize, u32); 3] = [(36, 9), (32, 8), (53, 9)];

fn count<const N: usize>(all: impl Iterator<Item = usize>) -> [u32; N] {
    let mut out = [0; N];
    all.for_each(|i| out[i] += 1);
    out
}

fn literals(bytes: &[u8], known: &mut Known) -> Vec<u8> {
    let n = bytes.len() as u32;
    let plain = |kind: u32| match n {
        0..32 => vec![(kind | n << 3) as u8],
        32..4096 => ((kind | 1 << 2 | n << 4) as u16).to_le_bytes().to_vec(),
        _ => (kind | 3 << 2 | n << 4).to_le_bytes()[..3].to_vec(),
    };
    if n > 3 && bytes.iter().all(|b| *b == bytes[0]) {
        return [&plain(1)[..], &bytes[..1]].concat();
    }
    let raw = [&plain(0)[..], bytes].concat();
    let counts = count::<256>(bytes.iter().map(|b| *b as usize));
    if n < 16 || counts.iter().filter(|c| **c > 0).count() < 2 {
        return raw;
    }
    let new = Tree::new(&counts).map(|t| (t.said.len() * 8 + t.cost(&counts).unwrap(), t));
    let old = known.tree.clone().and_then(|t| Some((t.cost(&counts)?, t)));
    let (again, tree) = match (new, old) {
        (Some(new), Some(old)) if new.0 < old.0 => (false, new.1),
        (_, Some(old)) => (true, old.1),
        (Some(new), None) => (false, new.1),
        _ => return raw,
    };
    let mut data = if again { Vec::new() } else { tree.said.clone() };
    let one = n < 256;
    if one {
        data.extend(tree.write(bytes));
    } else {
        let all: Vec<Vec<u8>> = bytes.chunks(bytes.len().div_ceil(4)).map(|b| tree.write(b)).collect();
        all[..3].iter().for_each(|s| data.extend((s.len() as u16).to_le_bytes()));
        data.extend(all.concat());
    }
    let (kind, size) = (2 + again as u64, data.len() as u64);
    let (n, most) = (n as u64, (n as u64).max(size));
    let head = match most {
        0..1024 => (kind | (!one as u64) << 2 | n << 4 | size << 14).to_le_bytes()[..3].to_vec(),
        1024..16384 => (kind | 2 << 2 | n << 4 | size << 18).to_le_bytes()[..4].to_vec(),
        _ => (kind | 3 << 2 | n << 4 | size << 22).to_le_bytes()[..5].to_vec(),
    };
    if head.len() + data.len() >= raw.len() {
        return raw;
    }
    known.tree = Some(tree);
    [head, data].concat()
}

fn steps(all: &[Step], known: &mut Known) -> Vec<u8> {
    let n = all.len();
    let mut out = match n {
        0..128 => vec![n as u8],
        128..0x7f00 => vec![(n >> 8) as u8 + 128, n as u8],
        _ => [&[255][..], &((n - 0x7f00) as u16).to_le_bytes()].concat(),
    };
    if n == 0 {
        return out;
    }
    let codes: Vec<_> = all.iter().map(Step::codes).collect();
    let mut coders: [Option<Coder>; 3] = [const { None }; 3];
    let (mut ways, mut said) = (0, Vec::new());
    for (k, (many, most)) in KINDS.into_iter().enumerate() {
        let counts = count::<53>(codes.iter().map(|c| c[k].0));
        let shift = 6 - k * 2;
        if counts.iter().filter(|c| **c > 0).count() == 1 {
            ways |= 1 << shift;
            said.push(codes[0][k].0 as u8);
            known.shares[k] = None;
            continue;
        }
        let new = Shares::best(&counts[..many], most);
        let cost = new.cost(&counts).unwrap() as usize + new.said().len() * 8 * BIT as usize;
        let old = known.shares[k].take().filter(|s| s.cost(&counts).is_some_and(|c| c as usize <= cost));
        ways |= if old.is_some() { 3 } else { 2 } << shift;
        let shares = old.unwrap_or_else(|| {
            said.extend(new.said());
            new
        });
        coders[k] = Some(Coder::new(&shares));
        known.shares[k] = Some(shares);
    }
    out.push(ways);
    out.extend(said);
    let mut bits = Bits::default();
    let mut states = [0; 3];
    for (i, c) in codes.iter().enumerate().rev() {
        for k in [1, 2, 0] {
            let Some(coder) = &coders[k] else { continue };
            if i == n - 1 { states[k] = coder.start(c[k].0) } else { coder.put(&mut bits, &mut states[k], c[k].0) }
        }
        [0, 2, 1].into_iter().for_each(|k| bits.put(c[k].1, c[k].2));
    }
    for k in [2, 1, 0] {
        if let Some(coder) = &coders[k] {
            bits.put(states[k], coder.log);
        }
    }
    out.extend(bits.closed());
    out
}

/// How many bytes are the same at the start of both. `b` is not shorter.
fn alike(a: &[u8], b: &[u8]) -> usize {
    let n = a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0).take_while(|(a, b)| a == b).count() * 8;
    n + a[n..].iter().zip(&b[n..]).take_while(|(a, b)| a == b).count()
}

/// What was said before that is the same as what is at each place: longer and
/// longer, each time as near as it can be.
struct Same {
    starts: Vec<u32>,
    all: Vec<(u32, u32)>,
}

impl Same {
    fn find(data: &[u8]) -> Self {
        const NONE: u32 = u32::MAX;
        let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        let mix = |v: u32, bits: u32| (v.wrapping_mul(0x9e37_79b1) >> (32 - bits)) as usize;
        let (mut four, mut three) = (vec![NONE; 1 << 16], vec![NONE; 1 << 15]);
        let mut before = vec![NONE; data.len()];
        let (mut starts, mut all, mut quiet) = (Vec::with_capacity(data.len() + 1), Vec::new(), 0);
        for i in 0..data.len() {
            starts.push(all.len() as u32);
            if i + 4 > data.len() {
                continue;
            }
            // Not over the end of the block it is in.
            let end = data.len().min((i / MOST + 1) * MOST);
            let (a, b) = (mix(word(i), 16), mix(word(i) << 8, 15));
            let near = std::mem::replace(&mut three[b], i as u32);
            let mut at = std::mem::replace(&mut four[a], i as u32);
            before[i] = at;
            if i < quiet {
                continue;
            }
            let long = |j: usize| alike(&data[i..end], &data[j..]);
            let mut best = 2;
            if near != NONE && i - (near as usize) < 1 << 17 {
                let n = long(near as usize);
                if n > best {
                    best = n;
                    all.push((n as u32, i as u32 - near));
                }
            }
            for _ in 0..DEEP {
                if at == NONE || i + best >= end {
                    break;
                }
                let j = at as usize;
                if data[j + best] == data[i + best] && data[j] == data[i] {
                    let n = long(j);
                    if n > best {
                        best = n;
                        all.push((n as u32, (i - j) as u32));
                    }
                }
                at = before[j];
            }
            if best >= LONG {
                quiet = i + best;
            }
        }
        starts.push(all.len() as u32);
        Self { starts, all }
    }

    fn at(&self, i: usize) -> &[(u32, u32)] {
        &self.all[self.starts[i] as usize..self.starts[i + 1] as usize]
    }
}

/// What each thing takes, by how often it was used the last time.
struct Prices {
    bytes: [u32; 256],
    codes: [[u32; 53]; 3],
}

impl Prices {
    fn guess(data: &[u8]) -> Self {
        let mut p = Self { bytes: [0; 256], codes: [[5 * BIT as u32; 53]; 3] };
        p.bytes = Self::of(&count(data.iter().map(|b| *b as usize)), 1.0);
        (0..36).for_each(|i| p.codes[0][i] = (2.0 + i as f32 * 0.3) as u32 * BIT as u32);
        p
    }

    fn of<const N: usize>(counts: &[u32; N], least: f32) -> [u32; N] {
        let total = counts.iter().sum::<u32>().max(1) as f32;
        counts.map(|c| (((total / (c as f32).max(0.4)).log2()).max(least) * BIT) as u32)
    }

    fn new(steps: &[Step], bytes: &[u8]) -> Self {
        let counts = count::<256>(bytes.iter().map(|b| *b as usize));
        let mut p = Self { bytes: Self::of(&counts, 1.0), codes: [[0; 53]; 3] };
        if counts.iter().filter(|c| **c > 0).count() > 1 {
            let whole = lengths(&counts);
            (0..256).filter(|i| whole[*i] > 0).for_each(|i| p.bytes[i] = whole[i] as u32 * BIT as u32);
        }
        for (k, codes) in p.codes.iter_mut().enumerate() {
            *codes = Self::of(&count(steps.iter().map(|s| s.codes()[k].0)), 0.05);
        }
        p
    }

    fn of_code(&self, k: usize, (code, _, bits): (usize, u32, u32)) -> u32 {
        self.codes[k][code] + bits * BIT as u32
    }
}

/// What the last three distances are after one more: `v` as it is written.
fn moved([a, b, c]: [u32; 3], v: u32, no_literals: bool) -> [u32; 3] {
    match v {
        4.. => [v - 3, a, b],
        _ => match v - 1 + no_literals as u32 {
            0 => [a, b, c],
            1 => [b, a, c],
            2 => [c, a, b],
            _ => [a - 1, a, b],
        },
    }
}

#[derive(Clone, Copy)]
struct Place {
    cost: u32,
    literals: u32,
    long: u32,
    far: u32,
    last: [u32; 3],
}

/// The cheapest way through a block, with the literals at its end.
fn way(data: &[u8], from: usize, to: usize, same: &Same, last: [u32; 3], p: &Prices) -> Vec<Step> {
    let n = to - from;
    let zero = p.of_code(0, literal_code(0));
    let runs: Vec<u32> = (0..=n as u32).map(|i| p.of_code(0, literal_code(i))).collect();
    let longs: Vec<u32> = (0..=n as u32).map(|i| if i < 3 { 0 } else { p.of_code(2, match_code(i)) }).collect();
    let none = Place { cost: u32::MAX, literals: 0, long: 0, far: 0, last };
    let mut all = vec![none; n + 1];
    all[0].cost = zero;
    let mut quiet = 0;
    for i in 0..n {
        let here = all[i];
        let run = here.literals + 1;
        let cost = here.cost + p.bytes[data[from + i] as usize] + runs[run as usize] - runs[run as usize - 1];
        if cost < all[i + 1].cost {
            all[i + 1] = Place { cost, literals: run, long: 0, far: 0, last: here.last };
        }
        if i < quiet {
            continue;
        }
        let empty = here.literals == 0;
        let mut go = |far: u32, least: u32, most: u32| {
            let base = here.cost + p.of_code(1, far_code(far)) + zero;
            let last = moved(here.last, far, empty);
            // Of the very long ones, only whole.
            let least = if most as usize >= LONG { most } else { least };
            if least == most && most as usize >= LONG {
                quiet = quiet.max(i + most as usize);
            }
            for long in least..=most {
                let (cost, to) = (base + longs[long as usize], &mut all[i + long as usize]);
                if cost < to.cost {
                    *to = Place { cost, literals: 0, long, far, last };
                }
            }
        };
        let at = from + i;
        for v in 1..=3 {
            let d = moved(here.last, v, empty)[0] as usize;
            if d == 0 || d > at {
                continue;
            }
            let long = alike(&data[at..to], &data[at - d..]);
            if long >= 3 {
                go(v, 3, long as u32);
            }
        }
        let mut least = 3;
        for (long, far) in same.at(at) {
            go(far + 3, least, *long);
            least = long + 1;
        }
    }
    let (mut at, mut out) = (n, Vec::new());
    while at > 0 {
        let here = all[at];
        if here.long == 0 {
            at -= here.literals as usize;
            continue;
        }
        at -= here.long as usize;
        out.push(Step { literals: all[at].literals, long: here.long, far: here.far });
    }
    out.reverse();
    out
}

/// The literals of some steps that start at `at`.
fn spoken(data: &[u8], mut at: usize, all: &[Step], end: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for s in all {
        let to = at + s.literals as usize;
        out.extend(&data[at..to]);
        at = to + s.long as usize;
    }
    out.extend(&data[at..end]);
    out
}

/// In one block, or in many if they take less, as each one has its own codes.
fn blocks(data: &[u8], from: usize, to: usize, all: &[Step], known: &mut Known) -> Vec<Vec<u8>> {
    let mut mine = known.clone();
    let said = spoken(data, from, all, to);
    let whole = [literals(&said, &mut mine), steps(all, &mut mine)].concat();
    if all.len() > 300 {
        let half = all.len() / 2;
        let middle = from + all[..half].iter().map(|s| (s.literals + s.long) as usize).sum::<usize>();
        let mut other = known.clone();
        let mut two = blocks(data, from, middle, &all[..half], &mut other);
        two.extend(blocks(data, middle, to, &all[half..], &mut other));
        if two.iter().map(|b| b.len() + 3).sum::<usize>() < whole.len() + 3 {
            *known = other;
            return two;
        }
    }
    *known = mine;
    vec![whole]
}

/// A whole frame.
pub fn pack(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let mut out = 0xfd2f_b528u32.to_le_bytes().to_vec();
    match n {
        0..256 => out.extend([1 << 5, n as u8]),
        256..65792 => {
            out.push(1 << 6 | 1 << 5);
            out.extend(((n - 256) as u16).to_le_bytes());
        }
        _ => {
            out.push(2 << 6 | 1 << 5);
            out.extend((n as u32).to_le_bytes());
        }
    }
    let same = Same::find(data);
    let (mut last, mut known) = ([1, 4, 8], Known::default());
    let mut prices = Prices::guess(data);
    let mut from = 0;
    loop {
        let to = (from + MOST).min(n);
        let mut best = Vec::new();
        for _ in 0..4 {
            best = way(data, from, to, &same, last, &prices);
            prices = Prices::new(&best, &spoken(data, from, &best, to));
        }
        let mut mine = known.clone();
        let all = blocks(data, from, to, &best, &mut mine);
        let end = (to == n) as u32;
        let head = |kind: u32, size: usize, end: u32| (end | kind << 1 | (size as u32) << 3).to_le_bytes();
        if all.iter().map(|b| b.len() + 3).sum::<usize>() < to - from + 3 {
            for (i, b) in all.iter().enumerate() {
                out.extend(&head(2, b.len(), if i + 1 == all.len() { end } else { 0 })[..3]);
                out.extend(b);
            }
            known = mine;
            for s in &best {
                last = moved(last, s.far, s.literals == 0);
            }
        } else {
            out.extend(&head(0, to - from, end)[..3]);
            out.extend(&data[from..to]);
        }
        from = to;
        if from == n {
            return out;
        }
    }
}
