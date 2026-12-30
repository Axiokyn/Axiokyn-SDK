// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving and resizing the frameless windows through the desktop, which has
//! the mouse from the press on: the engine lets go of it (`MouseTaken`), and
//! the double click on a title bar is told here for the same reason.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::dropped::DropEvent;
use axiokyn_base::maths::hypot;
use gui::Handle;
use gui::native::{DesktopWindow, Edge, Event, Finger};
use gui::platform::{MouseButton, WindowEvent};

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// So far (logical) from where it was pressed, it is a drag and no click.
const DRAG: f32 = 4.0;

/// The title bar that was pressed. There is one mouse.
#[derive(Clone, Copy, Default)]
struct Press {
    /// Since when, for the double click. None once the window was dragged:
    /// taking it a bit at a time is no double click.
    last: Option<Instant>,
    /// Where the mouse went down.
    at: (f32, f32),
    /// It is still down, and the window has not been given to the desktop.
    held: bool,
}

impl Press {
    /// Whether it is the second one of a double click.
    fn down(&mut self, now: Instant) -> bool {
        let double = self.last.take().is_some_and(|t| now.duration_since(t) < DOUBLE_CLICK);
        self.held = !double;
        if !double {
            self.last = Some(now);
        }
        double
    }

    /// Whether it goes far enough to take the window along (once).
    fn moved(&mut self, to: (f32, f32)) -> bool {
        let drags = self.held && hypot(to.0 - self.at.0, to.1 - self.at.1) >= DRAG;
        if drags {
            (self.held, self.last) = (false, None);
        }
        drags
    }
}

thread_local! {
    static PRESS: Cell<Press> = const { Cell::new(Press { last: None, at: (0.0, 0.0), held: false }) };
}

fn press<R>(f: impl FnOnce(&mut Press) -> R) -> R {
    PRESS.with(|cell| {
        let mut p = cell.get();
        let r = f(&mut p);
        cell.set(p);
        r
    })
}

/// A press on a title bar: the window goes with the pointer once it moves
/// ([`follow`] sees it). True when it is the second press of a double click
/// (the caller maximizes instead).
///
/// Not from the press on: the desktop has the window by then, and a click, or
/// a hand that rests on it, is a move to it (KWin snaps, and maximizes).
pub fn start_move<C: Handle + 'static>(component: &C) -> bool {
    let double = press(|p| p.down(Instant::now()));
    if double {
        release_later(component);
    }
    double
}

/// Lets go of what is still pressed, outside, so that nothing is clicked (on
/// the next turn of the event loop, once the press has been handled).
fn release_later<C: Handle + 'static>(component: &C) {
    let weak = component.weak();
    gui::Timer::once(Duration::ZERO, move || {
        if let Some(c) = weak.upgrade() {
            let outside = gui::LogicalPosition::new(-1.0, -1.0);
            c.window().tell_event(WindowEvent::MouseReleased { position: outside, button: MouseButton::Left });
            c.window().tell_event(WindowEvent::MouseLeft);
        }
    });
}

/// The minimize button: asked of the desktop every time. A "minimized" flag
/// of our own is one that Wayland never clears (a window restored from the
/// taskbar says nothing), so a second `set_minimized(true)` was a no-op and
/// the button stopped working.
pub fn minimize<C: Handle + 'static>(component: &C) {
    component.window().with_desktop_window(|w| w.set_minimized(true));
}

/// The desktop's own menu for the window (above the others, to another
/// desktop…), at a place of it: for a right press on its title bar.
pub fn show_menu<C: Handle + 'static>(component: &C, x: f32, y: f32) {
    let scale = component.window().scale_factor();
    component.window().with_desktop_window(|w| w.show_menu([x, y].map(|v| f64::from(v * scale))));
}

/// A press on an edge or a corner ("n", "se"…): the window resizes.
pub fn start_resize<C: Handle + 'static>(component: &C, edge: &str) {
    let edge = match edge {
        "n" => Edge::Top,
        "s" => Edge::Bottom,
        "e" => Edge::Right,
        "w" => Edge::Left,
        "ne" => Edge::TopRight,
        "nw" => Edge::TopLeft,
        "se" => Edge::BottomRight,
        _ => Edge::BottomLeft,
    };
    component.window().with_desktop_window(|w| w.drag_edge(edge));
}

/// What happens to a window that the design does not hear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Happened {
    /// It has another size; whether it is maximized, whoever maximized it (the
    /// desktop too: a drag off the top, a shortcut).
    Resized { maximized: bool },
    /// A press of a mouse button, in logical window coordinates, once the
    /// engine has handled it.
    Pressed(f32, f32),
    /// The screen's scale is another one.
    Scaled,
    /// The files that went with the mouse were let go of; whether somebody
    /// took them.
    Taken(bool),
}

/// Tells `f` what happens to the window, each on the next turn of the event
/// loop (the window is borrowed meanwhile).
pub fn follow<C: Handle + 'static>(component: &C, f: impl Fn(&C, Happened) + 'static) {
    let weak = component.weak();
    let f = std::rc::Rc::new(f);
    let cursor = Cell::new((0.0f32, 0.0f32));
    component.window().on_desktop_event(move |window, event| {
        let tell = |what: Happened| {
            let (weak, f) = (weak.clone(), f.clone());
            gui::Timer::once(Duration::ZERO, move || {
                let Some(c) = weak.upgrade() else { return };
                let what = match what {
                    Happened::Resized { .. } => match c.window().with_desktop_window(|w| w.is_maximized()) {
                        Some(maximized) => Happened::Resized { maximized },
                        None => return,
                    },
                    other => other,
                };
                f(&c, what);
            });
        };
        let unit = |[x, y]: [f64; 2]| {
            let scale = window.scale_factor();
            (x as f32 / scale, y as f32 / scale)
        };
        let moved = |to: (f32, f32)| {
            if press(|p| p.moved(to)) {
                let weak = weak.clone();
                gui::Timer::once(Duration::ZERO, move || {
                    if let Some(c) = weak.upgrade() {
                        c.window().with_desktop_window(|w| w.drag());
                    }
                });
            }
        };
        match event {
            Event::Resized(_) => tell(Happened::Resized { maximized: false }),
            Event::Scaled(_) => tell(Happened::Scaled),
            Event::MouseMoved(at) => {
                cursor.set(unit(*at));
                moved(cursor.get());
            }
            Event::Mouse { down: true, .. } => {
                let (x, y) = cursor.get();
                // (The title bar hears of it after this.)
                press(|p| (p.at, p.held) = ((x, y), false));
                tell(Happened::Pressed(x, y));
            }
            Event::Touch { what: Finger::Down, at, .. } => press(|p| (p.at, p.held) = (unit(*at), false)),
            Event::Touch { what: Finger::Moved, at, .. } => moved(unit(*at)),
            Event::Mouse { down: false, .. } | Event::Touch { .. } | Event::MouseTaken => press(|p| p.held = false),
            Event::FilesTaken(taken) => tell(Happened::Taken(*taken)),
            Event::FilesOver(files) => crate::dropped::tell(DropEvent::Hover(files.clone())),
            Event::FilesLeft => crate::dropped::tell(DropEvent::Left),
            Event::FilesDropped(files) => crate::dropped::tell(DropEvent::Dropped(files.clone())),
            _ => {}
        }
        gui::native::AfterApp::GoOn
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_goes_with_the_mouse_once_it_moves() {
        let now = Instant::now();
        let mut p = Press { at: (50.0, 10.0), ..Press::default() };
        assert!(!p.moved((90.0, 10.0)), "nothing is pressed");
        assert!(!p.down(now));
        assert!(!p.moved((52.0, 11.0)), "a hand that rests");
        assert!(p.moved((50.0, 5.0)));
        assert!(!p.moved((50.0, 0.0)), "the desktop has it already");
        // Again and again, a bit at a time.
        assert!(!p.down(now + Duration::from_millis(200)), "it was moved in between");
    }

    #[test]
    fn two_clicks_are_a_double_click() {
        let now = Instant::now();
        let ms = |n| now + Duration::from_millis(n);
        let mut p = Press::default();
        assert!(!p.down(ms(0)) && p.down(ms(200)));
        assert!(!p.held, "it is maximized: it does not go anywhere");
        assert!(!p.down(ms(300)), "a third one is the first of the next");
        assert!(!p.down(ms(900)), "too late");
    }
}
