// SPDX-License-Identifier: GPL-3.0-or-later
//! The tray icon on Linux: a StatusNotifierItem (`org.kde.StatusNotifierItem`)
//! registered with `org.kde.StatusNotifierWatcher`, with its menu exported as
//! `com.canonical.dbusmenu`. KDE Plasma, GNOME's AppIndicator extension,
//! waybar, XFCE's and LXQt's panels all read it.
//!
//! The menu is the app's ([`Entry`]); a left click on the icon is
//! [`Command::Activate`]. What the panel asks for arrives on a D-Bus thread:
//! hand it to the interface's and return. Dropping the [`Tray`] takes the
//! icon off the panel.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use super::bus::{Answer, Bus, Error, Interface, Signals, To, Value};
use super::tray_menu::{Command, Entry};
use crate::app::app;

pub const WATCHER: &str = "org.kde.StatusNotifierWatcher";
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
pub const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
pub const ITEM_PATH: &str = "/StatusNotifierItem";
pub const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
/// Where a tray icon's menu is exported.
pub const MENU_PATH: &str = "/MenuBar";

/// The menu's root; its rows are 1, 2, 3… in order.
const ROOT: i32 = 0;

/// The bus name an item takes: `org.kde.StatusNotifierItem-<pid>-<n>`
/// (`n` counts the tray icons the process has made, from 1).
pub fn item_service_name(pid: u32, n: u32) -> String {
    format!("{ITEM_INTERFACE}-{pid}-{n}")
}

/// A dbusmenu label for plain text: `_` marks an access key there, so a
/// literal one is doubled.
pub fn menu_label(text: &str) -> String {
    text.replace('_', "__")
}

/// SNI pixmaps: (width, height, ARGB32 in network byte order).
pub type Pixmap = (i32, i32, Vec<u8>);

/// The app's icon (`AppInfo::icons`) as SNI pixmaps, only the sizes up to 64
/// px, to save D-Bus bandwidth; the panel scales the closest one.
pub fn icon_pixmaps() -> &'static [Pixmap] {
    static PIXMAPS: OnceLock<Vec<Pixmap>> = OnceLock::new();
    PIXMAPS.get_or_init(|| app().icons.iter().filter_map(|png| argb_pixmap(png)).filter(|p| p.0 <= 64).collect())
}

/// A PNG as an SNI pixmap.
fn argb_pixmap(png: &[u8]) -> Option<Pixmap> {
    let image = axiokyn_base::png::read(png)?;
    let data = image.rgba.as_chunks().0.iter().flat_map(|&[r, g, b, a]| [a, r, g, b]).collect();
    Some((i32::try_from(image.width).ok()?, i32::try_from(image.height).ok()?, data))
}

// --- Shared state ---------------------------------------------------------------

type CommandFn = Box<dyn Fn(Command) + Send + Sync>;

struct State {
    entries: Vec<Entry>,
    tooltip: String,
    /// The menu layout's revision (LayoutUpdated).
    revision: u32,
}

impl State {
    fn entry(&self, id: i32) -> Option<&Entry> {
        usize::try_from(id - 1).ok().and_then(|i| self.entries.get(i))
    }

    /// The menu's ids, in order.
    fn ids(&self) -> std::ops::RangeInclusive<i32> {
        1..=self.entries.len() as i32
    }

    /// An item's properties, or None for an id the menu doesn't have.
    fn properties(&self, id: i32) -> Option<Vec<(&'static str, Value)>> {
        if id == ROOT {
            return Some(vec![("children-display", Value::from("submenu"))]);
        }
        let e = self.entry(id)?;
        if e.separator {
            return Some(vec![("type", Value::from("separator"))]);
        }
        let mut all = vec![("label", Value::from(menu_label(&e.text))), ("enabled", Value::from(e.enabled))];
        if let Some(checked) = e.checked {
            all.push(("toggle-type", Value::from("checkmark")));
            all.push(("toggle-state", Value::from(i32::from(checked))));
        }
        Some(all)
    }

    /// The properties asked for (all of them when `names` is empty).
    fn filtered(&self, id: i32, names: &[&str]) -> Option<Value> {
        let props = self.properties(id)?;
        Some(Value::map(props.into_iter().filter(|(k, _)| names.is_empty() || names.contains(k))))
    }

    /// `(ia{sv}av)` for `id`, children down to `depth` levels (-1: all).
    fn layout(&self, id: i32, depth: i32, names: &[&str]) -> Option<Value> {
        let props = self.filtered(id, names)?;
        // The rows have nothing under them.
        let rows = (id == ROOT && depth != 0).then(|| self.ids()).into_iter().flatten();
        let children = rows.filter_map(|child| self.layout(child, depth - 1, names)).map(Value::any).collect();
        Some(Value::Struct(vec![id.into(), props, Value::List("v".into(), children)]))
    }
}

struct Ctx {
    state: Mutex<State>,
    on_command: CommandFn,
    activation_token: Mutex<Option<String>>,
}

impl Ctx {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, command: Command) {
        (self.on_command)(command);
    }
}

// --- The tray icon ---------------------------------------------------------------

/// Tray icons made by this process, for their bus names.
static INSTANCES: AtomicU32 = AtomicU32::new(0);

/// The tray icon on the panel, while it lives.
pub struct Tray {
    bus: Bus,
    ctx: Arc<Ctx>,
    /// The well-known name held, if it could be.
    name: Option<String>,
    registered: Arc<AtomicBool>,
}

const THE_WATCHER: To = To { name: WATCHER, path: WATCHER_PATH, interface: WATCHER };

impl Tray {
    /// [`Tray::available`] on the session's bus.
    pub fn in_session() -> bool {
        Bus::session().is_ok_and(|bus| Self::available(&bus))
    }

    /// Puts the icon on the session's panel; None (and why, on stderr) when
    /// it could not be.
    pub fn try_start(entries: Vec<Entry>, on_command: impl Fn(Command) + Send + Sync + 'static) -> Option<Tray> {
        let tray = Bus::session().and_then(|bus| Self::start(bus, entries, on_command));
        tray.map_err(|e| eprintln!("{}: tray: {e}", app().binary)).ok()
    }

    /// Whether a panel shows tray icons: the watcher is on the bus and a host
    /// has registered with it.
    pub fn available(bus: &Bus) -> bool {
        // (Asked first whether it is there, so as not to start one.)
        let shown = || bus.property_within(Duration::from_secs(2), THE_WATCHER, "IsStatusNotifierHostRegistered");
        bus.has(WATCHER) && shown().is_ok_and(|v| v.bool() == Some(true))
    }

    /// Puts the icon on the panel, through a bus that is only for it;
    /// `on_command` runs on the thread of the bus for each command (hand it
    /// to the UI thread and return).
    ///
    /// The watcher missing is no error: the icon registers whenever one
    /// appears (also again after the panel restarts).
    pub fn start(
        bus: Bus,
        entries: Vec<Entry>,
        on_command: impl Fn(Command) + Send + Sync + 'static,
    ) -> Result<Tray, Error> {
        let ctx = Arc::new(Ctx {
            state: Mutex::new(State { entries, tooltip: app().name.to_owned(), revision: 1 }),
            on_command: Box::new(on_command),
            activation_token: Mutex::new(None),
        });
        bus.serve_interface(ITEM_PATH, item(&ctx));
        bus.serve_interface(MENU_PATH, menu(&ctx));
        let mut name = None;
        let service = match bus.name() {
            Some(unique) => {
                let mine = item_service_name(std::process::id(), INSTANCES.fetch_add(1, Ordering::Relaxed) + 1);
                // A Flatpak may own only the names its manifest lists (and
                // the pid is the sandbox's): the item goes then by the
                // connection's own name, which watchers take as well.
                name = Some(mine).filter(|n| bus.take(n).unwrap_or(false));
                name.clone().unwrap_or_else(|| unique.to_owned())
            }
            // Without names the watcher takes an object path and the sender
            // instead (as KDE's does).
            None => ITEM_PATH.to_owned(),
        };
        let registered = Arc::new(AtomicBool::new(false));
        // Again each time a watcher takes the name: the panel restarted.
        let changes = Signals {
            from: if bus.name().is_some() { "org.freedesktop.DBus".into() } else { String::new() },
            path: "/org/freedesktop/DBus".into(),
            interface: "org.freedesktop.DBus".into(),
            name: "NameOwnerChanged".into(),
            first: WATCHER.into(),
        };
        // Listening first: a watcher appearing meanwhile is not missed.
        let (to, is) = (service.clone(), registered.clone());
        bus.listen(changes, move |bus, m| {
            if m.text(2).is_empty() { is.store(false, Ordering::SeqCst) } else { register(bus, &to, &is) }
        })?;
        register(&bus, &service, &registered);
        Ok(Tray { bus, ctx, name, registered })
    }

    /// The watcher took the icon (it may come later than [`Tray::start`]).
    pub fn is_registered(&self) -> bool {
        self.registered.load(Ordering::SeqCst)
    }

    /// The bus name held (None on a peer-to-peer connection).
    pub fn service_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Another menu (a text, a tick or a row changed).
    pub fn set_entries(&self, entries: Vec<Entry>) {
        let revision = {
            let mut s = self.ctx.state();
            if s.entries == entries {
                return;
            }
            s.entries = entries;
            s.revision = s.revision.wrapping_add(1);
            s.revision
        };
        // The whole layout again: rows may have come or gone.
        let _ = self.bus.signal(MENU_PATH, MENU_INTERFACE, "LayoutUpdated", vec![revision.into(), ROOT.into()]);
    }

    /// The tooltip (the app's name until it is set).
    pub fn set_tooltip(&self, text: &str) {
        {
            let mut s = self.ctx.state();
            if s.tooltip == text {
                return;
            }
            s.tooltip = text.to_string();
        }
        let _ = self.bus.signal(ITEM_PATH, ITEM_INTERFACE, "NewToolTip", vec![]);
    }

    /// The XDG activation token the panel sent before the last click
    /// (ProvideXdgActivationToken), for raising the window on Wayland.
    pub fn take_activation_token(&self) -> Option<String> {
        self.ctx.activation_token.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // The watcher drops the item when its name goes, also if the bus were
        // to stay open.
        if let Some(name) = &self.name {
            self.bus.leave(name);
        }
    }
}

fn register(bus: &Bus, service: &str, registered: &Arc<AtomicBool>) {
    let is = registered.clone();
    bus.ask(THE_WATCHER, "RegisterStatusNotifierItem", vec![service.into()], move |_, answer| {
        is.store(answer.is_ok(), Ordering::SeqCst);
    });
}

// --- org.kde.StatusNotifierItem ---------------------------------------------------

fn pixmaps(all: &[Pixmap]) -> Value {
    let one = |(w, h, argb): &Pixmap| Value::Struct(vec![(*w).into(), (*h).into(), Value::Bytes(argb.clone())]);
    Value::List("(iiay)".into(), all.iter().map(one).collect())
}

fn item(ctx: &Arc<Ctx>) -> Interface {
    let nothing = |_: &_| Ok(vec![]);
    let (click, token, tooltip) = (ctx.clone(), ctx.clone(), ctx.clone());
    Interface::new(ITEM_INTERFACE)
        // A left click.
        .method("Activate", "ii", "", move |_| {
            click.send(Command::Activate);
            Ok(vec![])
        })
        // A middle one, and the menu of the panels that don't read `Menu`:
        // they all do.
        .method("SecondaryActivate", "ii", "", nothing)
        .method("ContextMenu", "ii", "", nothing)
        .method("Scroll", "is", "", nothing)
        // KDE: sent before Activate, for the window to take the focus on Wayland.
        .method("ProvideXdgActivationToken", "s", "", move |m| {
            *token.activation_token.lock().unwrap_or_else(|e| e.into_inner()) = Some(m.text(0).to_owned());
            Ok(vec![])
        })
        .signal("NewTitle", "")
        .signal("NewIcon", "")
        .signal("NewAttentionIcon", "")
        .signal("NewOverlayIcon", "")
        .signal("NewToolTip", "")
        .signal("NewStatus", "s")
        .property("Category", || "ApplicationStatus".into())
        .property("Id", || app().id.into())
        .property("Title", || app().name.into())
        .property("Status", || "Active".into())
        .property("WindowId", || 0.into())
        .property("IconThemePath", || "".into())
        .property("IconName", || app().id.into())
        .property("IconPixmap", || pixmaps(icon_pixmaps()))
        .property("OverlayIconName", || "".into())
        .property("OverlayIconPixmap", || pixmaps(&[]))
        .property("AttentionIconName", || "".into())
        .property("AttentionIconPixmap", || pixmaps(&[]))
        .property("AttentionMovieName", || "".into())
        // The icon by name and by pictures, a title and a description.
        .property("ToolTip", move || {
            let text = tooltip.state().tooltip.clone();
            Value::Struct(vec![app().id.into(), pixmaps(icon_pixmaps()), text.into(), "".into()])
        })
        // A left click activates; the menu is for the right one.
        .property("ItemIsMenu", || false.into())
        .property("Menu", || Value::path(MENU_PATH))
}

// --- com.canonical.dbusmenu -------------------------------------------------------

fn unknown_id(id: i32) -> Error {
    Error::wrong(format!("no menu item {id}"))
}

impl Ctx {
    /// An event on an item; false for an id the menu doesn't have.
    fn event(&self, id: i32, event_id: &str) -> bool {
        let picked = {
            let s = self.state();
            if s.properties(id).is_none() {
                return false;
            }
            s.entry(id).filter(|e| event_id == "clicked" && !e.separator && e.enabled).map(|e| e.id.clone())
        };
        if let Some(id) = picked {
            self.send(Command::Menu(id));
        }
        true
    }
}

/// An id, or some.
fn id_of(v: &Value) -> i32 {
    // One that no item has, when it is none.
    v.int().and_then(|n| i32::try_from(n).ok()).unwrap_or(-1)
}
fn ids_of(v: &Value) -> Vec<i32> {
    v.all().iter().map(id_of).collect()
}
fn names_of(v: &Value) -> Vec<&str> {
    v.all().iter().filter_map(Value::text).collect()
}
fn ids(all: Vec<i32>) -> Value {
    Value::List("i".into(), all.into_iter().map(Value::from).collect())
}

// The bodies have what the types of each method say: it was looked at before.
fn menu(ctx: &Arc<Ctx>) -> Interface {
    type On = fn(&Ctx, &[Value]) -> Answer;
    let on = |f: On| {
        let ctx = ctx.clone();
        move |m: &super::bus::Message| f(&ctx, &m.body)
    };
    Interface::new(MENU_INTERFACE)
        .method(
            "GetLayout",
            "iias",
            "u(ia{sv}av)",
            on(|ctx, b| {
                let (s, id) = (ctx.state(), id_of(&b[0]));
                let layout = s.layout(id, id_of(&b[1]), &names_of(&b[2])).ok_or_else(|| unknown_id(id))?;
                Ok(vec![s.revision.into(), layout])
            }),
        )
        .method(
            "GetGroupProperties",
            "aias",
            "a(ia{sv})",
            on(|ctx, b| {
                let (s, mut ids, names) = (ctx.state(), ids_of(&b[0]), names_of(&b[1]));
                if ids.is_empty() {
                    ids = std::iter::once(ROOT).chain(s.ids()).collect();
                }
                let one = |id: i32| Some(Value::Struct(vec![id.into(), s.filtered(id, &names)?]));
                Ok(vec![Value::List("(ia{sv})".into(), ids.into_iter().filter_map(one).collect())])
            }),
        )
        .method(
            "GetProperty",
            "is",
            "v",
            on(|ctx, b| {
                let (id, name) = (id_of(&b[0]), b[1].text().unwrap_or_default());
                let props = ctx.state().properties(id).ok_or_else(|| unknown_id(id))?;
                let found = props.into_iter().find(|(k, _)| *k == name);
                let (_, v) = found.ok_or_else(|| Error::wrong(format!("no property {name} on item {id}")))?;
                Ok(vec![Value::any(v)])
            }),
        )
        .method(
            "Event",
            "isvu",
            "",
            on(|ctx, b| {
                let id = id_of(&b[0]);
                let known = ctx.event(id, b[1].text().unwrap_or_default());
                if known { Ok(vec![]) } else { Err(unknown_id(id)) }
            }),
        )
        // Gives the ids not found.
        .method(
            "EventGroup",
            "a(isvu)",
            "ai",
            on(|ctx, b| {
                let events = b[0].all();
                let unknown = |e: &Value| {
                    let id = id_of(&e.all()[0]);
                    (!ctx.event(id, e.all()[1].text().unwrap_or_default())).then_some(id)
                };
                let errors: Vec<i32> = events.iter().filter_map(unknown).collect();
                if !events.is_empty() && errors.len() == events.len() {
                    return Err(Error::wrong("no such menu items"));
                }
                Ok(vec![ids(errors)])
            }),
        )
        // The menu never changes on opening.
        .method(
            "AboutToShow",
            "i",
            "b",
            on(|ctx, b| {
                let id = id_of(&b[0]);
                ctx.state().properties(id).map(|_| vec![false.into()]).ok_or_else(|| unknown_id(id))
            }),
        )
        .method(
            "AboutToShowGroup",
            "ai",
            "aiai",
            on(|ctx, b| {
                let s = ctx.state();
                let unknown = ids_of(&b[0]).into_iter().filter(|&id| s.properties(id).is_none()).collect();
                Ok(vec![ids(vec![]), ids(unknown)])
            }),
        )
        .signal("ItemsPropertiesUpdated", "a(ia{sv})a(ias)")
        .signal("LayoutUpdated", "ui")
        .signal("ItemActivationRequested", "iu")
        .property("Version", || 3u32.into())
        .property("TextDirection", || "ltr".into())
        .property("Status", || "normal".into())
        .property("IconThemePath", || Value::texts([""; 0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let entries = vec![
            Entry::item("open", "Open"),
            Entry::check("quiet", "Be_quiet", true),
            Entry::separator(),
            Entry::item("quit", "Quit"),
        ];
        State { entries, tooltip: String::new(), revision: 1 }
    }

    fn property(s: &State, id: i32, name: &str) -> Option<Value> {
        s.filtered(id, &[name])?.get(name).cloned()
    }

    #[test]
    fn rows_have_their_properties() {
        let s = state();
        let text = |id| property(&s, id, "label").map(|v| v.text().unwrap().to_owned());
        assert_eq!(text(1).as_deref(), Some("Open"));
        assert_eq!(text(2).as_deref(), Some("Be__quiet"), "a literal underscore");
        assert_eq!(text(3), None);
        assert_eq!(property(&s, 2, "toggle-state"), Some(1.into()));
        assert!(property(&s, 1, "toggle-type").is_none());
        assert!(s.properties(5).is_none());
        assert!(s.properties(-1).is_none());
    }

    #[test]
    fn layout_depth() {
        let s = state();
        let all = s.layout(ROOT, -1, &[]).unwrap();
        assert_eq!(all.signature(), "(ia{sv}av)");
        assert_eq!(all.all()[0], ROOT.into());
        assert!(all.all()[1].get("children-display").is_some());
        assert_eq!(all.all()[2].all().len(), 4);
        let rows = |id, depth| s.layout(id, depth, &[]).unwrap().all()[2].all().len();
        assert_eq!((rows(ROOT, 0), rows(1, -1)), (0, 0));
        assert!(s.layout(99, -1, &[]).is_none());
    }

    #[test]
    fn service_names() {
        assert_eq!(item_service_name(1234, 1), "org.kde.StatusNotifierItem-1234-1");
    }

    /// A panel on the other side of a connection of our own: the icon
    /// registers, its menu reads, a click on a row arrives.
    #[test]
    fn a_panel_reads_it_and_clicks() {
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (ours, panel) = (Bus::over(ours).unwrap(), Bus::over(theirs).unwrap());
        let (registered, registrations) = mpsc::channel();
        let registered = Mutex::new(registered);
        let came = move |m: &super::super::bus::Message| {
            registered.lock().unwrap().send(m.text(0).to_owned()).unwrap();
            Ok(vec![])
        };
        let watcher = Interface::new(WATCHER).method("RegisterStatusNotifierItem", "s", "", came);
        panel.serve_interface(WATCHER_PATH, watcher.property("IsStatusNotifierHostRegistered", || true.into()));
        assert!(Tray::available(&ours));
        let (tx, commands) = mpsc::channel();
        let tx = Mutex::new(tx);
        let tray = Tray::start(ours, state().entries, move |c| {
            let _ = tx.lock().unwrap().send(c);
        })
        .unwrap();
        let wait = Duration::from_secs(10);
        assert_eq!(registrations.recv_timeout(wait).unwrap(), ITEM_PATH);
        let menu = To { name: "", path: MENU_PATH, interface: MENU_INTERFACE };
        let item = To { name: "", path: ITEM_PATH, interface: ITEM_INTERFACE };
        let click = |id: i32| panel.call(menu, "Event", vec![id.into(), "clicked".into(), Value::any(0), 0u32.into()]);
        click(4).unwrap();
        assert_eq!(commands.recv_timeout(wait).unwrap(), Command::Menu("quit".into()));
        click(3).unwrap(); // the separator: nothing
        assert!(click(9).is_err());
        panel.call(item, "Activate", vec![0.into(), 0.into()]).unwrap();
        assert_eq!(commands.recv_timeout(wait).unwrap(), Command::Activate);
        let all = panel.call(menu, "GetLayout", vec![ROOT.into(), (-1).into(), Value::texts([""; 0])]).unwrap();
        assert_eq!((all[0].int(), all[1].all()[2].all().len()), (Some(1), 4));
        assert_eq!(panel.property(item, "Menu"), Ok(Value::path(MENU_PATH)));
        assert_eq!(panel.property(item, "ToolTip").unwrap().signature(), "(sa(iiay)ss)");
        // The panel comes back: it registers again.
        let back = vec![WATCHER.into(), "".into(), ":1.9".into()];
        panel.signal("/org/freedesktop/DBus", "org.freedesktop.DBus", "NameOwnerChanged", back).unwrap();
        assert_eq!(registrations.recv_timeout(wait).unwrap(), ITEM_PATH);
        // A shorter menu: the old ids are gone.
        tray.set_entries(vec![Entry::item("quit", "Quit").enabled(false)]);
        assert!(click(4).is_err());
        click(1).unwrap();
        assert!(commands.recv_timeout(Duration::from_millis(100)).is_err(), "a disabled row does nothing");
    }
}
