//! The app without a screen: for its pictures and its tests. Time only passes
//! when it is told to, so everything is in the same place every time.

use crate::app::{App, AppContext, Shared, WindowId};
use crate::element::ExternalPaths;
use crate::events::MouseButton;
use crate::picture::{self, AssetSource};
use crate::task;
use crate::window::Window;
use gui::platform::pictures::{Keeps, PicturePixel, PictureWindow};
use gui::platform::{self, Key, WindowEvent};
use gui::{LogicalPosition, PhysicalSize, ScreenError, SharedText};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// How often the screen shows something new.
const FRAME: Duration = Duration::from_millis(16);

pub struct Stage {
    app: Shared,
    place: Rc<PictureWindow>,
    clock: Rc<Cell<Duration>>,
    size: Cell<[u32; 2]>,
    pixels: RefCell<Vec<PicturePixel>>,
}

/// A text that is seen.
#[derive(Clone, PartialEq, Debug)]
pub struct Seen {
    pub text: String,
    /// Where: left, top, width and height, in the units of the window.
    pub place: [f32; 4],
    /// The part of it that is not hidden by something it is in.
    pub clip: [f32; 4],
}

impl Seen {
    /// Its middle.
    pub fn middle(&self) -> [f32; 2] {
        let [x, y, w, h] = self.place;
        [x + w / 2.0, y + h / 2.0]
    }
}

struct Clock(Rc<PictureWindow>, Rc<Cell<Duration>>);

impl platform::Stage for Clock {
    fn place_for_window(&self) -> Result<Rc<dyn platform::WindowPlace>, ScreenError> {
        Ok(self.0.clone())
    }
    fn time_since_start(&self) -> Duration {
        self.1.get()
    }
}

impl Stage {
    pub fn new(files: impl AssetSource) -> Result<Self, ScreenError> {
        let place = PictureWindow::new(Keeps::TheLast);
        let clock = Rc::new(Cell::new(Duration::from_millis(100)));
        platform::set_stage(Box::new(Clock(place.clone(), clock.clone())))?;
        picture::set_files(Rc::new(files));
        let app = App::start();
        task::serve(&app);
        Ok(Self { app, place, clock, size: Cell::default(), pixels: RefCell::default() })
    }

    /// The window measures this, in units, at that scale.
    pub fn resize(&self, [w, h]: [f32; 2], scale: f32) {
        self.place.tell_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
        let size = [w, h].map(|v| (v * scale).round() as u32);
        self.place.set_size(PhysicalSize::new(size[0], size[1]));
        self.size.set(size);
        *self.pixels.borrow_mut() = vec![PicturePixel::default(); (size[0] * size[1]) as usize];
        self.place.tell_event(WindowEvent::ActiveChanged(true));
    }

    /// Something is done to the app.
    pub fn update<R>(&self, f: impl FnOnce(&mut App) -> R) -> R {
        let r = self.app.borrow_mut().change(f);
        task::run_ready();
        r
    }
    /// The same, to one of its windows. `None` if it is not there.
    pub fn update_window<R>(&self, id: WindowId, f: impl FnOnce(&mut Window, &mut App) -> R) -> Option<R> {
        self.update(|cx| cx.update_window(id, f))
    }

    /// Everything that can be done now is done, in every thread.
    pub fn settle(&self) {
        while task::run_ready() || task::busy() {
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// What it shows is painted, if it is not as it was.
    pub fn draw(&self) {
        self.settle();
        let ([w, _], mut pixels) = (self.size.get(), self.pixels.borrow_mut());
        self.place.request_redraw();
        self.place.draw_if_wanted(|r| r.render(&mut pixels, w as usize));
    }

    /// Time goes by, with all its frames.
    pub fn wait(&self, long: Duration) {
        let end = self.clock.get() + long;
        self.draw();
        while self.clock.get() < end {
            self.clock.set((self.clock.get() + FRAME).min(end));
            platform::advance_time();
            self.draw();
        }
    }

    pub fn tell(&self, e: WindowEvent) {
        self.place.tell_event(e);
        self.settle();
    }
    pub fn move_mouse(&self, [x, y]: [f32; 2]) {
        self.tell(WindowEvent::MouseMoved { position: LogicalPosition::new(x, y) });
    }
    pub fn press(&self, [x, y]: [f32; 2], button: MouseButton) {
        self.tell(WindowEvent::MousePressed { position: LogicalPosition::new(x, y), button: button.into() });
    }
    pub fn release(&self, [x, y]: [f32; 2], button: MouseButton) {
        self.tell(WindowEvent::MouseReleased { position: LogicalPosition::new(x, y), button: button.into() });
    }
    pub fn click(&self, at: [f32; 2], button: MouseButton) {
        self.move_mouse(at);
        self.press(at, button);
        self.release(at, button);
    }
    /// The wheel, there. `by`: how far up.
    pub fn turn_wheel(&self, [x, y]: [f32; 2], by: f32) {
        self.move_mouse([x, y]);
        let position = LogicalPosition::new(x, y);
        self.tell(WindowEvent::WheelTurned { position, delta_x: 0.0, delta_y: by });
    }
    /// Files of another program held over the window, or not any more.
    pub fn hold_files(&self, id: WindowId, files: Option<Vec<PathBuf>>) {
        self.update_window(id, |w, _| w.set_dropping(files.map(ExternalPaths)));
        self.settle();
    }
    /// They are let go there.
    pub fn drop_files(&self, id: WindowId, files: Vec<PathBuf>) {
        self.update_window(id, |w, cx| w.dropped(ExternalPaths(files), cx));
        self.settle();
    }
    /// Keys at the same time: `ctrl-shift-t`, `escape`, `a`. `false` if there
    /// is no such one.
    pub fn press_keys(&self, keys: &str) -> bool {
        let mut parts: Vec<&str> = keys.split('-').collect();
        let last = parts.pop().unwrap_or_default();
        let held: Option<Vec<Key>> = parts
            .into_iter()
            .map(|p| match p {
                "ctrl" => Some(Key::Control),
                "shift" => Some(Key::Shift),
                "alt" => Some(Key::Alt),
                "super" => Some(Key::Meta),
                _ => None,
            })
            .collect();
        let shift = held.as_ref().is_some_and(|h| h.contains(&Key::Shift));
        let (Some(held), Some(text)) = (held, key(last, shift)) else { return false };
        held.iter().for_each(|k| self.tell(WindowEvent::KeyPressed { text: (*k).into() }));
        self.tell(WindowEvent::KeyPressed { text: text.clone() });
        self.tell(WindowEvent::KeyReleased { text });
        held.iter().for_each(|k| self.tell(WindowEvent::KeyReleased { text: (*k).into() }));
        true
    }
    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            self.tell(WindowEvent::KeyPressed { text: c.into() });
            self.tell(WindowEvent::KeyReleased { text: c.into() });
        }
    }

    /// The texts of a window, the ones on top the last.
    pub fn texts(&self, id: WindowId) -> Vec<Seen> {
        self.draw();
        self.update_window(id, |w, cx| w.texts(cx)).unwrap_or_default()
    }

    /// What is seen now: width, height, and red, green, blue and alpha.
    pub fn picture(&self) -> (u32, u32, Vec<u8>) {
        self.draw();
        let [w, h] = self.size.get();
        let one = |p: &PicturePixel| {
            let a = p.alpha as u32;
            let own = |c: u8| (c as u32 * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
            [own(p.red), own(p.green), own(p.blue), p.alpha]
        };
        (w, h, self.pixels.borrow().iter().flat_map(one).collect())
    }
}

impl AppContext for Stage {
    fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        Some(self.update(f))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        task::end();
        self.app.borrow_mut().change(App::end);
    }
}

fn key(name: &str, shift: bool) -> Option<SharedText> {
    Some(match name {
        "space" => " ".into(),
        "enter" => Key::Return.into(),
        "escape" => Key::Escape.into(),
        "tab" => Key::Tab.into(),
        "backspace" => Key::Backspace.into(),
        "delete" => Key::Delete.into(),
        "up" => Key::Up.into(),
        "down" => Key::Down.into(),
        "left" => Key::Left.into(),
        "right" => Key::Right.into(),
        "home" => Key::Home.into(),
        "end" => Key::End.into(),
        "pageup" => Key::PageUp.into(),
        "pagedown" => Key::PageDown.into(),
        "" => "-".into(),
        one if one.chars().count() == 1 && shift => one.to_uppercase().as_str().into(),
        one if one.chars().count() == 1 => one.into(),
        _ => return None,
    })
}
