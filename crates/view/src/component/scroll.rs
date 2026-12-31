//! The bar of something that scrolls, over its right edge: it is seen while
//! the mouse is there.

use super::Theme;
use crate::app::App;
use crate::element::{
    AnyElement, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Stateful, canvas, div, later,
};
use crate::events::MouseButton;
use crate::geometry::{Bounds, Pixels, px};
use crate::list::Scrollable;
use crate::paint::fill;
use crate::style::Styled;
use crate::window::Window;
use std::cell::Cell;
use std::rc::Rc;

/// Where it hears the mouse, how thick it is, and how far from the edges.
const WIDE: f32 = 14.0;
const THICK: f32 = 6.0;
const AWAY: f32 = 4.0;
const SHORTEST: f32 = 24.0;

/// Put it over what scrolls, as large as it.
pub struct Scrollbar<H> {
    handle: H,
    id: ElementId,
}

impl<H: Scrollable> Scrollbar<H> {
    pub fn vertical(handle: &H) -> Self {
        Self { handle: handle.clone(), id: ElementId::Name("scrollbar".into()) }
    }
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

/// Where the thumb starts and how long it is, in a way this long; `None` if
/// everything is seen.
fn thumb([from, page, whole]: [f32; 3], way: f32) -> Option<[f32; 2]> {
    if whole - page < 1.0 || page <= 0.0 || way <= 0.0 {
        return None;
    }
    let long = (page / whole * way).max(SHORTEST).min(way);
    Some([(from / (whole - page)).clamp(0.0, 1.0) * (way - long), long])
}

/// The place that puts the thumb's start there.
fn place([_, page, whole]: [f32; 3], way: f32, start: f32) -> f32 {
    let long = (page / whole * way).max(SHORTEST).min(way);
    if way > long { (start / (way - long)).clamp(0.0, 1.0) * (whole - page) } else { 0.0 }
}

impl<H: Scrollable> IntoElement for Scrollbar<H> {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w, cx| self.build(w, cx))
    }
}

impl<H: Scrollable> Scrollbar<H> {
    fn build(self, w: &mut Window, cx: &mut App) -> AnyElement {
        let s = Theme::global(cx).style.clone();
        let path = w.path.with(&self.id);
        // How far down the thumb it was taken, while it is.
        let held = w.state::<Rc<Cell<Option<f32>>>>(path);
        let (h, taken) = (self.handle.clone(), held.clone());
        let (moved, going) = (self.handle.clone(), held.clone());
        // Where the way of the thumb starts in the window, and how long it is.
        let way_of = |b: Bounds<Pixels>| (b.top().0 + AWAY, b.size.height.0 - 2.0 * AWAY);
        let known = Rc::new(Cell::new((0.0, 0.0)));
        let at = known.clone();
        let strip = div()
            .id("strip")
            .group("strip")
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(WIDE))
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                let (from, way) = known.get();
                let Some([start, long]) = thumb(h.extent(), way) else { return };
                cx.stop_propagation();
                let y = e.position.y.0 - from;
                let inside = y >= start && y < start + long;
                let grab = if inside { y - start } else { long / 2.0 };
                taken.set(Some(grab));
                if !inside {
                    h.go(place(h.extent(), way, y - grab));
                }
                w.refresh();
            })
            .on_drag_move(move |e, w, _| {
                let (from, way) = way_of(e.bounds);
                if let Some(grab) = going.get() {
                    moved.go(place(moved.extent(), way, e.event.position.y.0 - from - grab));
                    w.refresh();
                }
            });
        let paint = canvas(
            move |b, _, _| at.set(way_of(b)),
            move |b, _, w, _| {
                if w.pressed_button().is_none() {
                    held.set(None);
                }
                let held = held.get().is_some();
                let (from, way) = way_of(b);
                let Some([start, long]) = thumb(self.handle.extent(), way).filter(|_| held || w.is_hot(path)) else {
                    return;
                };
                let over = held || w.mouse_position().x.0 >= b.right().0 - WIDE;
                let color = match (held, over) {
                    (true, _) => s.accent,
                    (_, true) => s.text_dim,
                    _ => s.text_faint,
                };
                let thick = if over { THICK + 2.0 } else { THICK };
                let left = b.right().0 - AWAY - (THICK + thick) / 2.0;
                let place = Bounds::of([left, from + start, thick, long]);
                w.paint_quad(fill(place, color).corner_radii(px(thick / 2.0)));
            },
        );
        let area = div().id(self.id).group("area").relative().size_full();
        area.child(strip).child(paint.absolute().inset_0()).into_any_element()
    }
}

/// Something that shows the bar of what scrolls inside.
pub trait ScrollableElement: ParentElement {
    /// It has to be `relative`, and as large as what scrolls.
    fn vertical_scrollbar<H: Scrollable>(self, handle: &H) -> Self {
        self.child(div().absolute().inset_0().child(Scrollbar::vertical(handle)))
    }
}
impl ScrollableElement for Div {}
impl ScrollableElement for Stateful<Div> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_and_the_place_agree() {
        assert_eq!(thumb([0.0, 100.0, 100.0], 92.0), None);
        for from in [0.0, 50.0, 300.0] {
            let e = [from, 100.0, 400.0];
            let [start, long] = thumb(e, 92.0).expect("there is more than what is seen");
            assert!((SHORTEST..=92.0).contains(&long) && start + long <= 92.0 + 0.01);
            assert!((place(e, 92.0, start) - from).abs() < 0.01);
        }
    }
}
