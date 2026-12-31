//! Strips that nobody sees around a window.
//!
//! One that the desktop puts no frame around ends where it is painted: the
//! mouse, a pixel further, is on what is behind, and its size changes only from
//! the few units inside. The strips are the edge outside, which the frames of
//! the desktop, and the shadows of others, have too.
//!
//! They also are what KWin (6.8.4) needs to leave nothing of a window behind
//! when it is moved. It works out what has to be painted again with 64 bits,
//! and where the window goes with 32. When it is at half a pixel (a third of a
//! unit, with a scale of 1.5) one of them may go down and the other one up: the
//! window is a pixel further than what is painted again, and its last row, or
//! column, stays on the screen until something else is painted there.

use super::Wayland;
use crate::native::sys::Shared;
use crate::native::{Edge, cursor};
use axiokyn_base::wayland::protocol::*;
use std::cell::Cell;
use std::os::fd::AsFd;

/// How far out of the window it is still its edge, in units.
const GRIP: i32 = 10;
/// And how far from a corner it is still the corner.
const CORNER: f64 = 22.0;
/// Where nothing can be taken: more than what KWin misses.
const DEEP: i32 = 2;

struct Strip {
    surface: WlSurface,
    part: WlSubsurface,
    viewport: WpViewport,
    /// Where it is in the window, and its size.
    at: Cell<[i32; 4]>,
}

pub struct Edges {
    /// Under it, at its right, over it, at its left.
    all: Vec<Strip>,
    /// The mouse can take them, and they are on the screen.
    taken: Cell<Option<bool>>,
    /// A pixel with nothing in it.
    pixel: WlBuffer,
    pool: WlShmPool,
    _memory: Shared,
}

impl Edges {
    /// None if the desktop cannot put them.
    pub fn new(d: &Wayland, window: WlSurface) -> Option<Self> {
        let (parts, viewporter) = d.parts.zip(d.viewporter)?;
        let memory = Shared::new(c"an edge", 4).ok()?;
        let pool = d.shm.create_pool(memory.file().as_fd(), 4);
        const ARGB: u32 = 0;
        let pixel = pool.create_buffer(0, 1, 1, 4, ARGB);
        let strip = || {
            let surface = d.compositor.create_surface();
            let part = parts.get_subsurface(surface, window);
            Strip { surface, part, viewport: viewporter.get_viewport(surface), at: Cell::default() }
        };
        let all = std::iter::repeat_with(strip).take(4).collect();
        Some(Self { all, taken: Cell::default(), pixel, pool, _memory: memory })
    }

    /// With the next frame of the window, which has this size: whether its
    /// edges can be `taken`, and whether it needs the ones that cannot
    /// (`clean`).
    pub fn fit(&self, d: &Wayland, [w, h]: [i32; 2], taken: bool, clean: bool) {
        let g = if taken { GRIP } else { DEEP };
        let places = [[-g, h, w + 2 * g, g], [w, 0, g, h], [-g, -g, w + 2 * g, g], [-g, 0, g, h]];
        let other = self.taken.replace(Some(taken)) != Some(taken);
        for (i, (s, at)) in self.all.iter().zip(places).enumerate() {
            if other {
                // The mouse goes through, where they are not to be taken.
                let nothing = (!taken).then(|| d.compositor.create_region());
                s.surface.set_input_region(nothing);
                nothing.iter().for_each(|n| n.destroy());
                let shown = taken || clean && i < 2;
                s.surface.attach(shown.then_some(self.pixel), 0, 0);
            }
            s.at.set(at);
            s.part.set_position(at[0], at[1]);
            s.viewport.set_destination(at[2], at[3]);
            s.surface.commit();
        }
    }

    /// Where the one that is on this surface is in the window.
    pub fn place(&self, on: WlSurface) -> Option<[f64; 2]> {
        let [left, top, ..] = self.all.iter().find(|s| s.surface == on)?.at.get();
        Some([left, top].map(f64::from))
    }

    /// The edge of a window of this size that is at a place of it, or None if
    /// that is inside, or its edges are not to be taken.
    pub fn edge(&self, at: [f64; 2], size: [i32; 2]) -> Option<Edge> {
        let size = size.map(f64::from);
        let out = [0, 1].iter().any(|i| at[*i] < 0.0 || at[*i] >= size[*i]);
        (out && self.taken.get() == Some(true)).then(|| edge(at, size))
    }
}

/// The one that is nearest to a place out of the window.
fn edge([x, y]: [f64; 2], [w, h]: [f64; 2]) -> Edge {
    // A small one keeps something between its corners.
    let near = |v: f64, long: f64| {
        let c = CORNER.min(long / 3.0);
        (v < c, v >= long - c)
    };
    match (near(x, w), near(y, h)) {
        ((true, _), (true, _)) => Edge::TopLeft,
        ((_, true), (true, _)) => Edge::TopRight,
        ((true, _), (_, true)) => Edge::BottomLeft,
        ((_, true), (_, true)) => Edge::BottomRight,
        _ if y < 0.0 => Edge::Top,
        _ if y >= h => Edge::Bottom,
        _ if x < 0.0 => Edge::Left,
        _ => Edge::Right,
    }
}

/// What the mouse looks like there.
pub fn shape(e: Edge) -> usize {
    let name = match e {
        Edge::Left | Edge::Right => "ew-resize",
        Edge::Top | Edge::Bottom => "ns-resize",
        Edge::TopRight | Edge::BottomLeft => "nesw-resize",
        Edge::TopLeft | Edge::BottomRight => "nwse-resize",
    };
    cursor::NAMES.iter().position(|(_, names)| names[0] == name).unwrap_or(0)
}

impl Drop for Edges {
    fn drop(&mut self) {
        for s in &self.all {
            s.viewport.destroy();
            s.part.destroy();
            s.surface.destroy();
        }
        self.pixel.destroy();
        self.pool.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_of_a_window() {
        let at = |x: f64, y: f64| edge([x, y], [400.0, 300.0]);
        assert_eq!([at(200.0, -1.0), at(200.0, 300.0)], [Edge::Top, Edge::Bottom]);
        assert_eq!([at(-1.0, 150.0), at(400.0, 150.0)], [Edge::Left, Edge::Right]);
        assert_eq!([at(-1.0, -1.0), at(400.0, 300.0)], [Edge::TopLeft, Edge::BottomRight]);
        // Near one it is the corner too, from both of its sides.
        assert_eq!([at(385.0, 304.0), at(404.0, 285.0)], [Edge::BottomRight; 2]);
        assert_eq!([at(15.0, 304.0), at(-4.0, 285.0)], [Edge::BottomLeft; 2]);
        assert_eq!(edge([15.0, 30.0], [30.0, 30.0]), Edge::Bottom);
    }

    #[test]
    fn every_edge_has_a_shape() {
        let all = [Edge::Top, Edge::Left, Edge::TopLeft, Edge::TopRight].map(shape);
        assert!(all.iter().all(|s| *s > 1), "{all:?}");
        assert_eq!(shape(Edge::BottomRight), shape(Edge::TopLeft));
    }
}
