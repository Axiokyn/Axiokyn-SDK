//! The pixels of a window, painted by the processor: a picture in memory that
//! GDI copies to the window.

use super::State;
use super::sys::{DeleteObject, GetDC, P, ReleaseDC};
use crate::draw::Region;
use axiokyn_base::win::error;
use std::ptr::{NonNull, null_mut};
use std::rc::Rc;

/// BITMAPINFO, without a palette.
#[repr(C)]
struct Info {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    packed: u32,
    rest: [u32; 6],
}

#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: P) -> P;
    fn CreateDIBSection(dc: P, info: *const Info, colours: u32, bits: *mut P, file: P, at: u32) -> P;
    fn SelectObject(dc: P, o: P) -> P;
    fn DeleteDC(dc: P) -> i32;
    fn BitBlt(to: P, x: i32, y: i32, w: i32, h: i32, from: P, x1: i32, y1: i32, how: u32) -> i32;
}

/// A picture of its own place, which GDI can read.
struct Picture {
    dc: P,
    bitmap: P,
    /// What `dc` came with.
    before: P,
    pixels: NonNull<u32>,
    size: [u32; 2],
    shown: bool,
}

impl Picture {
    fn new(window: P, [width, height]: [u32; 2]) -> Result<Self, String> {
        let side = |v: u32| i32::try_from(v).map_err(|_| "a window that large cannot be painted".to_string());
        // The first line is the top one.
        let (size, h) = (size_of::<Info>() as u32 - 4, -side(height)?);
        let info = Info { size, width: side(width)?, height: h, planes: 1, bits: 32, packed: 0, rest: [0; 6] };
        let failed = || format!("no picture of {width}x{height}: {}", error());
        let mut pixels = null_mut();
        // SAFETY: `info` says how the picture is, and where it is comes back
        // in `pixels`; what is made goes in `drop`.
        unsafe {
            let dc = CreateCompatibleDC(window);
            if dc.is_null() {
                return Err(failed());
            }
            let bitmap = CreateDIBSection(dc, &info, 0, &mut pixels, null_mut(), 0);
            let (false, Some(pixels)) = (bitmap.is_null(), NonNull::new(pixels.cast())) else {
                let e = failed();
                DeleteDC(dc);
                return Err(e);
            };
            let before = SelectObject(dc, bitmap);
            Ok(Self { dc, bitmap, before, pixels, size: [width, height], shown: false })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        let [w, h] = self.size.map(|v| v as usize);
        // SAFETY: it has four bytes a pixel and no gap between the lines, and
        // only this reaches it.
        unsafe { std::slice::from_raw_parts_mut(self.pixels.as_ptr(), w * h) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: they were made by `new`, and nobody else has them.
        unsafe {
            SelectObject(self.dc, self.before);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub struct Memory {
    dc: P,
    picture: Option<Picture>,
    /// It lives as long as this.
    window: Rc<State>,
}

impl Memory {
    pub fn new(window: Rc<State>) -> Result<Self, String> {
        // SAFETY: the window is alive.
        let dc = unsafe { GetDC(window.window()) };
        if dc.is_null() {
            return Err(format!("the window cannot be painted: {}", error()));
        }
        Ok(Self { dc, picture: None, window })
    }

    /// The next ones to paint, and how many frames ago what they have was
    /// shown: 0 if they have nothing of use.
    pub fn frame(&mut self, size: [u32; 2]) -> Result<(&mut [u32], usize), String> {
        if self.picture.as_ref().is_none_or(|p| p.size != size) {
            // (The old one goes first: both may not fit.)
            self.picture = None;
            self.picture = Some(Picture::new(self.dc, size)?);
        }
        let p = self.picture.as_mut().ok_or("there is no picture")?;
        let age = usize::from(p.shown);
        Ok((p.pixels(), age))
    }

    /// They go to the window; only this changed since the last ones.
    pub fn show(&mut self, changed: &Region) -> Result<(), String> {
        const AS_IT_IS: u32 = 0x00cc_0020;
        let Some(p) = &mut self.picture else { return Ok(()) };
        for r in changed.areas() {
            // SAFETY: both are alive, and GDI cuts what is outside.
            if unsafe { BitBlt(self.dc, r.x0, r.y0, r.width(), r.height(), p.dc, r.x0, r.y0, AS_IT_IS) } == 0 {
                return Err(error());
            }
        }
        p.shown = true;
        Ok(())
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: it came from this window, which is still alive.
        unsafe { ReleaseDC(self.window.window(), self.dc) };
    }
}
