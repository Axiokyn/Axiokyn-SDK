//! Painting with OpenGL ES 3, or OpenGL 3.3 on Windows.
//!
//! Each window has a texture with all it shows; what changed is painted on it
//! and then all of it goes to the window. That way what the desktop does with
//! the buffers does not matter.

#[cfg(not(windows))]
mod egl;
#[cfg(windows)]
mod wgl;

#[cfg(not(windows))]
use egl as link;
#[cfg(windows)]
use wgl as link;

use super::{CardError, Cell, Desktop, Device, Job, List, Place, Store};
use crate::draw::{Pixel, Region};
use axiokyn_base::functions;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};

type E = u32;
type U = u32;
type I = i32;

functions! {
    struct Gl {
        fn active_texture as "glActiveTexture"(E);
        fn attach_shader as "glAttachShader"(U, U);
        fn bind_framebuffer as "glBindFramebuffer"(E, U);
        fn bind_texture as "glBindTexture"(E, U);
        fn bind_vertex_array as "glBindVertexArray"(U);
        fn blend_func as "glBlendFunc"(E, E);
        fn blit_framebuffer as "glBlitFramebuffer"(I, I, I, I, I, I, I, I, U, E);
        fn check_framebuffer as "glCheckFramebufferStatus"(E) -> E;
        fn clear as "glClear"(U);
        fn clear_color as "glClearColor"(f32, f32, f32, f32);
        fn compile_shader as "glCompileShader"(U);
        fn create_program as "glCreateProgram"() -> U;
        fn create_shader as "glCreateShader"(E) -> U;
        fn delete_framebuffers as "glDeleteFramebuffers"(I, *const U);
        fn delete_shader as "glDeleteShader"(U);
        fn delete_textures as "glDeleteTextures"(I, *const U);
        fn disable as "glDisable"(E);
        fn draw_arrays as "glDrawArrays"(E, I, I);
        fn enable as "glEnable"(E);
        fn framebuffer_texture as "glFramebufferTexture2D"(E, E, E, U, I);
        fn gen_framebuffers as "glGenFramebuffers"(I, *mut U);
        fn gen_textures as "glGenTextures"(I, *mut U);
        fn gen_vertex_arrays as "glGenVertexArrays"(I, *mut U);
        fn get_error as "glGetError"() -> E;
        fn get_integer as "glGetIntegerv"(E, *mut I);
        fn get_program as "glGetProgramiv"(U, E, *mut I);
        fn get_program_log as "glGetProgramInfoLog"(U, I, *mut I, *mut c_char);
        fn get_shader as "glGetShaderiv"(U, E, *mut I);
        fn get_shader_log as "glGetShaderInfoLog"(U, I, *mut I, *mut c_char);
        fn get_string as "glGetString"(E) -> *const c_char;
        fn get_uniform as "glGetUniformLocation"(U, *const c_char) -> I;
        fn link_program as "glLinkProgram"(U);
        fn pixel_store as "glPixelStorei"(E, I);
        fn read_pixels as "glReadPixels"(I, I, I, I, E, E, *mut c_void);
        fn scissor as "glScissor"(I, I, I, I);
        fn shader_source as "glShaderSource"(U, I, *const *const c_char, *const I);
        fn tex_image as "glTexImage2D"(E, I, I, I, I, I, E, E, *const c_void);
        fn tex_parameter as "glTexParameteri"(E, E, I);
        fn tex_sub_image as "glTexSubImage2D"(E, I, I, I, I, I, E, E, *const c_void);
        fn uniform_int as "glUniform1i"(I, I);
        fn uniform_vec2 as "glUniform2f"(I, f32, f32);
        fn use_program as "glUseProgram"(U);
        fn viewport as "glViewport"(I, I, I, I);
    }
}

const TEXTURE_2D: E = 0x0de1;
const FRAMEBUFFER: E = 0x8d40;
const READ_FRAMEBUFFER: E = 0x8ca8;
const DRAW_FRAMEBUFFER: E = 0x8ca9;
const COLOR_ATTACHMENT: E = 0x8ce0;
const FRAMEBUFFER_COMPLETE: E = 0x8cd5;
const COLOR_BUFFER: U = 0x4000;
const SCISSOR_TEST: E = 0x0c11;
const BLEND: E = 0x0be2;
const DITHER: E = 0x0bd0;
const ONE: E = 1;
const ONE_MINUS_SRC_ALPHA: E = 0x0303;
const TRIANGLES: E = 4;
const NEAREST: I = 0x2600;
const CLAMP_TO_EDGE: I = 0x812f;
const RGBA: E = 0x1908;
const RED: E = 0x1903;
const RGBA_INTEGER: E = 0x8d99;
const RGBA8: I = 0x8058;
const R8: I = 0x8229;
const RGBA32UI: I = 0x8d70;
const UNSIGNED_BYTE: E = 0x1401;
const UNSIGNED_INT: E = 0x1405;
const TEXTURE0: E = 0x84c0;

/// Cells in a line of their texture, as the program has it.
const LINE: usize = 1024;

struct Surface {
    link: Option<link::Surface>,
    size: [i32; 2],
    texture: U,
    framebuffer: U,
}

pub(crate) struct Card {
    link: link::Link,
    gl: Gl,
    /// The driver: who makes the card and which one.
    name: String,
    store: Store,
    textures: HashMap<u32, U>,
    surfaces: Vec<Option<Surface>>,
    cells: U,
    /// The lines the texture of the cells has.
    lines: usize,
    size_at: I,
    extra_at: I,
    /// The surface the driver has now.
    current: Option<usize>,
}

fn check(ok: bool, what: &str) -> Result<(), CardError> {
    if ok { Ok(()) } else { Err(format!("OpenGL: {what}").into()) }
}

impl Card {
    pub fn new(desktop: Desktop, place: Place) -> Result<Self, CardError> {
        let link = link::Link::new(desktop, place)?;
        let gl = Gl::load(|n| link.find(n)).map_err(|n| format!("OpenGL has no {n}"))?;
        // SAFETY: the link leaves its context current in this thread, and
        // every pointer below lives as long as the call.
        unsafe {
            let text = |e| {
                let p = (gl.get_string)(e);
                if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
            };
            let name = format!("{} ({})", text(0x1f01), text(0x1f02));
            let mut longest = 0;
            (gl.get_integer)(0x0d33, &mut longest);
            check(longest >= 2048, "it is too old")?;
            let program = program(&gl)?;
            (gl.use_program)(program);
            let at = |n: &CStr| (gl.get_uniform)(program, n.as_ptr());
            for (i, n) in [c"cells", c"masks", c"pictures"].into_iter().enumerate() {
                (gl.uniform_int)(at(n), i as I);
            }
            let mut vertices = 0;
            (gl.gen_vertex_arrays)(1, &mut vertices);
            (gl.bind_vertex_array)(vertices);
            (gl.disable)(DITHER);
            (gl.blend_func)(ONE, ONE_MINUS_SRC_ALPHA);
            (gl.pixel_store)(0x0cf5, 1);
            (gl.pixel_store)(0x0d05, 1);
            let (size_at, extra_at) = (at(c"size"), at(c"extra"));
            let cells = texture(&gl);
            Ok(Self {
                link,
                gl,
                name,
                store: Store::new(longest as u32),
                textures: HashMap::new(),
                surfaces: Vec::new(),
                cells,
                lines: 0,
                size_at,
                extra_at,
                current: None,
            })
        }
    }

    fn surface(&mut self, id: usize) -> Result<&mut Surface, CardError> {
        self.surfaces.get_mut(id).and_then(Option::as_mut).ok_or_else(|| "OpenGL: the window is gone".into())
    }

    /// The driver works on this window from now on.
    fn enter(&mut self, id: usize) -> Result<(), CardError> {
        if self.current != Some(id) {
            let s = self.surfaces.get(id).and_then(Option::as_ref);
            self.link.enter(s.and_then(|s| s.link.as_ref()))?;
            self.current = Some(id);
        }
        Ok(())
    }

    /// The textures the list needs are as it wants them.
    fn work(&mut self) {
        let gl = &self.gl;
        for j in std::mem::take(&mut self.store.jobs) {
            // SAFETY: the context is current, and the data has all the pixels
            // of the size.
            unsafe {
                match j {
                    Job::Make { texture: t, bytes, size: [w, h] } => {
                        let id = texture(gl);
                        let (inside, format) = if bytes == 1 { (R8, RED) } else { (RGBA8, RGBA) };
                        let (w, h) = (w as I, h as I);
                        (gl.tex_image)(TEXTURE_2D, 0, inside, w, h, 0, format, UNSIGNED_BYTE, std::ptr::null());
                        self.textures.insert(t, id);
                    }
                    Job::Write { texture, bytes, at: [x, y], size: [w, h], data } => {
                        let Some(id) = self.textures.get(&texture) else { continue };
                        assert_eq!(data.len(), (w * h * bytes) as usize);
                        (gl.bind_texture)(TEXTURE_2D, *id);
                        let format = if bytes == 1 { RED } else { RGBA };
                        let (x, y, w, h) = (x as I, y as I, w as I, h as I);
                        (gl.tex_sub_image)(TEXTURE_2D, 0, x, y, w, h, format, UNSIGNED_BYTE, data.as_ptr().cast());
                    }
                    Job::Drop { texture } => {
                        if let Some(id) = self.textures.remove(&texture) {
                            (gl.delete_textures)(1, &id);
                        }
                    }
                }
            }
        }
    }

    /// The numbers of the list go to their texture.
    fn send(&mut self, cells: &[Cell]) {
        let gl = &self.gl;
        let lines = cells.len().div_ceil(LINE);
        // SAFETY: as above; the last line is sent on its own, as it is shorter.
        unsafe {
            (gl.bind_texture)(TEXTURE_2D, self.cells);
            let line = LINE as I;
            if lines > self.lines {
                self.lines = lines.next_power_of_two();
                let h = self.lines as I;
                let none = std::ptr::null();
                (gl.tex_image)(TEXTURE_2D, 0, RGBA32UI, line, h, 0, RGBA_INTEGER, UNSIGNED_INT, none);
            }
            let (whole, rest) = cells.split_at(cells.len() / LINE * LINE);
            for (data, y, w, h) in [(whole, 0, LINE, whole.len() / LINE), (rest, whole.len() / LINE, rest.len(), 1)] {
                if !data.is_empty() {
                    let (y, w, h) = (y as I, w as I, h as I);
                    (gl.tex_sub_image)(TEXTURE_2D, 0, 0, y, w, h, RGBA_INTEGER, UNSIGNED_INT, data.as_ptr().cast());
                }
            }
        }
    }

    fn trouble(&self, what: &str) -> Result<(), CardError> {
        // SAFETY: the context is current.
        let e = unsafe { (self.gl.get_error)() };
        check(e == 0, &format!("error {e:#x} {what}"))
    }
}

/// A texture that gives its own pixels, bound where the first one goes.
unsafe fn texture(gl: &Gl) -> U {
    unsafe {
        let mut id = 0;
        (gl.gen_textures)(1, &mut id);
        (gl.active_texture)(TEXTURE0);
        (gl.bind_texture)(TEXTURE_2D, id);
        for (name, v) in [(0x2801, NEAREST), (0x2800, NEAREST), (0x2802, CLAMP_TO_EDGE), (0x2803, CLAMP_TO_EDGE)] {
            (gl.tex_parameter)(TEXTURE_2D, name, v);
        }
        id
    }
}

unsafe fn program(gl: &Gl) -> Result<U, CardError> {
    unsafe {
        let program = (gl.create_program)();
        for (kind, name) in [(0x8b31, "VERTEX"), (0x8b30, "FRAGMENT")] {
            let text = format!("{}\n#define {name}\n{}\0", link::VERSION, include_str!("shaders/paint.glsl"));
            let shader = (gl.create_shader)(kind);
            (gl.shader_source)(shader, 1, &text.as_ptr().cast(), std::ptr::null());
            (gl.compile_shader)(shader);
            let mut ok = 0;
            (gl.get_shader)(shader, 0x8b81, &mut ok);
            if ok == 0 {
                let mut log = [0u8; 1024];
                (gl.get_shader_log)(shader, 1024, std::ptr::null_mut(), log.as_mut_ptr().cast());
                return Err(format!("OpenGL: {name}: {}", told(&log)).into());
            }
            (gl.attach_shader)(program, shader);
            (gl.delete_shader)(shader);
        }
        (gl.link_program)(program);
        let mut ok = 0;
        (gl.get_program)(program, 0x8b82, &mut ok);
        if ok == 0 {
            let mut log = [0u8; 1024];
            (gl.get_program_log)(program, 1024, std::ptr::null_mut(), log.as_mut_ptr().cast());
            return Err(format!("OpenGL: {}", told(&log)).into());
        }
        Ok(program)
    }
}

fn told(log: &[u8]) -> String {
    CStr::from_bytes_until_nul(log).map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default()
}

impl Device for Card {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_program(&self) -> bool {
        let name = self.name.to_lowercase();
        ["llvmpipe", "softpipe", "swrast", "swiftshader", "gdi generic"].iter().any(|n| name.contains(n))
    }

    fn open(&mut self, place: Place, size: [i32; 2]) -> Result<usize, CardError> {
        let link = self.link.surface(place, size)?;
        let s = Surface { link, size: [0; 2], texture: 0, framebuffer: 0 };
        let id = self.surfaces.iter().position(Option::is_none).unwrap_or(self.surfaces.len());
        if id == self.surfaces.len() {
            self.surfaces.push(None);
        }
        self.surfaces[id] = Some(s);
        self.current = None;
        Ok(id)
    }

    fn close(&mut self, id: usize) {
        if self.enter(id).is_err() {
            return;
        }
        let Some(s) = self.surfaces[id].take() else { return };
        // SAFETY: they are its own, and nobody uses them now.
        unsafe {
            (self.gl.delete_framebuffers)(1, &s.framebuffer);
            (self.gl.delete_textures)(1, &s.texture);
        }
        self.current = None;
        if let Some(s) = s.link {
            self.link.close(s);
        }
    }

    fn resize(&mut self, id: usize, size: [i32; 2]) -> Result<bool, CardError> {
        if self.surface(id)?.size == size {
            return Ok(false);
        }
        self.enter(id)?;
        let gl = self.gl;
        let s = self.surface(id)?;
        if let Some(l) = &mut s.link {
            l.resize(size);
        }
        s.size = size;
        // SAFETY: the context is current.
        unsafe {
            (gl.delete_textures)(1, &s.texture);
            if s.framebuffer == 0 {
                (gl.gen_framebuffers)(1, &mut s.framebuffer);
            }
            s.texture = texture(&gl);
            let none = std::ptr::null();
            (gl.tex_image)(TEXTURE_2D, 0, RGBA8, size[0], size[1], 0, RGBA, UNSIGNED_BYTE, none);
            (gl.bind_framebuffer)(FRAMEBUFFER, s.framebuffer);
            (gl.framebuffer_texture)(FRAMEBUFFER, COLOR_ATTACHMENT, TEXTURE_2D, s.texture, 0);
            check((gl.check_framebuffer)(FRAMEBUFFER) == FRAMEBUFFER_COMPLETE, "the window is too large")?;
        }
        Ok(true)
    }

    fn store(&mut self) -> &mut Store {
        &mut self.store
    }

    fn paint(&mut self, id: usize, list: &List, region: &Region) -> Result<(), CardError> {
        self.enter(id)?;
        let gl = self.gl;
        // SAFETY: the context is current.
        unsafe { (gl.active_texture)(TEXTURE0) };
        self.work();
        self.send(&list.cells);
        let s = self.surface(id)?;
        let [w, h] = s.size;
        let framebuffer = s.framebuffer;
        // SAFETY: the program only reads the cells that were sent.
        unsafe {
            (gl.bind_framebuffer)(FRAMEBUFFER, framebuffer);
            (gl.viewport)(0, 0, w, h);
            if list.clear {
                (gl.enable)(SCISSOR_TEST);
                (gl.clear_color)(0.0, 0.0, 0.0, 0.0);
                for r in region.areas() {
                    (gl.scissor)(r.x0, r.y0, r.width(), r.height());
                    (gl.clear)(COLOR_BUFFER);
                }
                (gl.disable)(SCISSOR_TEST);
            }
            (gl.enable)(BLEND);
            (gl.uniform_vec2)(self.size_at, w as f32, h as f32);
            (gl.uniform_int)(self.extra_at, list.extra as I);
            for b in &list.batches {
                for (i, t) in [(1, b.mask), (2, b.picture)] {
                    if let Some(id) = self.textures.get(&t) {
                        (gl.active_texture)(TEXTURE0 + i);
                        (gl.bind_texture)(TEXTURE_2D, *id);
                    }
                }
                (gl.draw_arrays)(TRIANGLES, b.first as I * 6, b.count as I * 6);
            }
            (gl.disable)(BLEND);
            (gl.active_texture)(TEXTURE0);
        }
        self.trouble("while painting")
    }

    fn show(&mut self, id: usize, damage: &Region) -> Result<(), CardError> {
        self.enter(id)?;
        let gl = self.gl;
        let s = self.surfaces[id].as_ref().ok_or("OpenGL: the window is gone")?;
        let Some(to) = &s.link else { return Ok(()) };
        let [w, h] = s.size;
        // SAFETY: the context is current. The first line of a window is the
        // lowest one for OpenGL.
        unsafe {
            (gl.bind_framebuffer)(READ_FRAMEBUFFER, s.framebuffer);
            (gl.bind_framebuffer)(DRAW_FRAMEBUFFER, 0);
            (gl.blit_framebuffer)(0, 0, w, h, 0, h, w, 0, COLOR_BUFFER, NEAREST as E);
        }
        self.trouble("while showing")?;
        self.link.show(to, damage, h)
    }

    fn read(&mut self, id: usize) -> Result<Vec<Pixel>, CardError> {
        self.enter(id)?;
        let gl = self.gl;
        let s = self.surface(id)?;
        let [w, h] = s.size;
        let mut out = vec![0u32; w as usize * h as usize];
        // SAFETY: there is a place for all the pixels.
        unsafe {
            (gl.bind_framebuffer)(FRAMEBUFFER, s.framebuffer);
            (gl.read_pixels)(0, 0, w, h, RGBA, UNSIGNED_BYTE, out.as_mut_ptr().cast());
        }
        for p in &mut out {
            let [r, g, b, a] = p.to_ne_bytes();
            *p = u32::from_be_bytes([a, r, g, b]);
        }
        self.trouble("while reading")?;
        Ok(out)
    }
}
