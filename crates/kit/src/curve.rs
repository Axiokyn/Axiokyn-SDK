// SPDX-License-Identifier: GPL-3.0-or-later
//! The line of a graph through its values, as the drawing of a `Path`.

use std::fmt::Write;

/// The values from side to side of a box `width` × `height`, in pixels, the
/// scale from `from` (the bottom) to `to`. `down`: with its two ends taken
/// down to the bottom, to be filled. A value that is not a number leaves a
/// hole. With more than two for each pixel, the lowest and the highest of
/// each one: nothing that sticks out is lost.
pub fn line(values: &[f32], (from, to): (f32, f32), (width, height): (f32, f32), down: bool) -> String {
    let mut out = String::new();
    let Some(last) = values.len().checked_sub(1).filter(|l| *l > 0) else { return out };
    let span = if to > from { to - from } else { 1.0 };
    let x = |i: usize| i as f32 * width / last as f32;
    let y = |v: f32| (1.0 - ((v - from) / span).clamp(0.0, 1.0)) * height;
    let mut points: Vec<(f32, Option<f32>)> = Vec::new();
    let part = (values.len() as f32 / width.max(1.0)).floor().max(1.0) as usize;
    if part <= 2 {
        points.extend(values.iter().enumerate().map(|(i, v)| (x(i), v.is_finite().then(|| y(*v)))));
    } else {
        for (n, of) in values.chunks(part).enumerate() {
            let at = |v: f32| of.iter().position(|o| *o == v).unwrap_or(0);
            let low = of.iter().copied().fold(f32::NAN, f32::min);
            let high = of.iter().copied().fold(f32::NAN, f32::max);
            let mut two = [low, high];
            if at(high) < at(low) {
                two.reverse();
            }
            let place = |v: f32| (x((n * part + at(v)).min(last)), v.is_finite().then(|| y(v)));
            points.extend(two.map(place));
        }
    }
    let mut start = None;
    let mut before = 0.0;
    for (x, y) in points.into_iter().chain([(0.0, None)]) {
        match (y, start) {
            (Some(y), None) => {
                start = Some(x);
                _ = if down { write!(out, "M{x:.2} {height:.2}L{x:.2} {y:.2}") } else { write!(out, "M{x:.2} {y:.2}") };
            }
            (Some(y), Some(_)) => _ = write!(out, "L{x:.2} {y:.2}"),
            (None, Some(_)) => {
                if down {
                    _ = write!(out, "L{before:.2} {height:.2}Z");
                }
                start = None;
            }
            (None, None) => {}
        }
        before = x;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line() {
        let size = (100.0, 10.0);
        assert_eq!(line(&[0.0, 1.0, 0.5], (0.0, 1.0), size, false), "M0.00 10.00L50.00 0.00L100.00 5.00");
        assert_eq!(line(&[0.0, 1.0], (0.0, 2.0), size, true), "M0.00 10.00L0.00 10.00L100.00 5.00L100.00 10.00Z");
        assert_eq!(line(&[1.0], (0.0, 1.0), size, false), "");
        let hole = [0.0, 1.0, f32::NAN, 1.0, 9.0];
        assert_eq!(line(&hole, (0.0, 1.0), size, false), "M0.00 10.00L25.00 0.00M75.00 0.00L100.00 0.00");
    }

    #[test]
    fn many_values() {
        let mut all = vec![0.0; 10_000];
        all[4321] = 1.0;
        let text = line(&all, (0.0, 1.0), (100.0, 10.0), false);
        assert!(text.matches('L').count() < 220);
        assert!(text.contains(" 0.00L"), "the one that sticks out is there");
    }
}
