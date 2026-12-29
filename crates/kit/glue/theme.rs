// SPDX-License-Identifier: GPL-3.0-or-later
//! The appearance settings turned into the colours and sizes of each window's
//! `Theme`, and what Settings › Appearance shows of them.

use axiokyn_kit::look::{self, Look};
use axiokyn_kit::paint::{self, Rgba};
use axiokyn_kit::{fonts, i18n, startup};
use gui::{Color, Model};

use super::frame::{Frame, View};
use super::{Kit, gui, rows, tr};
use crate::{Opt, Skin, SkinTile, Theme};

impl Kit {
    /// Shows the appearance settings in a window.
    pub(super) fn apply_look(&self, frame: &Frame) {
        let look = Look::load(&self.0.settings.borrow());
        frame.with(|v| {
            let skins: Vec<Skin> = v.skins.get_list().iter().collect();
            let index = skins.iter().position(|s| s.name.as_str() == look.skin).unwrap_or(0);
            if let Some(skin) = skins.get(index) {
                apply(&v.theme, &look, skin);
                fill_appearance(v, &look, &skins, index);
            }
        });
    }

    /// The skin of the tile `index` of Settings › Appearance.
    pub(super) fn pick_skin(&self, index: i32) {
        if let Some(name) = self.skin_name(index) {
            self.set_text("appearance/skin", &name);
        }
    }

    /// That skin's side panel and pane trade their shades.
    pub(super) fn invert_skin(&self, index: i32) {
        let Some(name) = self.skin_name(index) else { return };
        let mut names = Look::load(&self.0.settings.borrow()).inverted_skins;
        if names.contains(&name) {
            names.retain(|n| *n != name);
        } else {
            names.push(name);
        }
        self.set_text("appearance/invertedSkins", &names.join(","));
    }

    fn skin_name(&self, index: i32) -> Option<String> {
        self.frame(0).with(|v| v.skins.get_list().row_at(index as usize).map(|s| s.name.to_string())).flatten()
    }
}

fn is_inverted(look: &Look, skin: &Skin) -> bool {
    look.inverted_skins.iter().any(|n| *n == skin.name.as_str())
}

fn apply(t: &Theme, look: &Look, skin: &Skin) {
    let (frame, pane) = look::tones(skin.bg, skin.sidebar, skin.surface, skin.dark, is_inverted(look, skin));
    let own = look::parse_color(&look.accent);
    let accent = own.unwrap_or(skin.accent);
    t.set_font_family(look.font.as_str().into());
    t.set_dark(skin.dark);
    t.set_bg(skin.bg);
    t.set_frame(frame);
    t.set_pane(pane);
    t.set_surface(skin.surface);
    t.set_surface_hi(skin.surface_hi);
    t.set_hover(skin.hover);
    t.set_border(skin.border);
    t.set_text(skin.text);
    t.set_text_dim(skin.text_dim);
    t.set_text_faint(skin.text_faint);
    t.set_accent(accent);
    t.set_on_accent(if own.is_some() { look::over(accent) } else { skin.on_accent });
    t.set_good(skin.good);
    t.set_warn(skin.warn);
    t.set_radius(skin.radius as f32);
    t.set_compact(if look.density == "auto" { skin.compact } else { look.density == "compact" });
    t.set_spacious(look.density == "spacious");
    // The Line and Tile styles use the line glyphs.
    t.set_solid_icons(look.icon_style == "solid");
    t.set_icon_style(look.icon_style.as_str().into());
    t.set_slider_style(look.slider_style.as_str().into());
    t.set_window_buttons(look.window_buttons.as_str().into());
    t.set_interface_scale(startup::applied_scale() as f32);
    // Windows rounds the window itself (startup::window_attributes).
    t.set_window_radius(if cfg!(windows) { 0.0 } else { look.window_radius as f32 });
    t.set_window_outline(look.window_outline.as_str().into());
    t.set_animations(look.animations);
    t.set_backdrop(look.backdrop.as_str().into());
    let turned = |turn: f64| {
        let c = paint::shifted(Rgba::from_color(accent), turn);
        let part = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        Color::rgb(part(c.r as f32), part(c.g as f32), part(c.b as f32))
    };
    t.set_backdrop_second(turned(0.11));
    t.set_backdrop_third(turned(0.86));
}

fn fill_appearance(v: &View, look: &Look, skins: &[Skin], index: usize) {
    let a = &v.appearance;
    let tile = |(i, s): (usize, &Skin)| {
        let inverted = is_inverted(look, s);
        let (frame, pane) = look::tones(s.bg, s.sidebar, s.surface, s.dark, inverted);
        SkinTile {
            index: i as i32,
            name: s.name.clone(),
            hint: tr("Skins", &s.hint).into(),
            frame,
            pane,
            accent: s.accent,
            border: s.border,
            surface_hi: s.surface_hi,
            text_dim: s.text_dim,
            text_faint: s.text_faint,
            radius: s.radius as f32,
            inverted,
        }
    };
    a.set_skins(rows(skins.iter().enumerate().map(tile).collect()));
    a.set_skin(index as i32);
    a.set_skin_accent(skins[index].accent);
    a.set_skin_on_accent(skins[index].on_accent);
    if a.get_fonts().row_count() > 0 {
        return;
    }
    let opt = |text: &str, value: &str| Opt { text: text.into(), value: value.into() };
    let mut languages = vec![opt(&tr("Kit", "The system's language"), "")];
    languages.extend(i18n::choices().into_iter().map(|(id, name)| opt(name, id)));
    // Only English: nothing to choose.
    if languages.len() > 2 {
        a.set_languages(rows(languages));
    }
    let mut all: Vec<Opt> = fonts::FONTS.iter().map(|(id, name, _)| opt(name, id)).collect();
    all.push(opt(&tr("Kit", "The system's font"), "system"));
    a.set_fonts(rows(all));
}

/// What a ground was painted from: the same is not painted again.
#[derive(Clone, PartialEq)]
pub(super) struct Ground {
    style: String,
    pixels: (u32, u32),
    scale: f32,
    accent: Color,
    bg: Color,
    dark: bool,
}

/// The picture behind the window (Settings › Appearance › Background).
pub(super) fn paint_ground(window: &gui::Window, t: &Theme, last: &mut Option<Ground>) {
    if !t.get_decorated() {
        *last = None;
        t.set_backdrop_image(Default::default());
        return;
    }
    let size = window.size();
    let now = Ground {
        style: t.get_backdrop().to_string(),
        pixels: (size.width, size.height),
        scale: window.scale_factor(),
        accent: t.get_accent(),
        bg: t.get_bg(),
        dark: t.get_dark(),
    };
    if last.as_ref() == Some(&now) {
        return;
    }
    let (w, h) = (size.width as f32 / now.scale, size.height as f32 / now.scale);
    let (bg, accent) = (Rgba::from_color(now.bg), Rgba::from_color(now.accent));
    if let Some(image) = paint::backdrop(&now.style, w, h, now.scale, bg, accent, now.dark) {
        t.set_backdrop_image(image);
        *last = Some(now);
    }
}
