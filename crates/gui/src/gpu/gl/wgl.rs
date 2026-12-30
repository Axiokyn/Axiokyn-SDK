//! OpenGL on the windows of Windows.

use crate::draw::Region;
use crate::gpu::{CardError, Desktop, Place};
use axiokyn_base::functions;
use axiokyn_base::library::Library;
use std::ffi::{CStr, c_char, c_void};

/// The first line of the programs.
pub const VERSION: &str = "#version 330 core";

type P = *mut c_void;

functions! {
    struct Wgl {
        fn create_context as "wglCreateContext"(P) -> P;
        fn delete_context as "wglDeleteContext"(P) -> i32;
        fn get_proc as "wglGetProcAddress"(*const c_char) -> P;
        fn make_current as "wglMakeCurrent"(P, P) -> i32;
    }
}

/// `PIXELFORMATDESCRIPTOR`.
#[repr(C)]
#[derive(Default)]
struct PixelFormat {
    size: u16,
    version: u16,
    flags: u32,
    pixel_type: u8,
    color_bits: u8,
    color_shifts: [u8; 6],
    alpha_bits: u8,
    alpha_shift: u8,
    accum: [u8; 5],
    depth_bits: u8,
    stencil_bits: u8,
    aux_buffers: u8,
    layer_type: u8,
    reserved: u8,
    masks: [u32; 3],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn ChoosePixelFormat(dc: P, wanted: *const PixelFormat) -> i32;
    fn SetPixelFormat(dc: P, format: i32, described: *const PixelFormat) -> i32;
    fn SwapBuffers(dc: P) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(window: P) -> P;
    fn ReleaseDC(window: P, dc: P) -> i32;
}

pub struct Surface {
    window: P,
    dc: P,
}

pub struct Link {
    library: Library,
    wgl: Wgl,
    context: P,
    /// The first window: what is current when no other is.
    first: Surface,
}

impl Surface {
    /// A window with the colours OpenGL needs. They can be set only once, and
    /// they stay.
    fn new(place: Place) -> Result<Self, CardError> {
        let Place::Windows(window, _) = place else { return Err("OpenGL needs a window".into()) };
        let wanted = PixelFormat {
            size: size_of::<PixelFormat>() as u16,
            version: 1,
            // Two buffers, on a window, for OpenGL.
            flags: 1 | 4 | 0x20,
            color_bits: 32,
            alpha_bits: 8,
            ..Default::default()
        };
        // SAFETY: the window is alive, and its own device context stays with
        // it until this is dropped.
        unsafe {
            let dc = GetDC(window);
            if dc.is_null() {
                return Err("OpenGL: the window cannot be used".into());
            }
            let s = Self { window, dc };
            let format = ChoosePixelFormat(dc, &wanted);
            if format == 0 || SetPixelFormat(dc, format, &wanted) == 0 {
                return Err("OpenGL: no colours for the window".into());
            }
            Ok(s)
        }
    }

    pub fn resize(&mut self, _: [i32; 2]) {}
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: it was got from that window.
        unsafe { ReleaseDC(self.window, self.dc) };
    }
}

impl Link {
    pub fn new(_: Desktop, place: Place) -> Result<Self, CardError> {
        let first = Surface::new(place)?;
        let library = Library::open(&["opengl32.dll"]).ok_or("there is no OpenGL")?;
        let wgl = Wgl::load(|n| library.find(n)).map_err(|n| format!("OpenGL has no {n}"))?;
        // SAFETY: the window has the colours for it.
        let context = unsafe { (wgl.create_context)(first.dc) };
        if context.is_null() {
            return Err("OpenGL does not start".into());
        }
        let link = Self { library, wgl, context, first };
        link.enter(None)?;
        if let Some(f) = link.find(c"wglSwapIntervalEXT") {
            // SAFETY: the type it has in its extension.
            unsafe { std::mem::transmute::<P, unsafe extern "system" fn(i32) -> i32>(f)(0) };
        }
        Ok(link)
    }

    pub fn find(&self, name: &CStr) -> Option<P> {
        // SAFETY: a name that ends in zero. What it does not have is a small
        // number or -1.
        let p = unsafe { (self.wgl.get_proc)(name.as_ptr()) };
        if (p as isize) > 3 { Some(p) } else { self.library.find(name) }
    }

    pub fn enter(&self, s: Option<&Surface>) -> Result<(), CardError> {
        let dc = s.map_or(self.first.dc, |s| s.dc);
        // SAFETY: both have the same colours.
        let ok = unsafe { (self.wgl.make_current)(dc, self.context) };
        if ok == 0 { Err("OpenGL: the window cannot be painted".into()) } else { Ok(()) }
    }

    pub fn surface(&self, place: Place, _: [i32; 2]) -> Result<Option<Surface>, CardError> {
        match place {
            Place::None => Ok(None),
            _ => Surface::new(place).map(Some),
        }
    }

    pub fn close(&self, s: Surface) {
        let _ = self.enter(None);
        drop(s);
    }

    pub fn show(&self, s: &Surface, _: &Region, _: i32) -> Result<(), CardError> {
        // SAFETY: the window is alive.
        let ok = unsafe { SwapBuffers(s.dc) };
        if ok == 0 { Err("OpenGL: the window was not shown".into()) } else { Ok(()) }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: the last one that uses it.
        unsafe {
            (self.wgl.make_current)(std::ptr::null_mut(), std::ptr::null_mut());
            (self.wgl.delete_context)(self.context);
        }
    }
}
