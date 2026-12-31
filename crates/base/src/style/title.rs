//! The buttons of the window: minimize, maximize and close, in the way of each
//! desktop.

use super::{Color, Press, Style};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TitleButtons {
    #[default]
    Windows,
    Mac,
    Gnome,
    Breeze,
    Cinnamon,
    Minimal,
}

impl TitleButtons {
    pub const ALL: [(&'static str, Self); 6] = [
        ("windows", Self::Windows),
        ("mac", Self::Mac),
        ("gnome", Self::Gnome),
        ("breeze", Self::Breeze),
        ("cinnamon", Self::Cinnamon),
        ("minimal", Self::Minimal),
    ];
    /// By the name the settings keep.
    pub fn named(name: &str) -> Self {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, b)| *b).unwrap_or_default()
    }
    /// From one button to the next.
    pub fn gap(self) -> f32 {
        match self {
            Self::Windows => 0.0,
            Self::Mac => 4.0,
            _ => 2.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TitleButton {
    Minimize,
    Maximize,
    Close,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TitleFace {
    /// What answers to the pointer.
    pub width: f32,
    pub height: f32,
    /// What is painted in the middle of it: its size and its corner. In the way
    /// of Windows, all of it: the lower corners round, and the upper right of the
    /// close button the window's own.
    pub plate: (f32, f32),
    pub corner: f32,
    pub ground: Color,
    pub line: Option<Color>,
    /// How large the sign is, and its colour; none when it is not seen.
    pub sign: f32,
    pub ink: Option<Color>,
}

/// The corner of the window's ground under a close button that is lit: 5 px
/// further in, or the red would have a dark ring around it.
pub fn under_close(corner: f32, lit: bool) -> f32 {
    if lit && corner > 0.0 { (corner + 5.0).min(32.0) } else { corner }
}

impl Style {
    /// `over` and `down` are this button's; in the way of a Mac the signs of
    /// the three are seen with the pointer over any (`near`).
    pub fn title_button(&self, way: TitleButtons, which: TitleButton, press: Press, near: bool) -> TitleFace {
        let close = which == TitleButton::Close;
        let hex = |c| Color::hex(c);
        let veil = |down: f32, over: f32, rest: f32| match press {
            Press::Down => self.text.with_opacity(down),
            Press::Over => self.text.with_opacity(over),
            Press::Rest => self.text.with_opacity(rest),
        };
        let hot = press != Press::Rest;
        let round = |side: f32, size: f32, ground: Color, sign: f32, ink: Color| TitleFace {
            width: side,
            height: 30.0,
            plate: (size, size),
            corner: size / 2.0,
            ground,
            line: None,
            sign,
            ink: Some(ink),
        };
        match way {
            TitleButtons::Windows => TitleFace {
                width: 46.0,
                height: 32.0,
                plate: (46.0, 32.0),
                corner: 8.0,
                ground: match (press, close) {
                    (Press::Rest, _) => Color::from_bits(0),
                    (Press::Over, true) => hex(0xc42b1c),
                    (Press::Down, true) => hex(0xb32618),
                    (Press::Over, false) => self.hover,
                    (Press::Down, false) => self.border,
                },
                line: None,
                sign: 10.0,
                ink: Some(if close && hot { hex(0xffffff) } else { self.text }),
            },
            TitleButtons::Mac => {
                let light = hex(match which {
                    TitleButton::Close => 0xff5f57,
                    TitleButton::Minimize => 0xfebc2e,
                    TitleButton::Maximize => 0x28c840,
                });
                let ground = if press == Press::Down { light.deeper(0.2) } else { light };
                TitleFace {
                    line: Some(Color::from_bits(0x3000_0000)),
                    ink: near.then(|| Color::from_bits(0x9900_0000)),
                    ..round(20.0, 13.0, ground, 8.0, self.text)
                }
            }
            TitleButtons::Gnome => round(30.0, 24.0, veil(0.2, 0.15, 0.09), 12.0, self.text),
            TitleButtons::Breeze => match (close, press) {
                (true, Press::Over) => round(30.0, 26.0, hex(0xda4453), 14.0, hex(0xffffff)),
                (true, Press::Down) => round(30.0, 26.0, hex(0xda4453).deeper(0.15), 14.0, hex(0xffffff)),
                _ => round(30.0, 26.0, veil(0.18, 0.12, 0.0), 14.0, self.text),
            },
            TitleButtons::Cinnamon if close => {
                let blue = hex(match press {
                    Press::Rest => 0x1f9ede,
                    Press::Over => 0x45b3ec,
                    Press::Down => 0x1883ba,
                });
                round(28.0, 18.0, blue, 10.0, hex(0xffffff))
            }
            TitleButtons::Cinnamon => round(28.0, 22.0, veil(0.16, 0.1, 0.0), 12.0, self.text),
            TitleButtons::Minimal => {
                let ink = match (hot, close) {
                    (false, _) => self.text_dim,
                    (_, true) => hex(0xe81123),
                    _ => self.accent,
                };
                round(30.0, 0.0, Color::from_bits(0), 12.0, ink)
            }
        }
    }
}
