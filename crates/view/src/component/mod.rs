//! What almost every screen needs: the buttons and the small pieces all the
//! Axiokyn apps have, fields to write in, sliders, scroll bars, and the frame of
//! the window.

pub mod controls;
pub mod input;
pub mod scroll;
pub mod slider;
mod theme;
mod window;

pub use theme::{Theme, WindowOutline};
pub use window::{window_border, window_corner_radii};

/// How large something is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Extent {
    Small,
    #[default]
    Medium,
}

pub trait Sizable: Sized {
    fn with_extent(self, e: Extent) -> Self;
    fn small(self) -> Self {
        self.with_extent(Extent::Small)
    }
}
