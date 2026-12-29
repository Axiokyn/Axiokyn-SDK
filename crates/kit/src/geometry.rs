// SPDX-License-Identifier: GPL-3.0-or-later
//! A window's size as it was left, and whether it was maximized: "920x640"
//! or "920x640 maximized". Not its place: Wayland tells no window where it
//! is, and the desktop puts it where it should go.

/// What a window opens with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// The size it has when it is not maximized, in logical pixels.
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// Reads what [`write`] wrote; None for what makes no sense as a window.
pub fn parse(text: &str) -> Option<Geometry> {
    let mut words = text.split_whitespace();
    let (w, h) = words.next()?.split_once('x')?;
    let (width, height) = (w.parse().ok()?, h.parse().ok()?);
    let sane = 1..=16384;
    (sane.contains(&width) && sane.contains(&height)).then_some(Geometry {
        width,
        height,
        maximized: words.next() == Some("maximized"),
    })
}

pub fn write(g: &Geometry) -> String {
    format!("{}x{}{}", g.width, g.height, if g.maximized { " maximized" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for maximized in [false, true] {
            let g = Geometry { width: 1320, height: 840, maximized };
            assert_eq!(parse(&write(&g)), Some(g));
        }
    }

    #[test]
    fn nonsense_is_no_size() {
        for text in ["", "x", "0x600", "900", "900x-1", "99999x600", "axb maximized"] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }
}
