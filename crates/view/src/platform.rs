//! The app on the desktop: its windows, and what it asks the system for.

use crate::app::{App, WindowAppearance, WindowId, WindowNews};
use crate::channel::oneshot;
use crate::component::input::FieldNews;
use crate::design::ViewWindow;
use crate::element::{ExternalPaths, Render};
use crate::geometry::{Bounds, Pixels, Size};
use crate::picture::{self, AssetSource};
use crate::task;
use crate::window::Window;
use crate::{Entity, SharedString};
use gui::host::DesktopWindow;
use gui::input::Key;
use gui::pointer::Event;
use gui::{Handle, LogicalSize, OnClose, ScreenError};
use kit::AppInfo;
use kit::dropped::DropEvent;
use kit::window_drag::Happened;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// Where a window is and how large, without what the desktop adds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WindowBounds {
    Windowed(Bounds<Pixels>),
    /// With what it has when it is not.
    Maximized(Bounds<Pixels>),
}

impl WindowBounds {
    pub fn get_bounds(&self) -> Bounds<Pixels> {
        match self {
            Self::Windowed(b) | Self::Maximized(b) => *b,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowOptions {
    pub title: SharedString,
    pub bounds: WindowBounds,
    /// It cannot be smaller.
    pub least: Option<Size<Pixels>>,
    /// Its edges can be dragged.
    pub resizable: bool,
}

/// What is asked for in [`App::prompt_for_paths`].
#[derive(Clone, Default, Debug)]
pub struct PathPromptOptions {
    pub title: SharedString,
    /// Folders rather than files.
    pub directories: bool,
    pub multiple: bool,
}

/// An app that has not started. `info`: who it is, for the desktop.
pub struct Application(&'static AppInfo);

pub fn application(info: &'static AppInfo) -> Application {
    Application(info)
}

impl Application {
    /// Where its files are.
    pub fn with_assets(self, files: impl AssetSource) -> Self {
        picture::set_files(Rc::new(files));
        self
    }

    /// `start` opens its windows; this ends when [`App::quit`] says so.
    pub fn run(self, start: impl FnOnce(&mut App) + 'static) -> Result<(), ScreenError> {
        let info = self.0;
        gui::OnDesktop::new().with_attributes(|a| kit::startup::window_attributes(a, info)).select()?;
        let app = App::start();
        task::serve(&app);
        app.borrow_mut().change(start);
        task::run_ready();
        let end = gui::run_loop();
        // While everything that is told when something goes is still there.
        task::end();
        app.borrow_mut().change(App::end);
        end
    }
}

/// What a window of the engine tells, for the one of the app.
struct Link {
    app: Weak<RefCell<App>>,
    id: WindowId,
}

impl Link {
    /// `None` if the window is gone, or if it is it who does this.
    fn with<R>(&self, f: impl FnOnce(&mut Window, &mut App) -> R) -> Option<R> {
        let app = self.app.upgrade()?;
        let r = app.try_borrow_mut().ok()?.update_window(self.id, f);
        r
    }
}

impl gui::author::Author for Link {
    fn frame(&self, w: &Rc<gui::Window>) {
        let done = self.with(|w, cx| w.prepare(cx));
        if done.is_none() && self.app.upgrade().is_some_and(|a| a.try_borrow_mut().is_err()) {
            w.ask_frame();
        }
    }
    fn mouse(&self, _: &Rc<gui::Window>, e: &Event) -> bool {
        let took = self.with(|w, cx| w.mouse(e, cx)).unwrap_or(true);
        task::run_ready();
        took
    }
    fn key(&self, _: &Rc<gui::Window>, k: &Key, pressed: bool) -> bool {
        let took = pressed && self.with(|w, cx| w.key(k, cx)).unwrap_or(true);
        task::run_ready();
        took
    }
    fn news(&self, w: &Rc<gui::Window>) {
        let dark = w.color_scheme() == 1;
        let (active, id) = (w.is_active(), self.id);
        self.with(|w, cx| w.hear(active, dark, id, cx));
    }
}

impl Window {
    fn hear(&mut self, active: bool, dark: bool, id: WindowId, cx: &mut App) {
        let appearance = if dark { WindowAppearance::Dark } else { WindowAppearance::Light };
        if self.active != active {
            self.active = active;
            self.dirty();
            cx.tell_news(WindowNews::Activation, id);
        }
        if self.appearance != appearance {
            (self.appearance, cx.appearance) = (appearance, appearance);
            self.dirty();
            cx.tell_news(WindowNews::Appearance, id);
        }
    }
}

impl App {
    pub fn open_window<V: Render>(
        &mut self,
        o: WindowOptions,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> Result<WindowId, ScreenError> {
        let ui = ViewWindow::new()?;
        ui.set_name(o.title);
        let bounds = o.bounds.get_bounds();
        let size = [bounds.size.width.0, bounds.size.height.0];
        let least = if o.resizable { o.least.map(|s| [s.width.0, s.height.0]) } else { Some(size) };
        if let Some([w, h]) = least {
            ui.set_least_width(w);
            ui.set_least_height(h);
        }
        if !o.resizable {
            ui.set_most_width(size[0]);
            ui.set_most_height(size[1]);
        }
        ui.window().set_size(LogicalSize::new(size[0], size[1]));
        let id = WindowId(self.id());
        self.join(&ui, id);
        let shown = ui.another();
        let mut window = Window::new(id, ui);
        window.resizable = o.resizable;
        window.appearance = self.appearance;
        window.set_restored(bounds);
        self.change(|cx| {
            let view = build(&mut window, cx);
            window.set_root(view.into());
            cx.windows.insert(id, Some(Box::new(window)));
        });
        let maximized = matches!(o.bounds, WindowBounds::Maximized(_));
        self.later(move || {
            if maximized {
                shown.window().set_maximized(true);
            }
            if let Err(e) = shown.show() {
                eprintln!("{}: {e}", kit::app::app().binary);
            }
        });
        Ok(id)
    }

    /// What happens to a window of the engine goes to the one with that name.
    fn join(&self, ui: &ViewWindow, id: WindowId) {
        let link = || Rc::new(Link { app: self.me.clone(), id });
        ui.window().set_author(link());
        let l = link();
        ui.window().on_close(move || {
            // It is hidden once it is out of the app.
            let there = l.with(|w, cx| w.wants_close(cx)).is_some();
            task::run_ready();
            if there { OnClose::Stay } else { OnClose::Hide }
        });
        let l = link();
        ui.on_edited(move |id, text| {
            l.with(|w, cx| w.field_news(id, FieldNews::Edited(text), cx));
        });
        let l = link();
        ui.on_has_keys(move |id, on| {
            l.with(|w, _| w.field_has_keys(id, on));
        });
        let l = link();
        ui.on_tall(move |id, tall| {
            l.with(|w, cx| w.field_news(id, FieldNews::Tall(tall / w.ui_zoom()), cx));
        });
        let l = link();
        kit::window_drag::follow(ui, move |_, what| {
            if what == (Happened::Resized { maximized: false }) {
                l.with(|w, _| w.note_bounds());
            }
        });
        let l = link();
        kit::dropped::set_handler(move |e| {
            l.with(|w, cx| match e {
                DropEvent::Hover(files) => w.set_dropping(Some(ExternalPaths(files))),
                DropEvent::Left => w.set_dropping(None),
                DropEvent::Dropped(files) => w.dropped(ExternalPaths(files), cx),
            });
        });
    }

    /// The app is over once what is being done now is.
    pub fn quit(&mut self) {
        self.later(|| {
            let _ = gui::quit_loop();
        });
    }

    pub fn write_to_clipboard(&mut self, text: impl Into<SharedString>) {
        gui::field::copy(&text.into());
    }

    /// Another font the app has. `file` can have many weights.
    pub fn add_font(&mut self, file: &'static [u8]) {
        gui::text::add_font(file);
        self.refresh_windows();
    }
    /// Whether the system has a font of that family.
    pub fn has_font(&self, family: &str) -> bool {
        axiokyn_base::fonts::named(family, 400).is_some()
    }

    /// The desktop asks for files or folders. None if the user does not want.
    pub fn prompt_for_paths(&mut self, o: PathPromptOptions) -> oneshot::Receiver<Vec<PathBuf>> {
        let (tell, answer) = oneshot::channel();
        let app = self.me.clone();
        self.later(move || {
            let over = app.upgrade().and_then(|a| a.try_borrow().ok()?.known_window());
            let request = kit::file_dialog::Request {
                title: o.title.to_string(),
                directory: o.directories,
                multiple: o.multiple,
                over: over.unwrap_or_default(),
                ..Default::default()
            };
            kit::file_dialog::ask(request, move |paths| {
                let _ = tell.send(paths.into_iter().map(PathBuf::from).collect());
            });
        });
        answer
    }
    /// The window in use, as the system knows it.
    fn known_window(&self) -> Option<String> {
        let all = || self.windows.values().flatten();
        let w = all().find(|w| w.active).or_else(|| all().next())?;
        w.ui.window().with_desktop_window(|w| w.known_as())
    }
}
