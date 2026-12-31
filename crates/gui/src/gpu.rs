//! Painting with the graphics card, with OpenGL or Vulkan. Nothing is needed
//! to build it, and both are opened from the system when a window asks.
//!
//! The windows say what they have as they do for the painter in memory
//! ([`draw::Sheet`]); here it becomes a list of quads ([`Recorder`]) and the
//! masks and pictures they need, which stay in the card ([`Store`]). Then
//! `gl` or `vulkan` paint the list, on what was there the last time: only
//! what changed is painted here too.

mod gl;
mod store;
mod vulkan;

use crate::draw::{Gradient, Paint, Pixel, Rect, Rounded, Shape, Sheet, Source, Stencil, Texture, Way};
use crate::draw::{Region, premultiply, with_opacity};
use crate::window::Window;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_ulong, c_void};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
pub(crate) use store::{Job, Store};

/// How the windows are painted.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Kind {
    /// In memory, by the processor.
    #[default]
    Memory,
    OpenGl,
    Vulkan,
}

/// The names in settings and in AXIOKYN_RENDERER.
impl std::str::FromStr for Kind {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        match s.to_ascii_lowercase().as_str() {
            "cpu" | "memory" => Ok(Self::Memory),
            "gl" | "opengl" => Ok(Self::OpenGl),
            "vk" | "vulkan" => Ok(Self::Vulkan),
            _ => Err(()),
        }
    }
}

/// The desktop the card shows things on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Desktop {
    /// None: only pictures.
    None,
    /// Its `wl_display`.
    Wayland(*mut c_void),
    /// Its `Display`.
    X11(*mut c_void),
    Windows,
}

/// A window of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    None,
    /// Its `wl_surface`.
    Wayland(*mut c_void),
    /// Its number, and the one of its visual.
    X11(c_ulong, u32),
    /// Its `HWND` and `HINSTANCE`.
    Windows(*mut c_void, *mut c_void),
}

/// What the card could not do.
#[derive(Clone, Debug)]
pub struct CardError(pub String);

impl std::fmt::Display for CardError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for CardError {}
impl From<String> for CardError {
    fn from(s: String) -> Self {
        Self(s)
    }
}
impl From<&str> for CardError {
    fn from(s: &str) -> Self {
        Self(s.into())
    }
}

/// A card with one of the two, and its windows.
trait Device {
    fn name(&self) -> &str;
    fn is_program(&self) -> bool;
    fn open(&mut self, place: Place, size: [i32; 2]) -> Result<usize, CardError>;
    fn close(&mut self, id: usize);
    /// `true`: it has nothing now, and all of it has to be painted.
    fn resize(&mut self, id: usize, size: [i32; 2]) -> Result<bool, CardError>;
    fn store(&mut self) -> &mut Store;
    fn paint(&mut self, id: usize, list: &List, region: &Region) -> Result<(), CardError>;
    /// What was painted goes to the window.
    fn show(&mut self, id: usize, damage: &Region) -> Result<(), CardError>;
    fn read(&mut self, id: usize) -> Result<Vec<Pixel>, CardError>;
}

type Shared = Rc<RefCell<dyn Device>>;
thread_local! {
    /// The windows of a desktop share the card: it takes a while to start.
    static CARDS: RefCell<Vec<(Kind, Desktop, Shared)>> = const { RefCell::new(Vec::new()) };
}

/// The desktop goes away: the cards that show things on it go before.
pub fn forget() {
    // At the end of the thread they may be gone already.
    let all = CARDS.try_with(|c| std::mem::take(&mut *c.borrow_mut()));
    drop(all);
}

/// A window painted by the card, or a picture of one.
pub struct Painting {
    kind: Kind,
    device: Shared,
    id: usize,
}

impl Painting {
    /// `Kind::Memory` is not one of these.
    pub fn new(kind: Kind, desktop: Desktop, place: Place, size: [i32; 2]) -> Result<Self, CardError> {
        let found = CARDS.with(|c| c.borrow().iter().find(|c| (c.0, c.1) == (kind, desktop)).map(|c| c.2.clone()));
        let device = match (found, kind) {
            (Some(d), _) => d,
            (None, Kind::OpenGl) => Rc::new(RefCell::new(gl::Card::new(desktop, place)?)) as Shared,
            (None, Kind::Vulkan) => Rc::new(RefCell::new(vulkan::Card::new(desktop, place)?)) as Shared,
            (None, Kind::Memory) => return Err("the processor is not a card".into()),
        };
        let id = device.borrow_mut().open(place, size.map(|v| v.max(1)))?;
        CARDS.with(|c| {
            let mut c = c.borrow_mut();
            if !c.iter().any(|c| (c.0, c.1) == (kind, desktop)) {
                c.push((kind, desktop, device.clone()));
            }
        });
        Ok(Self { kind, device, id })
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The card, as its driver calls it.
    pub fn name(&self) -> String {
        self.device.borrow().name().to_string()
    }

    /// It is not a card but a program that does as if: the painter in memory
    /// does the same with less work.
    pub fn is_program(&self) -> bool {
        self.device.borrow().is_program()
    }

    /// `true`: there is nothing in it, and all of it has to be painted.
    pub fn resize(&mut self, size: [i32; 2]) -> Result<bool, CardError> {
        self.device.borrow_mut().resize(self.id, size)
    }

    /// Paints some areas of a window, as everything was when it was prepared.
    pub fn paint(&mut self, w: &Window, region: &Region) -> Result<(), CardError> {
        self.paint_with(region, |sheet| w.paint_on(sheet))
    }

    /// The same, of anything: what `all` puts on the sheet it is given.
    pub fn paint_with(&mut self, region: &Region, all: impl FnOnce(&mut dyn Sheet)) -> Result<(), CardError> {
        let mut device = self.device.borrow_mut();
        let mut recorder = Recorder::new(region, device.store());
        all(&mut recorder);
        let list = recorder.finish();
        device.paint(self.id, &list, region)
    }

    pub fn show(&mut self, damage: &Region) -> Result<(), CardError> {
        self.device.borrow_mut().show(self.id, damage)
    }

    /// What was painted.
    pub fn read(&mut self) -> Result<Vec<Pixel>, CardError> {
        self.device.borrow_mut().read(self.id)
    }
}

impl Drop for Painting {
    fn drop(&mut self) {
        self.device.borrow_mut().close(self.id);
    }
}

pub(crate) type Cell = [u32; 4];
/// The cells of a quad.
const QUAD: usize = 6;

/// Quads one after the other that need the same mask and picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Batch {
    pub first: u32,
    pub count: u32,
    /// The textures, 0 for none.
    pub mask: u32,
    pub picture: u32,
}

/// What a card has to do for a frame.
#[derive(Default)]
pub(crate) struct List {
    /// The quads and then the rest; and where the rest starts.
    pub cells: Vec<Cell>,
    pub extra: usize,
    pub batches: Vec<Batch>,
    /// The areas are emptied before.
    pub clear: bool,
}

/// Writes down what a window has.
pub(crate) struct Recorder<'a> {
    region: &'a [Rect],
    store: &'a mut Store,
    list: List,
    extra: Vec<Cell>,
    /// The last clips, and where they are.
    clips: (Vec<Shape>, u32),
    /// Gradients already written, by what they are.
    gradients: HashMap<u64, u32>,
}

fn ints(r: &Rect) -> Cell {
    [r.x0 as u32, r.y0 as u32, r.x1 as u32, r.y1 as u32]
}

const FILL: u32 = 0;
const ROUNDED: u32 = 1;
const MASK: u32 = 2;
const PICTURE: u32 = 3;
const TINTED: u32 = 256;
const MULTIPLIED: u32 = 512;

impl<'a> Recorder<'a> {
    pub fn new(region: &'a Region, store: &'a mut Store) -> Self {
        store.begin();
        Self {
            region: region.areas(),
            store,
            list: List::default(),
            extra: Vec::new(),
            clips: (Vec::new(), 0),
            gradients: HashMap::new(),
        }
    }

    pub fn finish(mut self) -> List {
        self.list.extra = self.list.cells.len();
        self.list.cells.append(&mut self.extra);
        self.list
    }

    /// The clips that cut something of an area.
    fn clips(&mut self, area: &Rect, clips: &[Shape]) -> [u32; 2] {
        let count = clips.iter().filter(|c| c.rounds(area)).count();
        if count == 0 {
            return [0, 0];
        }
        let those = || clips.iter().filter(|c| c.rounds(area));
        if !self.clips.0.iter().eq(those()) {
            self.clips = (those().copied().collect(), self.extra.len() as u32);
            for c in &self.clips.0 {
                self.extra.extend([ints(&c.area), c.radius.map(f32::to_bits)]);
            }
        }
        [self.clips.1, count as u32]
    }

    fn gradient(&mut self, g: &Gradient) -> Cell {
        let (kind, way) = match g.way {
            Way::Line { start, across, down } => (1, [start, across, down, 0.0]),
            Way::Circle { center: [x, y], radius } => (2, [x, y, radius, 0.0]),
        };
        let way = way.map(f32::to_bits);
        let mut h = DefaultHasher::new();
        (kind, way, &g.colors).hash(&mut h);
        let extra = &mut self.extra;
        let at = *self.gradients.entry(h.finish()).or_insert_with(|| {
            let at = extra.len() as u32;
            extra.push(way);
            extra.extend(g.colors.chunks(4).map(|c| std::array::from_fn(|i| c.get(i).copied().unwrap_or(0))));
            at
        });
        [kind, at, g.colors.len() as u32, 0]
    }

    fn paint(&mut self, p: &Paint) -> Cell {
        match p {
            Paint::Solid(c) => [0, *c, 0, 0],
            Paint::Gradient(g) => self.gradient(g),
        }
    }

    fn quads(&mut self, area: Rect, clips: &[Shape], kind: u32, alpha: u32, what: [Cell; 4], textures: [u32; 2]) {
        for i in 0..self.region.len() {
            let Some(r) = self.region[i].and(&area) else { continue };
            let [at, count] = self.clips(&r, clips);
            let first = (self.list.cells.len() / QUAD) as u32;
            self.list.cells.extend([ints(&r), [kind, at, count, alpha]]);
            self.list.cells.extend(what);
            let [mask, picture] = textures;
            let same = |a: u32, b: u32| a == 0 || b == 0 || a == b;
            match self.list.batches.last_mut() {
                Some(b) if same(b.mask, mask) && same(b.picture, picture) => {
                    b.count += 1;
                    b.mask = b.mask.max(mask);
                    b.picture = b.picture.max(picture);
                }
                _ => self.list.batches.push(Batch { first, count: 1, mask, picture }),
            }
        }
    }
}

impl Sheet for Recorder<'_> {
    fn touches(&self, area: &Rect) -> bool {
        self.region.iter().any(|r| r.touches(area))
    }

    fn clear(&mut self) {
        // What was painted before is not seen.
        self.list.cells.clear();
        self.list.batches.clear();
        self.list.clear = true;
    }

    fn fill(&mut self, area: Rect, clips: &[Shape], paint: &Paint) {
        let paint = self.paint(paint);
        self.quads(area, clips, FILL, 0, [[0; 4], [0; 4], [0; 4], paint], [0; 2]);
    }

    fn rounded(&mut self, area: Rect, clips: &[Shape], what: &Rounded) {
        let paint = self.paint(what.fill);
        let border =
            what.inner.map_or([0; 4], |(shape, line)| [(shape.area.x0 - what.shape.area.x0) as u32, line, 0, 0]);
        let shape = [ints(&what.shape.area), what.shape.radius.map(f32::to_bits), border, paint];
        self.quads(area, clips, ROUNDED, 0, shape, [0; 2]);
    }

    fn stencil(&mut self, area: Rect, clips: &[Shape], what: &Stencil) {
        let size = [what.area.width() as u32, what.area.height() as u32];
        let (texture, [u, v]) = self.store.mask(&what.key, size, what.mask);
        if texture == 0 {
            // Too large for the card: in pieces that are not.
            return self.pieces(area, clips, &|x, y, out| what.line(x, y, out));
        }
        let paint = self.paint(what.paint);
        self.quads(area, clips, MASK, 0, [ints(&what.area), [u, v, 0, 0], [0; 4], paint], [texture, 0]);
    }

    fn texture(&mut self, area: Rect, clips: &[Shape], what: &Texture) {
        let size = what.size.map(|v| v as u32);
        let (texture, [u, v]) = self.store.picture(size, what.of);
        if texture == 0 {
            return self.pieces(area, clips, &|x, y, out| what.line(x, y, out));
        }
        let mut kind = PICTURE;
        let mut tint = 0;
        if let Some(c) = what.tint {
            kind |= TINTED;
            tint = premultiply(with_opacity(c, what.alpha));
        } else if what.premultiplied {
            kind |= MULTIPLIED;
        }
        let step = ((what.size[0] as i64) << 16) / what.to.width().max(1) as i64;
        let cells = [ints(&what.to), [u, v, size[0], size[1]], [step as u32, tint, 0, 0], [0; 4]];
        self.quads(area, clips, kind, what.alpha, cells, [0, texture]);
    }
}

/// Side of the pieces of something that does not fit in the card.
const PIECE: i32 = 1024;

impl Recorder<'_> {
    /// Painted here, a piece at a time, and sent as pictures of this frame.
    fn pieces(&mut self, area: Rect, clips: &[Shape], line: &dyn Fn(i32, i32, &mut [Pixel])) {
        for r in self.region {
            let Some(r) = r.and(&area) else { continue };
            for y in (r.y0..r.y1).step_by(PIECE as usize) {
                for x in (r.x0..r.x1).step_by(PIECE as usize) {
                    let to = Rect::new(x, y, (x + PIECE).min(r.x1), (y + PIECE).min(r.y1));
                    let (w, h) = (to.width() as usize, to.height() as usize);
                    let mut pixels = vec![0; w * h];
                    for (i, row) in pixels.chunks_mut(w).enumerate() {
                        line(x, y + i as i32, row);
                    }
                    let (texture, [u, v]) = self.store.passing([w as u32, h as u32], &pixels);
                    let cells = [ints(&to), [u, v, w as u32, h as u32], [1 << 16, 0, 0, 0], [0; 4]];
                    self.quads(to, clips, PICTURE | MULTIPLIED, 255, cells, [0, texture]);
                }
            }
        }
    }
}
