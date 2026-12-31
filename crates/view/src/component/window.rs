//! The frame of a window the desktop puts none around: its round corners, its
//! line, and its edges, that change its size.

use super::{Theme, WindowOutline};
use crate::CursorStyle;
use crate::app::App;
use crate::element::{AnyElement, InteractiveElement, IntoElement, ParentElement, deferred, div, later};
use crate::events::MouseButton;
use crate::geometry::{Corners, Pixels, px};
use crate::style::Styled;
use crate::window::Window;

/// How far from the edge it is still the edge.
const EDGE: f32 = 5.0;
/// And how far from a corner it is still the corner.
const CORNER: f32 = 12.0;

pub fn window_corner_radii(window: &Window, cx: &App) -> Corners<Pixels> {
    let own = cx.try_global::<Theme>().map_or(px(0.0), |t| t.window_radius);
    Corners::all(if window.is_maximized() { px(0.0) } else { own })
}

/// Goes around everything the window shows.
pub struct WindowBorder(Vec<AnyElement>);

pub fn window_border() -> WindowBorder {
    WindowBorder(Vec::new())
}

impl ParentElement for WindowBorder {
    fn extend(&mut self, all: impl IntoIterator<Item = AnyElement>) {
        self.0.extend(all);
    }
}
impl IntoElement for WindowBorder {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w, cx| frame(self.0, w, cx))
    }
}

fn frame(inside: Vec<AnyElement>, w: &mut Window, cx: &mut App) -> AnyElement {
    let radii = window_corner_radii(w, cx);
    let t = Theme::global(cx).clone();
    let line = t.window_outline == WindowOutline::On && !w.is_maximized();
    let all = div().size_full().relative().font_family(t.font_family).text_size(t.font_size);
    let all = all.text_color(t.colors.foreground).children(inside);
    let all = all.children(line.then(|| {
        let hair = px(1.0 / w.scale_factor());
        div().absolute().inset_0().corner_radii(radii).border(hair).border_color(t.colors.window_border)
    }));
    all.children((w.is_resizable() && !w.is_maximized()).then(edges)).into_any_element()
}

/// Over everything else: a window can be made larger whatever it shows.
fn edges() -> impl IntoElement {
    let (g, c) = (px(EDGE), px(CORNER));
    let strip = |i: usize, edge: &'static str, shape: CursorStyle| {
        let grip = div().id(("window-edge", i)).absolute().cursor(shape).occlude();
        grip.on_mouse_down(MouseButton::Left, move |_, w, cx| {
            cx.stop_propagation();
            w.start_window_resize(edge);
        })
    };
    use CursorStyle::{ResizeLeftRight as Across, ResizeUpDown as Down};
    use CursorStyle::{ResizeUpLeftDownRight as Falls, ResizeUpRightDownLeft as Rises};
    let all = div()
        .absolute()
        .inset_0()
        .child(strip(0, "w", Across).left_0().top(c).bottom(c).w(g))
        .child(strip(1, "e", Across).right_0().top(c).bottom(c).w(g))
        .child(strip(2, "n", Down).top_0().left(c).right(c).h(g))
        .child(strip(3, "s", Down).bottom_0().left(c).right(c).h(g))
        .child(strip(4, "nw", Falls).top_0().left_0().size(c))
        .child(strip(5, "ne", Rises).top_0().right_0().size(c))
        .child(strip(6, "sw", Rises).bottom_0().left_0().size(c))
        .child(strip(7, "se", Falls).bottom_0().right_0().size(c));
    deferred(all).with_priority(usize::MAX)
}
