//! The pixels of a picture that is painted bigger, smaller, turned or as it is.

use super::PixmapRef;
use super::colour::times;
use super::paint::FilterQuality;
use crate::gradient::Spread;
use crate::path::Transform;

/// A picture in its place, that says the colour of each pixel.
pub(super) struct Stretch<'a> {
    of: PixmapRef<'a>,
    spread: Spread,
    opacity: u8,
    /// From where it is painted to it.
    back: Transform,
    /// Where what is painted starts.
    left: i32,
    way: Way,
}

/// How a line is made. If the picture is not turned, all of them take the same
/// pixels of each row: they are known from the start. And what a line has of
/// its rows is put together before going along it.
enum Way {
    Turned(FilterQuality),
    One(Vec<u32>),
    /// Two, and how much of the second one, up to 256.
    Two(Vec<([u32; 2], u16)>, Vec<[u16; 4]>),
    Four(Vec<([u32; 4], [f32; 4])>, Vec<[f32; 4]>),
}

impl<'a> Stretch<'a> {
    /// To paint so many pixels from `left` on.
    pub fn new(
        of: PixmapRef<'a>,
        spread: Spread,
        quality: FilterQuality,
        opacity: u8,
        back: Transform,
        (left, many): (i32, usize),
    ) -> Self {
        let long = of.width as usize;
        let at = |x: i32| inside(x, of.width, spread);
        let all = (0..many).map(|i| back.of([left as f32 + i as f32 + 0.5, 0.0])[0]);
        let way = match quality {
            _ if back.0[1] != 0.0 || back.0[2] != 0.0 => Way::Turned(quality),
            FilterQuality::Nearest => Way::One(all.map(|x| at(x.floor() as i32)).collect()),
            FilterQuality::Bilinear => {
                let two = all.map(split).map(|(x, d)| ([at(x), at(x.saturating_add(1))], parts(d)));
                Way::Two(two.collect(), vec![[0; 4]; long])
            }
            FilterQuality::Bicubic => {
                let four = all.map(split).map(|(x, d)| (around(x).map(at), sixteen(d)));
                Way::Four(four.collect(), vec![[0.0; 4]; long])
            }
        };
        Self { of, spread, opacity, back, left, way }
    }

    /// The colours of a line, from one of the pixels on.
    pub fn line(&mut self, from: usize, y: i32, out: &mut [[u8; 4]]) {
        let (width, height, spread) = (self.of.width as usize, self.of.height, self.spread);
        let pixels = self.of.data.as_chunks::<4>().0;
        let row = |y: i32| &pixels[inside(y, height, spread) as usize * width..][..width];
        let y = y as f32 + 0.5;
        let down = self.back.of([0.0, y])[1];
        // What is taken of the rows.
        let taken = |first: &[u32], last: &[u32]| match spread {
            Spread::Pad => {
                let ends = || first.iter().chain(last).map(|x| *x as usize);
                ends().min().unwrap_or(0)..ends().max().map_or(0, |x| x + 1)
            }
            _ => 0..width,
        };
        match &mut self.way {
            Way::One(all) => {
                let row = row(down.floor() as i32);
                out.iter_mut().zip(&all[from..]).for_each(|(out, x)| *out = row[*x as usize]);
            }
            Way::Two(all, both) => {
                let all = &all[from..from + out.len()];
                let [Some(first), Some(last)] = [all.first(), all.last()] else { return };
                let taken = taken(&first.0, &last.0);
                let (y, d) = split(down);
                let (d, up, low) = (parts(d), &row(y)[taken.clone()], &row(y.saturating_add(1))[taken.clone()]);
                let rows = up.as_flattened().iter().zip(low.as_flattened());
                for (v, (up, low)) in both[taken].as_flattened_mut().iter_mut().zip(rows) {
                    *v = u16::from(*up) * (256 - d) + u16::from(*low) * d;
                }
                for (out, ([a, b], d)) in out.iter_mut().zip(all) {
                    let (a, b, d) = (both[*a as usize], both[*b as usize], u32::from(*d));
                    let one = |i: usize| (u32::from(a[i]) * (256 - d) + u32::from(b[i]) * d + (1 << 15)) >> 16;
                    *out = std::array::from_fn(|i| one(i) as u8);
                }
            }
            Way::Four(all, made) => {
                let all = &all[from..from + out.len()];
                let [Some(first), Some(last)] = [all.first(), all.last()] else { return };
                let taken = taken(&first.0, &last.0);
                let (y, d) = split(down);
                let made_now = made[taken.clone()].as_flattened_mut();
                made_now.fill(0.0);
                for (y, much) in around(y).into_iter().zip(sixteen(d)) {
                    let row = row(y)[taken.clone()].as_flattened();
                    made_now.iter_mut().zip(row).for_each(|(v, p)| *v += f32::from(*p) * much);
                }
                for (out, (four, much)) in out.iter_mut().zip(all) {
                    let mut sum = [0.0; 4];
                    for (x, much) in four.iter().zip(much) {
                        let p = made[*x as usize];
                        (0..4).for_each(|i| sum[i] += p[i] * much);
                    }
                    *out = whole(sum);
                }
            }
            Way::Turned(quality) => {
                let get = |x: i32, y: i32| row(y)[inside(x, width as u32, spread) as usize];
                let (back, left) = (self.back, self.left as f32 + from as f32 + 0.5);
                for (i, out) in out.iter_mut().enumerate() {
                    let [x, y] = back.of([left + i as f32, y]);
                    let ((ax, dx), (ay, dy)) = (split(x), split(y));
                    *out = match quality {
                        FilterQuality::Nearest => get(x.floor() as i32, y.floor() as i32),
                        FilterQuality::Bilinear => {
                            let (dx, dy) = (u32::from(parts(dx)), u32::from(parts(dy)));
                            let (bx, by) = (ax.saturating_add(1), ay.saturating_add(1));
                            let four = [
                                (get(ax, ay), (256 - dx) * (256 - dy)),
                                (get(bx, ay), dx * (256 - dy)),
                                (get(ax, by), (256 - dx) * dy),
                                (get(bx, by), dx * dy),
                            ];
                            std::array::from_fn(|i| {
                                ((four.iter().map(|(p, by)| u32::from(p[i]) * by).sum::<u32>() + (1 << 15)) >> 16) as u8
                            })
                        }
                        FilterQuality::Bicubic => {
                            let mut sum = [0.0; 4];
                            for (y, by_y) in around(ay).into_iter().zip(sixteen(dy)) {
                                for (x, by_x) in around(ax).into_iter().zip(sixteen(dx)) {
                                    let p = get(x, y);
                                    (0..4).for_each(|i| sum[i] += f32::from(p[i]) * by_x * by_y);
                                }
                            }
                            whole(sum)
                        }
                    };
                }
            }
        }
        if self.opacity < 255 {
            out.iter_mut().for_each(|p| *p = times(*p, self.opacity));
        }
    }
}

/// The pixel whose middle is before a place, and how much of the way to the
/// next one the place is.
#[inline]
fn split(at: f32) -> (i32, f32) {
    let at = at - 0.5;
    (at.floor() as i32, at - at.floor())
}

#[inline]
fn parts(d: f32) -> u16 {
    (d * 256.0) as u16
}

fn around(at: i32) -> [i32; 4] {
    [-1, 0, 1, 2].map(|k| at.saturating_add(k))
}

/// No colour is more than how opaque it is.
fn whole(c: [f32; 4]) -> [u8; 4] {
    let a = c[3].clamp(0.0, 255.0);
    c.map(|v| (v.clamp(0.0, a) + 0.5) as u8)
}

#[inline]
fn inside(at: i32, size: u32, spread: Spread) -> u32 {
    let size = size as i32;
    if (0..size).contains(&at) {
        return at as u32;
    }
    let at = match spread {
        Spread::Pad => at.clamp(0, size - 1),
        Spread::Repeat => at.rem_euclid(size),
        Spread::Reflect => {
            let at = at.rem_euclid(size * 2);
            at.min(size * 2 - 1 - at)
        }
    };
    at as u32
}

/// How much each of the four around takes, by Mitchell and Netravali.
fn sixteen(d: f32) -> [f32; 4] {
    let near = |t: f32| 1.0 / 18.0 + t * (0.5 + t * (1.5 - t * 7.0 / 6.0));
    let far = |t: f32| t * t * (t * 7.0 / 18.0 - 1.0 / 3.0);
    [far(1.0 - d), near(1.0 - d), near(d), far(d)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known from the start or worked out at each pixel, the colours are the
    /// same ones.
    #[test]
    fn straight_as_turned() {
        let data: Vec<u8> = (0..7 * 5u32)
            .flat_map(|i| {
                let a = i * 37 % 256;
                [i * 91 % (a + 1), i * 53 % (a + 1), i * 29 % (a + 1), a].map(|v| v as u8)
            })
            .collect();
        let of = PixmapRef::from_bytes(&data, 7, 5).unwrap();
        for quality in [FilterQuality::Nearest, FilterQuality::Bilinear, FilterQuality::Bicubic] {
            for spread in [Spread::Pad, Spread::Repeat, Spread::Reflect] {
                for (by, x, y) in [(1.0, 0.0, 0.0), (0.37, -1.3, 0.6), (-2.2, 9.0, 4.1), (3.0, 1e12, -1e12)] {
                    let back = Transform([by, 0.0, 0.0, by, x, y]);
                    let mut fast = Stretch::new(of, spread, quality, 200, back, (-6, 30));
                    let mut slow = Stretch::new(of, spread, quality, 200, back, (-6, 30));
                    slow.way = Way::Turned(quality);
                    for (line, from) in [(-4, 0), (0, 3), (2, 17), (9, 29)] {
                        let mut all = [[[0; 4]; 30]; 2];
                        fast.line(from, line, &mut all[0][from..]);
                        slow.line(from, line, &mut all[1][from..]);
                        let far = all[0].as_flattened().iter().zip(all[1].as_flattened()).map(|(a, b)| a.abs_diff(*b));
                        let most = if quality == FilterQuality::Bicubic { 1 } else { 0 };
                        assert!(far.max().unwrap() <= most, "{quality:?} {spread:?} {by} {line}");
                    }
                }
            }
        }
    }
}
