//! Interfaces written in Rust. The app keeps what it has in entities ([`Entity`]);
//! the ones that are shown say how they look as a tree of elements ([`Render`],
//! [`div`]), and every time something changes that tree is made again, measured,
//! and painted by the engine (`crates/gui`), which only touches the pixels that
//! are not the same.
//!
//! `docs/view.md` tells how to use it, and when to write a design (`.ui`) instead.

extern crate axiokyn_gui as gui;
extern crate axiokyn_kit as kit;

mod anim;
mod app;
pub mod channel;
mod color;
pub mod component;
mod element;
mod events;
mod frame;
mod geometry;
mod layout;
mod list;
mod paint;
mod picture;
mod platform;
pub mod stage;
mod style;
mod task;
mod text;
mod window;

/// The window everything is painted in, and the fields of the engine.
#[allow(clippy::all, unused, unreachable_pub)]
mod design {
    include!(concat!(env!("OUT_DIR"), "/ui.rs"));
}

pub use axiokyn_base::style as look;

pub use anim::{
    Animation, AnimationElement, AnimationExt, SpringAnimation, SpringAnimationElement, SpringConfig, ease_in_out,
    ease_out_quint, linear,
};
pub use app::{
    App, AppContext, Context, Entity, EntityId, EventEmitter, Global, Gone, Subscription, WeakEntity, WindowAppearance,
    WindowId,
};
pub use color::{
    Background, Hsla, LinearColorStop, Rgba, black, hsla, linear_color_stop, linear_gradient, rgb, rgba,
    transparent_black, white,
};
pub use element::{
    Anchor, Anchored, AnyElement, AnyView, Canvas, Deferred, Div, Element, ElementId, Empty, ExternalPaths,
    FluentBuilder, HighlightStyle, ImageSource, Img, InteractiveElement, IntoElement, ParentElement, Render,
    RenderOnce, Stateful, StatefulInteractiveElement, StyledImage, StyledText, Svg, Transformation, anchored, canvas,
    deferred, div, img, svg,
};
pub use events::{
    ClickEvent, DispatchPhase, DragMoveEvent, FocusHandle, FocusId, KeyDownEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollWheelEvent, actions,
};
pub use geometry::{
    Bounds, Corners, DefiniteLength, Edges, Length, Percentage, Pixels, Point, Size, auto, percentage, point, px,
    relative, size,
};
pub use gui::SharedText as SharedString;
pub use list::{
    List, ListAlignment, ListOffset, ListState, ScrollHandle, ScrollStrategy, Scrollable, UniformList,
    UniformListDecoration, UniformListScrollHandle, UniformListScrollState, list, uniform_list,
};
pub use paint::{PaintQuad, Path, PathBuilder, fill};
pub use picture::{AssetSource, Image, ImageFormat, inner_shadow, shadow};
pub use platform::{Application, PathPromptOptions, WindowBounds, WindowOptions, application};
pub use style::{
    Align, BoxShadow, Cut, Display, FontFeatures, FontWeight, Overflow, StyleRefinement, Styled, TextAlign,
};
pub use task::{AsyncApp, BackgroundExecutor, Task, block_on};
pub use window::Window;

/// Everything the code of a screen uses all the time.
pub mod prelude {
    pub use crate::{
        AppContext, Context, FluentBuilder, InteractiveElement, IntoElement, ParentElement, Render, RenderOnce,
        StatefulInteractiveElement, Styled, StyledImage,
    };
}

/// The shapes of the arrow.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CursorStyle {
    #[default]
    Arrow,
    PointingHand,
    IBeam,
    ResizeLeftRight,
    ResizeUpDown,
    ResizeUpLeftDownRight,
    ResizeUpRightDownLeft,
    ResizeColumn,
    ResizeRow,
    Crosshair,
    OpenHand,
    ClosedHand,
    OperationNotAllowed,
}
