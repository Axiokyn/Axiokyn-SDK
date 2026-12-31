//! What the mouse and the keys do.

use crate::geometry::{Pixels, Point};
use crate::window::Window;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
    Other,
}

impl From<MouseButton> for gui::platform::MouseButton {
    fn from(b: MouseButton) -> Self {
        match b {
            MouseButton::Left => Self::Left,
            MouseButton::Right => Self::Right,
            MouseButton::Middle => Self::Middle,
            MouseButton::Other => Self::Other,
        }
    }
}

/// The keys that change what others do.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// Windows, Command, Super.
    pub platform: bool,
    pub function: bool,
}

impl Modifiers {
    /// The one of the shortcuts here.
    pub fn secondary(&self) -> bool {
        self.control
    }
    pub fn modified(&self) -> bool {
        self.control || self.alt || self.shift || self.platform
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct MouseDownEvent {
    pub button: MouseButton,
    pub position: Point<Pixels>,
    pub modifiers: Modifiers,
    /// 2 for the second press of two that go together.
    pub click_count: usize,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct MouseUpEvent {
    pub button: MouseButton,
    pub position: Point<Pixels>,
    pub modifiers: Modifiers,
    pub click_count: usize,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct MouseMoveEvent {
    pub position: Point<Pixels>,
    /// The one that is held.
    pub pressed_button: Option<MouseButton>,
    pub modifiers: Modifiers,
}

impl MouseMoveEvent {
    pub fn dragging(&self) -> bool {
        self.pressed_button == Some(MouseButton::Left)
    }
}

/// The mouse goes with the button held.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct DragMoveEvent {
    pub event: MouseMoveEvent,
    /// Of the element where it was pressed.
    pub bounds: crate::geometry::Bounds<Pixels>,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct ScrollWheelEvent {
    pub position: Point<Pixels>,
    /// How far it moves things: down and to the right.
    pub delta: Point<Pixels>,
    /// A step of a wheel, that things glide with. Otherwise, the fingers on a
    /// touchpad, that they follow.
    pub notch: bool,
    pub modifiers: Modifiers,
}

/// Pressed and let go in the same place.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct ClickEvent {
    pub down: MouseDownEvent,
    pub up: MouseUpEvent,
}

impl ClickEvent {
    pub fn position(&self) -> Point<Pixels> {
        self.up.position
    }
    pub fn modifiers(&self) -> Modifiers {
        self.up.modifiers
    }
    pub fn click_count(&self) -> usize {
        self.up.click_count
    }
    pub fn standard_click(&self) -> bool {
        self.up.button == MouseButton::Left
    }
    pub fn is_right_click(&self) -> bool {
        self.up.button == MouseButton::Right
    }
    pub fn is_middle_click(&self) -> bool {
        self.up.button == MouseButton::Middle
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Keystroke {
    pub modifiers: Modifiers,
    /// `a`, `enter`, `escape`, `f5`, `left`…
    pub key: String,
    /// What it writes.
    pub key_char: Option<String>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct KeyDownEvent {
    pub keystroke: Keystroke,
    pub is_held: bool,
}

/// Whether handlers run from the outside in, or from the inside out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DispatchPhase {
    Capture,
    Bubble,
}

impl DispatchPhase {
    pub fn bubble(self) -> bool {
        self == Self::Bubble
    }
    pub fn capture(self) -> bool {
        self == Self::Capture
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FocusId(pub(crate) u64);

/// Who has the keys: the element that follows it.
#[derive(Clone, Debug)]
pub struct FocusHandle(pub(crate) Rc<FocusId>);

impl FocusHandle {
    pub fn id(&self) -> FocusId {
        *self.0
    }
    pub fn focus(&self, window: &mut Window, cx: &mut crate::App) {
        window.focus(self, cx);
    }
    pub fn is_focused(&self, window: &Window) -> bool {
        window.focused() == Some(self.id())
    }
}

impl PartialEq for FocusHandle {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}

/// What a field is about to do with a key, for those around it to do another
/// thing: `InteractiveElement::capture_action`.
pub mod actions {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct MoveUp;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct MoveDown;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Escape;
}
