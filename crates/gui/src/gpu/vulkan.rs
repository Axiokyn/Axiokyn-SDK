//! Painting with Vulkan 1.0.
//!
//! As with OpenGL, each window has a picture in the card with all it shows:
//! what changed is painted on it, and then it is copied to the window.

mod sys;

use super::{Batch, CardError, Desktop, Device, Job, List, Place, Store};
use crate::draw::{Pixel, Region};
use axiokyn_base::library::Library;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int};
use std::ptr::{null, null_mut};
use sys::*;

const R8: u32 = 9;
const RGBA8: u32 = 37;
const BGRA8: u32 = 44;
/// Its bytes are the ones of a [`Pixel`].
const TARGET: u32 = BGRA8;

// How a picture is kept, for what is going to be done with it.
const NOTHING: u32 = 0;
const PAINTED: u32 = 2;
const READ: u32 = 5;
const COPIED: u32 = 6;
const WRITTEN: u32 = 7;
const SHOWN: u32 = 1000001002;

const SUBOPTIMAL: R = 1000001003;
const OUT_OF_DATE: R = -1000001004;

/// Work the card has not finished yet: one is always being written while it
/// does the others.
const FRAMES: usize = 4;
/// Pairs of textures a pool has a place for.
const SETS: u32 = 64;

/// Memory both sides see.
#[derive(Clone, Copy, Default)]
struct Buffer {
    buffer: H,
    memory: H,
    at: usize,
    size: u64,
}

#[derive(Clone, Copy, Default)]
struct Texture {
    image: H,
    memory: H,
    view: H,
    layout: u32,
}

#[derive(Default)]
struct Frame {
    commands: P0,
    fence: H,
    acquired: H,
    cells: Buffer,
    /// The set of the cells, and the pool it is from.
    set: H,
    uploads: Buffer,
    pools: Vec<H>,
    /// What nobody will use when it is done.
    old: Vec<Texture>,
}

/// A pointer that starts at nothing.
#[derive(Clone, Copy)]
struct P0(P);
impl Default for P0 {
    fn default() -> Self {
        Self(null_mut())
    }
}

#[derive(Default)]
struct Chain {
    chain: H,
    images: Vec<H>,
    /// Painted and ready, one for each image.
    ready: Vec<H>,
    size: [i32; 2],
}

struct Surface {
    surface: H,
    chain: Chain,
    target: Texture,
    framebuffer: H,
    size: [i32; 2],
}

pub(crate) struct Card {
    instance: P,
    i: Instance,
    windows: Option<Windows>,
    find: unsafe extern "system" fn(P, *const c_char) -> P,
    physical: P,
    memory: MemoryProperties,
    device: P,
    f: Functions,
    swap: Option<Swap>,
    /// The desktop can be told which parts changed.
    regions: bool,
    desktop: Desktop,
    queue: P,
    pool: H,
    set_layouts: [H; 2],
    layout: H,
    pass: H,
    pipeline: H,
    cell_pool: H,
    frames: Vec<Frame>,
    frame: usize,
    name: String,
    program: bool,
    store: Store,
    textures: HashMap<u32, Texture>,
    /// Those of who needs none: a mask and a picture.
    empty: [Texture; 2],
    surfaces: Vec<Option<Surface>>,
}

fn check(r: R, what: &str) -> Result<(), CardError> {
    if r >= 0 { Ok(()) } else { Err(format!("Vulkan: {what} ({r})").into()) }
}

/// All of a list the driver has.
fn list<T: Default + Clone>(mut f: impl FnMut(*mut u32, *mut T) -> R) -> Vec<T> {
    let mut n = 0;
    if f(&mut n, null_mut()) < 0 {
        return Vec::new();
    }
    let mut all = vec![T::default(); n as usize];
    if f(&mut n, all.as_mut_ptr()) < 0 {
        return Vec::new();
    }
    all.truncate(n as usize);
    all
}

fn text(bytes: &[u8]) -> String {
    CStr::from_bytes_until_nul(bytes).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

const COLOR: Range = Range { aspect: 1, level: 0, levels: 1, layer: 0, layers: 1 };
const LAYERS: Layers = Layers { aspect: 1, level: 0, layer: 0, layers: 1 };

static VERTEX: &[u8] = include_bytes!("shaders/paint.vert.spv");
static FRAGMENT: &[u8] = include_bytes!("shaders/paint.frag.spv");

impl Card {
    pub fn new(desktop: Desktop, place: Place) -> Result<Self, CardError> {
        let names: &[&str] = if cfg!(windows) { &["vulkan-1.dll"] } else { &["libvulkan.so.1", "libvulkan.so"] };
        let library = Library::open(names).ok_or("there is no Vulkan")?;
        let find = library.find(c"vkGetInstanceProcAddr").ok_or("Vulkan: it is not complete")?;
        // SAFETY: the type this function has.
        let find: unsafe extern "system" fn(P, *const c_char) -> P = unsafe { std::mem::transmute(find) };
        let got = |p: P| (!p.is_null()).then_some(p);
        // SAFETY: names that end in zero, asked as the standard says: without
        // an instance the first ones, with it the rest.
        let entry = Entry::load(|n| got(unsafe { find(null_mut(), n.as_ptr()) })).map_err(missing)?;

        if let Desktop::X11(d) = desktop {
            if !has_glx(d) {
                return Err("this X11 desktop is not of a card".into());
            }
        }
        let system = match desktop {
            Desktop::None => None,
            Desktop::Wayland(_) => Some(c"VK_KHR_wayland_surface"),
            Desktop::X11(_) => Some(c"VK_KHR_xlib_surface"),
            Desktop::Windows => Some(c"VK_KHR_win32_surface"),
        };
        // SAFETY: it writes as many as it is told there is a place for.
        let has = list(|n, to| unsafe { (entry.extensions)(null(), n, to) });
        let has: Vec<String> = has.iter().map(|e| text(&e.name)).collect();
        let wanted: Vec<&CStr> = system.into_iter().flat_map(|s| [c"VK_KHR_surface", s]).collect();
        if let Some(n) = wanted.iter().find(|n| !has.iter().any(|h| h.as_bytes() == n.to_bytes())) {
            return Err(format!("Vulkan has no {}", n.to_string_lossy()).into());
        }
        let extensions: Vec<_> = wanted.iter().map(|n| n.as_ptr()).collect();
        let about = ApplicationInfo { engine: c"axiokyn-gui".as_ptr(), api: 1 << 22, ..Default::default() };
        let info = InstanceInfo {
            application: &about,
            extension_count: extensions.len() as u32,
            extensions: extensions.as_ptr(),
            ..Default::default()
        };
        let mut instance = null_mut();
        // SAFETY: everything it points to is alive.
        check(unsafe { (entry.create_instance)(&info, null(), &mut instance) }, "it does not start")?;
        let of = |n: &CStr| got(unsafe { find(instance, n.as_ptr()) });
        let i = Instance::load(of).map_err(missing)?;
        let result = Self::with(instance, i, find, desktop, place);
        if result.is_err() {
            // SAFETY: nothing of it is left.
            unsafe { (i.destroy)(instance, null()) };
        }
        result
    }

    fn with(
        instance: P,
        i: Instance,
        find: unsafe extern "system" fn(P, *const c_char) -> P,
        desktop: Desktop,
        place: Place,
    ) -> Result<Self, CardError> {
        let got = |p: P| (!p.is_null()).then_some(p);
        // SAFETY: as in `new`; every list is written in a place of its size.
        unsafe {
            let windows = match desktop {
                Desktop::None => None,
                _ => Some(Windows::load(|n| got(find(instance, n.as_ptr()))).map_err(missing)?),
            };
            let first = match windows {
                Some(_) => surface(instance, find, desktop, place)?,
                None => 0,
            };
            // The first one that can show something in the window; one that is
            // only a program, when there is no other.
            let mut best: Option<(bool, P, u32, Properties)> = None;
            for card in list::<P0>(|n, to| (i.cards)(instance, n, to.cast())) {
                let mut about = Properties::default();
                (i.properties)(card.0, &mut about);
                let families = list::<QueueFamily>(|n, to| {
                    (i.families)(card.0, n, to);
                    0
                });
                let fits = |&(n, f): &(usize, &QueueFamily)| {
                    let mut shows = 1;
                    if let Some(w) = &windows {
                        (w.supports)(card.0, n as u32, first, &mut shows);
                    }
                    f.flags & 1 != 0 && shows != 0
                };
                let Some((family, _)) = families.iter().enumerate().find(fits) else { continue };
                let program = about.kind == 4;
                if best.as_ref().is_none_or(|b| b.0 && !program) {
                    best = Some((program, card.0, family as u32, about));
                }
            }
            if let Some(w) = &windows {
                (w.destroy_surface)(instance, first, null());
            }
            let (_, physical, family, about) = best.ok_or("Vulkan: there is no card for the window")?;
            let name = text(&about.name);
            let program = about.kind == 4;

            let has = list::<Extension>(|n, to| (i.extensions)(physical, null(), n, to));
            let has = |n: &CStr| has.iter().any(|e| CStr::from_bytes_until_nul(&e.name) == Ok(n));
            let regions = has(c"VK_KHR_incremental_present");
            let mut extensions = Vec::new();
            if windows.is_some() {
                extensions.push(c"VK_KHR_swapchain".as_ptr());
                if regions {
                    extensions.push(c"VK_KHR_incremental_present".as_ptr());
                }
            }
            let queue = QueueInfo { family, count: 1, priorities: &1.0, ..Default::default() };
            let info = DeviceInfo {
                queue_count: 1,
                queues: &queue,
                extension_count: extensions.len() as u32,
                extensions: extensions.as_ptr(),
                ..Default::default()
            };
            let mut device = null_mut();
            check((i.create_device)(physical, &info, null(), &mut device), "the card does not start")?;
            let of = |n: &CStr| got((i.device_proc)(device, n.as_ptr()));
            let f = Functions::load(of).map_err(missing)?;
            let swap = match windows {
                Some(_) => Some(Swap::load(of).map_err(missing)?),
                None => None,
            };
            let mut memory = MemoryProperties::default();
            (i.memory)(physical, &mut memory);
            let mut queue = null_mut();
            (f.queue)(device, family, 0, &mut queue);
            let mut card = Self {
                instance,
                i,
                windows,
                find,
                physical,
                memory,
                device,
                f,
                swap,
                regions,
                desktop,
                queue,
                pool: 0,
                set_layouts: [0; 2],
                layout: 0,
                pass: 0,
                pipeline: 0,
                cell_pool: 0,
                frames: Vec::new(),
                frame: 0,
                name,
                program,
                store: Store::new(about.limits.longest_2d),
                textures: HashMap::new(),
                empty: Default::default(),
                surfaces: Vec::new(),
            };
            // From here on what was made goes with it; the instance too.
            if let Err(e) = card.prepare(family) {
                card.instance = null_mut();
                return Err(e);
            }
            Ok(card)
        }
    }

    /// Everything that stays the same until the end.
    unsafe fn prepare(&mut self, family: u32) -> Result<(), CardError> {
        let (d, f) = (self.device, self.f);
        unsafe {
            let info = CommandPoolInfo { flags: 2, family, ..Default::default() };
            check((f.create_command_pool)(d, &info, null(), &mut self.pool), "no commands")?;

            let cells = [Binding { kind: 7, count: 1, stages: 0x11, ..Default::default() }];
            let texture = |binding| Binding { binding, kind: 2, count: 1, stages: 0x10, ..Default::default() };
            let textures = [texture(0), texture(1)];
            for (bindings, to) in [&cells[..], &textures[..]].into_iter().zip(&mut self.set_layouts) {
                let info =
                    SetLayoutInfo { count: bindings.len() as u32, bindings: bindings.as_ptr(), ..Default::default() };
                check((f.create_set_layout)(d, &info, null(), to), "no layout")?;
            }
            let push = PushRange { stages: 0x11, offset: 0, size: 12 };
            let info = LayoutInfo {
                set_count: 2,
                sets: self.set_layouts.as_ptr(),
                push_count: 1,
                push: &push,
                ..Default::default()
            };
            check((f.create_layout)(d, &info, null(), &mut self.layout), "no layout")?;

            // On what was there, that stays.
            let attachment = Attachment {
                format: TARGET,
                samples: 1,
                stencil_load: 2,
                stencil_store: 1,
                before: PAINTED,
                after: PAINTED,
                ..Default::default()
            };
            let color = Reference { attachment: 0, layout: PAINTED };
            let subpass = Subpass { color_count: 1, colors: &color, ..Default::default() };
            let info = PassInfo {
                attachment_count: 1,
                attachments: &attachment,
                subpass_count: 1,
                subpasses: &subpass,
                ..Default::default()
            };
            check((f.create_pass)(d, &info, null(), &mut self.pass), "no pass")?;
            self.pipeline = self.make_pipeline()?;

            let size = PoolSize { kind: 7, count: FRAMES as u32 };
            let info = PoolInfo { sets: FRAMES as u32, size_count: 1, sizes: &size, ..Default::default() };
            check((f.create_set_pool)(d, &info, null(), &mut self.cell_pool), "no pool")?;
            for _ in 0..FRAMES {
                self.frames.push(Frame::default());
                let to = self.frames.last_mut().unwrap();
                let info = CommandsInfo { pool: self.pool, count: 1, ..Default::default() };
                check((f.allocate_commands)(d, &info, &mut to.commands.0), "no commands")?;
                let info = FenceInfo { flags: 1, ..Default::default() };
                check((f.create_fence)(d, &info, null(), &mut to.fence), "no fence")?;
                check((f.create_semaphore)(d, &SemaphoreInfo::default(), null(), &mut to.acquired), "no semaphore")?;
                let info =
                    SetInfo { pool: self.cell_pool, count: 1, layouts: &self.set_layouts[0], ..Default::default() };
                check((f.allocate_sets)(d, &info, &mut to.set), "no sets")?;
            }
            self.empty = [self.texture(R8, [1; 2], 6)?, self.texture(RGBA8, [1; 2], 6)?];
            let c = self.begin()?;
            for t in self.empty {
                self.turn(c, t.image, NOTHING, READ);
            }
            self.submit(0, 0)
        }
    }

    unsafe fn make_pipeline(&self) -> Result<H, CardError> {
        let (d, f) = (self.device, self.f);
        unsafe {
            let mut modules = [0; 2];
            for (code, to) in [VERTEX, FRAGMENT].into_iter().zip(&mut modules) {
                let words: Vec<u32> = code.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
                let info = ShaderInfo { size: code.len(), code: words.as_ptr(), ..Default::default() };
                check((f.create_shader)(d, &info, null(), to), "no program")?;
            }
            let stage = |stage, module| StageInfo { stage, module, name: c"main".as_ptr(), ..Default::default() };
            let stages = [stage(1, modules[0]), stage(0x10, modules[1])];
            let vertex = VertexInfo::default();
            let assembly = AssemblyInfo { topology: 3, ..Default::default() };
            let viewport = ViewportInfo { viewport_count: 1, scissor_count: 1, ..Default::default() };
            let raster = RasterInfo { line_width: 1.0, ..Default::default() };
            let samples = SamplesInfo { samples: 1, ..Default::default() };
            // What is painted, and the rest of what was there.
            let attachment = BlendAttachment {
                enable: 1,
                source: 1,
                destination: 7,
                source_alpha: 1,
                destination_alpha: 7,
                write: 15,
                ..Default::default()
            };
            let blend = BlendInfo { attachment_count: 1, attachments: &attachment, ..Default::default() };
            let states = [0, 1];
            let dynamic = DynamicInfo { count: 2, states: states.as_ptr(), ..Default::default() };
            let info = PipelineInfo {
                stage_count: 2,
                stages: stages.as_ptr(),
                vertex: &vertex,
                assembly: &assembly,
                viewport: &viewport,
                raster: &raster,
                samples: &samples,
                blend: &blend,
                dynamic: &dynamic,
                layout: self.layout,
                pass: self.pass,
                base_index: -1,
                ..Default::default()
            };
            let mut out = 0;
            let r = (f.create_pipelines)(d, 0, 1, &info, null(), &mut out);
            modules.iter().for_each(|m| (f.destroy_shader)(d, *m, null()));
            check(r, "no pipeline")?;
            Ok(out)
        }
    }

    // ------------------------------------------------------------- the memory
    unsafe fn allocate(&self, needs: &Requirements, flags: u32) -> Result<H, CardError> {
        let types = &self.memory.types[..self.memory.type_count as usize];
        let fits = |i: usize, flags: u32| needs.types >> i & 1 != 0 && types[i].flags & flags == flags;
        let found = (0..types.len()).find(|i| fits(*i, flags)).or_else(|| (0..types.len()).find(|i| fits(*i, 0)));
        let memory_type = found.ok_or("Vulkan: no memory of that kind")? as u32;
        let info = AllocateInfo { size: needs.size, memory_type, ..Default::default() };
        let mut out = 0;
        check(unsafe { (self.f.allocate)(self.device, &info, null(), &mut out) }, "there is no memory left")?;
        Ok(out)
    }

    /// One at least this large, that this side can write.
    unsafe fn buffer(&self, size: u64, usage: u32) -> Result<Buffer, CardError> {
        let (d, f) = (self.device, self.f);
        let size = size.next_power_of_two().max(1 << 16);
        let mut b = Buffer { size, ..Default::default() };
        unsafe {
            let info = BufferInfo { size, usage, ..Default::default() };
            check((f.create_buffer)(d, &info, null(), &mut b.buffer), "no buffer")?;
            let mut needs = Requirements::default();
            (f.buffer_needs)(d, b.buffer, &mut needs);
            // Both see it, and at once.
            b.memory = self.allocate(&needs, 2 | 4)?;
            check((f.bind_buffer)(d, b.buffer, b.memory, 0), "no buffer")?;
            let mut at = null_mut();
            check((f.map)(d, b.memory, 0, u64::MAX, 0, &mut at), "the memory is not seen")?;
            b.at = at as usize;
        }
        Ok(b)
    }

    unsafe fn drop_buffer(&self, b: Buffer) {
        unsafe {
            (self.f.destroy_buffer)(self.device, b.buffer, null());
            (self.f.free)(self.device, b.memory, null());
        }
    }

    unsafe fn texture(&self, format: u32, size: [u32; 2], usage: u32) -> Result<Texture, CardError> {
        let (d, f) = (self.device, self.f);
        let mut t = Texture::default();
        unsafe {
            let info = ImageInfo {
                dimensions: 1,
                format,
                extent: [size[0], size[1], 1],
                levels: 1,
                layers: 1,
                samples: 1,
                usage,
                ..Default::default()
            };
            check((f.create_image)(d, &info, null(), &mut t.image), "no picture")?;
            let mut needs = Requirements::default();
            (f.image_needs)(d, t.image, &mut needs);
            t.memory = self.allocate(&needs, 1)?;
            check((f.bind_image)(d, t.image, t.memory, 0), "no picture")?;
            let info = ViewInfo { image: t.image, dimensions: 1, format, range: COLOR, ..Default::default() };
            check((f.create_view)(d, &info, null(), &mut t.view), "no picture")?;
        }
        Ok(t)
    }

    unsafe fn drop_texture(&self, t: Texture) {
        unsafe {
            (self.f.destroy_view)(self.device, t.view, null());
            (self.f.destroy_image)(self.device, t.image, null());
            (self.f.free)(self.device, t.memory, null());
        }
    }

    // ----------------------------------------------------------- the commands
    /// The next frame, when the card has finished what it had of it.
    unsafe fn begin(&mut self) -> Result<P, CardError> {
        let (d, f) = (self.device, self.f);
        self.frame = (self.frame + 1) % FRAMES;
        let frame = &mut self.frames[self.frame];
        let commands = frame.commands.0;
        let old = std::mem::take(&mut frame.old);
        unsafe {
            check((f.wait_fences)(d, 1, &frame.fence, 1, 5_000_000_000), "the card does not answer")?;
            for p in &frame.pools {
                (f.reset_set_pool)(d, *p, 0);
            }
            old.into_iter().for_each(|t| self.drop_texture(t));
            check((f.begin)(commands, &BeginInfo { flags: 1, ..Default::default() }), "no commands")?;
        }
        Ok(commands)
    }

    /// Sends the commands, after something and before something else.
    unsafe fn submit(&mut self, after: H, before: H) -> Result<(), CardError> {
        let f = self.f;
        let frame = &self.frames[self.frame];
        unsafe {
            check((f.end)(frame.commands.0), "no commands")?;
            check((f.reset_fences)(self.device, 1, &frame.fence), "no fence")?;
            // It waits where the copies are made.
            let stage = 0x1000;
            let info = SubmitInfo {
                wait_count: (after != 0) as u32,
                waits: &after,
                stages: &stage,
                command_count: 1,
                commands: &frame.commands.0,
                signal_count: (before != 0) as u32,
                signals: &before,
                ..Default::default()
            };
            check((f.submit)(self.queue, 1, &info, frame.fence), "the card did not take the work")
        }
    }

    /// A picture is going to be used for something else.
    unsafe fn turn(&self, c: P, image: H, old: u32, new: u32) {
        // Where each thing is done, and what it does.
        let of = |l: u32| match l {
            PAINTED => (0x400, 0x100 | 0x80),
            READ => (0x80, 0x20),
            COPIED => (0x1000, 0x800),
            WRITTEN => (0x1000, 0x1000),
            SHOWN => (0x2000, 0),
            _ => (0x1000, 0),
        };
        let ((from_stage, from), (to_stage, to)) = (of(old), of(new));
        let b = Barrier {
            from,
            to,
            old,
            new,
            from_family: u32::MAX,
            to_family: u32::MAX,
            image,
            range: COLOR,
            ..Default::default()
        };
        unsafe { (self.f.barrier)(c, from_stage, to_stage, 0, 0, null(), 0, null(), 1, &b) };
    }

    /// The textures the list needs are as it wants them.
    unsafe fn work(&mut self, c: P) -> Result<(), CardError> {
        let jobs = std::mem::take(&mut self.store.jobs);
        let space = |data: &[u8]| (data.len() as u64).next_multiple_of(4);
        let total: u64 = jobs.iter().map(|j| if let Job::Write { data, .. } = j { space(data) } else { 0 }).sum();
        unsafe {
            if total > self.frames[self.frame].uploads.size {
                let new = self.buffer(total, 1)?;
                let old = std::mem::replace(&mut self.frames[self.frame].uploads, new);
                self.drop_buffer(old);
            }
            let to = self.frames[self.frame].uploads;
            let mut offset = 0;
            let mut written = Vec::new();
            for j in jobs {
                match j {
                    Job::Make { texture, bytes, size } => {
                        let t = self.texture(if bytes == 1 { R8 } else { RGBA8 }, size, 2 | 4)?;
                        self.textures.insert(texture, t);
                    }
                    Job::Write { texture, bytes, at: [x, y], size: [w, h], data } => {
                        let Some(t) = self.textures.get(&texture).copied() else { continue };
                        assert_eq!(data.len(), (w * h * bytes) as usize);
                        std::ptr::copy_nonoverlapping(data.as_ptr(), (to.at + offset as usize) as *mut u8, data.len());
                        if t.layout != WRITTEN {
                            self.turn(c, t.image, t.layout, WRITTEN);
                            self.textures.entry(texture).and_modify(|t| t.layout = WRITTEN);
                            written.push(texture);
                        }
                        let copy = CopyArea {
                            offset,
                            layers: LAYERS,
                            at: [x as i32, y as i32, 0],
                            size: [w, h, 1],
                            ..Default::default()
                        };
                        (self.f.copy_to_image)(c, to.buffer, t.image, WRITTEN, 1, &copy);
                        offset += space(&data);
                    }
                    Job::Drop { texture } => {
                        let t = self.textures.remove(&texture);
                        self.frames[self.frame].old.extend(t);
                    }
                }
            }
            for texture in written {
                if let Some(t) = self.textures.get(&texture).copied() {
                    self.turn(c, t.image, WRITTEN, READ);
                    self.textures.entry(texture).and_modify(|t| t.layout = READ);
                }
            }
        }
        Ok(())
    }

    unsafe fn send(&mut self, list: &List) -> Result<(), CardError> {
        let size = size_of_val(&list.cells[..]) as u64;
        unsafe {
            if size > self.frames[self.frame].cells.size || self.frames[self.frame].cells.buffer == 0 {
                let new = self.buffer(size, 0x20)?;
                let old = std::mem::replace(&mut self.frames[self.frame].cells, new);
                self.drop_buffer(old);
                let binding = BufferBinding { buffer: new.buffer, offset: 0, range: u64::MAX };
                let set = self.frames[self.frame].set;
                let write = Write { set, count: 1, what: 7, buffers: &binding, ..Default::default() };
                (self.f.update_sets)(self.device, 1, &write, 0, null());
            }
            let to = self.frames[self.frame].cells.at as *mut u8;
            std::ptr::copy_nonoverlapping(list.cells.as_ptr().cast(), to, size as usize);
        }
        Ok(())
    }

    /// The textures of each batch, as sets of the frame.
    unsafe fn sets(&mut self, batches: &[Batch]) -> Result<Vec<H>, CardError> {
        let mut made: HashMap<(u32, u32), H> = HashMap::new();
        let mut out = Vec::with_capacity(batches.len());
        for b in batches {
            if let Some(s) = made.get(&(b.mask, b.picture)) {
                out.push(*s);
                continue;
            }
            let pool = made.len() / SETS as usize;
            let mut set = 0;
            unsafe {
                if pool == self.frames[self.frame].pools.len() {
                    let size = PoolSize { kind: 2, count: SETS * 2 };
                    let info = PoolInfo { sets: SETS, size_count: 1, sizes: &size, ..Default::default() };
                    let mut new = 0;
                    check((self.f.create_set_pool)(self.device, &info, null(), &mut new), "no pool")?;
                    self.frames[self.frame].pools.push(new);
                }
                let pool = self.frames[self.frame].pools[pool];
                let info = SetInfo { pool, count: 1, layouts: &self.set_layouts[1], ..Default::default() };
                check((self.f.allocate_sets)(self.device, &info, &mut set), "no sets")?;
                let view = |t: u32, none: usize| {
                    let t = self.textures.get(&t).filter(|t| t.layout == READ).unwrap_or(&self.empty[none]);
                    ImageBinding { sampler: 0, view: t.view, layout: READ }
                };
                let views = [view(b.mask, 0), view(b.picture, 1)];
                let write = Write { set, count: 2, what: 2, images: views.as_ptr(), ..Default::default() };
                // One after the other: the second goes to the next binding.
                (self.f.update_sets)(self.device, 1, &write, 0, null());
            }
            made.insert((b.mask, b.picture), set);
            out.push(set);
        }
        Ok(out)
    }

    fn surface(&mut self, id: usize) -> Result<&mut Surface, CardError> {
        self.surfaces.get_mut(id).and_then(Option::as_mut).ok_or_else(|| "Vulkan: the window is gone".into())
    }

    // ------------------------------------------------------------ the windows
    unsafe fn drop_chain(&mut self, chain: Chain) {
        let Some(swap) = self.swap else { return };
        unsafe {
            chain.ready.iter().for_each(|s| (self.f.destroy_semaphore)(self.device, *s, null()));
            if chain.chain != 0 {
                (swap.destroy)(self.device, chain.chain, null());
            }
        }
    }

    /// The pictures that go to the window, of the size it has now.
    unsafe fn make_chain(&mut self, id: usize) -> Result<(), CardError> {
        let (Some(w), Some(swap)) = (self.windows, self.swap) else { return Ok(()) };
        let (d, f, physical) = (self.device, self.f, self.physical);
        let s = self.surface(id)?;
        let (surface, size) = (s.surface, s.size);
        let old = std::mem::take(&mut s.chain);
        unsafe {
            // Nobody is using the old ones.
            (f.wait_idle)(d);
            let mut can = SurfaceCapabilities::default();
            check((w.capabilities)(physical, surface, &mut can), "the window does not answer")?;
            let formats = list::<SurfaceFormat>(|n, to| (w.formats)(physical, surface, n, to));
            let plain = |f: u32| formats.iter().find(|x| x.format == f && x.space == 0);
            let format = plain(BGRA8).or_else(|| plain(RGBA8)).ok_or("Vulkan: no colours for the window")?;
            let modes = list::<u32>(|n, to| (w.modes)(physical, surface, n, to));
            // The host already waits for the desktop: it never has to here.
            let mode = [1, 0].into_iter().find(|m| modes.contains(m)).unwrap_or(2);
            let alpha = [2, 8, 1, 4].into_iter().find(|a| can.alphas & a != 0).unwrap_or(1);
            if can.usage & 2 == 0 {
                return Err("Vulkan: nothing can be copied to the window".into());
            }
            let extent = match can.extent {
                [u32::MAX, _] => {
                    [0, 1].map(|i| (size[i] as u32).clamp(can.smallest[i], can.largest[i].max(can.smallest[i])))
                }
                e => e,
            };
            if extent.contains(&0) {
                return Err("Vulkan: the window has no size".into());
            }
            let most = if can.most == 0 { u32::MAX } else { can.most };
            let info = SwapchainInfo {
                surface,
                count: (can.least + 1).max(3).min(most),
                format: format.format,
                space: format.space,
                extent,
                layers: 1,
                usage: 2,
                transform: can.transform,
                alpha,
                mode,
                clipped: 1,
                old: old.chain,
                ..Default::default()
            };
            let mut chain = Chain { size: extent.map(|v| v as i32), ..Default::default() };
            let made = (swap.create)(d, &info, null(), &mut chain.chain);
            self.drop_chain(old);
            check(made, "the window cannot be painted")?;
            chain.images = list(|n, to| (swap.images)(d, chain.chain, n, to));
            for _ in &chain.images {
                let mut s = 0;
                check((f.create_semaphore)(d, &SemaphoreInfo::default(), null(), &mut s), "no semaphore")?;
                chain.ready.push(s);
            }
            self.surface(id)?.chain = chain;
        }
        Ok(())
    }

    /// `false`: the window is not as it was, and it has to be done again.
    unsafe fn show_once(&mut self, id: usize, damage: &Region) -> Result<bool, CardError> {
        let Some(swap) = self.swap else { return Ok(true) };
        let s = self.surface(id)?;
        let (chain, target, size) = (s.chain.chain, s.target, s.size);
        let extent = s.chain.size;
        unsafe {
            let c = self.begin()?;
            let acquired = self.frames[self.frame].acquired;
            let mut image = 0;
            let r = (swap.acquire)(self.device, chain, 5_000_000_000, acquired, 0, &mut image);
            if r == OUT_OF_DATE {
                self.submit(0, 0)?;
                return Ok(false);
            }
            if r != 0 && r != SUBOPTIMAL {
                self.submit(0, 0)?;
                return Err(format!("Vulkan: the window does not answer ({r})").into());
            }
            let s = self.surface(id)?;
            let (to, ready) = (s.chain.images[image as usize], s.chain.ready[image as usize]);
            self.turn(c, to, NOTHING, WRITTEN);
            let [w, h] = [size[0].min(extent[0]), size[1].min(extent[1])];
            let area = [[0, 0, 0], [w, h, 1]];
            let blit = Blit { from: LAYERS, from_area: area, to: LAYERS, to_area: area };
            (self.f.blit)(c, target.image, COPIED, to, WRITTEN, 1, &blit, 0);
            self.turn(c, to, WRITTEN, SHOWN);
            self.submit(acquired, ready)?;
            let areas: Vec<_> = damage
                .areas()
                .iter()
                .map(|r| PresentArea { x: r.x0, y: r.y0, width: r.width() as u32, height: r.height() as u32, layer: 0 })
                .collect();
            let region = PresentRegion { count: areas.len() as u32, areas: areas.as_ptr() };
            let regions = PresentRegions { count: 1, regions: &region, ..Default::default() };
            let mut info = PresentInfo {
                wait_count: 1,
                waits: &ready,
                count: 1,
                swapchains: &chain,
                images: &image,
                ..Default::default()
            };
            if self.regions && !areas.is_empty() {
                info.next = std::ptr::from_ref(&regions).cast();
            }
            let r = (swap.present)(self.queue, &info);
            if r == OUT_OF_DATE {
                return Ok(false);
            }
            check(r, "the window was not shown")?;
            // Still shown, but the next one has to be as the window wants.
            if r == SUBOPTIMAL && extent != size {
                self.surface(id)?.chain.size = [0; 2];
            }
            Ok(true)
        }
    }
}

fn missing(name: &str) -> CardError {
    format!("Vulkan has no {name}").into()
}

/// A window, as Vulkan wants it.
unsafe fn surface(
    instance: P,
    find: unsafe extern "system" fn(P, *const c_char) -> P,
    desktop: Desktop,
    place: Place,
) -> Result<H, CardError> {
    type Create<T> = unsafe extern "system" fn(P, *const T, *const std::ffi::c_void, *mut H) -> R;
    unsafe fn make<T>(instance: P, f: P, info: &T) -> Result<H, CardError> {
        if f.is_null() {
            return Err("Vulkan: it has no windows".into());
        }
        let mut out = 0;
        // SAFETY: the function of this name takes this struct.
        let r = unsafe { std::mem::transmute::<P, Create<T>>(f)(instance, info, null(), &mut out) };
        check(r, "the window cannot be used")?;
        Ok(out)
    }
    // SAFETY: the pointers are the ones of the desktop, which is alive.
    unsafe {
        match (desktop, place) {
            (Desktop::Wayland(display), Place::Wayland(surface)) => {
                let info = WaylandInfo { display, surface, ..Default::default() };
                make(instance, find(instance, c"vkCreateWaylandSurfaceKHR".as_ptr()), &info)
            }
            (Desktop::X11(display), Place::X11(window, _)) => {
                let info = XlibInfo { display, window, ..Default::default() };
                make(instance, find(instance, c"vkCreateXlibSurfaceKHR".as_ptr()), &info)
            }
            (Desktop::Windows, Place::Windows(window, instance_of_app)) => {
                let info = Win32Info { instance: instance_of_app, window, ..Default::default() };
                make(instance, find(instance, c"vkCreateWin32SurfaceKHR".as_ptr()), &info)
            }
            _ => Err("Vulkan: it is a window of something else".into()),
        }
    }
}

/// Whether an X11 desktop shows what cards paint. The driver of NVIDIA breaks
/// the program if it is asked about one that does not, like the ones on
/// another machine.
fn has_glx(display: P) -> bool {
    type Query = unsafe extern "C" fn(P, *const c_char, *mut c_int, *mut c_int, *mut c_int) -> c_int;
    let Some(f) = Library::open(&["libX11.so.6", "libX11.so"]).and_then(|l| l.find(c"XQueryExtension")) else {
        return false;
    };
    let [mut a, mut b, mut c] = [0; 3];
    // SAFETY: the function of that name has this type, and the display is
    // alive.
    unsafe { std::mem::transmute::<P, Query>(f)(display, c"GLX".as_ptr(), &mut a, &mut b, &mut c) != 0 }
}

impl Device for Card {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_program(&self) -> bool {
        self.program
    }

    fn open(&mut self, place: Place, _: [i32; 2]) -> Result<usize, CardError> {
        let surface = match place {
            Place::None => 0,
            // SAFETY: the instance is alive.
            _ => unsafe { surface(self.instance, self.find, self.desktop, place)? },
        };
        let s = Surface { surface, chain: Chain::default(), target: Texture::default(), framebuffer: 0, size: [0; 2] };
        let id = self.surfaces.iter().position(Option::is_none).unwrap_or(self.surfaces.len());
        if id == self.surfaces.len() {
            self.surfaces.push(None);
        }
        self.surfaces[id] = Some(s);
        Ok(id)
    }

    fn close(&mut self, id: usize) {
        let Some(s) = self.surfaces.get_mut(id).and_then(Option::take) else { return };
        // SAFETY: the card has finished with all of it.
        unsafe {
            (self.f.wait_idle)(self.device);
            self.drop_chain(s.chain);
            (self.f.destroy_framebuffer)(self.device, s.framebuffer, null());
            self.drop_texture(s.target);
            if let Some(w) = self.windows.filter(|_| s.surface != 0) {
                (w.destroy_surface)(self.instance, s.surface, null());
            }
        }
    }

    fn resize(&mut self, id: usize, size: [i32; 2]) -> Result<bool, CardError> {
        if self.surface(id)?.size == size {
            return Ok(false);
        }
        // SAFETY: the card has finished with the old ones.
        unsafe {
            (self.f.wait_idle)(self.device);
            let target = self.texture(TARGET, size.map(|v| v as u32), 0x10 | 1)?;
            let info = FramebufferInfo {
                pass: self.pass,
                count: 1,
                views: &target.view,
                width: size[0] as u32,
                height: size[1] as u32,
                layers: 1,
                ..Default::default()
            };
            let mut framebuffer = 0;
            check((self.f.create_framebuffer)(self.device, &info, null(), &mut framebuffer), "no framebuffer")?;
            let s = self.surface(id)?;
            s.size = size;
            let old = (std::mem::replace(&mut s.target, target), std::mem::replace(&mut s.framebuffer, framebuffer));
            (self.f.destroy_framebuffer)(self.device, old.1, null());
            self.drop_texture(old.0);
        }
        Ok(true)
    }

    fn store(&mut self) -> &mut Store {
        &mut self.store
    }

    fn paint(&mut self, id: usize, list: &List, region: &Region) -> Result<(), CardError> {
        let f = self.f;
        // SAFETY: everything the commands name is alive until they are done.
        unsafe {
            let c = self.begin()?;
            self.work(c)?;
            self.send(list)?;
            let sets = self.sets(&list.batches)?;
            let s = self.surface(id)?;
            let (size, target, framebuffer) = (s.size, s.target, s.framebuffer);
            s.target.layout = COPIED;
            self.turn(c, target.image, target.layout, PAINTED);
            let [w, h] = size.map(|v| v as u32);
            let area = Area { x: 0, y: 0, width: w, height: h };
            let info = BeginPass { pass: self.pass, framebuffer, area, ..Default::default() };
            (f.begin_pass)(c, &info, 0);
            if list.clear {
                let clear = ClearAttachment { aspect: 1, ..Default::default() };
                let areas: Vec<_> = region
                    .areas()
                    .iter()
                    .map(|r| ClearArea {
                        area: Area { x: r.x0, y: r.y0, width: r.width() as u32, height: r.height() as u32 },
                        layer: 0,
                        layers: 1,
                    })
                    .collect();
                (f.clear)(c, 1, &clear, areas.len() as u32, areas.as_ptr());
            }
            (f.bind_pipeline)(c, 0, self.pipeline);
            let viewport = Viewport { width: w as f32, height: h as f32, far: 1.0, ..Default::default() };
            (f.viewport)(c, 0, 1, &viewport);
            (f.scissor)(c, 0, 1, &area);
            let push = [(w as f32).to_bits(), (h as f32).to_bits(), list.extra as u32];
            (f.push)(c, self.layout, 0x11, 0, 12, push.as_ptr().cast());
            (f.bind_sets)(c, 0, self.layout, 0, 1, &self.frames[self.frame].set, 0, null());
            for (b, set) in list.batches.iter().zip(&sets) {
                (f.bind_sets)(c, 0, self.layout, 1, 1, set, 0, null());
                (f.draw)(c, b.count * 6, 1, b.first * 6, 0);
            }
            (f.end_pass)(c);
            self.turn(c, target.image, PAINTED, COPIED);
            self.submit(0, 0)
        }
    }

    fn show(&mut self, id: usize, damage: &Region) -> Result<(), CardError> {
        let s = self.surface(id)?;
        if s.surface == 0 {
            return Ok(());
        }
        // SAFETY: the window is alive.
        unsafe {
            if s.chain.size != s.size {
                self.make_chain(id)?;
            }
            for _ in 0..3 {
                if self.show_once(id, damage)? {
                    return Ok(());
                }
                self.make_chain(id)?;
            }
        }
        Err("Vulkan: the window changes all the time".into())
    }

    fn read(&mut self, id: usize) -> Result<Vec<Pixel>, CardError> {
        let s = self.surface(id)?;
        let ([w, h], target) = (s.size, s.target);
        let count = w as usize * h as usize;
        // SAFETY: the buffer has a place for all the pixels, and it is read
        // when the card has finished.
        unsafe {
            let to = self.buffer(count as u64 * 4, 2)?;
            let c = self.begin()?;
            let copy = CopyArea { layers: LAYERS, size: [w as u32, h as u32, 1], ..Default::default() };
            (self.f.copy_to_buffer)(c, target.image, COPIED, to.buffer, 1, &copy);
            self.submit(0, 0)?;
            (self.f.wait_idle)(self.device);
            let out = std::slice::from_raw_parts(to.at as *const Pixel, count).to_vec();
            self.drop_buffer(to);
            Ok(out)
        }
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        for id in 0..self.surfaces.len() {
            self.close(id);
        }
        let (d, f) = (self.device, self.f);
        // SAFETY: the card has finished, and nothing of this is used again.
        unsafe {
            (f.wait_idle)(d);
            for frame in std::mem::take(&mut self.frames) {
                frame.old.iter().for_each(|t| self.drop_texture(*t));
                frame.pools.iter().for_each(|p| (f.destroy_set_pool)(d, *p, null()));
                self.drop_buffer(frame.cells);
                self.drop_buffer(frame.uploads);
                (f.destroy_fence)(d, frame.fence, null());
                (f.destroy_semaphore)(d, frame.acquired, null());
            }
            for t in std::mem::take(&mut self.textures).into_values().chain(self.empty) {
                self.drop_texture(t);
            }
            (f.destroy_set_pool)(d, self.cell_pool, null());
            (f.destroy_command_pool)(d, self.pool, null());
            (f.destroy_pipeline)(d, self.pipeline, null());
            (f.destroy_pass)(d, self.pass, null());
            (f.destroy_layout)(d, self.layout, null());
            self.set_layouts.iter().for_each(|l| (f.destroy_set_layout)(d, *l, null()));
            (f.destroy)(d, null());
            if !self.instance.is_null() {
                (self.i.destroy)(self.instance, null());
            }
        }
    }
}
