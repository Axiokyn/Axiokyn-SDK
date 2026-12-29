// SPDX-License-Identifier: GPL-3.0-or-later
//! The kit's side of the interface: [`run`] starts an app and [`Kit`] is what
//! the app does with its window, its settings, its menus and the desktop.
//!
//! This is compiled inside each app's interface crate (crates/kit-build adds
//! it as the module `kit`), so that it can be written against the windows and
//! the globals made from that app's design.
//!
//! ```ignore
//! use my_app_ui::kit::{self, Item, Menu};
//!
//! fn main() -> kit::Result {
//!     kit::run(&APP, |kit| {
//!         kit.on_menu("file", |_, about| {
//!             let file = about.to_owned();
//!             Menu::new().add(Item::new("Open", move |kit| kit.message(&file)))
//!         });
//!     })
//! }
//! ```

mod frame;
mod menus;
mod prefs;
mod theme;
mod tray;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use axiokyn_kit::desktop::instance::{self, Asked, Claim, Request};
use axiokyn_kit::{Settings, dropped, file_dialog, i18n, screenshot, startup};
use gui::{AnyRows, Handle, Model, RowList, Timer};

use crate::{MainWindow, SettingsWindow};
pub use axiokyn_gui as gui;
pub use axiokyn_kit::desktop::{notify, open, tray_menu};
pub use axiokyn_kit::file_dialog::Request as FileRequest;
pub use axiokyn_kit::i18n::{tr, trf};
pub use axiokyn_kit::{AppInfo, app_icons, panic_guard, paths};
use frame::Frame;
pub use frame::KitWindow;
pub use menus::{Item, Menu, Place, Question};

/// What [`run`] ends with: `fn main() -> kit::Result`.
pub type Result = std::result::Result<(), Box<dyn std::error::Error>>;

type On<A> = Rc<dyn Fn(&Kit, A)>;
type Hooks<A> = RefCell<Vec<On<A>>>;

/// The app while it runs. It is cheap to clone; what the app is told of comes
/// with a `&Kit`, so there is seldom need to.
#[derive(Clone)]
pub struct Kit(Rc<Inner>);

struct Inner {
    info: &'static AppInfo,
    window: MainWindow,
    /// Made the first time it is opened.
    settings_window: RefCell<Option<SettingsWindow>>,
    settings: RefCell<Settings>,
    save_timer: Timer,
    message_timer: Timer,
    /// Every window, the app's first.
    frames: RefCell<Vec<Rc<Frame>>>,
    /// The one last pressed: where a question is asked.
    current: Cell<usize>,
    menus: RefCell<HashMap<String, menus::Maker>>,
    tray: tray::State,
    files: RefCell<Option<On<Vec<String>>>>,
    on_setting: Hooks<String>,
    on_page: Hooks<String>,
    on_action: RefCell<HashMap<String, On<()>>>,
    on_quit: RefCell<Vec<Rc<dyn Fn(&Kit) -> bool>>>,
    instance: RefCell<Option<instance::Instance>>,
    restarting: Cell<bool>,
    /// A picture is being taken, there is no desktop.
    offscreen: bool,
}

thread_local! {
    static KIT: RefCell<Weak<Inner>> = const { RefCell::new(Weak::new()) };
}

/// Runs `f` with the app on the interface's thread, from any other: what a
/// thread has to say when it is done.
pub fn later(f: impl FnOnce(&Kit) + Send + 'static) {
    // Nobody to hear it: the app is ending.
    let _ = gui::on_main_thread(move || {
        if let Some(kit) = KIT.with(|k| k.borrow().upgrade()) {
            f(&Kit(kit));
        }
    });
}

/// Runs `f` with the app now: for the design's callbacks, whatever they are
/// told.
///
/// ```ignore
/// editor.on_opened(|path| kit::here(|kit| open(kit, &path)));
/// ```
///
/// Without an app (it is ending) nothing runs, and what comes back is empty.
pub fn here<R: Default>(f: impl FnOnce(&Kit) -> R) -> R {
    KIT.with(|k| k.borrow().upgrade()).map_or_else(R::default, |kit| f(&Kit(kit)))
}

/// The rows of a list of the design: `global.set_items(kit::rows(items))`.
pub fn rows<T: Clone + 'static>(all: Vec<T>) -> AnyRows<T>
where
    RowList<T>: Model<Data = T>,
{
    AnyRows::new(RowList::from(all))
}

/// What a list of the design has now, to change it and set it again.
pub fn items<T>(rows: &AnyRows<T>) -> Vec<T> {
    rows.iter().collect()
}

/// Runs the app `info` says until it is quit. `start` is called once with the
/// window made and not shown yet: it fills it and says what to do with what
/// happens. If the app is open already, that one comes to the front (with the
/// files it was asked to open) and this returns at once.
pub fn run(info: &'static AppInfo, start: impl FnOnce(&Kit)) -> Result {
    startup::begin(info);
    // First of all: it sets a variable, and D-Bus starts threads.
    let settings = Settings::open_default();
    startup::set_scale(&settings);
    let picture = std::env::var("AXIOKYN_SCREENSHOT").ok();
    // What this run is asked for.
    let asked = Asked { request: instance::from_args(std::env::args().skip(1)), token: instance::own_token() };
    let mut only = None;
    if info.one_instance && picture.is_none() {
        match instance::claim_session(info.id, &asked) {
            Claim::First(instance) => only = Some(instance),
            Claim::Forwarded => return Ok(()),
            Claim::Alone => {}
        }
    }
    // The language: Settings › General › Interface language, else the system's.
    i18n::load(crate::LANGUAGES, &i18n::language(&settings.text("general/language", "")));
    let offscreen = picture.as_ref().map(|_| screenshot::install());
    if offscreen.is_none() {
        gui::OnDesktop::new().with_attributes(|a| startup::window_attributes(a, info)).select()?;
    }
    let window = MainWindow::new()?;
    // The design's own texts (@say): they are there once a window is.
    i18n::select_interface();
    let kit = Kit(Rc::new(Inner {
        info,
        window,
        settings_window: RefCell::default(),
        settings: RefCell::new(settings),
        save_timer: Timer::default(),
        message_timer: Timer::default(),
        frames: RefCell::default(),
        current: Cell::new(0),
        menus: RefCell::default(),
        tray: tray::State::default(),
        files: RefCell::default(),
        on_setting: RefCell::default(),
        on_page: RefCell::default(),
        on_action: RefCell::default(),
        on_quit: RefCell::default(),
        instance: RefCell::new(only),
        restarting: Cell::new(false),
        offscreen: offscreen.is_some(),
    }));
    KIT.with(|k| *k.borrow_mut() = Rc::downgrade(&kit.0));
    kit.attach(kit.window(), "main");
    kit.connect();
    start(&kit);

    if let (Some(path), Some(offscreen)) = (picture, offscreen) {
        kit.pose()?;
        screenshot::capture(&offscreen, &path);
        return Ok(());
    }
    kit.check_tray();
    kit.show_window(kit.window())?;
    dropped::watch_wayland(kit.window().weak());
    if let Some(instance) = kit.0.instance.borrow().as_ref() {
        instance.on_asked(|asked| later(move |kit| kit.asked(asked)));
    }
    if asked.request != Request::Activate {
        later(move |kit| kit.requested(asked.request));
    }
    // Until quit() (not when the window hides: it may go to the panel).
    gui::run_loop()?;
    kit.save_now();
    // The name on D-Bus goes first, or the new one would find this one there.
    drop(kit.0.instance.take());
    if kit.0.restarting.get() {
        startup::start_again();
    }
    Ok(())
}

impl Kit {
    pub fn info(&self) -> &'static AppInfo {
        self.0.info
    }

    /// The app's window.
    pub fn window(&self) -> &MainWindow {
        &self.0.window
    }

    fn weak(&self) -> Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    /// `f` with the app, while there is one: for what a window calls.
    fn hook<A>(&self, f: impl Fn(&Kit, A) + 'static) -> impl Fn(A) + 'static {
        let weak = self.weak();
        move |a| {
            if let Some(kit) = weak.upgrade() {
                f(&Kit(kit), a);
            }
        }
    }

    fn tell<A: Clone>(&self, hooks: &Hooks<A>, what: &A) {
        // (Cloned out: one of them may add another.)
        let all = hooks.borrow().clone();
        for f in all {
            f(self, what.clone());
        }
    }

    /// What only the app's window has.
    fn connect(&self) {
        let shell = self.window().shell();
        let width = self.0.settings.borrow().number("windows/sidebar", 0.0);
        if width >= 100.0 {
            shell.set_sidebar_width(width as f32);
        }
        let f = self.hook(|kit, ()| {
            let width = kit.window().shell().get_sidebar_width();
            kit.0.settings.borrow_mut().set_number("windows/sidebar", width.round() as f64);
            kit.save_soon();
        });
        shell.on_sidebar_resized(move || f(()));
        let f = self.hook(|kit, page: gui::SharedText| kit.tell(&kit.0.on_page, &page.to_string()));
        shell.on_page_changed(f);
        let f = self.hook(|kit, event| kit.dragged(event));
        dropped::set_handler(f);
    }

    /// How the picture is wanted: AXIOKYN_SCREENSHOT_PAGE=id opens that page,
    /// AXIOKYN_SCREENSHOT_WINDOW=settings is the settings window's (and the
    /// page, its tab).
    fn pose(&self) -> Result {
        self.window().show()?;
        let page = std::env::var("AXIOKYN_SCREENSHOT_PAGE").unwrap_or_default();
        if std::env::var("AXIOKYN_SCREENSHOT_WINDOW").is_ok_and(|w| w == "settings") {
            self.open_settings();
            if let (false, Some(settings)) = (page.is_empty(), self.settings_window()) {
                settings.set_tab(page.into());
            }
        } else if !page.is_empty() {
            self.set_page(&page);
        }
        Ok(())
    }

    // --- The page -----------------------------------------------------------------------

    /// The page shown: its `NavItem`'s id.
    pub fn page(&self) -> String {
        self.window().shell().get_page().to_string()
    }

    pub fn set_page(&self, id: &str) {
        self.window().shell().set_page(id.into());
    }

    /// Each time another page is shown.
    pub fn on_page(&self, f: impl Fn(&Kit, &str) + 'static) {
        self.0.on_page.borrow_mut().push(Rc::new(move |kit, page| f(kit, &page)));
    }

    // --- Saying something ------------------------------------------------------------------

    /// A line at the bottom of the window for a few seconds.
    pub fn message(&self, text: &str) {
        self.window().shell().set_message(text.into());
        // Longer for a longer one: about how fast one reads.
        let time = Duration::from_millis((2500 + 50 * text.chars().count() as u64).min(10_000));
        let f = self.hook(|kit, ()| kit.window().shell().set_message(Default::default()));
        self.0.message_timer.start(gui::Times::Once, time, move || f(()));
    }

    /// A notification of the desktop, for what ends while nobody is looking.
    pub fn notify(&self, title: &str, text: &str) {
        notify::show(title, text);
    }

    // --- Files --------------------------------------------------------------------------

    /// Asks for files or folders with the desktop's dialog; `done` gets their
    /// paths, or is not called when nothing was chosen.
    pub fn choose_files(&self, request: FileRequest, done: impl FnOnce(&Kit, Vec<String>) + 'static) {
        let weak = self.weak();
        file_dialog::ask(request, move |paths| {
            if let (false, Some(kit)) = (paths.is_empty(), weak.upgrade()) {
                done(&Kit(kit), paths);
            }
        });
    }

    /// The app opens files: those it is started with (or asked for while it
    /// runs) and those dropped on its window, where `hint` says what the drop
    /// will do.
    pub fn on_files(&self, hint: &str, f: impl Fn(&Kit, Vec<String>) + 'static) {
        self.window().drops().set_hint(hint.into());
        *self.0.files.borrow_mut() = Some(Rc::new(f));
    }

    fn dragged(&self, event: dropped::DropEvent) {
        use dropped::DropEvent as E;
        if self.0.files.borrow().is_none() {
            return;
        }
        self.window().drops().set_shown(matches!(event, E::Hover(_)));
        if let E::Dropped(paths) = event {
            self.requested(Request::Open(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect()));
        }
    }

    /// A quick action of the desktop file (`--action=name`).
    pub fn on_action(&self, name: &str, f: impl Fn(&Kit) + 'static) {
        self.0.on_action.borrow_mut().insert(name.to_owned(), Rc::new(move |kit, ()| f(kit)));
    }

    /// Another run of the app was asked for something and left it to this one.
    fn asked(&self, asked: Asked) {
        axiokyn_kit::desktop::raise::raise(self.window(), asked.token);
        self.requested(asked.request);
    }

    fn requested(&self, request: Request) {
        match request {
            Request::Activate => {}
            Request::Open(files) => {
                let f = self.0.files.borrow().clone();
                if let (Some(f), false) = (f, files.is_empty()) {
                    f(self, files);
                }
            }
            Request::Action(name) => {
                let f = self.0.on_action.borrow().get(&name).cloned();
                if let Some(f) = f {
                    f(self, ());
                }
            }
        }
    }

    // --- The end ------------------------------------------------------------------------

    /// To the front, also out of the panel.
    pub fn raise(&self) {
        axiokyn_kit::desktop::raise::raise(self.window(), None);
    }

    /// Before the app ends: to save what it has open. It stays when `f` says
    /// false (it asked something first, and will call [`Kit::quit`] again).
    pub fn on_quit(&self, f: impl Fn(&Kit) -> bool + 'static) {
        self.0.on_quit.borrow_mut().push(Rc::new(f));
    }

    /// Ends the app, also when closing leaves it in the panel. False when
    /// [`Kit::on_quit`] had it stay.
    pub fn quit(&self) -> bool {
        let all = self.0.on_quit.borrow().clone();
        if !all.iter().all(|f| f(self)) {
            self.raise();
            return false;
        }
        for frame in self.0.frames.borrow().iter() {
            self.keep_geometry(frame);
        }
        let _ = gui::quit_loop();
        true
    }

    /// Ends it and starts it again: a new language or interface scale.
    pub fn restart(&self) {
        self.0.restarting.set(true);
        if !self.quit() {
            self.0.restarting.set(false);
        }
    }
}
