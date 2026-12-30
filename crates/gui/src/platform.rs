//! Where the windows are shown, for who wants to decide it: the app's own
//! pictures without a screen, with the names they already used.

use crate::api::ScreenError;
use crate::input::{self, key};
use crate::pointer::{Event, Kind, Turn};
use crate::screen::{LogicalPosition, LogicalSize, Screen};
use crate::value::SharedText;
use crate::window::Window;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The keys that write nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Backspace,
    Tab,
    Return,
    Escape,
    Delete,
    Shift,
    Control,
    Alt,
    Meta,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Menu,
}

impl From<Key> for char {
    fn from(k: Key) -> Self {
        match k {
            Key::Backspace => key::BACKSPACE,
            Key::Tab => key::TAB,
            Key::Return => key::RETURN,
            Key::Escape => key::ESCAPE,
            Key::Delete => key::DELETE,
            Key::Shift => key::SHIFT,
            Key::Control => key::CONTROL,
            Key::Alt => key::ALT,
            Key::Meta => key::META,
            Key::Up => key::UP,
            Key::Down => key::DOWN,
            Key::Left => key::LEFT,
            Key::Right => key::RIGHT,
            Key::Home => key::HOME,
            Key::End => key::END,
            Key::PageUp => key::PAGE_UP,
            Key::PageDown => key::PAGE_DOWN,
            Key::Menu => key::MENU,
        }
    }
}
impl From<Key> for SharedText {
    fn from(k: Key) -> Self {
        char::from(k).into()
    }
}

/// As the interface numbers them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseButton {
    Other,
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// Something that happens to a window.
#[derive(Clone, PartialEq, Debug)]
pub enum WindowEvent {
    MousePressed { position: LogicalPosition, button: MouseButton },
    MouseReleased { position: LogicalPosition, button: MouseButton },
    MouseMoved { position: LogicalPosition },
    WheelTurned { position: LogicalPosition, delta_x: f32, delta_y: f32 },
    MouseLeft,
    KeyPressed { text: SharedText },
    KeyRepeated { text: SharedText },
    KeyReleased { text: SharedText },
    ScaleFactorChanged { scale_factor: f32 },
    Resized { size: LogicalSize },
    CloseRequested,
    ActiveChanged(bool),
}

impl Window {
    pub fn tell_event(&self, e: WindowEvent) {
        let Some(me) = self.me() else { return };
        let point = |e| {
            me.mouse(e);
        };
        let press = |kind, p: LogicalPosition, b| point(Event::button(kind, [p.x, p.y], b as u32));
        let typed = |text: &str, pressed, repeat| {
            me.key(text, text, pressed, repeat);
        };
        match e {
            WindowEvent::MousePressed { position, button } => press(Kind::Press, position, button),
            WindowEvent::MouseReleased { position, button } => press(Kind::Release, position, button),
            WindowEvent::MouseMoved { position: p } => point(Event::new(Kind::Move, [p.x, p.y])),
            // One that is told like this moves things at once.
            WindowEvent::WheelTurned { position: p, delta_x, delta_y } => {
                point(Event::wheel([p.x, p.y], [delta_x, delta_y], Turn::Jump));
            }
            WindowEvent::MouseLeft => point(Event::new(Kind::Leave, [0.0; 2])),
            WindowEvent::KeyPressed { text } => typed(&text, true, false),
            WindowEvent::KeyRepeated { text } => typed(&text, true, true),
            WindowEvent::KeyReleased { text } => typed(&text, false, false),
            WindowEvent::ScaleFactorChanged { scale_factor } => self.resize(self.pixels(), scale_factor),
            WindowEvent::Resized { size } => {
                let s = size.to_physical(self.scale());
                self.resize([s.width as i32, s.height as i32], self.scale());
            }
            WindowEvent::CloseRequested => self.close_requested(),
            WindowEvent::ActiveChanged(on) => me.set_active(on),
        }
    }
}

/// What gives each window its place.
pub trait WindowPlace {
    fn screen(self: Rc<Self>, w: &Rc<Window>) -> Rc<dyn Screen>;
}

pub trait Stage {
    fn place_for_window(&self) -> Result<Rc<dyn WindowPlace>, ScreenError>;

    /// What timers and animations go by.
    fn time_since_start(&self) -> Duration {
        thread_local!(static START: Instant = Instant::now());
        START.with(Instant::elapsed)
    }
}

/// The windows made from now on are shown where it says.
pub fn set_stage(p: Box<dyn Stage>) -> Result<(), ScreenError> {
    let p: Rc<dyn Stage> = p.into();
    let clock = p.clone();
    crate::timer::ask_the_time(move || clock.time_since_start());
    crate::screen::set_screens(move |w| {
        let adapter = p.place_for_window().unwrap_or_else(|e| panic!("a window has no place: {e}"));
        adapter.screen(w)
    });
    Ok(())
}

/// Time goes on: what moves, moves, and what was for later is done if it is
/// its time.
pub fn advance_time() {
    crate::graph::advance(crate::timer::clock());
    crate::timer::run_expired();
    crate::tree::run_changes();
}

/// The modifier keys are up. For who sends events by hand.
pub fn release_modifiers() {
    input::release_all_but(input::Modifiers::default());
}

/// Windows that are only a picture in memory.
pub mod pictures {
    use super::{Stage, WindowEvent, WindowPlace};
    use crate::gpu::{self, CardError, Kind, Painting};
    use crate::screen::{LogicalSize, PhysicalSize, Screen, WindowSize};
    use crate::window::Window;
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::rc::{Rc, Weak};
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Keeps {
        /// It is painted whole each time.
        Nothing,
        /// The same picture each time: only what changed is painted.
        TheLast,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
    pub struct PicturePixel {
        pub red: u8,
        pub green: u8,
        pub blue: u8,
        pub alpha: u8,
    }

    /// The window that was shown the last, as a picture.
    pub struct PictureWindow {
        window: RefCell<Weak<Window>>,
        size: Cell<[i32; 2]>,
        scale: Cell<f32>,
        wanted: Cell<bool>,
        kind: Keeps,
        /// Who paints it, when it is not the processor.
        card: RefCell<Option<Painting>>,
    }

    /// The place of one of the windows it can show.
    struct Shown(Rc<PictureWindow>, Weak<Window>);

    impl Screen for Shown {
        fn show(&self) -> Result<(), crate::api::ScreenError> {
            *self.0.window.borrow_mut() = self.1.clone();
            self.0.resized();
            Ok(())
        }
        fn resize(&self, size: WindowSize) {
            let s = size.to_physical(self.0.scale.get());
            self.0.set_size(s);
        }
        fn redraw(&self) {
            self.0.request_redraw();
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    impl WindowPlace for PictureWindow {
        fn screen(self: Rc<Self>, w: &Rc<Window>) -> Rc<dyn Screen> {
            *self.window.borrow_mut() = Rc::downgrade(w);
            Rc::new(Shown(self, Rc::downgrade(w)))
        }
    }

    impl Stage for Rc<PictureWindow> {
        fn place_for_window(&self) -> Result<Rc<dyn WindowPlace>, crate::api::ScreenError> {
            Ok(self.clone())
        }
    }

    impl PictureWindow {
        pub fn new(kind: Keeps) -> Rc<Self> {
            Rc::new(Self {
                window: RefCell::default(),
                size: Cell::default(),
                scale: Cell::new(1.0),
                wanted: Cell::new(true),
                kind,
                card: RefCell::default(),
            })
        }

        /// A size, within the least and the most of the window it shows.
        pub fn fit(&self, size: LogicalSize) -> LogicalSize {
            self.window.borrow().upgrade().map_or(size, |w| crate::host::fit(&w, size))
        }

        /// From now on the graphics card paints it. The name of the card.
        pub fn paint_with(&self, kind: Kind) -> Result<String, CardError> {
            let card = match kind {
                Kind::Memory => None,
                _ => Some(Painting::new(kind, gpu::Desktop::None, gpu::Place::None, [1; 2])?),
            };
            let name = card.as_ref().map_or(String::new(), Painting::name);
            *self.card.borrow_mut() = card;
            Ok(name)
        }

        pub fn window(&self) -> Option<Rc<Window>> {
            self.window.borrow().upgrade()
        }

        fn resized(&self) {
            self.wanted.set(true);
            if let Some(w) = self.window() {
                w.resize(self.size.get(), self.scale.get());
            }
        }

        pub fn set_size(&self, size: PhysicalSize) {
            self.size.set([size.width as i32, size.height as i32]);
            self.resized();
        }

        pub fn scale_factor(&self) -> f32 {
            self.scale.get()
        }

        pub fn tell_event(&self, e: WindowEvent) {
            match e {
                WindowEvent::ScaleFactorChanged { scale_factor } => {
                    self.scale.set(scale_factor);
                    self.resized();
                }
                WindowEvent::Resized { size } => self.set_size(size.to_physical(self.scale.get())),
                e => {
                    if let Some(w) = self.window() {
                        w.tell_event(e);
                    }
                }
            }
        }

        pub fn request_redraw(&self) {
            self.wanted.set(true);
        }

        /// Paints all of it this many times: how long this side took for each
        /// one, and how long it took until they were done.
        pub fn time(&self, times: u32) -> [Duration; 2] {
            let Some(w) = self.window() else { return Default::default() };
            let size = w.pixels();
            let mut pixels = vec![0; size[0] as usize * size[1] as usize];
            let mut card = self.card.borrow_mut();
            let start = Instant::now();
            for _ in 0..times {
                w.repaint();
                let region = w.prepare();
                match &mut *card {
                    Some(c) => c.paint(&w, &region).expect("the card"),
                    None => w.paint(&mut pixels, size[0] as usize, &region),
                }
            }
            let own = start.elapsed();
            if let Some(c) = &mut *card {
                let _ = c.read();
            }
            [own, start.elapsed()].map(|d| d / times.max(1))
        }

        pub fn draw_if_wanted(&self, f: impl FnOnce(&Renderer)) -> bool {
            let Some(w) = self.window() else { return false };
            if !self.wanted.replace(false) {
                return false;
            }
            f(&Renderer(w, self));
            true
        }
    }

    pub struct Renderer<'a>(Rc<Window>, &'a PictureWindow);

    impl Renderer<'_> {
        /// Paints the window, whole or what changed.
        pub fn render(&self, out: &mut [PicturePixel], stride: usize) {
            let mut card = self.1.card.borrow_mut();
            let size = self.0.pixels();
            let empty = card.as_mut().is_some_and(|c| c.resize(size).expect("the card"));
            if self.1.kind == Keeps::Nothing || empty {
                self.0.repaint();
            }
            let region = self.0.prepare();
            let mut pixels = vec![0; out.len()];
            match &mut *card {
                Some(card) => {
                    card.paint(&self.0, &region).expect("the card");
                    let all = card.read().expect("the card");
                    let lines = all.chunks(size[0].max(1) as usize).zip(pixels.chunks_mut(stride));
                    lines.for_each(|(from, to)| to[..from.len()].copy_from_slice(from));
                }
                None => self.0.paint(&mut pixels, stride, &region),
            }
            for r in region.areas() {
                for y in r.y0 as usize..r.y1 as usize {
                    let row = y * stride + r.x0 as usize..y * stride + r.x1 as usize;
                    for (o, p) in out[row.clone()].iter_mut().zip(&pixels[row]) {
                        let [alpha, red, green, blue] = p.to_be_bytes();
                        *o = PicturePixel { red, green, blue, alpha };
                    }
                }
            }
            // For looking into what is not seen: a list of every element.
            if let (true, Some(to)) = (cfg!(debug_assertions), std::env::var_os("AXIOKYN_GUI_TREE")) {
                let _ = std::fs::write(to, self.0.describe());
            }
        }
    }
}
