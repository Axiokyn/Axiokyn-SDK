//! Two strips that nobody sees, under a window and at its right, so that KWin
//! leaves nothing of it behind when it is moved.
//!
//! KWin (6.8.4) works out what has to be painted again with 64 bits, and where
//! the window goes with 32. When it is at half a pixel (a third of a unit, with
//! a scale of 1.5) one of them may go down and the other one up: the window is
//! a pixel further than what is painted again, and its last row, or column,
//! stays on the screen until something else is painted there. Those with a
//! shadow do not show it, as the shadow moves with them and is larger. The
//! strips do the same.

use super::Wayland;
use crate::native::sys::Shared;
use axiokyn_base::wayland::protocol::*;
use std::os::fd::AsFd;

/// In units: more than what is missed.
const DEEP: i32 = 2;

struct Strip {
    surface: WlSurface,
    part: WlSubsurface,
    viewport: WpViewport,
}

pub struct Edges {
    under: Strip,
    beside: Strip,
    /// A pixel with nothing in it.
    pixel: WlBuffer,
    pool: WlShmPool,
    _memory: Shared,
}

impl Edges {
    /// None if the desktop does not need them.
    pub fn new(d: &Wayland, window: WlSurface) -> Option<Self> {
        let (parts, viewporter) = d.parts.zip(d.viewporter)?;
        let memory = Shared::new(c"an edge", 4).ok()?;
        let pool = d.shm.create_pool(memory.file().as_fd(), 4);
        const ARGB: u32 = 0;
        let pixel = pool.create_buffer(0, 1, 1, 4, ARGB);
        let strip = || {
            let surface = d.compositor.create_surface();
            // The mouse goes through.
            let nothing = d.compositor.create_region();
            surface.set_input_region(Some(nothing));
            nothing.destroy();
            surface.attach(Some(pixel), 0, 0);
            Strip { surface, part: parts.get_subsurface(surface, window), viewport: viewporter.get_viewport(surface) }
        };
        Some(Self { under: strip(), beside: strip(), pixel, pool, _memory: memory })
    }

    /// With the next frame of the window, which has this size.
    pub fn fit(&self, [w, h]: [i32; 2]) {
        for (s, at, size) in [(&self.under, [0, h], [w + DEEP, DEEP]), (&self.beside, [w, 0], [DEEP, h])] {
            s.part.set_position(at[0], at[1]);
            s.viewport.set_destination(size[0], size[1]);
            s.surface.commit();
        }
    }
}

impl Drop for Edges {
    fn drop(&mut self) {
        for s in [&self.under, &self.beside] {
            s.viewport.destroy();
            s.part.destroy();
            s.surface.destroy();
        }
        self.pixel.destroy();
        self.pool.destroy();
    }
}
