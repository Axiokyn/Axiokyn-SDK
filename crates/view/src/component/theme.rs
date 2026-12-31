//! What the pieces that know the app are painted with (fields, sliders, scroll
//! bars, the window): the app says it once.

use crate::SharedString;
use crate::app::{App, Global};
use crate::geometry::{Pixels, px};
use axiokyn_base::style::Style;

/// The line around the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WindowOutline {
    #[default]
    On,
    /// The app draws its own, or none.
    Off,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub style: Style,
    pub window_radius: Pixels,
    pub window_outline: WindowOutline,
    pub font_family: SharedString,
    pub font_size: Pixels,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self {
            style: Style::default(),
            window_radius: px(10.0),
            window_outline: WindowOutline::On,
            font_family: SharedString::default(),
            font_size: px(14.0),
        }
    }
}

impl Theme {
    pub fn global(cx: &mut App) -> &Self {
        cx.default_global::<Self>()
    }
    /// Every window is drawn again with what `f` changes.
    pub fn update(cx: &mut App, f: impl FnOnce(&mut Self)) {
        f(cx.default_global());
        cx.refresh_windows();
    }
}
