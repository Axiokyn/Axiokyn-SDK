// SPDX-License-Identifier: GPL-3.0-or-later
//! Colours, and the pictures painted on the CPU: the window's decorated
//! ground.

use gui::{Color, Image, PixelBuffer, PixelRgba};

// --- Colours ------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub fn from_color(c: Color) -> Rgba {
        Rgba {
            r: c.red() as f32 / 255.0,
            g: c.green() as f32 / 255.0,
            b: c.blue() as f32 / 255.0,
            a: c.alpha() as f32 / 255.0,
        }
    }
    /// The alpha multiplied by `alpha` (alpha · the colour's own).
    pub fn with_opacity(self, alpha: f64) -> Rgba {
        Rgba { a: (alpha.clamp(0.0, 1.0) as f32) * self.a, ..self }
    }
    fn hsv(self) -> (f64, f64, f64) {
        let (r, g, b) = (self.r as f64, self.g as f64, self.b as f64);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d == 0.0 {
            -1.0
        } else if max == r {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        (h, if max > 0.0 { d / max } else { 0.0 }, max)
    }
    fn from_hsv(h: f64, s: f64, v: f64, a: f32) -> Rgba {
        if h < 0.0 || s == 0.0 {
            return Rgba { r: v as f32, g: v as f32, b: v as f32, a };
        }
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
        let m = v - c;
        let (r, g, b) = match (h / 60.0) as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        Rgba { r: (r + m) as f32, g: (g + m) as f32, b: (b + m) as f32, a }
    }
    /// Lighter by `factor` %: the HSV value times factor/100; past full
    /// value the saturation gives way instead.
    pub fn lighter(self, factor: f64) -> Rgba {
        let (h, mut s, mut v) = self.hsv();
        v = v * factor / 100.0;
        if v > 1.0 {
            s = (s - (v - 1.0)).max(0.0);
            v = 1.0;
        }
        Rgba::from_hsv(h, s, v, self.a)
    }
    /// (hue 0..1 or -1 for greys, saturation, lightness).
    pub fn hsl(self) -> (f64, f64, f64) {
        let (r, g, b) = (self.r as f64, self.g as f64, self.b as f64);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d == 0.0 {
            return (-1.0, 0.0, l);
        }
        let s = if l <= 0.5 { d / (max + min) } else { d / (2.0 - max - min) };
        let (h, _, _) = self.hsv();
        (h / 360.0, s, l)
    }
    pub fn from_hsl(h: f64, s: f64, l: f64) -> Rgba {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hh = h.rem_euclid(1.0) * 6.0;
        let x = c * (1.0 - (hh.rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match hh as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Rgba { r: (r + m) as f32, g: (g + m) as f32, b: (b + m) as f32, a: 1.0 }
    }
}

// --- The window's ground ------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct Tone {
    r: f32,
    g: f32,
    b: f32,
    w: f32,
}

fn hash(x: f32, y: f32) -> f32 {
    let (mut a, mut b, mut c) = (x * 0.1031, y * 0.1031, x * 0.1031);
    a -= a.floor();
    b -= b.floor();
    c -= c.floor();
    let d = a * (b + 33.33) + b * (c + 33.33) + c * (a + 33.33);
    a += d;
    b += d;
    c += d;
    let r = (a + b) * c;
    r - r.floor()
}

/// The accent with its hue turned (`turn` of a whole turn): the second and
/// third colours of a decorated ground.
pub fn shifted(accent: Rgba, turn: f64) -> Rgba {
    let (h, s, l) = accent.hsl();
    Rgba::from_hsl((h.max(0.0) + turn).rem_euclid(1.0), s.max(0.4), l.max(0.35))
}

/// The decorated window ground (Settings › Appearance › Background: aurora,
/// gradient, glow) for a `w` x `h` logical area at `dpr`: the style's
/// parameters and its picture (smooth field on an 8 px grid,
/// triangular dither of one 8-bit step), opaque, square corners.
pub fn backdrop(style: &str, w: f32, h: f32, dpr: f32, bg: Rgba, accent: Rgba, dark: bool) -> Option<Image> {
    let width = (w * dpr).ceil() as usize;
    let height = (h * dpr).ceil() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let (aurora, glow, gradient) = (style == "aurora", style == "glow", style == "gradient");
    let (wd, hd) = (w as f64, h as f64);
    let span = wd.max(hd);
    let k = if dark { 1.0 } else { 0.7 };
    let (a1, a2, a3) = (accent, shifted(accent, 0.11), shifted(accent, 0.86));
    let tone = |c: Rgba, strength: f64| Tone { r: c.r, g: c.g, b: c.b, w: (strength * k) as f32 };
    let tones = [
        tone(
            a1,
            if aurora {
                0.34
            } else if glow {
                0.32
            } else if gradient {
                0.3
            } else {
                0.0
            },
        ),
        if glow {
            tone(a1, 0.1)
        } else {
            tone(
                a2,
                if aurora {
                    0.28
                } else if gradient {
                    0.1
                } else {
                    0.0
                },
            )
        },
        tone(
            a3,
            if aurora {
                0.2
            } else if gradient {
                0.22
            } else {
                0.0
            },
        ),
    ];
    let blobs: [(f64, f64, f64); 3] = [
        if glow { (wd * 0.5, hd * 1.05, span * 0.6) } else { (wd * 0.12, hd * 0.2, span * 0.7) },
        if glow { (0.0, 0.0, span * 0.4) } else { (wd * 0.804, hd * 0.858, span * 0.65) },
        (wd * 0.559, hd * 0.091, span * 0.45),
    ];
    let s = dpr;
    let (area_x, area_y) = (width as f32 / s, height as f32 / s);
    let area_dot = (area_x * area_x + area_y * area_y).max(1.0);
    const STEP: usize = 8;
    let (gw, gh) = (width / STEP + 2, height / STEP + 2);
    let mut grid = vec![0f32; gw * gh * 3];
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    for gy in 0..gh {
        for gx in 0..gw {
            let px = ((gx * STEP) as f32 + 0.5) / s;
            let py = ((gy * STEP) as f32 + 0.5) / s;
            let (mut r, mut g, mut b) = (bg.r, bg.g, bg.b);
            if gradient {
                let t = ((px * area_x + py * area_y) / area_dot).clamp(0.0, 1.0);
                let lerp = |a: Tone, c: Tone, u: f32| Tone {
                    r: mix(a.r, c.r, u),
                    g: mix(a.g, c.g, u),
                    b: mix(a.b, c.b, u),
                    w: mix(a.w, c.w, u),
                };
                let st = if t < 0.55 {
                    lerp(tones[0], tones[1], t / 0.55)
                } else {
                    lerp(tones[1], tones[2], (t - 0.55) / 0.45)
                };
                r = mix(r, st.r, st.w);
                g = mix(g, st.g, st.w);
                b = mix(b, st.b, st.w);
            } else {
                for (t, blob) in tones.iter().zip(&blobs) {
                    if t.w <= 0.0 {
                        continue;
                    }
                    let (dx, dy) = (px - blob.0 as f32, py - blob.1 as f32);
                    let u = ((dx * dx + dy * dy).sqrt() / (blob.2 as f32).max(1.0)).clamp(0.0, 1.0);
                    let kk = t.w * (1.0 - u);
                    r = mix(r, t.r, kk);
                    g = mix(g, t.g, kk);
                    b = mix(b, t.b, kk);
                }
            }
            let cell = &mut grid[(gy * gw + gx) * 3..][..3];
            cell.copy_from_slice(&[r, g, b]);
        }
    }
    // Triangular dither of about one 8-bit step, from a 256 x 256 tile.
    thread_local! {
        static DITHER: Vec<i32> = (0..256 * 256)
            .map(|i| {
                let (x, y) = ((i % 256) as f32 + 0.5, (i / 256) as f32 + 0.5);
                let n = hash(x, y) + hash(x + 17.17, y + 17.17) - 1.0;
                (n * 65536.0).round() as i32
            })
            .collect();
    }
    const FIXED: f32 = 255.0 * 65536.0;
    let level = |v: i32| ((v + 32768) >> 16).clamp(0, 255) as u8;
    let mut buf = PixelBuffer::<PixelRgba>::new(width as u32, height as u32);
    let pixels = buf.pixels_mut();
    let mut row = vec![0i32; gw * 3];
    DITHER.with(|dither| {
        for y in 0..height {
            let gy = y / STEP;
            let fy = (y % STEP) as f32 / STEP as f32;
            let a = &grid[gy * gw * 3..][..gw * 3];
            let b = &grid[(gy + 1) * gw * 3..][..gw * 3];
            for i in 0..gw * 3 {
                row[i] = ((a[i] + (b[i] - a[i]) * fy) * FIXED) as i32;
            }
            let noise = &dither[(y & 255) * 256..][..256];
            let line = &mut pixels[y * width..][..width];
            let mut x0 = 0;
            while x0 < width {
                let c0 = &row[(x0 / STEP) * 3..][..6];
                let (dr, dg, db) =
                    ((c0[3] - c0[0]) / STEP as i32, (c0[4] - c0[1]) / STEP as i32, (c0[5] - c0[2]) / STEP as i32);
                let (mut r, mut g, mut bl) = (c0[0], c0[1], c0[2]);
                for x in x0..(x0 + STEP).min(width) {
                    let n = noise[x & 255];
                    line[x] = PixelRgba { r: level(r + n), g: level(g + n), b: level(bl + n), a: 255 };
                    r += dr;
                    g += dg;
                    bl += db;
                }
                x0 += STEP;
            }
        }
    });
    Some(Image::from_pixels(buf))
}
