//! The frames the processor paints. The desktop reads them from the same
//! memory, or they are sent to it if it cannot.

use super::X11;
use super::lib::{P, Segment};
use super::window::Window;
use crate::draw::Region;
use crate::native::sys;
use std::ffi::{c_int, c_uint};
use std::ptr::null_mut;
use std::rc::Rc;

enum Pixels {
    /// What the desktop knows of it has to stay where it is.
    Shared(sys::Segment, Box<Segment>),
    Own(Vec<u32>),
}

/// The memory of a frame, larger than it: a window that is being made larger
/// does not need new memory every time.
struct Buffer {
    desktop: Rc<X11>,
    pixels: Pixels,
    room: usize,
    /// How the library knows the frame in it, and its size.
    image: P,
    size: [u32; 2],
}

impl Buffer {
    fn new(d: &Rc<X11>, count: usize) -> Self {
        let room = count.next_power_of_two();
        let pixels = Self::shared(d, room).unwrap_or_else(|| Pixels::Own(vec![0; room]));
        Self { desktop: d.clone(), pixels, room, image: null_mut(), size: [0; 2] }
    }

    fn shared(d: &X11, room: usize) -> Option<Pixels> {
        let (link, shm) = (&d.link, d.link.l.shm.filter(|_| d.shares.get())?);
        let s = sys::Segment::new(room * 4).ok()?;
        let mut told = Box::new(Segment { id: 0, system: s.id, at: s.at, read_only: 1 });
        let fine = link.goes_well(|| {
            // SAFETY: what it is told of it stays in its box.
            unsafe { (shm.attach)(link.d, &raw mut *told) };
        });
        s.forget();
        // If not, it is on another machine or in another sandbox.
        d.shares.set(fine);
        fine.then(|| Pixels::Shared(s, told))
    }

    /// The same memory with another size, if it is what one of that size takes:
    /// a window that stops being the whole screen gives the memory of it back.
    fn resize(&mut self, size: [u32; 2]) -> bool {
        if self.size == size {
            return true;
        }
        let needs = size[0] as usize * size[1] as usize;
        if needs.next_power_of_two() != self.room {
            return false;
        }
        /// The pixels are given from the first one, a word each.
        const BY_PIXEL: c_int = 2;
        self.forget_image();
        let ([w, h], link) = (size, &self.desktop.link);
        let (visual, depth) = (self.desktop.visual.it, self.desktop.visual.depth as c_uint);
        // SAFETY: the memory is at least as large as it says.
        self.image = unsafe {
            match (&mut self.pixels, link.l.shm) {
                (Pixels::Shared(s, told), Some(shm)) => {
                    (shm.image)(link.d, visual, depth, BY_PIXEL, s.at, &raw mut **told, w, h)
                }
                (Pixels::Shared(..), None) => null_mut(),
                (Pixels::Own(v), _) => {
                    let at = v.as_mut_ptr().cast();
                    (link.l.x.image)(link.d, visual, depth, BY_PIXEL, 0, at, w, h, 32, w as c_int * 4)
                }
            }
        };
        self.size = size;
        !self.image.is_null()
    }

    fn forget_image(&mut self) {
        let old = std::mem::replace(&mut self.image, null_mut());
        if !old.is_null() {
            // SAFETY: only its own words: the pixels are not the library's.
            unsafe { (self.desktop.link.l.x.free)(old) };
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.forget_image();
        let link = &self.desktop.link;
        if let (Pixels::Shared(_, told), Some(shm)) = (&mut self.pixels, link.l.shm) {
            // SAFETY: what was attached; nobody reads it once it is done.
            unsafe { (shm.detach)(link.d, &raw mut **told) };
            link.sync();
        }
    }
}

pub struct Memory {
    window: Rc<Window>,
    buffer: Option<Buffer>,
    /// There is a frame in it, of the size it has.
    shown: bool,
    /// The desktop may still be reading it.
    busy: bool,
    gc: P,
}

impl Memory {
    pub fn new(window: &Rc<Window>) -> Result<Self, String> {
        let link = &window.desktop.link;
        // SAFETY: the window is alive.
        let gc = unsafe { (link.l.x.gc)(link.d, window.x, 0, null_mut()) };
        if gc.is_null() {
            return Err("the X11 desktop does not let anything be painted".into());
        }
        Ok(Self { window: window.clone(), buffer: None, shown: false, busy: false, gc })
    }

    pub fn frame(&mut self, size: [u32; 2]) -> Result<(&mut [u32], usize), String> {
        if std::mem::take(&mut self.busy) {
            self.window.desktop.link.sync();
        }
        self.shown &= self.buffer.as_ref().is_some_and(|b| b.size == size);
        let count = size[0] as usize * size[1] as usize;
        if !self.buffer.as_mut().is_some_and(|b| b.resize(size)) {
            // The old one goes before the new one comes.
            self.buffer = None;
            self.buffer = Some(Buffer::new(&self.window.desktop, count));
        }
        let b = self.buffer.as_mut().ok_or("there is no frame")?;
        if !b.resize(size) {
            return Err(format!("no room for a frame of {} by {}", size[0], size[1]));
        }
        let pixels = match &mut b.pixels {
            Pixels::Shared(s, _) => s.pixels(count),
            Pixels::Own(v) => &mut v[..count],
        };
        Ok((pixels, usize::from(self.shown)))
    }

    pub fn show(&mut self, changed: &Region) -> Result<(), String> {
        let (link, w) = (&self.window.desktop.link, &self.window);
        let b = self.buffer.as_ref().ok_or("there is no frame")?;
        for r in changed.areas() {
            let (x, y, width, height) = (r.x0, r.y0, r.width() as c_uint, r.height() as c_uint);
            // SAFETY: the image has these pixels, and they stay until they
            // are read: `frame` waits for it.
            unsafe {
                match (&b.pixels, link.l.shm) {
                    (Pixels::Shared(..), Some(shm)) => {
                        (shm.put)(link.d, w.x, self.gc, b.image, x, y, x, y, width, height, 0);
                        self.busy = true;
                    }
                    _ => {
                        (link.l.x.put)(link.d, w.x, self.gc, b.image, x, y, x, y, width, height);
                    }
                }
            }
        }
        link.flush();
        self.shown = true;
        Ok(())
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        let link = &self.window.desktop.link;
        // SAFETY: it is of this one only.
        unsafe { (link.l.x.end_gc)(link.d, self.gc) };
    }
}
