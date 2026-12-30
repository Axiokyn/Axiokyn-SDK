// SPDX-License-Identifier: GPL-3.0-or-later
//! Files and folders dragged from the file manager onto the window. The app
//! gets one `DropEvent` per hover and per drop, on the interface's thread
//! (`set_handler`); window_drag.rs hears them from the desktop.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// What is dragged over the window, or dropped on it.
#[derive(Clone, Debug, PartialEq)]
pub enum DropEvent {
    /// Something is over the window (its paths; empty while unknown).
    Hover(Vec<PathBuf>),
    /// It left, or the drag was cancelled.
    Left,
    Dropped(Vec<PathBuf>),
}

type Handler = Rc<dyn Fn(DropEvent)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// Who gets the drops, on the interface's thread.
pub fn set_handler(f: impl Fn(DropEvent) + 'static) {
    HANDLER.with(|h| *h.borrow_mut() = Some(Rc::new(f)));
}

/// On the next turn of the event loop: the window is borrowed meanwhile, and
/// the handler may open a dialog or set models.
pub(crate) fn tell(event: DropEvent) {
    if let Some(h) = HANDLER.with(|h| h.borrow().clone()) {
        gui::Timer::once(Duration::ZERO, move || h(event));
    }
}
