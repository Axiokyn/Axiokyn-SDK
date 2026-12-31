//! A window whose content is not in a design: some code of the app says what it
//! shows, one frame at a time, and hears the mouse and the keys before the
//! elements do. `crates/view` is one.

use crate::input::Key;
use crate::pointer::Event;
use crate::window::Window;
use std::rc::Rc;

pub trait Author {
    /// A frame is about to be made: what changed can still go into it.
    fn frame(&self, w: &Rc<Window>);
    /// The mouse did something. `true` if it is not for the elements.
    fn mouse(&self, w: &Rc<Window>, e: &Event) -> bool;
    /// The same with a key, pressed or let go.
    fn key(&self, w: &Rc<Window>, k: &Key, pressed: bool) -> bool;
    /// It is the one in use or not any more, or the desktop has other colours.
    fn news(&self, _: &Rc<Window>) {}
}

impl Window {
    pub fn set_author(&self, a: Rc<dyn Author>) {
        *self.author.borrow_mut() = Some(a);
    }
    pub fn author(&self) -> Option<Rc<dyn Author>> {
        self.author.borrow().clone()
    }

    pub(crate) fn tell_author(&self) {
        if let (Some(a), Some(me)) = (self.author(), self.me()) {
            a.news(&me);
        }
    }

    /// The author has something new to show: it is asked for as soon as the
    /// desktop is ready for a frame.
    pub fn ask_frame(&self) {
        self.asked.set(true);
    }
}
