//! A value between two, chosen by dragging or with the keys.

use super::Theme;
use crate::app::{App, Context, Entity, EventEmitter};
use crate::element::{AnyElement, ElementId, InteractiveElement, IntoElement, ParentElement, canvas, div, later};
use crate::events::{FocusHandle, KeyDownEvent, MouseButton};
use crate::geometry::px;
use crate::style::{StyleRefinement, Styled};
use crate::{FluentBuilder, SharedString, Window, relative, transparent_black};
use std::cell::Cell;
use std::rc::Rc;

const THUMB: f32 = 16.0;
/// What is around the thumb under the mouse, or when it has the keys.
const RING: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SliderValue(f32);

impl SliderValue {
    pub fn start(self) -> f32 {
        self.0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SliderEvent {
    Change(SliderValue),
    /// It was let go of.
    Release(SliderValue),
}

pub struct SliderState {
    least: f32,
    most: f32,
    step: f32,
    value: f32,
    held: bool,
    focus: Option<FocusHandle>,
    /// Where it starts in the window, and how wide it is.
    place: Rc<Cell<[f32; 2]>>,
}

impl EventEmitter<SliderEvent> for SliderState {}

impl Default for SliderState {
    fn default() -> Self {
        Self::new()
    }
}

impl SliderState {
    pub fn new() -> Self {
        Self { least: 0.0, most: 100.0, step: 1.0, value: 0.0, held: false, focus: None, place: Rc::default() }
    }
    pub fn min(mut self, v: f32) -> Self {
        self.least = v;
        self
    }
    pub fn max(mut self, v: f32) -> Self {
        self.most = v;
        self
    }
    pub fn step(mut self, v: f32) -> Self {
        self.step = v;
        self
    }
    pub fn default_value(mut self, v: f32) -> Self {
        self.value = v.max(self.least).min(self.most);
        self
    }
    pub fn value(&self) -> SliderValue {
        SliderValue(self.value)
    }
    pub fn set_value(&mut self, v: f32, _: &mut crate::Window, cx: &mut Context<Self>) {
        self.value = v.max(self.least).min(self.most);
        cx.notify();
    }

    /// The part of the way it is at.
    fn part(&self) -> f32 {
        let all = self.most - self.least;
        if all > 0.0 { ((self.value - self.least) / all).clamp(0.0, 1.0) } else { 0.0 }
    }
    /// The mouse is there, across the window.
    fn drag(&mut self, x: f32, cx: &mut Context<Self>) {
        let [from, wide] = self.place.get();
        if wide <= 0.0 {
            return;
        }
        let v = self.least + ((x - from) / wide).clamp(0.0, 1.0) * (self.most - self.least);
        self.change(if self.step > 0.0 { (v / self.step).round() * self.step } else { v }, cx);
    }
    /// Whether it was another one.
    fn change(&mut self, v: f32, cx: &mut Context<Self>) -> bool {
        let v = v.max(self.least).min(self.most);
        let other = v != self.value;
        if other {
            self.value = v;
            cx.emit(SliderEvent::Change(SliderValue(v)));
            cx.notify();
        }
        other
    }
    /// `false` if that key does nothing here.
    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = &e.keystroke.modifiers;
        if m.control || m.alt || m.shift || m.platform {
            return false;
        }
        let all = self.most - self.least;
        let step = if self.step > 0.0 { self.step } else { all / 100.0 };
        let by = match e.keystroke.key.as_str() {
            "right" | "up" => step,
            "left" | "down" => -step,
            "pageup" => step * 10.0,
            "pagedown" => step * -10.0,
            "home" => -all,
            "end" => all,
            _ => return false,
        };
        if self.change(self.value + by, cx) {
            cx.emit(SliderEvent::Release(SliderValue(self.value)));
        }
        true
    }
    fn release(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.held) {
            cx.emit(SliderEvent::Release(SliderValue(self.value)));
            cx.notify();
        }
    }
}

/// `bg` is the colour of the way, and `text_color` the one of what is dragged.
pub struct Slider {
    state: Entity<SliderState>,
    style: StyleRefinement,
}

impl Slider {
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self { state: state.clone(), style: StyleRefinement::default() }
    }
    /// What it is, for who does not see it.
    pub fn accessibility_label(self, _: impl Into<SharedString>) -> Self {
        self
    }

    fn build(self, w: &mut Window, cx: &mut App) -> AnyElement {
        let focus = self.state.update(cx, |s, cx| s.focus.get_or_insert_with(|| cx.focus_handle()).clone());
        let c = Theme::global(cx).colors.clone();
        let way = self.style.background.unwrap_or_else(|| c.primary.into());
        let thumb = self.style.text.color.unwrap_or(c.background);
        let s = self.state.read(cx);
        let (part, place) = (s.part(), s.place.clone());
        let lit = s.held || focus.is_focused(w);
        let ring = c.ring.opacity(0.5);
        let (down, drag, up, out) = (self.state.clone(), self.state.clone(), self.state.clone(), self.state.clone());
        let (keys, mine) = (self.state.clone(), focus.clone());
        div()
            .id(ElementId::View(self.state.entity_id()))
            .relative()
            .w_full()
            .h(px(24.0))
            .flex()
            .items_center()
            .track_focus(&focus)
            .tab_stop(true)
            .on_key_down(move |e, _, cx| {
                if keys.update(cx, |s, cx| s.key(e, cx)) {
                    cx.stop_propagation();
                }
            })
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                cx.stop_propagation();
                mine.focus(w, cx);
                down.update(cx, |s, cx| {
                    s.held = true;
                    s.drag(e.position.x.0, cx);
                });
            })
            .on_drag_move(move |e, _, cx| drag.update(cx, |s, cx| s.drag(e.event.position.x.0, cx)))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |s, cx| s.release(cx)))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| out.update(cx, |s, cx| s.release(cx)))
            .child(canvas(move |b, _, _| place.set([b.left().0, b.size.width.0]), |_, _, _, _| {}).absolute().inset_0())
            .child(div().w_full().h(px(6.0)).rounded_full().bg(way.clone()).opacity(0.2))
            .child(div().absolute().left_0().top(px(9.0)).h(px(6.0)).w(relative(part)).rounded_full().bg(way.clone()))
            .child(
                div()
                    .absolute()
                    .top(px(12.0 - THUMB / 2.0))
                    .left(relative(part))
                    .ml(px(-THUMB / 2.0))
                    .size(px(THUMB))
                    .group("thumb")
                    .child(
                        div()
                            .absolute()
                            .inset(px(-RING))
                            .rounded_full()
                            .border(px(RING))
                            .border_color(if lit { ring } else { transparent_black() })
                            .when(!lit, |d| d.group_hover("thumb", |s| s.border_color(ring))),
                    )
                    .child(
                        // The line around it is half of the colour of the way.
                        div().relative().size_full().rounded_full().bg(thumb).child(
                            div().absolute().inset_0().rounded_full().border_1().border_color(way.first()).opacity(0.5),
                        ),
                    ),
            )
            .into_any_element()
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
impl IntoElement for Slider {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w, cx| self.build(w, cx))
    }
}
