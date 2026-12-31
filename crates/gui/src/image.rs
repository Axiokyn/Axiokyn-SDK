//! Pictures: the ones of the design and the ones the app makes.

use crate::pieces::Pieces;
use axiokyn_base::svg::Drawing;
use axiokyn_base::{picture, png};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
#[repr(C)]
pub struct PixelRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl PixelRgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// The pixels of a picture. They can go to another thread, and copying it
/// does not copy them until one of the two is changed.
#[derive(Clone, Debug)]
pub struct PixelBuffer<P> {
    width: u32,
    height: u32,
    pixels: Arc<Vec<P>>,
}

impl<P> PixelBuffer<P> {
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn dims(&self) -> [u32; 2] {
        [self.width, self.height]
    }
    pub fn as_slice(&self) -> &[P] {
        &self.pixels
    }
    /// The same while its pixels are, and nobody else's while someone keeps
    /// [`Self::watch`].
    pub fn key(&self) -> crate::draw::Key {
        crate::draw::Key::Picture(Arc::as_ptr(&self.pixels) as usize)
    }
    /// Tells when nobody has them any more.
    pub fn watch(&self) -> std::sync::Weak<Vec<P>> {
        Arc::downgrade(&self.pixels)
    }
}

impl<P: Clone + Default> PixelBuffer<P> {
    pub fn new(width: u32, height: u32) -> Self {
        let n = width as usize * height as usize;
        Self { width, height, pixels: Arc::new(vec![P::default(); n]) }
    }
    pub fn pixels_mut(&mut self) -> &mut [P] {
        Arc::make_mut(&mut self.pixels).as_mut_slice()
    }
}

impl PixelBuffer<PixelRgba> {
    /// Copies pixels of four bytes each.
    pub fn clone_from_slice(bytes: &[u8], width: u32, height: u32) -> Self {
        let pixels: Vec<_> = bytes.as_chunks().0.iter().map(|&[r, g, b, a]| PixelRgba { r, g, b, a }).collect();
        assert_eq!(pixels.len(), width as usize * height as usize);
        Self { width, height, pixels: Arc::new(pixels) }
    }
    /// A picture in a file, as large as it is or, if it does not fit in
    /// `most`, made smaller: PNG, JPEG, WebP, GIF or BMP. A large one takes a
    /// while: not on the thread of the windows.
    pub fn read(file: &[u8], most: Option<[u32; 2]>) -> Option<Self> {
        let p = picture::read(file)?;
        let p = if let Some(most) = most { p.fitted(most) } else { p };
        Some(Self::clone_from_slice(&p.rgba, p.width, p.height))
    }
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: four bytes and nothing else, in the order they are written.
        unsafe { std::slice::from_raw_parts(self.pixels.as_ptr().cast(), self.pixels.len() * 4) }
    }
}

pub type Pixels = PixelBuffer<PixelRgba>;

#[allow(clippy::large_enum_variant)]
enum Kind {
    Pixels { pixels: Pixels, premultiplied: bool },
    Drawing(Arc<Drawing>),
    Pieces([u32; 2], Pieces),
}

/// A size, and how much it is turned (in halves of a degree).
type Painted = ([u32; 2], u32);

struct Picture {
    kind: Kind,
    /// A drawing at the sizes it has been painted, the last one first.
    painted: RefCell<Vec<(Painted, Later)>>,
    /// The size it was shown at with what was painted for another one.
    behind: Cell<Option<Painted>>,
}

/// A drawing that is shown stretched, to paint it at its size on any thread
/// ([`Image::behind`]).
pub struct Behind(Arc<Drawing>, Painted);

/// The same, already painted ([`Image::arrives`]).
pub struct Ready(Painted, Pixels);

impl Behind {
    pub fn paint(self) -> Ready {
        let Self(d, (fit, steps)) = self;
        Ready((fit, steps), paint(&d, fit, steps))
    }
}

/// Pixels that are made the first time they are wanted, by the thread that
/// wants them.
#[derive(Clone)]
pub struct Later {
    dims: [u32; 2],
    pixels: Arc<LazyLock<Pixels, Work>>,
}

type Work = Box<dyn FnOnce() -> Pixels + Send>;

impl Later {
    /// `dims`: how large the ones that `work` gives are.
    pub fn new(dims: [u32; 2], work: impl FnOnce() -> Pixels + Send + 'static) -> Self {
        Self { dims, pixels: Arc::new(LazyLock::new(Box::new(work))) }
    }
    pub fn dims(&self) -> [u32; 2] {
        self.dims
    }
}

impl std::ops::Deref for Later {
    type Target = Pixels;
    fn deref(&self) -> &Pixels {
        &self.pixels
    }
}

fn paint(d: &Drawing, fit: [u32; 2], steps: u32) -> Pixels {
    let [w, h] = d.fitted(fit);
    Pixels::clone_from_slice(&d.paint([w, h], steps as f32 / 2.0), w, h)
}

/// How many times larger or smaller one size is than another, by its longest way.
fn away([w, h]: [u32; 2], fit: [u32; 2]) -> f32 {
    let [a, b] = [w as f32 / fit[0] as f32, h as f32 / fit[1] as f32].map(|v| v.max(1.0 / v));
    a.max(b)
}

/// A picture, or none.
#[derive(Clone, Default)]
pub struct Image(Option<Rc<Picture>>);

impl PartialEq for Image {
    fn eq(&self, o: &Self) -> bool {
        match (&self.0, &o.0) {
            (Some(a), Some(b)) => {
                Rc::ptr_eq(a, b)
                    || matches!((&a.kind, &b.kind), (Kind::Pixels { pixels: a, .. }, Kind::Pixels { pixels: b, .. })
                        if Arc::ptr_eq(&a.pixels, &b.pixels))
            }
            (None, None) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [w, h] = self.dims();
        write!(f, "Image({w}x{h})")
    }
}

/// A picture is painted at a few sizes at most.
const SIZES: usize = 4;
/// Drawings smaller than this take no time, and are seen worse at another size.
const SMALL: u32 = 64;
/// One painted for a size this many times away is still better than waiting.
const FAR: f32 = 4.0;

/// In halves of a degree: a step nobody sees, so that a turn that goes on makes
/// no more than these.
fn steps_of(turn: f32) -> u32 {
    (turn.rem_euclid(360.0) * 2.0).round() as u32 % 720
}

impl Image {
    fn of(kind: Kind) -> Self {
        Self(Some(Rc::new(Picture { kind, painted: RefCell::default(), behind: Cell::default() })))
    }
    pub fn from_pixels(pixels: Pixels) -> Self {
        Self::of(Kind::Pixels { pixels, premultiplied: false })
    }
    pub fn from_premultiplied(pixels: Pixels) -> Self {
        Self::of(Kind::Pixels { pixels, premultiplied: true })
    }

    pub fn from_resource(bytes: &[u8], kind: &str) -> Self {
        match kind {
            "svg" => Drawing::read(bytes).map(|d| Self::of(Kind::Drawing(d.into()))).unwrap_or_default(),
            _ => png::read(bytes)
                .map(|p| Self::from_pixels(Pixels::clone_from_slice(&p.rgba, p.width, p.height)))
                .unwrap_or_default(),
        }
    }

    /// An icon in SVG, with a style sheet over the ones it has: with that a
    /// desktop gives its colours to the icons of its theme.
    pub fn from_styled_svg(file: &[u8], sheet: &str) -> Self {
        Drawing::read_styled(file, sheet).map(|d| Self::of(Kind::Drawing(d.into()))).unwrap_or_default()
    }

    /// One that is as large as `size`, in units, made of these pieces.
    pub fn from_pieces(size: [u32; 2], pieces: Pieces) -> Self {
        Self::of(Kind::Pieces(size, pieces))
    }
    pub fn pieces(&self) -> Option<&Pieces> {
        match &self.0.as_deref()?.kind {
            Kind::Pieces(_, p) => Some(p),
            _ => None,
        }
    }

    /// How many have it: what is kept for later can go when nobody else does.
    pub fn holders(&self) -> usize {
        self.0.as_ref().map_or(0, Rc::strong_count)
    }

    /// Its own size, in pixels.
    pub fn size(&self) -> crate::screen::PhysicalSize {
        let [width, height] = self.dims();
        crate::screen::PhysicalSize { width, height }
    }
    pub fn dims(&self) -> [u32; 2] {
        match self.0.as_deref() {
            None => [0; 2],
            Some(Picture { kind: Kind::Pixels { pixels, .. }, .. }) => [pixels.width, pixels.height],
            Some(Picture { kind: Kind::Drawing(d), .. }) => d.dims(),
            Some(Picture { kind: Kind::Pieces(size, _), .. }) => *size,
        }
    }

    /// Its pixels, a drawing painted to fit in a size, turned around its
    /// middle that many degrees; and if their colours are already multiplied
    /// by their alpha. One made of pieces has none.
    pub fn pixels(&self, fit: [u32; 2], turn: f32) -> Option<(Pixels, bool)> {
        self.whole(turn).or_else(|| Some((Pixels::clone(&*self.drawn(fit, turn)?), true)))
    }

    /// The same, for one that is shown as it is.
    pub(crate) fn whole(&self, turn: f32) -> Option<(Pixels, bool)> {
        match &self.0.as_deref()?.kind {
            Kind::Pixels { pixels, premultiplied } if steps_of(turn) == 0 => Some((pixels.clone(), *premultiplied)),
            _ => None,
        }
    }

    /// The same, for one that has to be painted.
    pub(crate) fn drawn(&self, fit: [u32; 2], turn: f32) -> Option<Later> {
        let p = self.0.as_deref()?;
        let steps = steps_of(turn);
        if fit.contains(&0) || self.pieces().is_some() {
            return None;
        }
        p.behind.set(None);
        let mut all = p.painted.borrow_mut();
        if let Some(i) = all.iter().position(|x| x.0 == (fit, steps)) {
            all[..=i].rotate_right(1);
            return Some(all[0].1.clone());
        }
        let out = match &p.kind {
            Kind::Drawing(d) => {
                let d = d.clone();
                Later::new(d.fitted(fit), move || paint(&d, fit, steps))
            }
            Kind::Pixels { pixels, premultiplied } => {
                let (pixels, premultiplied) = (pixels.clone(), *premultiplied);
                Later::new(fit, move || turned(&pixels, premultiplied, fit, steps as f32 / 2.0))
            }
            Kind::Pieces(..) => return None,
        };
        all.truncate(SIZES - 1);
        all.insert(0, ((fit, steps), out.clone()));
        Some(out)
    }

    /// A large drawing as it was painted for a size near this one, for while it
    /// grows or shrinks: painting it takes long, and at each frame it is another.
    /// [`Self::behind`] then has something to say.
    pub(crate) fn near(&self, fit: [u32; 2], turn: f32) -> Option<Later> {
        let p = self.0.as_deref()?;
        if !matches!(p.kind, Kind::Drawing(_)) || fit[0].max(fit[1]) < SMALL || fit.contains(&0) {
            return None;
        }
        let steps = steps_of(turn);
        let all = p.painted.borrow();
        let turned = all.iter().filter(|x| x.0.1 == steps).map(|x| (away(x.0.0, fit), x));
        let (_, (at, pixels)) = turned.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 < FAR)?;
        p.behind.set((at.0 != fit).then_some((fit, steps)));
        Some(pixels.clone())
    }

    /// While something grows or shrinks ([`crate::pieces::Group::moving`]) its
    /// large drawings are the ones there were, stretched. This is what it
    /// takes to have the one that goes there, if the one that is shown is `far`
    /// times larger or smaller, or more: it is painted on another thread and
    /// given to [`Self::arrives`].
    pub fn behind(&self, far: f32) -> Option<Behind> {
        let p = self.0.as_deref()?;
        let (Kind::Drawing(d), Some((fit, steps))) = (&p.kind, p.behind.get()) else { return None };
        let all = p.painted.borrow();
        let near = all.iter().filter(|x| x.0.1 == steps).any(|x| x.0.0 == fit || away(x.0.0, fit) < far);
        (!near).then(|| Behind(d.clone(), (fit, steps)))
    }

    /// One that was behind is there. Whoever shows it is painted again.
    pub fn arrives(&self, Ready(at, pixels): Ready) {
        let Some(p) = self.0.as_deref() else { return };
        let mut all = p.painted.borrow_mut();
        all.retain(|x| x.0 != at);
        all.truncate(SIZES - 1);
        all.insert(0, (at, Later::new(pixels.dims(), || pixels)));
    }
}

/// Pixels in another size and turned; each one is what four of them share, so
/// that a smaller one keeps its shape down to about half.
fn turned(of: &Pixels, premultiplied: bool, [w, h]: [u32; 2], turn: f32) -> Pixels {
    let mut out = Pixels::new(w, h);
    let (sin, cos) = turn.to_radians().sin_cos();
    let (by_x, by_y) = (of.width as f32 / w as f32, of.height as f32 / h as f32);
    let at = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= of.width as i32 || y >= of.height as i32 {
            return [0.0; 4];
        }
        let p = of.pixels[y as usize * of.width as usize + x as usize];
        let by = if premultiplied { 1.0 } else { p.a as f32 / 255.0 };
        [p.r as f32 * by, p.g as f32 * by, p.b as f32 * by, p.a as f32]
    };
    for (i, pixel) in out.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32 + 0.5 - w as f32 / 2.0, (i as u32 / w) as f32 + 0.5 - h as f32 / 2.0);
        // Where it comes from.
        let from_x = (x * cos + y * sin + w as f32 / 2.0) * by_x - 0.5;
        let from_y = (y * cos - x * sin + h as f32 / 2.0) * by_y - 0.5;
        let (x0, y0) = (from_x.floor(), from_y.floor());
        let (dx, dy) = (from_x - x0, from_y - y0);
        let mut sum = [0.0; 4];
        for (j, by) in [(1.0 - dx) * (1.0 - dy), dx * (1.0 - dy), (1.0 - dx) * dy, dx * dy].into_iter().enumerate() {
            let c = at(x0 as i32 + j as i32 % 2, y0 as i32 + j as i32 / 2);
            (0..4).for_each(|k| sum[k] += c[k] * by);
        }
        let [r, g, b, a] = sum.map(|v| v.round() as u8);
        *pixel = PixelRgba { r, g, b, a };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_turned() {
        // Two pixels side by side; a quarter of a turn puts the first one over
        // the second.
        let pixels = Pixels::clone_from_slice(&[255, 0, 0, 255, 0, 0, 255, 255], 2, 1);
        let image = Image::from_pixels(pixels.clone());
        assert_eq!(image.pixels([2, 1], 0.0).unwrap().0.as_slice(), pixels.as_slice());
        assert_eq!(image.pixels([2, 1], 360.0).unwrap().0.as_slice(), pixels.as_slice());
        let half = image.pixels([2, 1], 180.0).unwrap().0;
        assert_eq!([half.as_slice()[0].b, half.as_slice()[1].r], [255, 255]);

        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><path d="M0 0h2v4H0z"/></svg>"##;
        let image = Image::from_resource(svg.as_bytes(), "svg");
        let rows = |turn| {
            let p = image.pixels([4, 4], turn).unwrap().0;
            p.as_slice().chunks(4).map(|r| r.iter().map(|p| (p.a > 127) as u8).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(rows(0.0), vec![vec![1, 1, 0, 0]; 4]);
        // While it grows, the one there is; small, or far from it, none is.
        image.pixels([100, 100], 0.0);
        let near = |side| image.near([side; 2], 0.0).map(|p| p.width());
        assert_eq!([near(120), near(80), near(410), near(4)], [Some(100), Some(100), None, None]);
        // The one that goes there is painted apart.
        assert!(image.behind(1.0).is_some() && image.behind(1.5).is_none(), "80 is not that far from 100");
        assert_eq!(near(160), Some(100));
        let behind = image.behind(1.5).expect("100 is far from 160");
        assert_eq!(near(161), Some(100));
        let ready = std::thread::spawn(|| behind.paint()).join().expect("it paints");
        image.arrives(ready);
        assert_eq!((near(161), near(160)), (Some(160), Some(160)));
        assert!(image.behind(1.0).is_none(), "it is there");
        assert_eq!(image.pixels([160; 2], 0.0).unwrap().0.width(), 160);
        assert_eq!(rows(90.0), [[1; 4], [1; 4], [0; 4], [0; 4]], "the left goes up");
    }
}
