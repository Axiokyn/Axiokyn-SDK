//! A value between two, chosen by dragging or with the keys.

use super::Theme;
use crate::app::{App, Context, Entity, EventEmitter};
use crate::element::{AnyElement, ElementId, InteractiveElement, IntoElement, ParentElement, canvas, div, later};
use crate::events::{FocusHandle, KeyDownEvent, MouseButton};
use crate::geometry::px;
use crate::style::Styled;
use crate::{FluentBuilder, SharedString, Window, relative};
use std::cell::Cell;
use std::rc::Rc;

const THUMB: f32 = 13.0;
/// How tall what hears the mouse is, and how thick the way.
const TALL: f32 = 22.0;
const WAY: f32 = 6.0;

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
        // (the middle of the thumb goes from half of it to half of it)
        let part = (x - from - THUMB / 2.0) / (wide - THUMB).max(1.0);
        let v = self.least + part.clamp(0.0, 1.0) * (self.most - self.least);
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

pub struct Slider {
    state: Entity<SliderState>,
}

impl Slider {
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self { state: state.clone() }
    }
    /// What it is, for who does not see it.
    pub fn accessibility_label(self, _: impl Into<SharedString>) -> Self {
        self
    }

    fn build(self, w: &mut Window, cx: &mut App) -> AnyElement {
        let focus = self.state.update(cx, |s, cx| s.focus.get_or_insert_with(|| cx.focus_handle()).clone());
        let look = Theme::global(cx).style.clone();
        let s = self.state.read(cx);
        let (part, place, held) = (s.part(), s.place.clone(), s.held);
        let lit = held || focus.is_focused(w);
        let (rest, bright) = (look.slider_fill(lit, true), look.slider_fill(true, true));
        let (thumb, line) = look.slider_knob();
        let side = if held { THUMB + 2.0 } else { THUMB };
        let (down, drag, up, out) = (self.state.clone(), self.state.clone(), self.state.clone(), self.state.clone());
        let (keys, mine) = (self.state.clone(), focus.clone());
        div()
            .id(ElementId::View(self.state.entity_id()))
            .relative()
            .w_full()
            .h(px(TALL))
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
            .group("slider")
            .cursor_pointer()
            .child(canvas(move |b, _, _| place.set([b.left().0, b.size.width.0]), |_, _, _, _| {}).absolute().inset_0())
            .child(div().w_full().h(px(WAY)).rounded_full().bg(look.groove()))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px((TALL - WAY) / 2.0))
                    .h(px(WAY))
                    .w(relative(part))
                    .rounded_full()
                    .bg(rest)
                    .group_hover("slider", move |r| r.bg(bright)),
            )
            .child(
                // (it stays inside: its middle goes from half of it to half of it)
                div().absolute().top_0().bottom_0().left(px(THUMB / 2.0)).right(px(THUMB / 2.0)).child(
                    div()
                        .absolute()
                        .top(px((TALL - side) / 2.0))
                        .left(relative(part))
                        .ml(px(-side / 2.0))
                        .size(px(side))
                        .rounded_full()
                        .bg(thumb)
                        .when_some(line, |d, c| d.border_1().border_color(c)),
                ),
            )
            .into_any_element()
    }
}

impl IntoElement for Slider {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w, cx| self.build(w, cx))
    }
}
