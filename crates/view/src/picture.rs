//! The pictures of an app: its own files, and the ones it gets as bytes.

use crate::SharedString;
use crate::element::ImageSource;
use gui::image::Pixels;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Where the app has its files: icons, its logo.
pub trait AssetSource: 'static {
    fn load(&self, path: &str) -> Option<Cow<'static, [u8]>>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
    Svg,
}

/// A picture that is not one of the app's files, as it came.
#[derive(Debug)]
pub struct Image {
    id: u64,
    format: ImageFormat,
    bytes: Vec<u8>,
}

impl Image {
    pub fn from_bytes(format: ImageFormat, bytes: Vec<u8>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self { id: NEXT.fetch_add(1, Ordering::Relaxed), format, bytes }
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    File(SharedString),
    Image(u64),
    /// With round corners: whose, its size, and the radius of each one.
    Round(Box<Key>, [u32; 2], [u32; 4]),
    Shadow([u32; 2], [u32; 4], u32),
}

struct Entry {
    image: gui::Image,
    used: u32,
}

#[derive(Default)]
struct Shelf {
    files: Option<Rc<dyn AssetSource>>,
    all: HashMap<Key, Entry>,
    frame: u32,
}

thread_local!(static SHELF: RefCell<Shelf> = RefCell::default());

pub(crate) fn set_files(files: Rc<dyn AssetSource>) {
    SHELF.with(|s| s.borrow_mut().files = Some(files));
}

/// The pictures that are not seen for a while go; the ones in files are few.
pub(crate) fn begin_frame() {
    SHELF.with(|s| {
        let mut s = s.borrow_mut();
        s.frame = s.frame.wrapping_add(1);
        let now = s.frame;
        s.all.retain(|k, e| {
            let most = match k {
                Key::File(_) => return true,
                Key::Image(_) => 600,
                Key::Round(..) | Key::Shadow(..) => 3,
            };
            now.wrapping_sub(e.used) <= most
        });
    });
}

fn kept(key: Key, make: impl FnOnce() -> gui::Image) -> gui::Image {
    let found = SHELF.with(|s| {
        let mut s = s.borrow_mut();
        let now = s.frame;
        s.all.get_mut(&key).map(|e| {
            e.used = now;
            e.image.clone()
        })
    });
    found.unwrap_or_else(|| {
        let image = make();
        SHELF.with(|s| {
            let mut s = s.borrow_mut();
            let used = s.frame;
            s.all.insert(key, Entry { image: image.clone(), used });
        });
        image
    })
}

fn read(bytes: &[u8], drawing: bool) -> gui::Image {
    match drawing {
        true => gui::Image::from_resource(bytes, "svg"),
        false => Pixels::read(bytes, None).map(gui::Image::from_pixels).unwrap_or_default(),
    }
}

/// What empties a field.
const CLEAN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000"
stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="m15 9-6 6M9 9l6 6"/></svg>"##;

/// The ones of the pieces that come made (`component`).
fn ours(path: &str, name: &str) -> gui::Image {
    macro_rules! kits { ($($f:literal),*) => { match name {
        "clean" => Some(CLEAN),
        $($f => Some(&include_bytes!(concat!("../../kit/icons/", $f))[..]),)*
        _ => None,
    } } }
    let kept = kits!(
        "check.svg",
        "minus.svg",
        "breeze-min.svg",
        "breeze-max.svg",
        "breeze-restore.svg",
        "breeze-close.svg",
        "win-min.svg",
        "win-max.svg",
        "win-restore.svg"
    );
    let kept = if name == "win-close.svg" { Some(&include_bytes!("../../kit/icons/close.svg")[..]) } else { kept };
    match (kept, crate::component::controls::sign(path)) {
        (Some(bytes), _) => read(bytes, true),
        (_, Some(drawn)) => read(drawn.as_bytes(), true),
        _ => gui::Image::default(),
    }
}

/// One of the app's files. Empty if there is none.
pub(crate) fn file(path: &SharedString) -> gui::Image {
    kept(Key::File(path.clone()), || {
        if let Some(own) = path.strip_prefix("view:") {
            return ours(path, own);
        }
        let files = SHELF.with(|s| s.borrow().files.clone());
        let bytes = files.and_then(|f| f.load(path));
        bytes.map(|b| read(&b, path.ends_with(".svg"))).unwrap_or_default()
    })
}

pub(crate) fn find(source: &ImageSource) -> gui::Image {
    match source {
        ImageSource::File(f) => file(f),
        ImageSource::Image(i) => kept(Key::Image(i.id), || read(&i.bytes, i.format == ImageFormat::Svg)),
    }
}

/// In its own pixels.
pub(crate) fn natural_size(source: &ImageSource) -> [f32; 2] {
    find(source).dims().map(|v| v as f32)
}

/// The corner of a box where a pixel is, seen from its centre.
fn radius_at(x: f32, y: f32, [tl, tr, br, bl]: [f32; 4]) -> f32 {
    match (x < 0.0, y < 0.0) {
        (true, true) => tl,
        (false, true) => tr,
        (false, false) => br,
        (true, false) => bl,
    }
}

/// The picture in this many pixels, with round corners.
pub(crate) fn round(source: &ImageSource, [w, h]: [u32; 2], radii: [f32; 4]) -> gui::Image {
    let image = find(source);
    if w == 0 || h == 0 || image.dims().contains(&0) || radii.iter().all(|r| *r < 0.5) {
        return image;
    }
    let of = match source {
        ImageSource::File(f) => Key::File(f.clone()),
        ImageSource::Image(i) => Key::Image(i.id),
    };
    kept(Key::Round(Box::new(of), [w, h], radii.map(f32::to_bits)), || {
        let Some((pixels, premultiplied)) = image.pixels([w, h], 0.0) else { return gui::Image::default() };
        let [from_w, from_h] = [pixels.width() as usize, pixels.height() as usize];
        let old = pixels.as_slice();
        let mut new = Pixels::new(w, h);
        let half = [w as f32 / 2.0, h as f32 / 2.0];
        // All of it is seen, in the middle.
        let by = (from_w as f32 / w as f32).max(from_h as f32 / h as f32);
        let at = |v: u32, half: f32, from: usize| {
            let v = (v as f32 + 0.5 - half) * by + from as f32 / 2.0;
            (v - by / 2.0, v + by / 2.0)
        };
        for (i, p) in new.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let (x0, x1) = at(x, half[0], from_w);
            let (y0, y1) = at(y, half[1], from_h);
            // The mean of the pixels this one takes.
            let mut sum = [0.0f32; 5];
            let cover = |k: usize, a: f32, b: f32| (b.min(k as f32 + 1.0) - a.max(k as f32)).max(0.0);
            for yy in (y0.max(0.0) as usize)..(y1.ceil().max(0.0) as usize).min(from_h) {
                for xx in (x0.max(0.0) as usize)..(x1.ceil().max(0.0) as usize).min(from_w) {
                    let o = old[yy * from_w + xx];
                    let part = cover(xx, x0, x1) * cover(yy, y0, y1);
                    let alpha = o.a as f32 / 255.0;
                    let by = if premultiplied { part } else { part * alpha };
                    for (s, v) in sum.iter_mut().zip([o.r as f32 * by, o.g as f32 * by, o.b as f32 * by]) {
                        *s += v;
                    }
                    sum[3] += o.a as f32 * part;
                    sum[4] += part;
                }
            }
            let (cx, cy) = (x as f32 + 0.5 - half[0], y as f32 + 0.5 - half[1]);
            let r = radius_at(cx, cy, radii);
            let (dx, dy) = (cx.abs() - half[0] + r, cy.abs() - half[1] + r);
            let far = axiokyn_base::maths::hypot(dx.max(0.0), dy.max(0.0)) - r;
            let seen = (0.5 - far).clamp(0.0, 1.0);
            let all = (by * by).max(1e-6);
            let to = |v: f32| (v / all * seen).round().clamp(0.0, 255.0) as u8;
            (p.r, p.g, p.b, p.a) = (to(sum[0]), to(sum[1]), to(sum[2]), to(sum[3]));
        }
        gui::Image::from_premultiplied(new)
    })
}

/// How far a shadow goes, in parts of how much it is blurred.
const REACH: f32 = 3.0;

/// The integral of a bell from the start to `x`.
fn bell_until(x: f32) -> f32 {
    let (s, a) = (x.signum(), x.abs());
    let r = 1.0 + (0.278_393 + (0.230_389 + 0.078_108 * (a * a)) * a) * a;
    let r = r * r;
    0.5 + 0.5 * (s - s / (r * r))
}

/// How much of a pixel at (`x`, `y`) from the centre of a box the blur of that
/// box covers.
fn blurred(x: f32, y: f32, half: [f32; 2], radii: [f32; 4], blur: f32) -> f32 {
    let row = |x: f32, y: f32, r: f32| {
        let d = (half[1] - r - y.abs()).min(0.0);
        let edge = half[0] - r + (r * r - d * d).max(0.0).sqrt();
        let at = |x: f32| bell_until(x * std::f32::consts::FRAC_1_SQRT_2 / blur);
        at(x + edge) - at(x - edge)
    };
    let r = radius_at(x, y, radii);
    let (low, high) = (y - half[1], y + half[1]);
    let (from, to) = ((-REACH * blur).clamp(low, high), (REACH * blur).clamp(low, high));
    let step = (to - from) / 4.0;
    let part = |k: i32| {
        let at = from + step * (k as f32 + 0.5);
        let bell = (-(at * at) / (2.0 * blur * blur)).exp() / ((2.0 * std::f32::consts::PI).sqrt() * blur);
        row(x, y - at, r) * bell * step
    };
    (0..4).map(part).sum()
}

/// Past this from an edge, in parts of the blur, nothing is seen to change.
const STILL: f32 = 4.0;

/// Where the blur of a box doesn't change from one column to the next, and from
/// one row to the next: far enough from its sides and its corners.
fn still(half: [f32; 2], radii: [f32; 4], blur: f32) -> [f32; 2] {
    let corner = radii.into_iter().fold(0.0, f32::max);
    half.map(|v| v - corner - STILL * blur)
}

/// A white picture of `whole` pixels, as opaque as `f` says of each place from
/// its centre. It is so soft that fewer pixels are enough; and it is asked only
/// once for the columns, and for the rows, nearer than `still` to `middle`: a
/// large shadow has the same all along its sides.
fn soft(whole: [f32; 2], blur: f32, middle: [f32; 2], still: [f32; 2], f: impl Fn(f32, f32) -> f32) -> gui::Image {
    let by = (blur / 3.0).floor().clamp(1.0, 16.0);
    let size = whole.map(|v| (v / by).ceil().max(1.0) as u32);
    // Each place, and the first one that has the same.
    let [xs, ys] = [0, 1].map(|k| {
        let at = |i: u32| (i as f32 + 0.5) * whole[k] / size[k] as f32 - whole[k] / 2.0;
        let mut first = None;
        let each = (0..size[k]).map(|i| {
            let same = (at(i) - middle[k]).abs() < still[k];
            (at(i), if same { *first.get_or_insert(i as usize) } else { i as usize })
        });
        each.collect::<Vec<_>>()
    });
    let mut out = Pixels::new(size[0], size[1]);
    let (w, all) = (xs.len(), out.pixels_mut());
    for (j, &(y, row)) in ys.iter().enumerate() {
        if row != j {
            all.copy_within(row * w..(row + 1) * w, j * w);
            continue;
        }
        for (i, &(x, column)) in xs.iter().enumerate() {
            all[j * w + i] = match column == i {
                true => gui::PixelRgba::new(255, 255, 255, (f(x, y) * 255.0).round().clamp(0.0, 255.0) as u8),
                false => all[j * w + column],
            };
        }
    }
    gui::Image::from_pixels(out)
}

/// The shadow of a box of `size`, blurred by `blur`, all in pixels: a picture
/// that has to be painted `reach` further on every side, in any colour.
pub fn shadow(size: [f32; 2], radii: [f32; 4], blur: f32) -> (gui::Image, f32) {
    let reach = (blur * REACH).ceil();
    let whole = size.map(|v| (v + 2.0 * reach).round().max(1.0));
    let key = Key::Shadow(whole.map(|v| v as u32), radii.map(f32::to_bits), blur.to_bits());
    let half = size.map(|v| v / 2.0);
    let make = || soft(whole, blur, [0.0; 2], still(half, radii, blur), |x, y| blurred(x, y, half, radii, blur));
    (kept(key, make), reach)
}

/// The shadow that falls inside a box of `size` from its border: all but a hole
/// in it, `[x, y, w, h]` from its corner. A picture as big as the box.
pub fn inner_shadow(size: [f32; 2], [x, y, w, h]: [f32; 4], radii: [f32; 4], blur: f32) -> gui::Image {
    let (away, half) = ([x + (w - size[0]) / 2.0, y + (h - size[1]) / 2.0], [w / 2.0, h / 2.0]);
    let (whole, some) = (size.map(|v| v.max(1.0)), w > 0.0 && h > 0.0);
    soft(whole, blur, away, still(half, radii, blur), |x, y| match some {
        true => 1.0 - blurred(x - away[0], y - away[1], half, radii, blur),
        false => 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_fades_away() {
        let (image, reach) = shadow([100.0, 60.0], [8.0; 4], 10.0);
        assert_eq!(reach, 30.0);
        let (p, _) = image.pixels([1, 1], 0.0).unwrap();
        let (w, h) = (p.width() as usize, p.height() as usize);
        let at = |x: usize, y: usize| p.as_slice()[y * w + x].a;
        assert!(at(w / 2, h / 2) > 245, "{}", at(w / 2, h / 2));
        assert!(at(0, 0) == 0 && at(w - 1, h - 1) == 0);
        // Half of it at the border.
        let border = at((reach / (100.0 + 2.0 * reach) * w as f32) as usize, h / 2);
        assert!((90..165).contains(&border), "{border}");
    }

    /// What is not asked for is as if it had been.
    #[test]
    fn a_large_shadow_is_the_same_all_along() {
        for (size, radii, blur) in [
            ([400.0, 300.0], [12.0; 4], 6.0),
            ([401.0, 90.0], [0.0, 30.0, 8.0, 44.0], 9.9),
            ([64.0, 500.0], [6.0; 4], 3.0),
        ] {
            let half = size.map(|v: f32| v / 2.0);
            let f = |x: f32, y: f32| blurred(x - 3.0, y + 2.0, half, radii, blur);
            let make = |still| soft([size[0] + 60.0, size[1] + 60.0], blur, [3.0, -2.0], still, f);
            let [quick, all] =
                [make(still(half, radii, blur)), make([0.0; 2])].map(|i| i.pixels([1, 1], 0.0).unwrap().0);
            let far = quick.as_slice().iter().zip(all.as_slice()).map(|(a, b)| a.a.abs_diff(b.a)).max();
            assert_eq!(far, Some(0), "{size:?} {blur}");
        }
    }

    #[test]
    fn a_shadow_inside_is_at_the_border() {
        let image = inner_shadow([60.0, 40.0], [0.0, 4.0, 60.0, 40.0], [6.0; 4], 3.0);
        let (p, _) = image.pixels([60, 40], 0.0).unwrap();
        let at = |x: usize, y: usize| p.as_slice()[y * p.width() as usize + x].a;
        assert!(at(30, 0) > 220 && at(30, 20) < 3 && at(30, 39) < 40, "{} {} {}", at(30, 0), at(30, 20), at(30, 39));
    }

    #[test]
    fn the_corners_of_a_picture_are_cut() {
        let mut p = Pixels::new(8, 8);
        p.pixels_mut().fill(gui::PixelRgba::new(200, 100, 50, 255));
        let file = axiokyn_base::png::write(8, 8, p.as_bytes());
        let source = ImageSource::Image(std::sync::Arc::new(Image::from_bytes(ImageFormat::Png, file)));
        assert_eq!(natural_size(&source), [8.0, 8.0]);
        let (p, _) = round(&source, [16, 16], [8.0; 4]).pixels([16, 16], 0.0).unwrap();
        assert_eq!(p.as_slice()[0].a, 0);
        let middle = p.as_slice()[8 * 16 + 8];
        assert_eq!((middle.r, middle.g, middle.b, middle.a), (200, 100, 50, 255));
    }
}
