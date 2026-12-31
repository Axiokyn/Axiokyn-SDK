// SPDX-License-Identifier: GPL-3.0-or-later
//! What every window of the app has: its colours, its buttons and edges, its
//! menus and questions, and the size it was left with.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use axiokyn_kit::curve::line;
use axiokyn_kit::geometry::{self, Geometry};
use axiokyn_kit::window_drag::{self, Happened};
use axiokyn_kit::{desktop, metrics};
use gui::native::{DesktopWindow, Stuck};
use gui::{Handle, Timer};

use super::{Kit, gui, menus, theme};
use crate::{
    Appearance, Curves, Dialogs, Drops, Menus, Panes, Pointer, Prefs, SettingsWindow, Shell, Skins, TextMetrics, Theme, WindowActions,
};

/// A window with the kit's globals: all those of an app's design.
pub trait KitWindow: Handle + 'static {
    fn theme(&self) -> Theme<'_>;
    fn metrics(&self) -> TextMetrics<'_>;
    fn pointer(&self) -> Pointer<'_>;
    fn skins(&self) -> Skins<'_>;
    fn actions(&self) -> WindowActions<'_>;
    fn shell(&self) -> Shell<'_>;
    fn prefs(&self) -> Prefs<'_>;
    fn menus(&self) -> Menus<'_>;
    fn dialogs(&self) -> Dialogs<'_>;
    fn drops(&self) -> Drops<'_>;
    fn panes(&self) -> Panes<'_>;
    fn curves(&self) -> Curves<'_>;
    fn appearance(&self) -> Appearance<'_>;
}

impl<C> KitWindow for C
where
    C: Handle + 'static,
    for<'a> Theme<'a>: gui::Global<'a, C>,
    for<'a> TextMetrics<'a>: gui::Global<'a, C>,
    for<'a> Pointer<'a>: gui::Global<'a, C>,
    for<'a> Skins<'a>: gui::Global<'a, C>,
    for<'a> WindowActions<'a>: gui::Global<'a, C>,
    for<'a> Shell<'a>: gui::Global<'a, C>,
    for<'a> Prefs<'a>: gui::Global<'a, C>,
    for<'a> Menus<'a>: gui::Global<'a, C>,
    for<'a> Dialogs<'a>: gui::Global<'a, C>,
    for<'a> Drops<'a>: gui::Global<'a, C>,
    for<'a> Panes<'a>: gui::Global<'a, C>,
    for<'a> Curves<'a>: gui::Global<'a, C>,
    for<'a> Appearance<'a>: gui::Global<'a, C>,
{
    fn theme(&self) -> Theme<'_> {
        self.global()
    }
    fn metrics(&self) -> TextMetrics<'_> {
        self.global()
    }
    fn pointer(&self) -> Pointer<'_> {
        self.global()
    }
    fn skins(&self) -> Skins<'_> {
        self.global()
    }
    fn actions(&self) -> WindowActions<'_> {
        self.global()
    }
    fn shell(&self) -> Shell<'_> {
        self.global()
    }
    fn prefs(&self) -> Prefs<'_> {
        self.global()
    }
    fn menus(&self) -> Menus<'_> {
        self.global()
    }
    fn dialogs(&self) -> Dialogs<'_> {
        self.global()
    }
    fn drops(&self) -> Drops<'_> {
        self.global()
    }
    fn panes(&self) -> Panes<'_> {
        self.global()
    }
    fn curves(&self) -> Curves<'_> {
        self.global()
    }
    fn appearance(&self) -> Appearance<'_> {
        self.global()
    }
}

/// The globals of one window, whichever it is.
pub(super) struct View<'a> {
    pub window: &'a gui::Window,
    pub theme: Theme<'a>,
    pub skins: Skins<'a>,
    pub shell: Shell<'a>,
    pub prefs: Prefs<'a>,
    pub menus: Menus<'a>,
    pub dialogs: Dialogs<'a>,
    pub panes: Panes<'a>,
    pub appearance: Appearance<'a>,
}

type Look = Box<dyn Fn(&mut dyn FnMut(&View))>;

/// A window of the app.
pub(super) struct Frame {
    /// Its name in the settings ("windows/<key>").
    key: String,
    look: Look,
    /// Its size when it was not maximized, in logical pixels.
    size: Cell<Option<(u32, u32)>>,
    /// The app says its size each time.
    on_edge: Cell<bool>,
    pub menu: RefCell<menus::Open>,
    pub answer: RefCell<Option<menus::Answer>>,
}

impl Frame {
    /// `f` with its globals, while the window exists.
    pub fn with<R>(&self, f: impl FnOnce(&View) -> R) -> Option<R> {
        let mut f = Some(f);
        let mut result = None;
        (self.look)(&mut |view| result = f.take().map(|f| f(view)));
        result
    }
}

impl Kit {
    /// Makes `window` one of the app's: with its colours, its frame and its
    /// menus. `key` names it in the settings, where its size is kept. Closing
    /// it hides it. Once for each window, before it is shown.
    pub fn attach<C: KitWindow>(&self, window: &C, key: &str) {
        let weak = window.weak();
        let look: Look = Box::new(move |f| {
            if let Some(w) = weak.upgrade() {
                f(&View {
                    window: w.window(),
                    theme: w.theme(),
                    skins: w.skins(),
                    shell: w.shell(),
                    prefs: w.prefs(),
                    menus: w.menus(),
                    dialogs: w.dialogs(),
                    panes: w.panes(),
                    appearance: w.appearance(),
                });
            }
        });
        let frame = Rc::new(Frame {
            key: key.to_owned(),
            look,
            size: Cell::new(None),
            on_edge: Cell::new(false),
            menu: RefCell::default(),
            answer: RefCell::default(),
        });
        // One made again takes the place of the one that went.
        let gone = self.0.frames.borrow().iter().position(|f| f.key == key && f.with(|_| ()).is_none());
        let mut frames = self.0.frames.borrow_mut();
        let index = gone.unwrap_or(frames.len());
        if index == frames.len() {
            frames.push(frame.clone());
        } else {
            frames[index] = frame.clone();
        }
        drop(frames);
        install_metrics(window);
        window.curves().on_path(|values, from, to, width, height, down| {
            line(&gui::Model::iter(&values).collect::<Vec<f32>>(), (from, to), (width, height), down).into()
        });
        self.fill_shell(window);
        self.connect_frame(window, index);
        self.connect_prefs(window);
        self.connect_menus(window, index);
        self.connect_panes(window);
        self.connect_ground(window);
        self.apply_look(&frame);
        self.fill_prefs(&frame);
        if !self.0.offscreen
            && let Some(g) = self.kept_geometry(key)
        {
            window.window().set_size(gui::LogicalSize::new(g.width as f32, g.height as f32));
        }
    }

    pub(super) fn frame(&self, index: usize) -> Rc<Frame> {
        self.0.frames.borrow()[index].clone()
    }

    /// The window last pressed, else the app's.
    pub(super) fn current_frame(&self) -> Rc<Frame> {
        let current = self.frame(self.0.current.get());
        if current.with(|v| v.window.is_visible()).unwrap_or(false) { current } else { self.frame(0) }
    }

    /// Shows a window as it was left (`attach` it first), or brings it to the
    /// front.
    pub fn show_window<C: KitWindow>(&self, window: &C) -> super::Result {
        if self.0.offscreen {
            window.show()?;
            return Ok(());
        }
        if window.window().is_visible() {
            desktop::raise::raise(window, None);
            return Ok(());
        }
        window.show()?;
        if self.frame_of(window).and_then(|f| self.kept_geometry(&f.key)).is_some_and(|g| g.maximized) {
            window.window().set_maximized(true);
            window.actions().set_maximized(true);
        }
        Ok(())
    }

    fn frame_of<C: KitWindow>(&self, window: &C) -> Option<Rc<Frame>> {
        let is_it = |f: &&Rc<Frame>| f.with(|v| std::ptr::eq(v.window, window.window())).unwrap_or(false);
        self.0.frames.borrow().iter().find(is_it).cloned()
    }

    /// Shows an `EdgeWindow` (`attach` it first) on an edge of the screen, or
    /// moves it to another one. `window.hide()` takes it away. (On GNOME's
    /// Wayland there is no such thing: it is one more of the windows.)
    pub fn show_on_edge<C: KitWindow>(&self, window: &C, how: Stuck) -> super::Result {
        self.frame_of(window).iter().for_each(|f| f.on_edge.set(true));
        window.window().stick(Some(how));
        window.show()?;
        Ok(())
    }

    /// Opens Settings, or brings it to the front.
    pub fn open_settings(&self) {
        if self.0.settings_window.borrow().is_none() {
            match SettingsWindow::new() {
                Ok(window) => {
                    self.attach(&window, "settings");
                    *self.0.settings_window.borrow_mut() = Some(window);
                }
                Err(e) => return eprintln!("{}: settings: {e}", self.info().binary),
            }
        }
        // The panel may have come since.
        self.check_tray();
        if let Some(window) = self.settings_window()
            && let Err(e) = self.show_window(&window)
        {
            eprintln!("{}: settings: {e}", self.info().binary);
        }
    }

    /// The settings window, once it has been opened: to fill what the app put
    /// in it.
    pub fn settings_window(&self) -> Option<SettingsWindow> {
        self.0.settings_window.borrow().as_ref().map(Handle::another)
    }

    fn fill_shell<C: KitWindow>(&self, window: &C) {
        let info = self.info();
        let shell = window.shell();
        let (first, second) = if info.wordmark == ("", "") { (info.name, "") } else { info.wordmark };
        shell.set_name(info.name.into());
        shell.set_mark_first(first.into());
        shell.set_mark_second(second.into());
        shell.set_version(info.version.into());
        shell.set_summary(super::tr("App", info.summary).into());
        shell.set_website(info.website.into());
        shell.set_source(info.source.into());
        shell.set_license(info.license.into());
        let weak = window.weak();
        shell.on_open_link(move |address| {
            if let Some(w) = weak.upgrade() {
                desktop::open::link_from(&address, w.window());
            }
        });
        let f = self.hook(|kit, ()| kit.open_settings());
        shell.on_open_settings(move || f(()));
        let f = self.hook(|kit, ()| kit.restart());
        shell.on_restart(move || f(()));
        let f = self.hook(|kit, ()| {
            kit.quit();
        });
        shell.on_quit(move || f(()));
    }

    /// The frame's buttons and edges, through the desktop.
    fn connect_frame<C: KitWindow>(&self, window: &C, index: usize) {
        /// `f` with the window, while it exists.
        fn on<C: Handle + 'static>(window: &C, f: impl Fn(&C) + 'static) -> impl Fn() + 'static {
            let weak = window.weak();
            move || {
                if let Some(w) = weak.upgrade() {
                    f(&w);
                }
            }
        }
        let actions = window.actions();
        actions.on_minimize(on(window, window_drag::minimize));
        actions.on_toggle_maximize(on(window, |w| {
            let maximized = !w.window().is_maximized();
            w.window().set_maximized(maximized);
            w.actions().set_maximized(maximized);
        }));
        actions.on_start_move(on(window, |w| {
            // The second press of a double click.
            if window_drag::start_move(w) && w.actions().get_show_maximize() {
                w.actions().invoke_toggle_maximize();
            }
        }));
        let weak = window.weak();
        actions.on_start_resize(move |edge| {
            if let Some(w) = weak.upgrade() {
                window_drag::start_resize(&w, &edge);
            }
        });
        let f = self.hook(move |kit, ()| kit.closed(index));
        actions.on_close(move || f(()));
        // The desktop's close (Alt+F4, the taskbar) goes the same way.
        let f = self.hook(move |kit, ()| kit.closed(index));
        window.window().on_close(move || {
            f(());
            gui::OnClose::Stay
        });
        let kit = self.weak();
        window_drag::follow(window, move |w, what| {
            let Some(kit) = kit.upgrade().map(Kit) else { return };
            match what {
                Happened::Resized { maximized } => {
                    w.actions().set_maximized(maximized);
                    if !maximized {
                        kit.frame(index).size.set(Some(size(w.window())));
                    }
                }
                Happened::Pressed(x, y) => {
                    kit.0.current.set(index);
                    let pointer = w.pointer();
                    pointer.set_x(x);
                    pointer.set_y(y);
                    pointer.set_presses(pointer.get_presses().wrapping_add(1));
                }
                Happened::Scaled => w.shell().invoke_ground_changed(),
                Happened::Taken(taken) => kit.files_went(taken),
            }
        });
    }

    /// The decorated ground (Settings › Appearance › Background), painted once
    /// a change is through: several properties change together.
    fn connect_ground<C: KitWindow>(&self, window: &C) {
        let weak = window.weak();
        let pending = Rc::new(Cell::new(false));
        let painted = Rc::new(RefCell::new(None));
        window.shell().on_ground_changed(move || {
            if pending.replace(true) {
                return;
            }
            let (weak, pending, painted) = (weak.clone(), pending.clone(), painted.clone());
            Timer::once(std::time::Duration::ZERO, move || {
                pending.set(false);
                if let Some(w) = weak.upgrade() {
                    theme::paint_ground(w.window(), &w.theme(), &mut painted.borrow_mut());
                }
            });
        });
    }

    /// The close button of the window `index`.
    fn closed(&self, index: usize) {
        if index == 0 && !self.closes_to_tray() {
            self.quit();
            return;
        }
        let frame = self.frame(index);
        self.keep_geometry(&frame);
        self.save_soon();
        frame.with(|v| v.window.hide());
    }

    fn kept_geometry(&self, key: &str) -> Option<Geometry> {
        geometry::parse(&self.0.settings.borrow().text(&format!("windows/{key}"), ""))
    }

    pub(super) fn keep_geometry(&self, frame: &Frame) {
        let now = frame.with(|v| v.window.is_visible().then(|| (v.window.is_maximized(), size(v.window))));
        let Some(Some((maximized, now))) = now.filter(|_| !frame.on_edge.get()) else { return };
        // Maximized: the size it goes back to.
        let before = || frame.size.get().or_else(|| self.kept_geometry(&frame.key).map(|g| (g.width, g.height)));
        let (width, height) = if maximized { before().unwrap_or(now) } else { now };
        if width == 0 || height == 0 {
            return;
        }
        let text = geometry::write(&Geometry { width, height, maximized });
        self.0.settings.borrow_mut().set_text(&format!("windows/{}", frame.key), text);
    }
}

/// A window's size in logical pixels.
pub(super) fn size(window: &gui::Window) -> (u32, u32) {
    let size = window.size().to_logical(window.scale_factor().max(0.1));
    (size.width.round() as u32, size.height.round() as u32)
}

/// Gives a window's `TextMetrics` its widths. Each reads `Theme.font-family`,
/// so what was measured is measured again when the font changes (the engine
/// keeps a pure callback's result until a property it read changes).
fn install_metrics<C: KitWindow>(window: &C) {
    let font = |window: &C| {
        let weak = window.weak();
        move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.theme().get_font_family();
            }
        }
    };
    let heavy = |weight: i32| weight.clamp(100, 900) as u16;
    let g = window.metrics();
    let f = font(window);
    g.on_width(move |text, px, weight| {
        f();
        metrics::hinted_width(&text, px, heavy(weight), 0.0)
    });
    let f = font(window);
    g.on_spaced_width(move |text, px, weight, spacing| {
        f();
        metrics::hinted_width(&text, px, heavy(weight), spacing)
    });
    let f = font(window);
    g.on_tnum_width(move |text, px, weight| {
        f();
        metrics::hinted_tnum_width(&text, px, heavy(weight))
    });
}
