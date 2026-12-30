//! Two functions of the system's library, without it. Each new glibc brings
//! another version of them, and a program built with it then asks for that
//! one: it would not start on a system of some years before.

/// How long the line from the origin to a point is.
#[inline]
pub fn hypot(x: f32, y: f32) -> f32 {
    let [x, y] = [x, y].map(f64::from);
    (x * x + y * y).sqrt() as f32
}

/// The angle of the line from the origin to a point, from -π to π.
#[inline]
pub fn angle(x: f32, y: f32) -> f32 {
    f64::from(y).atan2(f64::from(x)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_the_ones_of_the_library() {
        let some: [f32; 12] = [-1e20, -640.5, -3.0, -1e-9, -0.0, 0.0, 1e-9, 0.1, 1.0, 4.0, 333.25, 1e20];
        for x in some {
            for y in some {
                let (h, a) = (x.hypot(y), y.atan2(x));
                assert!((hypot(x, y) - h).abs() <= h * f32::EPSILON, "{x} {y}");
                assert!((angle(x, y) - a).abs() <= a.abs() * f32::EPSILON, "{x} {y}");
            }
        }
        assert_eq!(hypot(3.0, -4.0), 5.0);
    }
}
