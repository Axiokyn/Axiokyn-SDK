//! The masks and pictures that are in the card: the small ones together in a
//! few large textures, the large ones on their own.

use crate::draw::{Key, Mask, Of, Pixel};
use crate::image::PixelRgba;
use std::collections::HashMap;
use std::sync::Weak;

/// What the card has to do with its textures before it paints.
pub(crate) enum Job {
    /// `bytes` of each pixel: 1 for masks, 4 for pictures (red first).
    Make {
        texture: u32,
        bytes: u32,
        size: [u32; 2],
    },
    Write {
        texture: u32,
        bytes: u32,
        at: [u32; 2],
        size: [u32; 2],
        data: Vec<u8>,
    },
    Drop {
        texture: u32,
    },
}

/// Things of about the same height, side by side.
struct Shelf {
    y: u32,
    height: u32,
    used: u32,
}

struct Page {
    texture: u32,
    size: [u32; 2],
    shelves: Vec<Shelf>,
    bottom: u32,
    /// The last frame that needed it.
    used: u32,
    /// For only one thing.
    single: bool,
}

impl Page {
    fn place(&mut self, [w, h]: [u32; 2]) -> Option<[u32; 2]> {
        let fits = |s: &&mut Shelf| s.height >= h && s.height <= h + h / 4 + 2 && self.size[0] - s.used >= w;
        if let Some(s) = self.shelves.iter_mut().filter(fits).min_by_key(|s| s.height) {
            s.used += w;
            return Some([s.used - w, s.y]);
        }
        if self.size[1] - self.bottom < h || self.size[0] < w {
            return None;
        }
        let y = self.bottom;
        self.bottom += h;
        self.shelves.push(Shelf { y, height: h, used: w });
        Some([0, y])
    }
}

struct Slot {
    texture: u32,
    at: [u32; 2],
    /// It goes when its picture does.
    owner: Option<Weak<Vec<PixelRgba>>>,
}

/// The ones that have the same kind of pixels.
struct Pool {
    bytes: u32,
    /// How many shared pages there can be before the old ones are used again.
    most: usize,
    pages: Vec<Page>,
    slots: HashMap<Key, Slot>,
}

/// The side of a shared page, and of the largest thing that goes in one.
const SIDE: u32 = 1024;
const SMALL: u32 = 256;
/// Bytes of pictures that are not seen that stay all the same.
const KEPT: u64 = 48 << 20;
/// Frames something on its own stays without being needed.
const WAIT: u32 = 120;

pub(crate) struct Store {
    masks: Pool,
    pictures: Pool,
    frame: u32,
    next: u32,
    /// The longest side a texture can have.
    longest: u32,
    pub jobs: Vec<Job>,
    /// Those of only one frame.
    passing: Vec<u32>,
}

impl Store {
    pub fn new(longest: u32) -> Self {
        let pool = |bytes, most| Pool { bytes, most, pages: Vec::new(), slots: HashMap::new() };
        // The horizontal steps in a picture have 16 bits after the point.
        let longest = longest.min(16383);
        Self {
            masks: pool(1, 4),
            pictures: pool(4, 3),
            frame: 0,
            next: 0,
            longest,
            jobs: Vec::new(),
            passing: Vec::new(),
        }
    }

    /// A frame starts: what nobody has any more goes.
    pub fn begin(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        for texture in self.passing.drain(..) {
            self.jobs.push(Job::Drop { texture });
        }
        let frame = self.frame;
        for p in [&mut self.masks, &mut self.pictures] {
            let gone = |s: &Slot| s.owner.as_ref().is_some_and(|o| o.strong_count() == 0);
            let mut lost: Vec<u32> = p.slots.values().filter(|s| gone(s)).map(|s| s.texture).collect();
            if !lost.is_empty() {
                p.slots.retain(|_, s| !gone(s));
                lost.sort_unstable();
                lost.dedup();
                // A shared page is free again when it has none.
                lost.retain(|t| p.slots.values().all(|s| s.texture != *t));
                for page in p.pages.iter_mut().filter(|p| !p.single && lost.contains(&p.texture)) {
                    (page.bottom, page.used) = (0, frame.wrapping_sub(1));
                    page.shelves.clear();
                }
            }
            let bytes = |p: &Page| p.size[0] as u64 * p.size[1] as u64 * 4;
            let mut total: u64 = p.pages.iter().filter(|p| p.single).map(bytes).sum();
            let few = p.bytes == 1;
            let (slots, jobs) = (&mut p.slots, &mut self.jobs);
            p.pages.retain(|page| {
                if !page.single {
                    return true;
                }
                let away = frame.wrapping_sub(page.used);
                let kept = !lost.contains(&page.texture) && (away <= 2 || (!few && (away <= WAIT || total <= KEPT)));
                if !kept {
                    total -= bytes(page);
                    slots.retain(|_, s| s.texture != page.texture);
                    jobs.push(Job::Drop { texture: page.texture });
                }
                kept
            });
        }
    }

    fn made(&mut self, bytes: u32, size: [u32; 2]) -> u32 {
        self.next += 1;
        self.jobs.push(Job::Make { texture: self.next, bytes, size });
        self.next
    }

    /// The texture it is in and where, 0 if it does not fit in any.
    fn find(
        &mut self,
        masks: bool,
        key: &Key,
        size: [u32; 2],
        owner: Option<Weak<Vec<PixelRgba>>>,
        data: impl FnOnce() -> Vec<u8>,
    ) -> (u32, [u32; 2]) {
        let frame = self.frame;
        let pool = if masks { &mut self.masks } else { &mut self.pictures };
        if let Some(s) = pool.slots.get(key) {
            if let Some(p) = pool.pages.iter_mut().find(|p| p.texture == s.texture) {
                p.used = frame;
            }
            return (s.texture, s.at);
        }
        if size[0].max(size[1]) > self.longest {
            return (0, [0; 2]);
        }
        let bytes = pool.bytes;
        let single = size[0].max(size[1]) > SMALL;
        let mut found = None;
        if !single {
            found = pool.pages.iter_mut().filter(|p| !p.single).find_map(|p| Some((p.texture, p.place(size)?)));
            let shared = pool.pages.iter().filter(|p| !p.single).count();
            if found.is_none() && shared >= pool.most {
                // The one that has been away the longest starts again.
                let old = pool.pages.iter_mut().filter(|p| !p.single && p.used != frame);
                if let Some(p) = old.max_by_key(|p| frame.wrapping_sub(p.used)) {
                    pool.slots.retain(|_, s| s.texture != p.texture);
                    p.shelves.clear();
                    p.bottom = 0;
                    found = p.place(size).map(|at| (p.texture, at));
                }
            }
        }
        let (texture, at) = found.unwrap_or_else(|| {
            let side = if single { size } else { [SIDE.min(self.longest); 2] };
            let texture = self.made(bytes, side);
            let mut p = Page { texture, size: side, shelves: Vec::new(), bottom: 0, used: frame, single };
            let at = p.place(size).unwrap_or_default();
            if masks { &mut self.masks } else { &mut self.pictures }.pages.push(p);
            (texture, at)
        });
        let pool = if masks { &mut self.masks } else { &mut self.pictures };
        if let Some(p) = pool.pages.iter_mut().find(|p| p.texture == texture) {
            p.used = frame;
        }
        pool.slots.insert(key.clone(), Slot { texture, at, owner });
        self.jobs.push(Job::Write { texture, bytes, at, size, data: data() });
        (texture, at)
    }

    pub fn mask(&mut self, key: &Key, size: [u32; 2], mask: &Mask) -> (u32, [u32; 2]) {
        self.find(true, key, size, None, || mask.to_vec())
    }

    pub fn picture(&mut self, size: [u32; 2], of: Of) -> (u32, [u32; 2]) {
        let (key, owner) = match of {
            Of::Letter(key, _) => (key.clone(), None),
            Of::Picture(p) => (p.key(), Some(p.watch())),
            Of::Drawing(l) => (l.key(), Some(l.watch())),
        };
        self.find(false, &key, size, owner, || of.pixels().iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect())
    }

    /// For this frame only.
    pub fn passing(&mut self, size: [u32; 2], pixels: &[Pixel]) -> (u32, [u32; 2]) {
        let texture = self.made(4, size);
        let swap = |p: &Pixel| {
            let [b, g, r, a] = p.to_le_bytes();
            [r, g, b, a]
        };
        let data = pixels.iter().flat_map(swap).collect();
        self.jobs.push(Job::Write { texture, bytes: 4, at: [0; 2], size, data });
        self.passing.push(texture);
        (texture, [0; 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Pixels;

    #[test]
    fn what_is_kept_does_not_overlap() {
        let mut s = Store::new(4096);
        s.begin();
        let mut seed = 5u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) % n
        };
        let mut all: Vec<(u32, [u32; 2], [u32; 2])> = Vec::new();
        for i in 0..3000 {
            let size = [1 + next(40), 1 + next(40)];
            let (t, at) =
                s.mask(&Key::Letter(i, 1, 0, 0), size, &Mask::new(move || vec![0; (size[0] * size[1]) as usize]));
            assert!(t != 0 && at[0] + size[0] <= SIDE && at[1] + size[1] <= SIDE);
            for (_, a, b) in all.iter().filter(|o| o.0 == t) {
                let apart = |i: usize| at[i] + size[i] <= a[i] || a[i] + b[i] <= at[i];
                assert!(apart(0) || apart(1));
            }
            all.push((t, at, size));
        }
        // Again in the same frame, the same place and nothing to do.
        let before = s.jobs.len();
        let again = Mask::new(|| unreachable!("it is there already"));
        assert_eq!(s.mask(&Key::Letter(7, 1, 0, 0), all[7].2, &again), (all[7].0, all[7].1));
        assert_eq!(s.jobs.len(), before);
    }

    #[test]
    fn a_picture_goes_with_its_owner() {
        let mut s = Store::new(4096);
        let small = Pixels::new(16, 16);
        let large = Pixels::new(600, 20);
        s.begin();
        let a = s.picture([16, 16], Of::Picture(&small));
        let b = s.picture([600, 20], Of::Picture(&large));
        assert_ne!(a.0, b.0);
        s.jobs.clear();
        drop((small, large));
        s.begin();
        assert!(matches!(s.jobs[..], [Job::Drop { texture }] if texture == b.0));
        assert!(s.pictures.slots.is_empty() && s.pictures.pages[0].bottom == 0);
    }
}
