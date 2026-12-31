//! What was read of a drawing, painted.

use super::{Clip, Group, Paint, Part};
use crate::gradient::Colour;
use crate::path::Transform;
use crate::picture::Picture;
use crate::raster::{self, Rule, Style};

pub fn paint(parts: &[Part], place: &Transform, [w, h]: [u32; 2], out: &mut [Colour]) {
    for part in parts {
        match part {
            Part::Shape { steps, style, paint, place: own } => {
                let place = own.then(place);
                // Only where it is: most of the shapes of a drawing are small.
                let Some(cover) = raster::cover(steps, *style, &place, [0, 0, w as i32, h as i32]) else { continue };
                let back = place.back();
                for (y, mask) in (cover.y as u32..).zip(cover.of.chunks_exact(cover.width as usize)) {
                    let from = (y * w) as usize + cover.x as usize;
                    for (i, (p, m)) in (from..).zip(out[from..].iter_mut().zip(mask)).filter(|x| *x.1.1 > 0) {
                        let c = match paint {
                            Paint::Plain(c) => *c,
                            Paint::Gradient(g, by) => {
                                back.map_or([0.0; 4], |b| g.at(b.of(middle(i, w))).map(|v| v * by))
                            }
                        };
                        over(p, c, *m as f32 / 255.0);
                    }
                }
            }
            Part::Picture { picture, place: own, by } => pasted(picture, &own.then(place), *by, [w, h], out),
            Part::Group(g) => {
                let mask = g.shown(place, [w, h]);
                for (i, (p, c)) in out.iter_mut().zip(g.canvas(place, [w, h])).enumerate() {
                    over(p, c, mask.as_ref().map_or(1.0, |m| m[i]) * g.opacity);
                }
            }
        }
    }
}

fn middle(i: usize, w: u32) -> [f32; 2] {
    [(i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5]
}

pub fn over(under: &mut Colour, c: Colour, by: f32) {
    let rest = 1.0 - c[3] * by;
    (0..4).for_each(|i| under[i] = under[i] * rest + c[i] * by);
}

impl Group {
    /// All that is in it, on its own.
    fn canvas(&self, place: &Transform, size: [u32; 2]) -> Vec<Colour> {
        let mut own = vec![[0.0; 4]; size[0] as usize * size[1] as usize];
        paint(&self.parts, place, size, &mut own);
        match &self.filter {
            Some(f) => f.run(own, size, place),
            None => own,
        }
    }

    /// How much is seen of each pixel, from 0 to 1.
    fn shown(&self, place: &Transform, size: [u32; 2]) -> Option<Vec<f32>> {
        let mut all: Option<Vec<f32>> = self.clip.as_ref().map(|c| clipped(c, place, size));
        if let Some((of, by_alpha)) = self.mask.as_deref() {
            let own = clipped(of.clip.as_deref().unwrap_or(&[]), place, size);
            // How bright it is, as much as it is there.
            let bright = |c: Colour| if *by_alpha { c[3] } else { c[0] * 0.2125 + c[1] * 0.7154 + c[2] * 0.0721 };
            let own = of.canvas(place, size).into_iter().zip(own).map(|(c, m)| bright(c) * m * of.opacity);
            all = Some(match all {
                Some(all) => all.into_iter().zip(own).map(|(a, b)| a * b).collect(),
                None => own.collect(),
            });
        }
        all
    }
}

fn clipped(clip: &[Clip], place: &Transform, [w, h]: [u32; 2]) -> Vec<f32> {
    let mut all = vec![0u8; w as usize * h as usize];
    for c in clip {
        let m = raster::mask(&c.steps, Style::Fill(c.rule), &c.place.then(place), w, h);
        all.iter_mut().zip(m).for_each(|(a, m)| *a = (*a).max(m));
    }
    all.into_iter().map(|v| v as f32 / 255.0).collect()
}

/// A picture, from its pixels to where they go.
fn pasted(picture: &Picture, place: &Transform, by: f32, [w, h]: [u32; 2], out: &mut [Colour]) {
    // One made smaller: each pixel is what all of those it covers share.
    let scale = place.scale();
    let small = (scale < 1.0).then(|| {
        let size = [picture.width, picture.height].map(|v| (v as f32 * scale).ceil().max(1.0) as u32);
        picture.clone().fitted(size)
    });
    let of = small.as_ref().unwrap_or(picture);
    let size = [of.width as f32, of.height as f32];
    let place = Transform::sized(picture.width as f32 / size[0], picture.height as f32 / size[1]).then(place);
    let Some(back) = place.back() else { return };
    let mut b = crate::path::Builder::default();
    b.rect([0.0, 0.0, size[0], size[1]], [0.0; 2]);
    let mask = raster::mask(&b.build(), Style::Fill(Rule::NonZero), &place, w, h);
    let pixels = of.rgba.as_chunks::<4>().0;
    for (i, (p, m)) in out.iter_mut().zip(&mask).enumerate().filter(|x| *x.1.1 > 0) {
        let [x, y] = back.of(middle(i, w)).map(|v| v - 0.5);
        let (dx, dy) = (x - x.floor(), y - y.floor());
        let mut c = [0.0; 4];
        for (j, part) in [(1.0 - dx) * (1.0 - dy), dx * (1.0 - dy), (1.0 - dx) * dy, dx * dy].into_iter().enumerate() {
            let x = (x.floor() + (j % 2) as f32).clamp(0.0, size[0] - 1.0) as usize;
            let y = (y.floor() + (j / 2) as f32).clamp(0.0, size[1] - 1.0) as usize;
            let [r, g, b, a] = pixels[y * of.width as usize + x].map(|v| v as f32 / 255.0);
            [r * a, g * a, b * a, a].iter().zip(&mut c).for_each(|(v, c)| *c += v * part);
        }
        over(p, c, *m as f32 / 255.0 * by);
    }
}
