//! A large frame, painted by several threads.
//!
//! What goes on it is noted down first, which only the thread of the windows
//! can do; then each of the threads takes some rows, and paints there what was
//! noted. The pixels are the same as without this.

use crate::draw::{Canvas, Key, Mask, Of, Paint, Pixel, Rect, Rounded, Shape, Sheet, Stencil, Texture};
use crate::image::{Later, PixelRgba, Pixels};
use crate::tiles::Tiles;
use std::ops::Range;
use std::sync::{Mutex, OnceLock, PoisonError};

/// Fewer pixels than this are painted sooner than other threads start.
const LARGE: i64 = 1 << 19;
/// At most; and half of those the computer has, which are its cores.
const THREADS: usize = 6;
/// What a thread takes at once.
const ROWS: i32 = 64;

/// Paints some areas of a frame: what `all` puts on the sheet it is given.
pub fn paint(pixels: &mut [Pixel], stride: usize, region: &[Rect], all: impl FnOnce(&mut dyn Sheet)) {
    static MOST: OnceLock<usize> = OnceLock::new();
    let threads = *MOST.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).min(THREADS)));
    if threads > 1 && region.iter().map(Rect::area).sum::<i64>() >= LARGE {
        let mut noted = Noted::new(region);
        all(&mut noted);
        noted.paint(pixels, stride, threads);
    } else {
        let mut tiles = Tiles::new(Canvas { pixels, stride, top: 0, region });
        all(&mut tiles);
        tiles.finish();
    }
}

/// What there is to paint, in order.
pub struct Noted<'a> {
    region: &'a [Rect],
    all: Vec<One>,
    // Many things in a row share what they are painted with.
    paints: Vec<Paint>,
    clips: Vec<Shape>,
    masks: Vec<Mask>,
    pictures: Vec<Shown>,
}

struct One {
    area: Rect,
    clips: Range<usize>,
    what: What,
}

/// The paints, the masks and the pictures, by their number.
enum What {
    Clear,
    Fill(usize),
    Rounded { shape: Shape, inner: Option<(Shape, Pixel)>, fill: usize },
    Stencil { mask: usize, area: Rect, paint: usize },
    Picture(usize),
}

struct Shown {
    of: Held,
    size: [i32; 2],
    premultiplied: bool,
    to: Rect,
    tint: Option<crate::value::Color>,
    alpha: u32,
}

enum Held {
    Letter(Key, Vec<PixelRgba>),
    Picture(Pixels),
    Drawing(Later),
}

impl<'a> Noted<'a> {
    pub fn new(region: &'a [Rect]) -> Self {
        Self { region, all: vec![], paints: vec![], clips: vec![], masks: vec![], pictures: vec![] }
    }

    fn note(&mut self, area: Rect, clips: &[Shape], what: What) {
        let last = self.all.last().map_or(0..0, |o| o.clips.clone());
        let clips = if self.clips[last.clone()] == *clips {
            last
        } else {
            let from = self.clips.len();
            self.clips.extend_from_slice(clips);
            from..self.clips.len()
        };
        self.all.push(One { area, clips, what });
    }

    fn paint_of(&mut self, p: &Paint) -> usize {
        if !matches!((self.paints.last(), p), (Some(Paint::Solid(a)), Paint::Solid(b)) if a == b) {
            self.paints.push(p.clone());
        }
        self.paints.len() - 1
    }

    /// Paints it all, on so many threads: this one is one of them.
    pub fn paint(&self, pixels: &mut [Pixel], stride: usize, threads: usize) {
        let mut bands = Vec::new();
        for (top, pixels) in (0..).step_by(ROWS as usize).zip(pixels.chunks_mut(ROWS as usize * stride)) {
            let rows = Rect::new(0, top, stride as i32, top + ROWS);
            let region: Vec<Rect> = self.region.iter().filter_map(|r| r.and(&rows)).collect();
            if !region.is_empty() {
                bands.push((top, pixels, region));
            }
        }
        let others = threads.min(bands.len()).saturating_sub(1);
        let bands = Mutex::new(bands.into_iter());
        let next = || bands.lock().unwrap_or_else(PoisonError::into_inner).next();
        let work = || {
            while let Some((top, pixels, region)) = next() {
                self.paint_band(Canvas { pixels, stride, top, region: &region });
            }
        };
        std::thread::scope(|s| {
            for _ in 0..others {
                // (One that cannot start leaves its share to the others.)
                let _ = std::thread::Builder::new().name("painting".into()).spawn_scoped(s, work);
            }
            work();
        });
    }

    fn paint_band(&self, canvas: Canvas) {
        let mut tiles = Tiles::new(canvas);
        for One { area, clips, what } in &self.all {
            if let What::Clear = what {
                tiles.clear();
                continue;
            }
            if !tiles.touches(area) {
                continue;
            }
            let clips = &self.clips[clips.clone()];
            match what {
                What::Clear => {}
                What::Fill(p) => tiles.fill(*area, clips, &self.paints[*p]),
                What::Rounded { shape, inner, fill } => {
                    let what = Rounded { shape: *shape, inner: *inner, fill: &self.paints[*fill] };
                    tiles.rounded(*area, clips, &what);
                }
                What::Stencil { mask, area: all, paint } => {
                    let (mask, paint) = (&self.masks[*mask], &self.paints[*paint]);
                    tiles.stencil(*area, clips, &Stencil { key: Key::Curve(0), mask, area: *all, paint });
                }
                What::Picture(n) => {
                    let &Shown { ref of, size, premultiplied, to, tint, alpha } = &self.pictures[*n];
                    let of = match of {
                        Held::Letter(key, p) => Of::Letter(key, p),
                        Held::Picture(p) => Of::Picture(p),
                        Held::Drawing(l) => Of::Drawing(l),
                    };
                    let what = Texture { of, size, premultiplied, to, tint, alpha };
                    tiles.texture(*area, clips, &what);
                }
            }
        }
        tiles.finish();
    }
}

impl Sheet for Noted<'_> {
    fn touches(&self, area: &Rect) -> bool {
        self.region.iter().any(|r| r.touches(area))
    }
    fn clear(&mut self) {
        // What was under it is not seen.
        self.all.clear();
        self.note(Rect::default(), &[], What::Clear);
    }
    fn fill(&mut self, area: Rect, clips: &[Shape], paint: &Paint) {
        let paint = self.paint_of(paint);
        self.note(area, clips, What::Fill(paint));
    }
    fn rounded(&mut self, area: Rect, clips: &[Shape], what: &Rounded) {
        let fill = self.paint_of(what.fill);
        self.note(area, clips, What::Rounded { shape: what.shape, inner: what.inner, fill });
    }
    fn stencil(&mut self, area: Rect, clips: &[Shape], what: &Stencil) {
        self.masks.push(what.mask.clone());
        let (mask, paint) = (self.masks.len() - 1, self.paint_of(what.paint));
        self.note(area, clips, What::Stencil { mask, area: what.area, paint });
    }
    fn texture(&mut self, area: Rect, clips: &[Shape], what: &Texture) {
        let &Texture { of, size, premultiplied, to, tint, alpha } = what;
        let of = match of {
            Of::Letter(key, p) => Held::Letter(key.clone(), p.to_vec()),
            Of::Picture(p) => Held::Picture(p.clone()),
            Of::Drawing(l) => Held::Drawing(l.clone()),
        };
        self.pictures.push(Shown { of, size, premultiplied, to, tint, alpha });
        self.note(area, clips, What::Picture(self.pictures.len() - 1));
    }
}
