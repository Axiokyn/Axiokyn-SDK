//! The colours and the letters of the components: the app says them once.

use crate::app::{App, Global};
use crate::color::{Hsla, black, hsla, white};
use crate::geometry::{Pixels, px};
use crate::{SharedString, transparent_black};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

/// The line around the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WindowOutline {
    #[default]
    On,
    /// The app draws its own, or none.
    Off,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Colors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub border: Hsla,
    /// The line around a field, and around the one that has the keys.
    pub input: Hsla,
    pub ring: Hsla,
    pub muted_foreground: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub caret: Hsla,
    pub selection: Hsla,
    pub accent: Hsla,
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    pub scrollbar: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
    pub window_border: Hsla,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub mode: ThemeMode,
    pub radius: Pixels,
    pub window_radius: Pixels,
    pub window_outline: WindowOutline,
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub mono_font_family: SharedString,
    pub colors: Colors,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        let gray = |l| hsla(0.0, 0.0, l, 1.0);
        let blue = hsla(0.6, 0.8, 0.5, 1.0);
        Self {
            mode: ThemeMode::Light,
            radius: px(6.0),
            window_radius: px(10.0),
            window_outline: WindowOutline::On,
            font_family: SharedString::default(),
            font_size: px(14.0),
            mono_font_family: "monospace".into(),
            colors: Colors {
                background: white(),
                foreground: gray(0.05),
                border: gray(0.9),
                input: gray(0.9),
                ring: blue,
                muted_foreground: gray(0.45),
                primary: blue,
                primary_foreground: white(),
                caret: gray(0.05),
                selection: blue.alpha(0.35),
                accent: gray(0.95),
                popover: white(),
                popover_foreground: gray(0.05),
                scrollbar: transparent_black(),
                scrollbar_thumb: black().alpha(0.2),
                scrollbar_thumb_hover: black().alpha(0.4),
                window_border: gray(0.8),
            },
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
