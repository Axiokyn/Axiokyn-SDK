//! The frames the processor paints, in memory the desktop sees too.

use super::window::Window;
use crate::draw::Region;
use crate::native::sys::Shared;
use axiokyn_base::wayland::protocol::*;
use std::cell::Cell;
use std::os::fd::AsFd;
use std::rc::Rc;

/// The memory of a frame, larger than it if it was made smaller.
struct Buffer {
    shared: Shared,
    pool: WlShmPool,
    it: WlBuffer,
    size: [u32; 2],
    /// The desktop is reading it.
    busy: Rc<Cell<bool>>,
    /// How many frames ago it was shown; 0 if there is nothing in it.
    age: usize,
}

impl Buffer {
    fn new(shm: WlShm, size: [u32; 2]) -> Result<Self, String> {
        let shared = Shared::new(c"a window", bytes(size)?).map_err(|e| format!("no room for a frame: {e}"))?;
        let pool = shm.create_pool(shared.file().as_fd(), shared.size() as i32);
        let busy = Rc::default();
        Ok(Self { it: cut(pool, size, &busy), pool, shared, size, busy, age: 0 })
    }

    /// The same memory with another size, if there is enough.
    fn resize(&mut self, size: [u32; 2]) -> bool {
        if self.size == size {
            return true;
        }
        let Ok(needs) = bytes(size) else { return false };
        // Neither more than one of that size takes: a window that stops being the whole screen gives
        // the memory of it back.
        if needs != self.shared.size() {
            return false;
        }
        self.it.destroy();
        self.it = cut(self.pool, size, &self.busy);
        (self.size, self.age) = (size, 0);
        true
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.it.destroy();
        self.pool.destroy();
    }
}

/// With room to grow: a window that is being made larger does not need new
/// memory every time.
fn bytes([w, h]: [u32; 2]) -> Result<usize, String> {
    let all = (w as usize * h as usize * 4).next_power_of_two();
    // The protocol counts them with 32 bits.
    if all < 1 << 31 { Ok(all) } else { Err(format!("a window of {w} by {h}")) }
}

fn cut(pool: WlShmPool, [w, h]: [u32; 2], busy: &Rc<Cell<bool>>) -> WlBuffer {
    // Blue, green, red and how opaque, already multiplied.
    const ARGB: u32 = 0;
    let b = pool.create_buffer(0, w as i32, h as i32, w as i32 * 4, ARGB);
    let busy = busy.clone();
    b.listen(move |WlBufferEvent::Release| busy.set(false));
    b
}

pub struct Memory {
    /// The one that is being painted is the first one.
    buffers: Vec<Buffer>,
    window: Rc<Window>,
}

impl Memory {
    #[allow(clippy::unnecessary_wraps)]
    pub fn new(window: &Rc<Window>) -> Result<Self, String> {
        Ok(Self { window: window.clone(), buffers: Vec::new() })
    }

    pub fn frame(&mut self, size: [u32; 2]) -> Result<(&mut [u32], usize), String> {
        // The newest one there is: less of it has to be painted again.
        let free = self.buffers.iter().enumerate().filter(|(_, b)| !b.busy.get());
        let best = free.min_by_key(|(_, b)| if b.size == size && b.age > 0 { b.age } else { usize::MAX });
        let i = match best.map(|(i, _)| i) {
            Some(i) if self.buffers[i].resize(size) => i,
            old => {
                let b = Buffer::new(self.window.desktop.shm, size)?;
                old.into_iter().for_each(|i| drop(self.buffers.remove(i)));
                self.buffers.push(b);
                self.buffers.len() - 1
            }
        };
        self.buffers.swap(0, i);
        // Two are enough; a third one only comes when the desktop is slow. Nor do those of when the
        // window was another size stay: with one that is free every time, they would never be used.
        let (mut left, room) = (3, self.buffers[0].shared.size());
        self.buffers.retain(|b| {
            left -= i32::from(!b.busy.get());
            b.busy.get() || left > 0 && b.shared.size() == room
        });
        let b = &mut self.buffers[0];
        Ok((b.shared.pixels(size[0] as usize * size[1] as usize), b.age))
    }

    #[allow(clippy::unnecessary_wraps)]
    pub fn show(&mut self, changed: &Region) -> Result<(), String> {
        let (new, old) = self.buffers.split_at_mut(1);
        let (b, s) = (&mut new[0], self.window.surface);
        old.iter_mut().filter(|b| b.age > 0).for_each(|b| b.age += 1);
        b.age = 1;
        b.busy.set(true);
        s.attach(Some(b.it), 0, 0);
        if s.0.version() >= 4 {
            changed.areas().iter().for_each(|r| s.damage_buffer(r.x0, r.y0, r.width(), r.height()));
        } else {
            s.damage(0, 0, i32::MAX, i32::MAX);
        }
        s.commit();
        self.window.desktop.display.flush().map(|_| ())
    }
}
