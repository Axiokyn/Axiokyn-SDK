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

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Poll, Waker};
use std::thread::JoinHandle;
use std::time::Duration;

use futures_lite::StreamExt;
use zbus::blocking::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::names::{BusName, WellKnownName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::bus::{Bus, get_property, name_has_owner};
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
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let (w, h) = image.dimensions();
    let mut data = Vec::with_capacity(image.as_raw().len());
    for &[r, g, b, a] in image.as_raw().as_chunks::<4>().0 {
        data.extend_from_slice(&[a, r, g, b]);
    }
    Some((i32::try_from(w).ok()?, i32::try_from(h).ok()?, data))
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
    fn properties(&self, id: i32) -> Option<Vec<(&'static str, Value<'static>)>> {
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
    fn filtered(&self, id: i32, names: &[String]) -> Option<HashMap<String, OwnedValue>> {
        let props = self.properties(id)?;
        Some(
            props
                .into_iter()
                .filter(|(k, _)| names.is_empty() || names.iter().any(|n| n == k))
                .map(|(k, v)| (k.to_string(), owned(v)))
                .collect(),
        )
    }

    /// `(ia{sv}av)` for `id`, children down to `depth` levels (-1: all).
    fn layout(&self, id: i32, depth: i32, names: &[String]) -> Option<Layout> {
        let props = self.filtered(id, names)?;
        let mut children = Vec::new();
        if id == ROOT && depth != 0 {
            for child in self.ids() {
                if let Some(layout) = self.layout(child, depth - 1, names) {
                    children.push(owned(Value::from(layout)));
                }
            }
        }
        Some((id, props, children))
    }
}

/// A dbusmenu layout node: (id, properties, children as variants of nodes).
type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

fn owned(v: Value<'_>) -> OwnedValue {
    OwnedValue::try_from(v).expect("no file descriptors")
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

/// Wakes the watcher thread to end it.
#[derive(Default)]
struct Stop {
    state: Mutex<(bool, Option<Waker>)>,
}

impl Stop {
    fn stop(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.0 = true;
        if let Some(waker) = s.1.take() {
            waker.wake();
        }
    }

    fn wait(&self) -> impl Future<Output = ()> + '_ {
        std::future::poll_fn(move |cx| {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if s.0 {
                Poll::Ready(())
            } else {
                s.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
    }
}

// --- The tray icon ---------------------------------------------------------------

/// Tray icons made by this process, for their bus names.
static INSTANCES: AtomicU32 = AtomicU32::new(0);

/// The tray icon on the panel, while it lives.
pub struct Tray {
    conn: Connection,
    ctx: Arc<Ctx>,
    /// The well-known name held (None on a peer-to-peer connection).
    name: Option<String>,
    registered: Arc<AtomicBool>,
    stop: Arc<Stop>,
    watcher: Option<JoinHandle<()>>,
}

impl Tray {
    /// [`Tray::available`] on the session's bus.
    pub fn in_session() -> bool {
        Self::available(&Bus::Session)
    }

    /// Puts the icon on the session's panel; None (and why, on stderr) when
    /// it could not be.
    pub fn try_start(entries: Vec<Entry>, on_command: impl Fn(Command) + Send + Sync + 'static) -> Option<Tray> {
        let tray = Self::start(Bus::Session, entries, on_command);
        tray.map_err(|e| eprintln!("{}: tray: {e}", app().binary)).ok()
    }

    /// Whether a panel shows tray icons: the watcher is on the bus and a host
    /// has registered with it.
    pub fn available(bus: &Bus) -> bool {
        let Ok(conn) = bus.connect(Duration::from_secs(2)) else {
            return false;
        };
        name_has_owner(&conn, WATCHER)
            && get_property(&conn, WATCHER, WATCHER_PATH, WATCHER, "IsStatusNotifierHostRegistered")
                .ok()
                .and_then(|v| bool::try_from(v).ok())
                .unwrap_or(false)
    }

    /// Puts the icon on the panel; `on_command` runs on a D-Bus thread for
    /// each command (hand it to the UI thread and return).
    ///
    /// Fails when the bus can't be reached or the objects or name can't be
    /// taken. The watcher missing is no error: the icon registers whenever
    /// one appears (also again after the panel restarts).
    pub fn start(
        bus: Bus,
        entries: Vec<Entry>,
        on_command: impl Fn(Command) + Send + Sync + 'static,
    ) -> zbus::Result<Tray> {
        let conn = bus.connect(Duration::from_secs(5))?;
        let ctx = Arc::new(Ctx {
            state: Mutex::new(State { entries, tooltip: app().name.to_owned(), revision: 1 }),
            on_command: Box::new(on_command),
            activation_token: Mutex::new(None),
        });
        let mut tray = Tray {
            conn,
            ctx,
            name: None,
            registered: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(Stop::default()),
            watcher: None,
        };
        {
            let server = tray.conn.object_server();
            server.at(ITEM_PATH, Item { ctx: Arc::clone(&tray.ctx) })?;
            server.at(MENU_PATH, Menu { ctx: Arc::clone(&tray.ctx) })?;
        }
        // From here on, an early return drops `tray`, which takes them off.
        let service = if tray.conn.is_bus() {
            let n = INSTANCES.fetch_add(1, Ordering::Relaxed) + 1;
            let name = item_service_name(std::process::id(), n);
            let dbus = zbus::blocking::fdo::DBusProxy::new(&tray.conn)?;
            match dbus.request_name(WellKnownName::try_from(name.as_str())?, RequestNameFlags::DoNotQueue.into()) {
                Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                    tray.name = Some(name.clone());
                    name
                }
                // A Flatpak may own only the names its manifest lists (and
                // the pid is the sandbox's): the item goes by the
                // connection's unique name, which watchers take as well.
                _ => match tray.conn.unique_name() {
                    Some(unique) => unique.to_string(),
                    None => return Err(zbus::Error::NameTaken),
                },
            }
        } else {
            // No names on a peer-to-peer connection: the watcher takes an
            // object path and the sender instead (as KDE's does).
            ITEM_PATH.to_string()
        };
        let watcher = {
            let conn = tray.conn.inner().clone();
            let registered = Arc::clone(&tray.registered);
            let stop = Arc::clone(&tray.stop);
            std::thread::Builder::new()
                .name("tray".into())
                .spawn(move || watch(conn, service, registered, stop))
                .map_err(|e| zbus::Error::Failure(e.to_string()))?
        };
        tray.watcher = Some(watcher);
        Ok(tray)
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
        let nobody = None::<BusName<'_>>;
        let _ = self.conn.emit_signal(nobody, MENU_PATH, MENU_INTERFACE, "LayoutUpdated", &(revision, ROOT));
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
        let _ = self.conn.emit_signal(None::<BusName<'_>>, ITEM_PATH, ITEM_INTERFACE, "NewToolTip", &());
    }

    /// The XDG activation token the panel sent before the last click
    /// (ProvideXdgActivationToken), for raising the window on Wayland.
    pub fn take_activation_token(&self) -> Option<String> {
        self.ctx.activation_token.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.stop.stop();
        if let Some(w) = self.watcher.take() {
            let _ = w.join();
        }
        // The watcher drops the item when its name goes.
        if let Some(name) = self.name.take()
            && let (Ok(dbus), Ok(n)) = (zbus::blocking::fdo::DBusProxy::new(&self.conn), WellKnownName::try_from(name))
        {
            let _ = dbus.release_name(n);
        }
        let server = self.conn.object_server();
        let _ = server.remove::<Item, _>(ITEM_PATH);
        let _ = server.remove::<Menu, _>(MENU_PATH);
    }
}

/// The watcher thread: registers the item, and again each time a watcher
/// takes the name (the panel restarted), until stopped.
fn watch(conn: zbus::Connection, service: String, registered: Arc<AtomicBool>, stop: Arc<Stop>) {
    let work = async {
        // Listening first: a watcher appearing meanwhile is not missed.
        let stream = match name_owner_rule(conn.is_bus()) {
            Ok(rule) => zbus::MessageStream::for_match_rule(rule, &conn, Some(8)).await.ok(),
            Err(_) => None,
        };
        register(&conn, &service, &registered).await;
        let Some(mut stream) = stream else {
            return;
        };
        while let Some(msg) = stream.next().await {
            let Ok(msg) = msg else {
                continue;
            };
            let Ok((name, _old, new)) = msg.body().deserialize::<(String, String, String)>() else {
                continue;
            };
            if name != WATCHER {
                continue;
            }
            if new.is_empty() {
                registered.store(false, Ordering::SeqCst);
            } else {
                register(&conn, &service, &registered).await;
            }
        }
    };
    futures_lite::future::block_on(futures_lite::future::or(stop.wait(), work));
}

/// NameOwnerChanged for the watcher (from the bus daemon; on a peer-to-peer
/// connection, from the peer).
fn name_owner_rule(bus: bool) -> zbus::Result<zbus::MatchRule<'static>> {
    let mut rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .path("/org/freedesktop/DBus")?
        .add_arg(WATCHER)?;
    if bus {
        rule = rule.sender("org.freedesktop.DBus")?;
    }
    Ok(rule.build())
}

async fn register(conn: &zbus::Connection, service: &str, registered: &AtomicBool) {
    let destination = conn.is_bus().then_some(WATCHER);
    let ok = conn
        .call_method(destination, WATCHER_PATH, Some(WATCHER), "RegisterStatusNotifierItem", &(service,))
        .await
        .is_ok();
    registered.store(ok, Ordering::SeqCst);
}

// --- org.kde.StatusNotifierItem ---------------------------------------------------

struct Item {
    ctx: Arc<Ctx>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    /// A left click.
    #[zbus(name = "Activate")]
    fn activate(&self, _x: i32, _y: i32) {
        self.ctx.send(Command::Activate);
    }

    /// A middle click (ignored).
    #[zbus(name = "SecondaryActivate")]
    fn secondary_activate(&self, _x: i32, _y: i32) {}

    /// Only for panels that don't read `Menu`; they all do.
    #[zbus(name = "ContextMenu")]
    fn context_menu(&self, _x: i32, _y: i32) {}

    #[zbus(name = "Scroll")]
    fn scroll(&self, _delta: i32, _orientation: String) {}

    /// KDE: sent before Activate, for the window to take the focus on Wayland.
    #[zbus(name = "ProvideXdgActivationToken")]
    fn provide_xdg_activation_token(&self, token: String) {
        *self.ctx.activation_token.lock().unwrap_or_else(|e| e.into_inner()) = Some(token);
    }

    #[zbus(signal, name = "NewTitle")]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "NewIcon")]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "NewAttentionIcon")]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "NewOverlayIcon")]
    async fn new_overlay_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "NewToolTip")]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "NewStatus")]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;

    #[zbus(property, name = "Category")]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property, name = "Id")]
    fn id(&self) -> &str {
        app().id
    }

    #[zbus(property, name = "Title")]
    fn title(&self) -> &str {
        app().name
    }

    #[zbus(property, name = "Status")]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property, name = "WindowId")]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property, name = "IconThemePath")]
    fn icon_theme_path(&self) -> &str {
        ""
    }

    #[zbus(property, name = "IconName")]
    fn icon_name(&self) -> &str {
        app().id
    }

    #[zbus(property, name = "IconPixmap")]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        icon_pixmaps().to_vec()
    }

    #[zbus(property, name = "OverlayIconName")]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property, name = "OverlayIconPixmap")]
    fn overlay_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property, name = "AttentionIconName")]
    fn attention_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property, name = "AttentionIconPixmap")]
    fn attention_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property, name = "AttentionMovieName")]
    fn attention_movie_name(&self) -> &str {
        ""
    }

    /// (icon name, icon pixmaps, title, description).
    #[zbus(property, name = "ToolTip")]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        let text = self.ctx.state().tooltip.clone();
        (app().id.to_string(), icon_pixmaps().to_vec(), text, String::new())
    }

    /// Left click activates; the menu is for the right one.
    #[zbus(property, name = "ItemIsMenu")]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property, name = "Menu")]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }
}

// --- com.canonical.dbusmenu -------------------------------------------------------

struct Menu {
    ctx: Arc<Ctx>,
}

fn unknown_id(id: i32) -> zbus::fdo::Error {
    zbus::fdo::Error::InvalidArgs(format!("no menu item {id}"))
}

impl Menu {
    /// An event on an item; false for an id the menu doesn't have.
    fn event(&self, id: i32, event_id: &str) -> bool {
        if self.ctx.state().properties(id).is_none() {
            return false;
        }
        if event_id == "clicked" {
            let picked = self.ctx.state().entry(id).filter(|e| !e.separator && e.enabled).map(|e| e.id.clone());
            if let Some(id) = picked {
                self.ctx.send(Command::Menu(id));
            }
        }
        true
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(name = "GetLayout", out_args("revision", "layout"))]
    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Layout)> {
        let s = self.ctx.state();
        let layout = s.layout(parent_id, recursion_depth, &property_names).ok_or_else(|| unknown_id(parent_id))?;
        Ok((s.revision, layout))
    }

    #[zbus(name = "GetGroupProperties")]
    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let s = self.ctx.state();
        let all: Vec<i32> = std::iter::once(ROOT).chain(s.ids()).collect();
        let ids = if ids.is_empty() { all } else { ids };
        ids.into_iter().filter_map(|id| Some((id, s.filtered(id, &property_names)?))).collect()
    }

    #[zbus(name = "GetProperty")]
    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let s = self.ctx.state();
        let props = s.properties(id).ok_or_else(|| unknown_id(id))?;
        props
            .into_iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| owned(v))
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name} on item {id}")))
    }

    #[zbus(name = "Event")]
    fn event_method(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) -> zbus::fdo::Result<()> {
        if self.event(id, &event_id) { Ok(()) } else { Err(unknown_id(id)) }
    }

    /// Returns the ids not found.
    #[zbus(name = "EventGroup")]
    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> zbus::fdo::Result<Vec<i32>> {
        let total = events.len();
        let errors: Vec<i32> =
            events.into_iter().filter(|(id, event_id, _, _)| !self.event(*id, event_id)).map(|(id, ..)| id).collect();
        if total > 0 && errors.len() == total {
            return Err(zbus::fdo::Error::InvalidArgs("no such menu items".into()));
        }
        Ok(errors)
    }

    /// The menu never changes on opening.
    #[zbus(name = "AboutToShow")]
    fn about_to_show(&self, id: i32) -> zbus::fdo::Result<bool> {
        self.ctx.state().properties(id).map(|_| false).ok_or_else(|| unknown_id(id))
    }

    #[zbus(name = "AboutToShowGroup", out_args("updatesNeeded", "idErrors"))]
    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        let s = self.ctx.state();
        (Vec::new(), ids.into_iter().filter(|&id| s.properties(id).is_none()).collect())
    }

    #[zbus(signal, name = "ItemsPropertiesUpdated")]
    async fn items_properties_updated(
        emitter: &SignalEmitter<'_>,
        updated_props: Vec<(i32, HashMap<String, OwnedValue>)>,
        removed_props: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "LayoutUpdated")]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;

    #[zbus(signal, name = "ItemActivationRequested")]
    async fn item_activation_requested(emitter: &SignalEmitter<'_>, id: i32, timestamp: u32) -> zbus::Result<()>;

    #[zbus(property, name = "Version")]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property, name = "TextDirection")]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property, name = "Status")]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property, name = "IconThemePath")]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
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

    fn property(s: &State, id: i32, name: &str) -> Option<OwnedValue> {
        s.filtered(id, &[name.to_string()])?.remove(name)
    }

    #[test]
    fn rows_have_their_properties() {
        let s = state();
        let text = |id| property(&s, id, "label").map(|v| String::try_from(v).unwrap());
        assert_eq!(text(1).as_deref(), Some("Open"));
        assert_eq!(text(2).as_deref(), Some("Be__quiet"), "a literal underscore");
        assert_eq!(text(3), None);
        assert_eq!(property(&s, 2, "toggle-state").map(|v| i32::try_from(v).unwrap()), Some(1));
        assert!(property(&s, 1, "toggle-type").is_none());
        assert!(s.properties(5).is_none());
        assert!(s.properties(-1).is_none());
    }

    #[test]
    fn layout_depth() {
        let s = state();
        let (id, props, children) = s.layout(ROOT, -1, &[]).unwrap();
        assert_eq!(id, 0);
        assert!(props.contains_key("children-display"));
        assert_eq!(children.len(), 4);
        assert!(s.layout(ROOT, 0, &[]).unwrap().2.is_empty());
        assert!(s.layout(1, -1, &[]).unwrap().2.is_empty());
        assert!(s.layout(99, -1, &[]).is_none());
    }

    #[test]
    fn service_names() {
        assert_eq!(item_service_name(1234, 1), "org.kde.StatusNotifierItem-1234-1");
    }

    /// A panel on the other side of a connection of our own: the icon
    /// registers, its menu reads, a click on a row arrives.
    #[test]
    #[allow(deprecated)] // unix_stream: fine without the tokio feature
    fn a_panel_reads_it_and_clicks() {
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;
        use zbus::blocking::connection::Builder;
        struct Watcher(mpsc::Sender<String>);
        #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
        impl Watcher {
            #[zbus(name = "RegisterStatusNotifierItem")]
            fn register(&self, service: String) {
                let _ = self.0.send(service);
            }
        }
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (registered, registrations) = mpsc::channel();
        let panel = std::thread::spawn(move || {
            Builder::unix_stream(theirs)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(WATCHER_PATH, Watcher(registered))
                .unwrap()
                .method_timeout(Duration::from_secs(5))
                .build()
                .unwrap()
        });
        let conn = Builder::unix_stream(ours).p2p().method_timeout(Duration::from_secs(5)).build().unwrap();
        let panel = panel.join().unwrap();
        // Both sides serve objects: listening before any call comes.
        let _ = conn.object_server();
        std::thread::sleep(Duration::from_millis(100));
        let (tx, commands) = mpsc::channel();
        let tx = Mutex::new(tx);
        let tray = Tray::start(Bus::Connection(conn), state().entries, move |c| {
            let _ = tx.lock().unwrap().send(c);
        })
        .unwrap();
        let wait = Duration::from_secs(10);
        assert_eq!(registrations.recv_timeout(wait).unwrap(), ITEM_PATH);
        let click = |id: i32| {
            panel.call_method(
                None::<&str>,
                MENU_PATH,
                Some(MENU_INTERFACE),
                "Event",
                &(id, "clicked", Value::from(0i32), 0u32),
            )
        };
        click(4).unwrap();
        assert_eq!(commands.recv_timeout(wait).unwrap(), Command::Menu("quit".into()));
        click(3).unwrap(); // the separator: nothing
        assert!(click(9).is_err());
        panel.call_method(None::<&str>, ITEM_PATH, Some(ITEM_INTERFACE), "Activate", &(0i32, 0i32)).unwrap();
        assert_eq!(commands.recv_timeout(wait).unwrap(), Command::Activate);
        // A shorter menu: the old ids are gone.
        tray.set_entries(vec![Entry::item("quit", "Quit").enabled(false)]);
        assert!(click(4).is_err());
        click(1).unwrap();
        assert!(commands.recv_timeout(Duration::from_millis(100)).is_err(), "a disabled row does nothing");
    }
}
