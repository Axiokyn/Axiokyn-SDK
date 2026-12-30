//! Pictures in files, of the kinds people have: each one says which it is in
//! its first bytes.

mod bmp;
mod gif;
mod jpeg;
mod vp8;
mod vp8l;
mod webp;

use crate::png;

/// Its pixels, four bytes each: red, green, blue and how opaque.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// No picture has more pixels, and one that says it has is not read.
pub(crate) const MOST: u64 = 1 << 28;

/// PNG, JPEG, WebP, GIF or BMP; of one that moves, how it begins.
pub fn read(file: &[u8]) -> Option<Picture> {
    read_within(file, MOST)
}

/// The same, if it has at most so many pixels. For what comes from others: a
/// file of a few bytes can say that it is enormous, and each pixel takes from
/// four bytes to some fifteen while it is read.
pub fn read_within(file: &[u8], most: u64) -> Option<Picture> {
    let most = most.min(MOST);
    match file {
        [0x89, b'P', b'N', b'G', ..] => png::read_within(file, most),
        [0xff, 0xd8, 0xff, ..] => jpeg::read(file, most),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', rest @ ..] => webp::read(rest, most),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', rest @ ..] => gif::read(rest, most),
        [b'B', b'M', ..] => bmp::read(file, most),
        _ => None,
    }
}

impl Picture {
    /// One of a size that can be, with nothing in it.
    fn new(width: usize, height: usize, most: u64) -> Option<Self> {
        let n = width as u64 * height as u64;
        (n > 0 && n <= most).then(|| Self { width: width as u32, height: height as u32, rgba: vec![0; n as usize * 4] })
    }

    /// Made smaller to fit, with its shape: each pixel is what all of those
    /// it covers share. One that fits is as it was.
    pub fn fitted(self, [w, h]: [u32; 2]) -> Self {
        let by = (w as f64 / self.width as f64).min(h as f64 / self.height as f64);
        if by >= 1.0 {
            return self;
        }
        let size = |v: u32| ((v as f64 * by).round() as usize).max(1);
        let (w, h) = (size(self.width), size(self.height));
        let (across, down) = (shares(self.width as usize, w), shares(self.height as usize, h));
        let mut out = vec![0; w * h * 4];
        let mut row = vec![[0f32; 4]; w];
        for (line, (from, by)) in out.chunks_exact_mut(w * 4).zip(&down) {
            row.fill([0.0; 4]);
            for (y, by_y) in by.iter().enumerate() {
                let pixels = self.rgba[(from + y) * self.width as usize * 4..].as_chunks::<4>().0;
                for (sum, (from, by)) in row.iter_mut().zip(&across) {
                    for (&[r, g, b, a], by_x) in pixels[*from..].iter().zip(by) {
                        // What nobody sees has no colour to give.
                        let a = a as f32 * by_x * by_y;
                        *sum = [sum[0] + r as f32 * a, sum[1] + g as f32 * a, sum[2] + b as f32 * a, sum[3] + a];
                    }
                }
            }
            for (to, &[r, g, b, a]) in line.as_chunks_mut::<4>().0.iter_mut().zip(&row) {
                let c = |v: f32| if a > 0.0 { (v / a).round() as u8 } else { 0 };
                *to = [c(r), c(g), c(b), a.round() as u8];
            }
        }
        Self { width: w as u32, height: h as u32, rgba: out }
    }

    /// As the camera was held, from what Exif says (1 to 8).
    fn upright(self, held: u8) -> Self {
        if !(2..=8).contains(&held) {
            return self;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        let (to_w, to_h) = if held > 4 { (h, w) } else { (w, h) };
        let from = self.rgba.as_chunks::<4>().0;
        let mut rgba = Vec::with_capacity(self.rgba.len());
        for y in 0..to_h {
            for x in 0..to_w {
                let (x, y) = match held {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                rgba.extend(from[y * w + x]);
            }
        }
        Self { width: to_w as u32, height: to_h as u32, rgba }
    }
}

/// For each of `to`, the first of `from` it covers and how much of each.
fn shares(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f64 / to as f64;
    let one = |i: usize| {
        let (a, b) = (i as f64 * step, ((i + 1) as f64 * step).min(from as f64));
        let (first, last) = (a as usize, (b.ceil() as usize).min(from));
        let share = |k: usize| ((b.min(k as f64 + 1.0) - a.max(k as f64)).max(0.0) / (b - a)) as f32;
        (first, (first..last).map(share).collect())
    };
    (0..to).map(one).collect()
}

/// A line of the colours, that are half as many as the pixels, at their size:
/// each pixel takes three parts of its own and one of the next one. `near`
/// and `far` are the two lines it is between, or twice the same.
fn doubled(near: &[u8], far: &[u8], round: [u16; 2], out: &mut [u8]) {
    let sum = |i: usize| near[i] as u16 * 3 + far[i] as u16;
    let last = near.len() - 1;
    for (i, two) in out.chunks_mut(2).enumerate() {
        let own = sum(i) * 3;
        two[0] = ((own + sum(i.saturating_sub(1)) + round[0]) >> 4) as u8;
        if let Some(second) = two.get_mut(1) {
            *second = ((own + sum((i + 1).min(last)) + round[1]) >> 4) as u8;
        }
    }
}

/// The two lines of half the height that a line is between, the nearest first.
fn between(y: usize, lines: usize) -> [usize; 2] {
    let near = y / 2;
    [near, if y.is_multiple_of(2) { near.saturating_sub(1) } else { (near + 1).min(lines - 1) }]
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &[u8]); 7] = [
        ("clear.webp", include_bytes!("../testdata/pictures/clear.webp")),
        ("held.jpg", include_bytes!("../testdata/pictures/held.jpg")),
        ("lines.gif", include_bytes!("../testdata/pictures/lines.gif")),
        ("list.bmp", include_bytes!("../testdata/pictures/list.bmp")),
        ("passes.jpg", include_bytes!("../testdata/pictures/passes.jpg")),
        ("same.webp", include_bytes!("../testdata/pictures/same.webp")),
        ("soft.webp", include_bytes!("../testdata/pictures/soft.webp")),
    ];

    /// To the last bit what everybody else's libraries read in them.
    #[test]
    fn the_same_pixels() {
        let as_others = [0x651e_5a9a, 0xb092_ccbc, 0x0a06_4dfc, 0x489c_3de3, 0xc944_38df, 0x7137_1759, 0xcb3b_7ced];
        for ((name, file), sum) in FILES.iter().zip(as_others) {
            let p = read(file).unwrap_or_else(|| panic!("{name}"));
            assert_eq!([p.width, p.height], if *name == "held.jpg" { [30, 43] } else { [43, 30] }, "{name}");
            assert_eq!(png::crc(&p.rgba), sum, "{name}");
        }
    }

    /// Cut anywhere, or with any byte wrong: no panic, whatever comes out.
    #[test]
    fn damaged() {
        for (_, file) in FILES {
            (0..file.len()).for_each(|n| _ = read(&file[..n]));
            for i in 0..file.len() {
                for by in [1, 0x80, 0xff] {
                    let mut wrong = file.to_vec();
                    wrong[i] ^= by;
                    read(&wrong);
                }
            }
        }
    }

    #[test]
    fn no_larger_than_asked() {
        for (name, file) in FILES {
            assert!(read_within(file, 43 * 30).is_some(), "{name}");
            assert!(read_within(file, 43 * 30 - 1).is_none(), "{name}");
        }
        let small = Picture { width: 2, height: 2, rgba: vec![9; 16] };
        let png = png::write(2, 2, &small.rgba);
        assert_eq!((read_within(&png, 4), read_within(&png, 3)), (Some(small), None));
        // A GIF of a pixel whose picture says that it is larger than any.
        let mut gif = b"GIF89a\x01\0\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;".to_vec();
        assert!(read(&gif).is_some());
        gif[18..22].fill(0xff);
        assert!(read(&gif).is_none());
    }

    #[test]
    fn smaller() {
        let of = |w, h, rgba: &[u8]| Picture { width: w, height: h, rgba: rgba.to_vec() };
        let p = of(4, 1, &[0, 0, 0, 255, 100, 0, 0, 255, 9, 9, 9, 0, 0, 200, 0, 255]);
        // What is not there does not darken what is.
        assert_eq!(p.clone().fitted([2, 2]), of(2, 1, &[50, 0, 0, 255, 0, 200, 0, 128]));
        assert_eq!(p.clone().fitted([4, 1]), p);
        assert_eq!(of(3, 300, &[7; 3600]).fitted([10, 10]), of(1, 10, &[7; 40]));
    }

    #[test]
    fn as_it_was_held() {
        // 1 2 3 / 4 5 6
        let p = Picture { width: 3, height: 2, rgba: (1..7).flat_map(|v| [v; 4]).collect() };
        let up = |held| {
            let p = p.clone().upright(held);
            (p.width, p.rgba.iter().step_by(4).copied().collect::<Vec<_>>())
        };
        assert_eq!(up(1), (3, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(up(2), (3, vec![3, 2, 1, 6, 5, 4]));
        assert_eq!(up(3), (3, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(up(4), (3, vec![4, 5, 6, 1, 2, 3]));
        assert_eq!(up(5), (2, vec![1, 4, 2, 5, 3, 6]));
        assert_eq!(up(6), (2, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(up(7), (2, vec![6, 3, 5, 2, 4, 1]));
        assert_eq!(up(8), (2, vec![3, 6, 2, 5, 1, 4]));
    }
}
