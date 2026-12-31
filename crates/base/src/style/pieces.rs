//! The controls: their sizes, and what they are painted with.

use super::{Color, Style};

/// In logical pixels.
pub mod size {
    /// The letters of a button, a field, a menu.
    pub const TEXT: f32 = 13.0;
    /// A page's or a dialog's heading, what explains, and the smallest.
    pub const TITLE: f32 = 15.0;
    pub const NOTE: f32 = 12.0;
    pub const SMALL: f32 = 11.0;
    /// How thick a button's letters are.
    pub const BUTTON_WEIGHT: u16 = 600;
    /// The icon of a button or a menu, and from it to the text.
    pub const ICON: f32 = 16.0;
    pub const ICON_GAP: f32 = 6.0;
    /// The icon of an `icon_button`, and how much larger the button is.
    pub const ICON_ALONE: f32 = 18.0;
    pub const ICON_ROOM: f32 = 16.0;
    /// The groove of a switch, its knob, and from one to the other.
    pub const SWITCH: (f32, f32) = (38.0, 22.0);
    pub const KNOB: f32 = 16.0;
    pub const KNOB_GAP: f32 = 3.0;
    pub const CHECK: f32 = 18.0;
    pub const CHECK_MARK: f32 = 14.0;
    /// A part of a segmented control, and from one to the next.
    pub const SEGMENT: f32 = 30.0;
    pub const SEGMENT_SIDES: f32 = 12.0;
    pub const SEGMENT_GAP: f32 = 6.0;
    pub const TABS: f32 = 42.0;
    pub const BADGE: f32 = 18.0;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Plain,
    /// The next step.
    Primary,
    /// It destroys something.
    Danger,
    /// Only its text, until the pointer is over it.
    Quiet,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Press {
    #[default]
    Rest,
    Over,
    Down,
}

impl Press {
    pub fn of(over: bool, down: bool) -> Self {
        match (over, down) {
            (_, true) => Self::Down,
            (true, _) => Self::Over,
            _ => Self::Rest,
        }
    }
}

/// What a piece is painted with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Face {
    pub ground: Color,
    /// The line around it, inside its edge; none when it is 0 wide.
    pub line: Color,
    pub line_width: f32,
    /// Its text and its icon.
    pub ink: Color,
    pub corner: f32,
    /// All of it: less when it is off.
    pub opacity: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SwitchFace {
    pub groove: Color,
    pub corner: f32,
    pub knob: Color,
    pub knob_corner: f32,
    pub opacity: f32,
}

const NONE: Color = Color::from_bits(0);
const WHITE: Color = Color::hex(0xffffff);
/// Behind the white text of what destroys something.
const DANGER: Color = Color::hex(0xd13438);

impl Style {
    /// Its height and the room at each side of what it says. The small one is
    /// the compact one, for where there is no room.
    pub fn button_size(&self, small: bool) -> (f32, f32) {
        if small || self.compact() { (28.0, 10.0) } else { (34.0, 14.0) }
    }
    /// What the corner of a button of that height is: round, unless nothing is.
    pub fn button_corner(&self, height: f32) -> f32 {
        if self.square() { self.radius_small() } else { height / 2.0 }
    }

    pub fn button(&self, kind: Kind, press: Press, enabled: bool, height: f32) -> Face {
        let press = if enabled { press } else { Press::Rest };
        let filled = |tone: Color| match press {
            Press::Rest => tone,
            Press::Over => tone.lighter(0.08),
            Press::Down => tone.deeper(0.15),
        };
        let (ground, ink) = match (kind, press) {
            (Kind::Primary, _) => (filled(self.accent), self.on_accent),
            (Kind::Danger, _) => (filled(DANGER), WHITE),
            (_, Press::Down) => (self.border, self.text),
            (_, Press::Over) => (self.hover, self.text),
            (Kind::Plain, _) => (self.surface_hi, self.text),
            (Kind::Quiet, _) => (NONE, self.text_dim),
        };
        Face {
            ground,
            line: self.border,
            line_width: if kind == Kind::Plain { 1.0 } else { 0.0 },
            ink,
            corner: self.button_corner(height),
            opacity: if enabled { 1.0 } else { 0.45 },
        }
    }

    /// An icon alone: a disc under the pointer.
    pub fn icon_button(&self, active: bool, press: Press, enabled: bool, side: f32) -> Face {
        let press = if enabled { press } else { Press::Rest };
        Face {
            ground: match press {
                Press::Rest => NONE,
                Press::Over => self.hover,
                Press::Down => self.border,
            },
            line: NONE,
            line_width: 0.0,
            ink: match press {
                _ if !enabled => self.text_faint,
                _ if active => self.accent,
                Press::Rest => self.text_dim,
                _ => self.text,
            },
            corner: side / 2.0,
            opacity: 1.0,
        }
    }

    pub fn switch(&self, on: bool, enabled: bool) -> SwitchFace {
        SwitchFace {
            groove: if on { self.accent } else { self.border },
            corner: if self.square() { 3.0 } else { size::SWITCH.1 / 2.0 },
            knob: WHITE,
            knob_corner: if self.square() { 2.0 } else { size::KNOB / 2.0 },
            opacity: if enabled { 1.0 } else { 0.5 },
        }
    }

    /// Its ink is the mark's.
    pub fn check_box(&self, on: bool, press: Press, enabled: bool) -> Face {
        let over = enabled && press != Press::Rest;
        Face {
            ground: match (on, over) {
                (true, _) => self.accent,
                (_, true) => self.hover,
                _ => NONE,
            },
            line: if over { self.text_dim } else { self.text_faint },
            line_width: if on { 0.0 } else { 2.0 },
            ink: self.on_accent,
            corner: 5.0,
            opacity: if enabled { 1.0 } else { 0.45 },
        }
    }

    /// A part of a segmented control: the chosen one is filled, its text bold.
    pub fn segment(&self, chosen: bool, press: Press) -> Face {
        Face {
            ground: match press {
                _ if chosen => self.accent,
                Press::Rest => self.surface_hi,
                _ => self.hover,
            },
            line: if chosen { self.accent } else { self.border },
            line_width: 1.0,
            ink: if chosen { self.on_accent } else { self.text },
            corner: self.radius_small(),
            opacity: 1.0,
        }
    }

    /// The groove the tabs are in, and one of them: 4 px inside, 4 px apart.
    pub fn tabs(&self) -> Face {
        Face {
            ground: self.surface,
            line: self.border,
            line_width: 1.0,
            ink: self.text,
            corner: self.radius_small() + 4.0,
            opacity: 1.0,
        }
    }
    pub fn tab(&self, chosen: bool, press: Press) -> Face {
        Face {
            ground: match press {
                _ if chosen => self.hover,
                Press::Rest => NONE,
                _ => self.text.with_opacity(0.04),
            },
            line: self.text.with_opacity(if self.dark { 0.08 } else { 0.12 }),
            line_width: if chosen { 1.0 } else { 0.0 },
            ink: if chosen { self.text } else { self.text_dim },
            corner: self.radius_small() + 1.0,
            opacity: 1.0,
        }
    }

    pub fn field_height(&self) -> f32 {
        if self.compact() { 28.0 } else { 36.0 }
    }
    /// What is written in; `keys`, while it has the keyboard.
    pub fn field(&self, keys: bool, valid: bool, enabled: bool) -> Face {
        Face {
            ground: self.surface_hi,
            line: match (valid, keys) {
                (false, _) => self.warn,
                (_, true) => self.accent,
                _ => self.border,
            },
            line_width: 1.0,
            ink: self.text,
            corner: self.radius_small(),
            opacity: if enabled { 1.0 } else { 0.5 },
        }
    }

    /// A short word in its tone.
    pub fn badge(&self, tone: Color) -> Face {
        Face {
            ground: tone.with_opacity(0.14),
            line: tone.with_opacity(0.35),
            line_width: 1.0,
            ink: tone,
            corner: if self.square() { 2.0 } else { size::BADGE / 2.0 },
            opacity: 1.0,
        }
    }

    /// A group of settings, a dialog.
    pub fn card(&self) -> Face {
        Face {
            ground: self.surface,
            line: self.border,
            line_width: 1.0,
            ink: self.text,
            corner: self.radius,
            opacity: 1.0,
        }
    }

    /// A menu: a dark line, and inside it a faint light one.
    pub fn menu(&self) -> (Face, Color) {
        let line = Color::from_bits(if self.dark { 0xd900_0000 } else { 0x4d00_0000 });
        let inner = Color::from_bits(if self.dark { 0x12ff_ffff } else { 0x99ff_ffff });
        (Face { line, ..self.card() }, inner)
    }
    /// A line of a menu.
    pub fn menu_row(&self, over: bool, danger: bool, enabled: bool) -> Face {
        Face {
            ground: if over && enabled { self.hover } else { NONE },
            line: NONE,
            line_width: 0.0,
            ink: match (enabled, danger) {
                (false, _) => self.text_faint,
                (_, true) => self.bad,
                _ => self.text,
            },
            corner: self.radius_small(),
            opacity: 1.0,
        }
    }

    /// A row of a list or an entry of the side panel.
    pub fn row(&self, chosen: bool, over: bool) -> Face {
        Face {
            ground: match (chosen, over) {
                (true, _) => self.accent_soft(),
                (_, true) => self.hover,
                _ => NONE,
            },
            line: NONE,
            line_width: 0.0,
            ink: self.text,
            corner: self.radius_small(),
            opacity: 1.0,
        }
    }

    /// The groove of a slider or of a bar of progress, and the part done.
    pub fn groove(&self) -> Color {
        self.text.with_opacity(if self.dark { 0.08 } else { 0.13 })
    }
    pub fn slider_fill(&self, active: bool, enabled: bool) -> Color {
        match (enabled, active) {
            (false, _) => self.text_faint,
            (_, false) if self.dark => self.accent.deeper(0.05),
            _ => self.accent,
        }
    }
    /// The knob of a slider, and the line around it.
    pub fn slider_knob(&self) -> (Color, Option<Color>) {
        if self.dark { (WHITE, None) } else { (self.surface, Some(self.border)) }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{SKINS, contrast};
    use super::*;

    #[test]
    fn what_a_button_says_can_be_read_in_every_skin() {
        for skin in SKINS {
            let s = Style::of(skin, None, Default::default());
            for kind in [Kind::Plain, Kind::Danger] {
                for press in [Press::Rest, Press::Over] {
                    let f = s.button(kind, press, true, 34.0);
                    assert!(contrast(f.ink, f.ground) >= 4.3, "{} {kind:?} {press:?}", skin.name);
                }
            }
            let f = s.button(Kind::Primary, Press::Rest, true, 34.0);
            assert!(contrast(f.ink, f.ground) >= 3.0, "{}: {:.2}", skin.name, contrast(f.ink, f.ground));
        }
    }

    #[test]
    fn one_that_is_off_does_not_answer() {
        let s = Style::default();
        for kind in [Kind::Plain, Kind::Primary, Kind::Danger, Kind::Quiet] {
            assert_eq!(s.button(kind, Press::Down, false, 34.0), s.button(kind, Press::Rest, false, 34.0));
        }
        assert_eq!(s.icon_button(false, Press::Over, false, 34.0).ground, NONE);
    }

    #[test]
    fn round_unless_the_skin_has_straight_corners() {
        assert_eq!(Style::default().button(Kind::Plain, Press::Rest, true, 34.0).corner, 17.0);
        let classic = Style::of(super::super::skin("Classic"), None, Default::default());
        assert_eq!(classic.button(Kind::Plain, Press::Rest, true, 34.0).corner, 2.0);
    }
}
