//! Filters: what is done to the pixels of a group once it is painted. Blurs,
//! shadows and changes of colour, which are what drawings have; what is not
//! known leaves the pixels as they are.

use super::paint::over;
use super::xml::Element;
use super::{colour, length, part, said};
use crate::gradient::{Colour, full};
use crate::maths::hypot;
use crate::path::{self, Numbers, Transform};

/// Real ones have less than ten steps, and each one keeps its pixels.
const MANY: usize = 40;
/// Nothing is seen of what is shared farther than this.
const FAR: f32 = 500.0;

pub struct Filter {
    steps: Vec<Step>,
    /// Where it can paint.
    within: [f32; 4],
    place: Transform,
}

struct Step {
    what: What,
    from: [From; 2],
    /// The colours as light adds up, and not as they are written.
    linear: bool,
    within: Option<[f32; 4]>,
}

#[derive(Clone, Copy)]
enum From {
    Drawing,
    /// Its shape, in black.
    Alpha,
    Step(usize),
    Nothing,
}

enum What {
    Blur([f32; 2]),
    Move([f32; 2]),
    Fill(Colour),
    /// How much of one goes where the other is, and of the other.
    Composite(Composite),
    Colours(Box<[f32; 20]>),
    Blend(Blend),
    Merge(Vec<From>),
    Same,
}

enum Composite {
    Over,
    In,
    Out,
    Atop,
    Xor,
    Arithmetic([f32; 4]),
}

enum Blend {
    Normal,
    Multiply,
    Screen,
    Darken,
    Lighten,
}

impl Filter {
    /// Of a thing that is in `bounds`, in a drawing of `size`.
    pub fn read(e: &Element, bounds: Option<[f32; 4]>, size: [f32; 2], place: &Transform) -> Option<Self> {
        let within = area(e, "filterUnits", "objectBoundingBox", bounds, size, MORE)?;
        let own = e.get("primitiveUnits") == Some("objectBoundingBox");
        let unit = if own { bounds.map(|[x0, y0, x1, y1]| [x1 - x0, y1 - y0])? } else { [1.0; 2] };
        let mut names: Vec<Option<&str>> = Vec::new();
        let mut steps = Vec::new();
        for c in e.children.iter().filter(|c| c.name.starts_with("fe")).take(MANY) {
            let from = |c: &Element, name| match c.get(name) {
                Some("SourceGraphic") => From::Drawing,
                Some("SourceAlpha") => From::Alpha,
                Some("BackgroundImage" | "BackgroundAlpha" | "FillPaint" | "StrokePaint") => From::Nothing,
                name => match name.and_then(|n| names.iter().rposition(|x| *x == Some(n))) {
                    Some(i) => From::Step(i),
                    None if names.is_empty() => From::Drawing,
                    None => From::Step(names.len() - 1),
                },
            };
            let number = |name, or: f32| c.get(name).and_then(|t| length(t, 1.0)).unwrap_or(or);
            let what = match &c.name[2..] {
                "GaussianBlur" => {
                    let mut n = Numbers(c.get("stdDeviation").unwrap_or("0").as_bytes());
                    let x = n.next().unwrap_or(0.0);
                    What::Blur([x * unit[0], n.next().unwrap_or(x) * unit[1]])
                }
                "Offset" => What::Move([number("dx", 0.0) * unit[0], number("dy", 0.0) * unit[1]]),
                "Flood" => {
                    let mut own =
                        colour::read(said(c, "flood-color").unwrap_or("#000")).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                    own[3] *= part(said(c, "flood-opacity"), 1.0);
                    What::Fill(own)
                }
                "Composite" => What::Composite(match c.get("operator") {
                    Some("in") => Composite::In,
                    Some("out") => Composite::Out,
                    Some("atop") => Composite::Atop,
                    Some("xor") => Composite::Xor,
                    Some("arithmetic") => Composite::Arithmetic(["k1", "k2", "k3", "k4"].map(|k| number(k, 0.0))),
                    _ => Composite::Over,
                }),
                "ColorMatrix" => What::Colours(Box::new(matrix(c))),
                "Blend" => What::Blend(match c.get("mode") {
                    Some("multiply") => Blend::Multiply,
                    Some("screen") => Blend::Screen,
                    Some("darken") => Blend::Darken,
                    Some("lighten") => Blend::Lighten,
                    _ => Blend::Normal,
                }),
                "Merge" => What::Merge(c.children.iter().take(MANY).map(|c| from(c, "in")).collect()),
                _ => What::Same,
            };
            let some = ["x", "y", "width", "height"].iter().any(|n| c.get(n).is_some());
            let all = [0.0, 0.0, 1.0, 1.0];
            let small =
                some.then(|| area(c, "", if own { "objectBoundingBox" } else { "" }, bounds, size, all)).flatten();
            let linear = said(c, "color-interpolation-filters").or_else(|| said(e, "color-interpolation-filters"));
            steps.push(Step {
                what,
                from: [from(c, "in"), from(c, "in2")],
                linear: linear != Some("sRGB"),
                within: small,
            });
            names.push(c.get("result"));
        }
        Some(Self { steps, within, place: *place })
    }

    /// How many times it goes over all the pixels.
    pub fn cost(&self) -> u32 {
        self.steps.len() as u32
    }

    /// The pixels it leaves of those.
    pub fn run(&self, drawing: Vec<Colour>, size: [u32; 2], place: &Transform) -> Vec<Colour> {
        let place = self.place.then(place);
        let [a, b, c, d, ..] = place.0;
        let mut done: Vec<(Vec<Colour>, bool)> = Vec::new();
        for step in &self.steps {
            let get = |from: From| -> Vec<Colour> {
                match from {
                    From::Drawing => light(drawing.clone(), false, step.linear),
                    From::Alpha => drawing.iter().map(|c| [0.0, 0.0, 0.0, c[3]]).collect(),
                    From::Step(i) => light(done[i].0.clone(), done[i].1, step.linear),
                    From::Nothing => vec![[0.0; 4]; drawing.len()],
                }
            };
            let both = |f: &dyn Fn(Colour, Colour) -> Colour| {
                let mut out = get(step.from[0]);
                out.iter_mut().zip(get(step.from[1])).for_each(|(a, b)| *a = f(*a, b));
                out
            };
            let mut out = match &step.what {
                What::Blur([x, y]) => {
                    let mut out = get(step.from[0]);
                    blur(&mut out, size, [hypot(a * x, c * y), hypot(b * x, d * y)]);
                    out
                }
                What::Move([x, y]) => moved(&get(step.from[0]), size, [a * x + c * y, b * x + d * y]),
                What::Fill(c) => light(vec![full(*c); drawing.len()], false, step.linear),
                What::Composite(how) => both(&|a, b| {
                    let (of_a, of_b) = match *how {
                        Composite::Over => (1.0, 1.0 - a[3]),
                        Composite::In => (b[3], 0.0),
                        Composite::Out => (1.0 - b[3], 0.0),
                        Composite::Atop => (b[3], 1.0 - a[3]),
                        Composite::Xor => (1.0 - b[3], 1.0 - a[3]),
                        Composite::Arithmetic([k1, k2, k3, k4]) => {
                            let c = |i: usize| (k1 * a[i] * b[i] + k2 * a[i] + k3 * b[i] + k4).clamp(0.0, 1.0);
                            // No colour is more than how opaque it is.
                            return [c(0).min(c(3)), c(1).min(c(3)), c(2).min(c(3)), c(3)];
                        }
                    };
                    std::array::from_fn(|i| a[i] * of_a + b[i] * of_b)
                }),
                What::Colours(m) => {
                    let mut out = get(step.from[0]);
                    for p in &mut out {
                        let [r, g, b, a] = *p;
                        let c = if a > 0.0 { [r / a, g / a, b / a, a, 1.0] } else { [0.0, 0.0, 0.0, 0.0, 1.0] };
                        let row = |i: usize| (0..5).map(|j| m[i * 5 + j] * c[j]).sum::<f32>().clamp(0.0, 1.0);
                        *p = full([row(0), row(1), row(2), row(3)]);
                    }
                    out
                }
                What::Blend(how) => both(&|a, b| {
                    let c = |i: usize| {
                        let (alone, under) = (a[i] * (1.0 - b[3]), b[i] * (1.0 - a[3]));
                        match how {
                            Blend::Normal => a[i] + under,
                            Blend::Multiply => alone + under + a[i] * b[i],
                            Blend::Screen => a[i] + b[i] - a[i] * b[i],
                            Blend::Darken => (under + a[i]).min(alone + b[i]),
                            Blend::Lighten => (under + a[i]).max(alone + b[i]),
                        }
                    };
                    [c(0), c(1), c(2), a[3] + b[3] - a[3] * b[3]]
                }),
                What::Merge(all) => {
                    let mut out = vec![[0.0; 4]; drawing.len()];
                    for from in all {
                        out.iter_mut().zip(get(*from)).for_each(|(under, c)| over(under, c, 1.0));
                    }
                    out
                }
                What::Same => get(step.from[0]),
            };
            only(&mut out, size, &place, step.within.unwrap_or(self.within));
            done.push((out, step.linear));
        }
        let Some((mut out, linear)) = done.pop() else { return vec![[0.0; 4]; drawing.len()] };
        only(&mut out, size, &place, self.within);
        light(out, linear, false)
    }
}

/// The bounds of a thing and some more: how far a filter or a mask goes.
pub const MORE: [f32; 4] = [-0.1, -0.1, 1.2, 1.2];

/// Where it says it goes, of the bounds of a thing or of the drawing.
pub fn area(
    e: &Element,
    units: &str,
    or: &str,
    bounds: Option<[f32; 4]>,
    size: [f32; 2],
    all: [f32; 4],
) -> Option<[f32; 4]> {
    let get = |name, i: usize, whole: f32| e.get(name).and_then(|t| length(t, whole)).unwrap_or(all[i] * whole);
    let names = ["x", "y", "width", "height"];
    let [x, y, w, h] = if e.get(units).unwrap_or(or) == "objectBoundingBox" {
        let [x0, y0, x1, y1] = bounds?;
        let [x, y, w, h]: [f32; 4] = std::array::from_fn(|i| get(names[i], i, 1.0));
        [x0 + x * (x1 - x0), y0 + y * (y1 - y0), w * (x1 - x0), h * (y1 - y0)]
    } else {
        std::array::from_fn(|i| get(names[i], i, size[i % 2]))
    };
    Some([x, y, x + w, y + h])
}

/// Nothing out of there.
fn only(pixels: &mut [Colour], [w, _]: [u32; 2], place: &Transform, [x0, y0, x1, y1]: [f32; 4]) {
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]].map(|p| place.of(p));
    let [x0, y0, x1, y1] = path::around(corners);
    for (y, row) in pixels.chunks_exact_mut(w as usize).enumerate() {
        let in_y = (y0..y1).contains(&(y as f32 + 0.5));
        let out = row.iter_mut().enumerate().filter(|(x, _)| !in_y || !(x0..x1).contains(&(*x as f32 + 0.5)));
        out.for_each(|(_, p)| *p = [0.0; 4]);
    }
}

/// The colours as they are written, or as light adds up.
fn light(mut pixels: Vec<Colour>, is: bool, linear: bool) -> Vec<Colour> {
    if is == linear {
        return pixels;
    }
    let to = |v: f32| match linear {
        true if v <= 0.04045 => v / 12.92,
        true => ((v + 0.055) / 1.055).powf(2.4),
        false if v <= 0.0031308 => v * 12.92,
        false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
    };
    // One next to the other is often the same.
    let mut last = ([0.0; 4], [0.0; 4]);
    for p in pixels.iter_mut().filter(|p| p[3] > 0.0) {
        if last.0 != *p {
            let [r, g, b, a] = *p;
            last = (*p, full([to((r / a).min(1.0)), to((g / a).min(1.0)), to((b / a).min(1.0)), a]));
        }
        *p = last.1;
    }
    pixels
}

/// Moved by parts of a pixel too.
fn moved(pixels: &[Colour], [w, h]: [u32; 2], [x, y]: [f32; 2]) -> Vec<Colour> {
    let at = |x: i64, y: i64| {
        let there = x >= 0 && y >= 0 && x < w as i64 && y < h as i64;
        if there { pixels[y as usize * w as usize + x as usize] } else { [0.0; 4] }
    };
    let (x, y) = (x.clamp(-1e6, 1e6), y.clamp(-1e6, 1e6));
    let (dx, dy) = (x - x.floor(), y - y.floor());
    let shares = [(0, 0, (1.0 - dx) * (1.0 - dy)), (1, 0, dx * (1.0 - dy)), (0, 1, (1.0 - dx) * dy), (1, 1, dx * dy)];
    let (x, y) = (x.floor() as i64, y.floor() as i64);
    let one = |i: usize| {
        let (to_x, to_y) = (i as i64 % w as i64 - x, i as i64 / w as i64 - y);
        let mut c = [0.0; 4];
        for (left, up, by) in shares.iter().filter(|s| s.2 > 0.0) {
            at(to_x - left, to_y - up).iter().zip(&mut c).for_each(|(v, c)| *c += v * by);
        }
        c
    };
    (0..pixels.len()).map(one).collect()
}

fn blur(pixels: &mut [Colour], [w, h]: [u32; 2], [x, y]: [f32; 2]) {
    let (w, h, x, y) = (w as usize, h as usize, x.min(FAR), y.min(FAR));
    if x > 0.0 {
        pixels.chunks_exact_mut(w).for_each(|row| smooth(row, x));
    }
    if y > 0.0 {
        let mut column = vec![[0.0; 4]; h];
        for x in 0..w {
            (0..h).for_each(|y| column[y] = pixels[y * w + x]);
            smooth(&mut column, y);
            (0..h).for_each(|y| pixels[y * w + x] = column[y]);
        }
    }
}

/// Each one shares with those around it, less the farther they are.
fn smooth(line: &mut [Colour], by: f32) {
    if line.iter().all(|c| *c == [0.0; 4]) {
        return;
    }
    let n = line.len();
    if by < 2.0 {
        let far = (by * 3.0).ceil() as usize;
        let mut parts: Vec<f32> = (0..=far).map(|i| (-((i * i) as f32) / (2.0 * by * by)).exp()).collect();
        let sum = parts[0] + 2.0 * parts[1..].iter().sum::<f32>();
        parts.iter_mut().for_each(|p| *p /= sum);
        let from = line.to_vec();
        for (i, to) in line.iter_mut().enumerate() {
            *to = [0.0; 4];
            for (c, j) in from[i.saturating_sub(far)..(i + far + 1).min(n)].iter().zip(i.saturating_sub(far)..) {
                c.iter().zip(&mut *to).for_each(|(v, to)| *to += v * parts[i.abs_diff(j)]);
            }
        }
        return;
    }
    // Three times the mean of those near it is almost the same, and does not
    // take longer the farther it goes.
    let wide = (by as f64 * 3.0 * std::f64::consts::TAU.sqrt() / 4.0 + 0.5) as usize;
    let half = wide / 2;
    let boxes = if wide % 2 == 1 { [(half, half); 3] } else { [(half, half - 1), (half - 1, half), (half, half)] };
    // With room at the ends for what goes out in one and comes back in another.
    let mut own = vec![[0f64; 4]; n + 4 * half];
    own[2 * half..][..n].iter_mut().zip(&*line).for_each(|(to, c)| *to = c.map(f64::from));
    for (before, after) in boxes {
        let from = own.clone();
        let many = (before + after + 1) as f64;
        let mut sum = [0.0; 4];
        from[..after.min(from.len())].iter().for_each(|c| (0..4).for_each(|k| sum[k] += c[k]));
        for (i, to) in own.iter_mut().enumerate() {
            if let Some(c) = from.get(i + after) {
                (0..4).for_each(|k| sum[k] += c[k]);
            }
            if let Some(c) = i.checked_sub(before + 1).map(|i| from[i]) {
                (0..4).for_each(|k| sum[k] -= c[k]);
            }
            *to = sum.map(|v| (v / many).max(0.0));
        }
    }
    line.iter_mut().zip(&own[2 * half..]).for_each(|(to, c)| *to = c.map(|v| v as f32));
}

/// What each colour is made of, a row for each.
fn matrix(e: &Element) -> [f32; 20] {
    let mut n = Numbers(e.get("values").unwrap_or("").as_bytes());
    let values: Vec<f32> = std::iter::from_fn(|| n.next()).collect();
    let mut out = [0.0; 20];
    (0..4).for_each(|i| out[i * 6] = 1.0);
    // How bright each one is.
    const LIGHT: [f32; 3] = [0.213, 0.715, 0.072];
    let mut turned = |by: [f32; 3], other: [[f32; 3]; 3]| {
        for i in 0..9 {
            let (row, of) = (i / 3, i % 3);
            let own = (row == of) as u8 as f32;
            out[row * 5 + of] = LIGHT[of] * by[0] + (own - LIGHT[of]) * by[1] + other[row][of] * by[2];
        }
    };
    match (e.get("type").unwrap_or("matrix"), &values[..]) {
        ("matrix", all) if all.len() == 20 => out.copy_from_slice(all),
        ("saturate", &[by]) => turned([1.0, by, 0.0], [[0.0; 3]; 3]),
        ("hueRotate", &[by]) => {
            let (sin, cos) = by.to_radians().sin_cos();
            let other = [[-0.213, -0.715, 0.928], [0.143, 0.140, -0.283], [-0.787, 0.715, 0.072]];
            turned([1.0, cos, sin], other);
        }
        ("luminanceToAlpha", _) => {
            out = [0.0; 20];
            out[15..18].copy_from_slice(&[0.2125, 0.7154, 0.0721]);
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::svg::Drawing;

    /// A blue square of 4 in the middle of 16, with a filter; the row of its
    /// middle.
    fn row(filter: &str, says: &str) -> Vec<[u8; 4]> {
        let file = format!(
            r#"<svg viewBox="0 0 16 16"><filter id="f" color-interpolation-filters="sRGB" {says}>{filter}</filter>
            <rect x="6" y="6" width="4" height="4" fill="blue" filter="url(#f)"/></svg>"#
        );
        let out = Drawing::read(file.as_bytes()).unwrap().paint([16; 2], 0.0);
        out.as_chunks().0[7 * 16..8 * 16].to_vec()
    }
    const WIDE: &str = r#"filterUnits="userSpaceOnUse" x="0" y="0" width="16" height="16""#;
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn a_blur_shares_and_loses_nothing() {
        for by in ["1", "1.9", "2.1", "2.6"] {
            let one = |by: &str| {
                let file = format!(
                    r#"<svg viewBox="0 0 64 64"><filter id="f" x="-9" y="-9" width="19" height="19">
                    <feGaussianBlur stdDeviation="{by}"/></filter>
                    <rect x="30" y="30" width="4" height="4" filter="url(#f)"/></svg>"#
                );
                Drawing::read(file.as_bytes()).unwrap().paint([64; 2], 0.0)
            };
            let out = one(by);
            let alpha = |x: usize, y: usize| out[(y * 64 + x) * 4 + 3];
            assert!(alpha(31, 31) > alpha(29, 31) && alpha(29, 31) > alpha(27, 31), "{by}");
            // The same to all sides.
            for (x, y) in [(28, 31), (25, 30), (31, 29)] {
                assert_eq!([alpha(x, y), alpha(63 - x, y)], [alpha(y, x), alpha(y, 63 - x)], "{by}");
            }
            let sum: u32 = out.iter().skip(3).step_by(4).map(|a| *a as u32).sum();
            assert!(sum.abs_diff(16 * 255) < 250, "{by}: {sum}");
        }
        // It ends where the filter does: a tenth more on each side.
        let near = row(r#"<feGaussianBlur stdDeviation="2"/>"#, "");
        assert_eq!([near[4][3], near[11][3]], [0; 2]);
        assert!(row(r#"<feGaussianBlur stdDeviation="2 0"/>"#, WIDE)[3][3] > 0);
        assert_eq!(row(r#"<feGaussianBlur stdDeviation="0 2"/>"#, WIDE)[5], [0; 4]);
    }

    #[test]
    fn a_shadow() {
        let steps = r#"<feFlood flood-color="red" result="c"/><feComposite in="c" in2="SourceGraphic" operator="in"/>
            <feOffset dx="2" result="s"/><feComposite in="SourceGraphic" in2="s"/>"#;
        let out = row(steps, WIDE);
        assert_eq!([out[5], out[6], out[9], out[10], out[11], out[12]], [[0; 4], BLUE, BLUE, RED, RED, [0; 4]]);
        let merged = r#"<feOffset in="SourceAlpha" dx="-2"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/>
            </feMerge>"#;
        let out = row(merged, WIDE);
        assert_eq!([out[3], out[4], out[6], out[9], out[10]], [[0; 4], [0, 0, 0, 255], BLUE, BLUE, [0; 4]]);
        const RED: [u8; 4] = [255, 0, 0, 255];
    }

    #[test]
    fn colours_and_the_rest() {
        let to = |values: &str| row(&format!("<feColorMatrix {values}/>"), WIDE)[7];
        assert_eq!(to(r#"values="0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .5 0""#), [128, 0, 0, 128]);
        assert_eq!(to(r#"type="saturate" values="1""#), BLUE);
        assert_eq!(to(r#"type="saturate" values="0""#), [18, 18, 18, 255]);
        assert_eq!(to(r#"type="hueRotate" values="0""#), BLUE);
        assert_eq!(to(r#"type="luminanceToAlpha""#), [0, 0, 0, 18]);
        assert_eq!(to(r#"values="what""#), BLUE);
        assert_eq!(row(r#"<feSomethingElse/>"#, WIDE)[7], BLUE);
        assert_eq!(row("", WIDE)[7], [0; 4]);
        let red = |more: &str| row(&format!(r#"<feFlood flood-color="red" result="r"/>{more}"#), WIDE)[7];
        assert_eq!(red(r#"<feBlend in="SourceGraphic" in2="r" mode="multiply"/>"#), [0, 0, 0, 255]);
        assert_eq!(red(r#"<feBlend in="SourceGraphic" in2="r" mode="screen"/>"#), [255, 0, 255, 255]);
        let half = r#"<feComposite in="SourceGraphic" in2="r" operator="arithmetic" k2=".5" k3=".5"/>"#;
        assert_eq!(red(half), [128, 0, 128, 255]);
        // As light adds up, the same half is brighter.
        let light = half.replace("k2", r#"color-interpolation-filters="linearRGB" k2"#);
        assert_eq!(red(&light), [188, 0, 188, 255]);
    }
}
