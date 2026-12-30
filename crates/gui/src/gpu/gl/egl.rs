//! OpenGL ES on the windows of Wayland and X11, and without a window.

use crate::draw::Region;
use crate::gpu::{CardError, Desktop, Place};
use axiokyn_base::functions;
use axiokyn_base::library::Library;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;

/// The first line of the programs.
pub const VERSION: &str = "#version 300 es";

type P = *mut c_void;

functions! {
    struct Egl {
        fn bind_api as "eglBindAPI"(u32) -> u32;
        fn choose_config as "eglChooseConfig"(P, *const i32, *mut P, i32, *mut i32) -> u32;
        fn create_context as "eglCreateContext"(P, P, P, *const i32) -> P;
        fn create_window_surface as "eglCreateWindowSurface"(P, P, P, *const i32) -> P;
        fn destroy_context as "eglDestroyContext"(P, P) -> u32;
        fn destroy_surface as "eglDestroySurface"(P, P) -> u32;
        fn get_config as "eglGetConfigAttrib"(P, P, i32, *mut i32) -> u32;
        fn get_error as "eglGetError"() -> i32;
        fn get_proc as "eglGetProcAddress"(*const c_char) -> P;
        fn initialize as "eglInitialize"(P, *mut i32, *mut i32) -> u32;
        fn make_current as "eglMakeCurrent"(P, P, P, P) -> u32;
        fn query_string as "eglQueryString"(P, i32) -> *const c_char;
        fn swap_buffers as "eglSwapBuffers"(P, P) -> u32;
        fn swap_interval as "eglSwapInterval"(P, i32) -> u32;
        fn terminate as "eglTerminate"(P) -> u32;
    }
}

functions! {
    struct WaylandEgl {
        fn create as "wl_egl_window_create"(P, i32, i32) -> P;
        fn destroy as "wl_egl_window_destroy"(P);
        fn resize as "wl_egl_window_resize"(P, i32, i32, i32, i32);
    }
}

type GetPlatformDisplay = unsafe extern "system" fn(u32, P, *const i32) -> P;
type QueryDevices = unsafe extern "system" fn(i32, *mut P, *mut i32) -> u32;
type SwapWithDamage = unsafe extern "system" fn(P, P, *const i32, i32) -> u32;

const EXTENSIONS: i32 = 0x3055;
const NONE: i32 = 0x3038;
const WAYLAND: u32 = 0x31d8;
const X11: u32 = 0x31d5;
const DEVICE: u32 = 0x313f;
const SURFACELESS: u32 = 0x31dd;
const OPENGL_ES: u32 = 0x30a0;

pub struct Link {
    egl: Egl,
    wayland: Option<WaylandEgl>,
    display: P,
    config: P,
    context: P,
    damage: Option<SwapWithDamage>,
}

pub struct Surface {
    surface: P,
    /// The window as EGL wants it, on Wayland, and its size.
    window: P,
    wayland: Option<WaylandEgl>,
    size: [i32; 2],
}

fn words(p: *const c_char) -> String {
    // SAFETY: a text of the driver, that ends in zero, or nothing.
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

impl Egl {
    fn error(&self, what: &str) -> CardError {
        // SAFETY: it only asks for a number.
        format!("EGL: {what} ({:#x})", unsafe { (self.get_error)() }).into()
    }

    /// A function of an extension.
    fn extra(&self, name: &CStr) -> Option<P> {
        // SAFETY: a name that ends in zero.
        let p = unsafe { (self.get_proc)(name.as_ptr()) };
        (!p.is_null()).then_some(p)
    }

    /// The displays there are for a desktop, the best one first.
    fn displays(&self, desktop: Desktop) -> Vec<P> {
        // SAFETY: these are the types they have in the extensions.
        let get: Option<GetPlatformDisplay> = [c"eglGetPlatformDisplay", c"eglGetPlatformDisplayEXT"]
            .iter()
            .find_map(|n| self.extra(n))
            .map(|p| unsafe { std::mem::transmute(p) });
        let Some(get) = get else { return Vec::new() };
        // SAFETY: the pointers are the ones of the desktop, which is alive.
        let of = |kind: u32, native: P| unsafe { get(kind, native, std::ptr::null()) };
        let mut all = Vec::new();
        match desktop {
            Desktop::Wayland(d) => all.push(of(WAYLAND, d)),
            Desktop::X11(d) => all.push(of(X11, d)),
            Desktop::Windows => {}
            Desktop::None => {
                // SAFETY: without a display it is what EGL has by itself.
                let known = words(unsafe { (self.query_string)(null_mut(), EXTENSIONS) });
                let query = self.extra(c"eglQueryDevicesEXT").filter(|_| known.contains("EGL_EXT_platform_device"));
                if let Some(query) = query {
                    let mut devices = [null_mut(); 16];
                    let mut n = 0;
                    // SAFETY: it writes at most sixteen.
                    unsafe {
                        let query: QueryDevices = std::mem::transmute(query);
                        query(16, devices.as_mut_ptr(), &mut n);
                    }
                    all.extend(devices.iter().take(n.max(0) as usize).map(|d| of(DEVICE, *d)));
                }
                if known.contains("EGL_MESA_platform_surfaceless") {
                    all.push(of(SURFACELESS, null_mut()));
                }
            }
        }
        all.retain(|d| !d.is_null());
        all
    }

    /// Eight bits of each colour and of alpha; on X11, the visual of the window.
    fn config(&self, display: P, place: Place) -> Option<P> {
        let window = if place == Place::None { 0 } else { 4 };
        let want = [0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3033, window, 0x3040, 0x40, NONE];
        let mut all = [null_mut(); 256];
        let mut n = 0;
        // SAFETY: the list ends in NONE and there is a place for 256.
        if unsafe { (self.choose_config)(display, want.as_ptr(), all.as_mut_ptr(), 256, &mut n) } == 0 {
            return None;
        }
        let get = |c: P, name: i32| {
            let mut v = 0;
            // SAFETY: it writes a number.
            unsafe { (self.get_config)(display, c, name, &mut v) };
            v
        };
        let mut all = all.into_iter().take(n.max(0) as usize);
        all.find(|&c| {
            [0x3024, 0x3023, 0x3022, 0x3021].iter().all(|&i| get(c, i) == 8)
                && match place {
                    Place::X11(_, visual) => get(c, 0x302e) as u32 == visual,
                    _ => true,
                }
        })
    }
}

impl Link {
    pub fn new(desktop: Desktop, place: Place) -> Result<Self, CardError> {
        let library = Library::open(&["libEGL.so.1", "libEGL.so"]).ok_or("there is no EGL")?;
        let egl = Egl::load(|n| library.find(n)).map_err(|n| format!("EGL has no {n}"))?;
        let wayland = match desktop {
            Desktop::Wayland(_) => {
                let l =
                    Library::open(&["libwayland-egl.so.1", "libwayland-egl.so"]).ok_or("there is no wayland-egl")?;
                Some(WaylandEgl::load(|n| l.find(n)).map_err(|n| format!("wayland-egl has no {n}"))?)
            }
            _ => None,
        };
        let mut error = CardError::from("EGL: there is no display");
        for display in egl.displays(desktop) {
            match Self::on(egl, wayland, display, place) {
                Ok(l) => return Ok(l),
                Err(e) => error = e,
            }
        }
        Err(error)
    }

    fn on(egl: Egl, wayland: Option<WaylandEgl>, display: P, place: Place) -> Result<Self, CardError> {
        // SAFETY: the display is one EGL gave; the lists end in NONE.
        unsafe {
            if (egl.initialize)(display, null_mut(), null_mut()) == 0 {
                return Err(egl.error("the display does not work"));
            }
            let has = words((egl.query_string)(display, EXTENSIONS));
            let damage = [
                ("EGL_KHR_swap_buffers_with_damage", c"eglSwapBuffersWithDamageKHR"),
                ("EGL_EXT_swap_buffers_with_damage", c"eglSwapBuffersWithDamageEXT"),
            ];
            let damage = damage.iter().filter(|d| has.contains(d.0)).find_map(|d| egl.extra(d.1));
            let mut link = Self {
                egl,
                wayland,
                display,
                config: null_mut(),
                context: null_mut(),
                damage: damage.map(|p| std::mem::transmute::<P, SwapWithDamage>(p)),
            };
            if !has.contains("EGL_KHR_surfaceless_context") {
                return Err("EGL: it needs a window to start".into());
            }
            link.config = egl.config(display, place).ok_or_else(|| egl.error("no colours for the window"))?;
            (egl.bind_api)(OPENGL_ES);
            let version = [0x3098, 3, NONE];
            link.context = (egl.create_context)(display, link.config, null_mut(), version.as_ptr());
            if link.context.is_null() {
                return Err(egl.error("no OpenGL ES 3"));
            }
            link.enter(None)?;
            Ok(link)
        }
    }

    pub fn find(&self, name: &CStr) -> Option<*mut c_void> {
        self.egl.extra(name)
    }

    pub fn enter(&self, s: Option<&Surface>) -> Result<(), CardError> {
        let to = s.map_or(null_mut(), |s| s.surface);
        // SAFETY: all of them are alive.
        unsafe {
            if (self.egl.make_current)(self.display, to, to, self.context) == 0 {
                return Err(self.egl.error("the window cannot be painted"));
            }
            if s.is_some() {
                // The host already waits for the desktop.
                (self.egl.swap_interval)(self.display, 0);
            }
        }
        Ok(())
    }

    pub fn surface(&self, place: Place, size: [i32; 2]) -> Result<Option<Surface>, CardError> {
        let mut s = Surface { surface: null_mut(), window: null_mut(), wayland: self.wayland, size };
        let native = match (place, &self.wayland) {
            (Place::Wayland(w), Some(l)) => {
                // SAFETY: the surface is alive, and outlives this.
                s.window = unsafe { (l.create)(w, size[0], size[1]) };
                s.window
            }
            (Place::X11(w, _), None) => w as usize as P,
            (Place::None, _) => return Ok(None),
            _ => return Err("EGL: it is a window of something else".into()),
        };
        // SAFETY: a window of the kind the display has.
        s.surface = unsafe { (self.egl.create_window_surface)(self.display, self.config, native, std::ptr::null()) };
        if s.surface.is_null() {
            let e = self.egl.error("the window cannot be used");
            self.close(s);
            return Err(e);
        }
        Ok(Some(s))
    }

    pub fn close(&self, s: Surface) {
        // SAFETY: nobody uses it after this, and it stops being the current one.
        unsafe {
            (self.egl.make_current)(self.display, null_mut(), null_mut(), self.context);
            if !s.surface.is_null() {
                (self.egl.destroy_surface)(self.display, s.surface);
            }
            if let Some(l) = s.wayland.filter(|_| !s.window.is_null()) {
                (l.destroy)(s.window);
            }
        }
    }

    /// `height`: of the window, as the lines are counted from below.
    pub fn show(&self, s: &Surface, damage: &Region, height: i32) -> Result<(), CardError> {
        let rects: Vec<i32> =
            damage.areas().iter().flat_map(|r| [r.x0, height - r.y1, r.width(), r.height()]).collect();
        // SAFETY: four numbers for each area.
        let ok = unsafe {
            match self.damage {
                Some(f) if !rects.is_empty() => f(self.display, s.surface, rects.as_ptr(), rects.len() as i32 / 4),
                _ => (self.egl.swap_buffers)(self.display, s.surface),
            }
        };
        if ok == 0 { Err(self.egl.error("the window was not shown")) } else { Ok(()) }
    }
}

impl Surface {
    pub fn resize(&mut self, size: [i32; 2]) {
        if let Some(l) = self.wayland.filter(|_| self.size != size) {
            // SAFETY: the window is alive.
            unsafe { (l.resize)(self.window, size[0], size[1], 0, 0) };
            self.size = size;
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: the last one that uses the display.
        unsafe {
            (self.egl.make_current)(self.display, null_mut(), null_mut(), null_mut());
            if !self.context.is_null() {
                (self.egl.destroy_context)(self.display, self.context);
            }
            (self.egl.terminate)(self.display);
        }
    }
}
