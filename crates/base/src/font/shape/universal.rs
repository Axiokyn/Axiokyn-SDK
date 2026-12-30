//! The rules most of the alphabets of the south of Asia and many others have
//! in common.

use super::Job;
use super::arabic::JOINED;
use super::buffer::{CHANGED, Letter};
use super::plan::{JOINERS, SYLLABLE, Wants};
use super::syllables::{clear, part, set};
use super::tables::{UNIVERSAL, place, universal as k, what};

/// The ones that have them.
#[rustfmt::skip]
pub const SCRIPTS: [&[u8; 4]; 88] = [
    b"Tibt", b"Mong", b"Sinh", b"Buhd", b"Hano", b"Tglg", b"Tagb", b"Limb", b"Tale", b"Bugi", b"Khar", b"Sylo",
    b"Tfng", b"Bali", b"Nkoo", b"Phag", b"Cham", b"Kali", b"Lepc", b"Rjng", b"Saur", b"Sund", b"Egyp", b"Java",
    b"Kthi", b"Mtei", b"Lana", b"Tavt", b"Batk", b"Brah", b"Mand", b"Cakm", b"Plrd", b"Shrd", b"Takr", b"Dupl",
    b"Gran", b"Khoj", b"Sind", b"Mahj", b"Mani", b"Modi", b"Hmng", b"Phlp", b"Sidd", b"Tirh", b"Ahom", b"Mult",
    b"Adlm", b"Bhks", b"Marc", b"Newa", b"Gonm", b"Soyo", b"Zanb", b"Dogr", b"Gong", b"Rohg", b"Maka", b"Medf",
    b"Sogo", b"Sogd", b"Elym", b"Nand", b"Hmnp", b"Wcho", b"Chrs", b"Diak", b"Kits", b"Yezi", b"Cpmn", b"Ougr",
    b"Tnsa", b"Toto", b"Vith", b"Kawi", b"Nagm", b"Gara", b"Gukh", b"Krai", b"Onao", b"Sunu", b"Todr", b"Tutg",
    b"Berf", b"Sidt", b"Tayo", b"Tols",
];

/// The shape of a syllable by its place in the word: alone, at the start, in
/// the middle and at the end.
const SHAPES: [&[u8; 4]; 4] = [b"isol", b"init", b"medi", b"fina"];

/// What goes after the letter of the syllable.
const AFTER: u64 = set(&[
    k::FABV,
    k::FBLW,
    k::FPST,
    k::FMABV,
    k::FMBLW,
    k::FMPST,
    k::MABV,
    k::MBLW,
    k::MPST,
    k::MPRE,
    k::VABV,
    k::VBLW,
    k::VPST,
    k::VPRE,
    k::VMABV,
    k::VMBLW,
    k::VMPST,
    k::VMPRE,
]);
/// They take the vowel off.
const KILLERS: u64 = set(&[k::H, k::HVM, k::IS]);

pub fn ask(w: &mut Wants) {
    w.then(find);
    for tag in [b"locl", b"ccmp", b"nukt"] {
        w.on(tag, SYLLABLE);
    }
    w.on(b"akhn", JOINERS | SYLLABLE);
    w.then(forget);
    w.some(b"rphf", JOINERS | SYLLABLE);
    w.then(see_repha);
    w.then(forget);
    w.on(b"pref", JOINERS | SYLLABLE);
    w.then(see_before);
    for tag in [b"rkrf", b"abvf", b"blwf", b"half", b"pstf", b"vatu", b"cjct"] {
        w.on(tag, JOINERS | SYLLABLE);
    }
    w.then(order);
    w.then(clear);
    for tag in SHAPES {
        w.some(tag, 0);
    }
    w.pause();
    for tag in [b"abvs", b"blws", b"haln", b"pres", b"psts"] {
        w.on(tag, JOINERS);
    }
}

fn find(job: &mut Job) -> bool {
    let all = &job.b.all;
    // The ones that are not seen do not count, and neither does what does not
    // let a mark join.
    let counts = |i: &usize| match all[*i].category {
        k::CGJ => false,
        k::ZWNJ => !all[i + 1..].iter().find(|l| l.category != k::CGJ).is_some_and(Letter::is_mark),
        _ => true,
    };
    let seen: Vec<usize> = (0..all.len()).filter(counts).collect();
    part(job.b, &UNIVERSAL, &seen);
    let repha = job.plan.mask(b"rphf");
    job.b.each_syllable(|b, from, to| {
        let n = if b.all[from].category == k::R { 1 } else { 3.min(to - from) };
        b.all[from..from + n].iter_mut().for_each(|l| l.mask |= repha);
    });
    if !JOINED.contains(&&job.plan.script) {
        shapes(job);
    }
    false
}

fn shapes(job: &mut Job) {
    let masks = SHAPES.map(|t| job.plan.mask(t)).map(|m| if m == job.plan.all { 0 } else { m });
    let others = !masks.iter().fold(0, |a, m| a | m);
    if others == !0 {
        return;
    }
    let [alone, start, middle, end] = [0, 1, 2, 3];
    // The one before, and its shape.
    let mut last: Option<(usize, usize)> = None;
    job.b.each_syllable(|b, from, to| {
        if matches!(b.all[from].syllable_kind(), what::HIEROGLYPH | what::OTHER | what::NONE) {
            last = None;
            return;
        }
        let mut put = |from: usize, to: usize, shape: usize| {
            b.all[from..to].iter_mut().for_each(|l| l.mask = l.mask & others | masks[shape]);
        };
        let mut shape = alone;
        if let Some((since, was)) = last {
            put(since, from, if was == end { middle } else { start });
            shape = end;
        }
        put(from, to, shape);
        last = Some((from, shape));
    });
}

fn forget(job: &mut Job) -> bool {
    job.b.all.iter_mut().for_each(|l| l.class &= !CHANGED);
    false
}

/// The r that the font made one that goes above.
fn see_repha(job: &mut Job) -> bool {
    let mask = job.plan.mask(b"rphf");
    job.b.each_syllable(|b, from, to| {
        let mut all = b.all[from..to].iter_mut().take_while(|l| l.mask & mask != 0);
        if let Some(l) = all.find(|l| l.is(CHANGED)) {
            l.category = k::R;
        }
    });
    false
}

/// The one that the font made one that goes before.
fn see_before(job: &mut Job) -> bool {
    job.b.each_syllable(|b, from, to| {
        if let Some(l) = b.all[from..to].iter_mut().find(|l| l.is(CHANGED)) {
            l.category = k::VPRE;
        }
    });
    false
}

fn order(job: &mut Job) -> bool {
    let changed = job.put_circles(k::B, Some(k::R), place::START);
    job.b.each_syllable(|b, from, to| {
        if !matches!(b.all[from].syllable_kind(), what::KILLED | what::SAKOT | what::USUAL | what::BROKEN) {
            return;
        }
        if b.all[from].category == k::R && to - from > 1 {
            // To the end, but before what goes after the letter.
            let after = |l: &Letter| AFTER >> l.category & 1 != 0 || l.is_of(KILLERS);
            let i = b.all[from + 1..to].iter().position(after).map_or(to - 1, |i| from + i);
            b.merge(from, i + 1);
            b.all[from..=i].rotate_left(1);
        }
        // What goes before it: to the start, or after what takes the vowel off.
        let mut start = from;
        for i in from..to {
            let l = &b.all[i];
            if l.is_of(KILLERS) {
                start = i + 1;
            } else if matches!(l.category, k::VPRE | k::VMPRE) && l.piece() == 0 && start < i {
                b.merge(start, i + 1);
                b.all[start..=i].rotate_right(1);
            }
        }
    });
    changed
}
