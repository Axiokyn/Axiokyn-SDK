//! Screen readers on Linux: AT-SPI, over a bus of its own. What they ask is
//! answered on the thread of that bus, from what the windows told last.

use crate::reader::{Ask, Node, Nodes, Range, Role, WINDOW, Writing};
use axiokyn_base::bus::{Answer, Bus, Error, Message, Signals, To, Value};
use axiokyn_base::unicode;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

const PATHS: &str = "/org/a11y/atspi/accessible";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const NOTHING: &str = "/org/a11y/atspi/null";
const CACHE: &str = "/org/a11y/atspi/cache";
const REGISTRY: &str = "org.a11y.atspi.Registry";

/// What a reader wants, for the thread of the windows.
pub enum Wish {
    /// To know everything: one came.
    Tell,
    Do {
        window: u32,
        node: u64,
        ask: Ask,
    },
}

struct Shown {
    nodes: Nodes,
    focus: u64,
    active: bool,
    /// Where it is on the screen, where that can be known.
    at: [i32; 2],
}

struct State {
    bus: Option<Bus>,
    /// The one of the bus that has all the programs.
    desktop: (String, String),
    number: i32,
    windows: BTreeMap<u32, Shown>,
    wish: fn(Wish),
}

static STATE: Mutex<State> = Mutex::new(State {
    bus: None,
    desktop: (String::new(), String::new()),
    number: 0,
    windows: BTreeMap::new(),
    wish: |_| {},
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Waits for a reader, without making anybody else wait.
pub fn watch(wish: fn(Wish)) {
    state().wish = wish;
    static SESSION: Mutex<Option<Bus>> = Mutex::new(None);
    let _ = std::thread::Builder::new().name("screen readers".into()).spawn(|| {
        // A desktop without them has nobody to tell.
        if let Ok(session) = ask_status() {
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
        }
    });
}

const STATUS: To = To { name: "org.a11y.Bus", path: "/org/a11y/bus", interface: "org.a11y.Status" };

fn ask_status() -> Result<Bus, Error> {
    let session = Bus::session()?;
    let changes = Signals {
        from: STATUS.name.into(),
        path: STATUS.path.into(),
        interface: "org.freedesktop.DBus.Properties".into(),
        name: "PropertiesChanged".into(),
        first: STATUS.interface.into(),
    };
    session.listen(changes, move |bus, _| {
        // It cannot wait here for what it asks.
        let bus = bus.clone();
        let _ = std::thread::Builder::new().name("screen readers".into()).spawn(move || turn(&bus));
    })?;
    turn(&session);
    Ok(session)
}

/// One came, or the last one went.
fn turn(session: &Bus) {
    // One at a time.
    static TURN: Mutex<()> = Mutex::new(());
    let _one = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let is = |p: &&str| session.property(STATUS, p).is_ok_and(|v| v.bool() == Some(true));
    let on = ["IsEnabled", "ScreenReaderEnabled"].iter().any(is);
    if on == state().bus.is_some() {
        return;
    }
    if !on {
        let mut s = state();
        (s.bus, s.windows) = (None, BTreeMap::new());
        return;
    }
    let connect = || {
        let address = session.call(To { interface: "org.a11y.Bus", ..STATUS }, "GetAddress", vec![])?;
        let bus = Bus::at(address.first().and_then(Value::text).unwrap_or_default())?;
        bus.serve(PATHS, true, |_, m| answer(m));
        bus.serve(CACHE, false, |_, m| cache(m));
        state().bus = Some(bus.clone());
        let me = bus.name().unwrap_or_default();
        let to = To { name: REGISTRY, path: ROOT, interface: "org.a11y.atspi.Socket" };
        let desktop = bus.call(to, "Embed", vec![address_of(me, ROOT)])?;
        let part = |i: usize| Some(desktop.first()?.all().get(i)?.text()?.to_owned());
        state().desktop = part(0).zip(part(1)).unwrap_or_default();
        Ok::<_, Error>(())
    };
    match connect() {
        Ok(()) => {
            let wish = state().wish;
            wish(Wish::Tell);
        }
        Err(_) => state().bus = None,
    }
}

/// Whether there is somebody to tell.
pub fn is_on() -> bool {
    state().bus.is_some()
}

// ------------------------------------------------------ how AT-SPI calls things

mod is {
    pub const ACTIVE: u32 = 1;
    pub const CHECKED: u32 = 4;
    pub const COLLAPSED: u32 = 5;
    pub const EDITABLE: u32 = 7;
    pub const ENABLED: u32 = 8;
    pub const EXPANDABLE: u32 = 9;
    pub const EXPANDED: u32 = 10;
    pub const FOCUSABLE: u32 = 11;
    pub const FOCUSED: u32 = 12;
    pub const MULTI_LINE: u32 = 17;
    pub const PRESSED: u32 = 20;
    pub const SELECTABLE: u32 = 22;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
    pub const SINGLE_LINE: u32 = 26;
    pub const VISIBLE: u32 = 30;
    pub const SELECTABLE_TEXT: u32 = 38;
    pub const CHECKABLE: u32 = 41;
    pub const READ_ONLY: u32 = 43;

    /// Those that are told when they change, by their names.
    pub const TOLD: [(u32, &str); 11] = [
        (ACTIVE, "active"),
        (CHECKED, "checked"),
        (EDITABLE, "editable"),
        (ENABLED, "enabled"),
        (EXPANDED, "expanded"),
        (FOCUSED, "focused"),
        (PRESSED, "pressed"),
        (READ_ONLY, "read-only"),
        (SELECTED, "selected"),
        (SENSITIVE, "sensitive"),
        (SHOWING, "showing"),
    ];
}

/// Its number and its name.
fn role(n: &Node) -> (u32, &'static str) {
    match n.role {
        Role::None => (67, "unknown"),
        Role::Button if n.checked.is_some() => (62, "toggle button"),
        Role::Button => (43, "button"),
        Role::Checkbox => (7, "check box"),
        Role::Switch => (62, "toggle button"),
        Role::Radio => (44, "radio button"),
        Role::Choice => (11, "combo box"),
        Role::Tab => (37, "page tab"),
        Role::Tabs => (38, "page tab list"),
        Role::List => (31, "list"),
        Role::Row => (32, "list item"),
        Role::Table => (55, "table"),
        Role::Image => (27, "image"),
        Role::Slider => (51, "slider"),
        Role::Progress => (42, "progress bar"),
        Role::Link => (88, "link"),
        Role::Menu => (33, "menu"),
        Role::MenuItem if n.checked.is_some() => (8, "check menu item"),
        Role::MenuItem => (35, "menu item"),
        Role::Heading => (83, "heading"),
        Role::Text => (29, "label"),
        Role::Group => (39, "panel"),
        Role::Dialog => (16, "dialog"),
        Role::Alert => (101, "notification"),
        Role::Tip => (64, "tool tip"),
        Role::Field if n.writing.as_ref().is_some_and(|w| w.secret) => (40, "password text"),
        Role::Field => (79, "entry"),
        Role::Window => (23, "frame"),
    }
}

fn states(n: &Node, focused: bool, active: bool) -> u64 {
    let mut out = 1 << is::VISIBLE;
    let mut set = |on: bool, bits: &[u32]| {
        if on {
            bits.iter().for_each(|b| out |= 1u64 << b);
        }
    };
    set(!n.outside, &[is::SHOWING]);
    set(!n.disabled, &[is::ENABLED, is::SENSITIVE]);
    set(n.focusable, &[is::FOCUSABLE]);
    set(focused, &[is::FOCUSED]);
    set(active, &[is::ACTIVE]);
    // What stays pressed says so with another one too.
    let presses = matches!(n.role, Role::Button | Role::Switch);
    set(n.checked.is_some(), &[is::CHECKABLE]);
    set(n.checked == Some(true), if presses { &[is::CHECKED, is::PRESSED] } else { &[is::CHECKED] });
    set(n.selected.is_some(), &[is::SELECTABLE]);
    set(n.selected == Some(true), &[is::SELECTED]);
    set(n.open.is_some(), &[is::EXPANDABLE]);
    set(n.open == Some(true), &[is::EXPANDED]);
    set(n.open == Some(false), &[is::COLLAPSED]);
    if let Some(w) = &n.writing {
        set(true, &[is::SELECTABLE_TEXT, if w.lines { is::MULTI_LINE } else { is::SINGLE_LINE }]);
        set(!w.read_only && !n.disabled, &[is::EDITABLE]);
        set(w.read_only, &[is::READ_ONLY]);
    }
    out
}

fn states_value(s: u64) -> Value {
    Value::List("u".into(), vec![(s as u32).into(), ((s >> 32) as u32).into()])
}

/// The text of one, for who reads it by letters.
fn text_of(n: &Node) -> Option<&str> {
    match (&n.writing, n.role) {
        (Some(w), _) => Some(&w.text),
        (None, Role::Text | Role::Heading) => Some(&n.name),
        _ => None,
    }
}

fn interfaces(n: &Node) -> Vec<&'static str> {
    let mut all = vec!["org.a11y.atspi.Accessible", "org.a11y.atspi.Component"];
    if n.pressable {
        all.push("org.a11y.atspi.Action");
    }
    if text_of(n).is_some() {
        all.push("org.a11y.atspi.Text");
    }
    if n.writing.as_ref().is_some_and(|w| !w.read_only) && !n.disabled {
        all.push("org.a11y.atspi.EditableText");
    }
    if n.range.is_some() {
        all.push("org.a11y.atspi.Value");
    }
    all
}

/// Its description: with what it has chosen now, when it is not a number.
fn about(n: &Node) -> String {
    match (n.about.is_empty(), n.value.is_empty()) {
        (false, false) => format!("{}. {}", n.value, n.about),
        (true, false) => n.value.clone(),
        _ => n.about.clone(),
    }
}

fn address_of(who: &str, path: &str) -> Value {
    Value::Struct(vec![who.into(), Value::path(path)])
}
fn path(window: u32, node: u64) -> String {
    format!("{PATHS}/{window}_{node}")
}
fn named(path: &str) -> Option<(u32, u64)> {
    let (w, n) = path.strip_prefix(PATHS)?.strip_prefix('/')?.split_once('_')?;
    Some((w.parse().ok()?, n.parse().ok()?))
}

// ------------------------------------------------------------- what they ask

impl State {
    fn me(&self) -> &str {
        self.bus.as_ref().and_then(Bus::name).unwrap_or_default()
    }
    fn at(&self, window: u32, node: u64) -> Value {
        address_of(self.me(), &path(window, node))
    }
    fn root(&self) -> Value {
        address_of(self.me(), ROOT)
    }
    fn states(&self, window: u32, node: u64) -> u64 {
        let Some(w) = self.windows.get(&window) else { return 0 };
        w.nodes.get(&node).map_or(0, |n| states(n, w.active && w.focus == node, w.active && node == WINDOW))
    }
    fn parent(&self, window: u32, node: u64) -> Value {
        let n = self.windows.get(&window).and_then(|w| w.nodes.get(&node));
        match n {
            Some(n) if node != WINDOW => self.at(window, n.parent),
            _ => self.root(),
        }
    }
    /// Which one it is, of those its parent has.
    fn index(&self, window: u32, node: u64) -> i32 {
        let i = if node == WINDOW {
            self.windows.keys().position(|w| *w == window)
        } else {
            let nodes = self.windows.get(&window).map(|w| &w.nodes);
            nodes.and_then(|all| all.get(&all.get(&node)?.parent)?.children.iter().position(|c| *c == node))
        };
        i.map_or(-1, |i| i as i32)
    }

    /// What the readers keep of one, so as not to ask for it.
    fn item(&self, window: u32, node: u64) -> Option<Value> {
        let n = self.windows.get(&window)?.nodes.get(&node)?;
        Some(Value::Struct(vec![
            self.at(window, node),
            self.root(),
            self.parent(window, node),
            self.index(window, node).into(),
            (n.children.len() as i32).into(),
            Value::texts(interfaces(n)),
            n.name.as_str().into(),
            role(n).0.into(),
            about(n).into(),
            states_value(self.states(window, node)),
        ]))
    }
}

const ITEM: &str = "((so)(so)(so)iiassusau)";

fn cache(m: &Message) -> Answer {
    if m.member != "GetItems" {
        return Err(Error::unknown(&m.member));
    }
    let s = state();
    let desktop = address_of(&s.desktop.0, &s.desktop.1);
    let mut all = vec![Value::Struct(vec![
        s.root(),
        s.root(),
        if s.desktop.0.is_empty() { address_of("", NOTHING) } else { desktop },
        (-1).into(),
        (s.windows.len() as i32).into(),
        Value::texts(["org.a11y.atspi.Accessible", "org.a11y.atspi.Application"]),
        program().into(),
        75u32.into(),
        "".into(),
        states_value(0),
    ])];
    for (window, w) in &s.windows {
        all.extend(w.nodes.keys().filter_map(|n| s.item(*window, *n)));
    }
    Ok(vec![Value::List(ITEM.into(), all)])
}

/// How the program is called.
fn program() -> String {
    let exe = std::env::current_exe().ok();
    exe.and_then(|e| Some(e.file_stem()?.to_string_lossy().into_owned())).unwrap_or_default()
}

fn answer(m: &Message) -> Answer {
    let interface = m.interface.strip_prefix("org.a11y.atspi.");
    if m.interface == "org.freedesktop.DBus.Properties" {
        return property(m);
    }
    if m.interface == "org.freedesktop.DBus.Introspectable" {
        return Ok(vec!["<node/>".into()]);
    }
    let s = state();
    if m.path == ROOT {
        return root(&s, m);
    }
    let gone = || Error::wrong("it is not there any more");
    let (window, node) = named(&m.path).ok_or_else(gone)?;
    let w = s.windows.get(&window).ok_or_else(gone)?;
    let n = w.nodes.get(&node).ok_or_else(gone)?;
    let wish = s.wish;
    let ask = |ask: Ask| {
        wish(Wish::Do { window, node, ask });
        Ok(vec![true.into()])
    };
    let int = |i: usize| m.int(i) as i32;
    match (interface.unwrap_or_default(), &*m.member) {
        ("Accessible", "GetChildAtIndex") => {
            let child = usize::try_from(int(0)).ok().and_then(|i| n.children.get(i));
            Ok(vec![child.map_or_else(|| address_of("", NOTHING), |c| s.at(window, *c))])
        }
        ("Accessible", "GetChildren") => {
            Ok(vec![Value::List("(so)".into(), n.children.iter().map(|c| s.at(window, *c)).collect())])
        }
        ("Accessible", "GetIndexInParent") => Ok(vec![s.index(window, node).into()]),
        ("Accessible", "GetRelationSet") => Ok(vec![Value::List("(ua(so))".into(), vec![])]),
        ("Accessible", "GetRole") => Ok(vec![role(n).0.into()]),
        ("Accessible", "GetRoleName" | "GetLocalizedRoleName") => Ok(vec![role(n).1.into()]),
        ("Accessible", "GetState") => Ok(vec![states_value(s.states(window, node))]),
        ("Accessible", "GetAttributes") => {
            let mut all = vec![("toolkit", "axiokyn-gui")];
            all.extend((n.role == Role::Switch).then_some(("xml-roles", "switch")));
            Ok(vec![names(all)])
        }
        ("Accessible", "GetApplication") => Ok(vec![s.root()]),
        ("Accessible", "GetInterfaces") => Ok(vec![Value::texts(interfaces(n))]),

        ("Component", "Contains") => Ok(vec![has(s.place(w, n, int(2)), int(0), int(1)).into()]),
        ("Component", "GetAccessibleAtPoint") => {
            let found = under(&s, w, node, [int(0), int(1)], int(2));
            Ok(vec![found.map_or_else(|| address_of("", NOTHING), |c| s.at(window, c))])
        }
        ("Component", "GetExtents") => Ok(vec![four(s.place(w, n, int(0)))]),
        ("Component", "GetPosition") => {
            let [x, y, ..] = s.place(w, n, int(0));
            Ok(vec![x.into(), y.into()])
        }
        ("Component", "GetSize") => Ok(vec![n.place[2].into(), n.place[3].into()]),
        // The one of a window, or the one of what is in it.
        ("Component", "GetLayer") => Ok(vec![(if node == WINDOW { 7u32 } else { 3 }).into()]),
        ("Component", "GetMDIZOrder") => Ok(vec![Value::I16(-1)]),
        ("Component", "GetAlpha") => Ok(vec![1.0.into()]),
        ("Component", "GrabFocus") if n.focusable => ask(Ask::Focus),
        ("Component", _) if m.member.starts_with("Scroll") || m.member == "GrabFocus" => Ok(vec![false.into()]),

        ("Action", "GetDescription" | "GetKeyBinding") => Ok(vec!["".into()]),
        ("Action", "GetName" | "GetLocalizedName") if n.pressable && int(0) == 0 => Ok(vec!["click".into()]),
        ("Action", "GetActions") => {
            let all = n.pressable.then(|| Value::Struct(vec!["click".into(), "".into(), "".into()]));
            Ok(vec![Value::List("(sss)".into(), all.into_iter().collect())])
        }
        ("Action", "DoAction") if n.pressable && int(0) == 0 => ask(Ask::Press),
        ("Action", "DoAction") => Ok(vec![false.into()]),

        ("Text", member) => letters(&s, w, n, member, m).unwrap_or_else(|| Err(Error::unknown(member))),

        ("EditableText", member) => {
            let Some(w) = n.writing.as_ref().filter(|w| !w.read_only) else { return Ok(vec![false.into()]) };
            let byte = |i: i32| byte_at(&w.text, i);
            let without = |from: usize, to: usize| [&w.text[..from.min(to)], &w.text[from.max(to)..]];
            match member {
                "SetTextContents" => ask(Ask::Write(m.text(0).to_owned())),
                // What it was told is not the text.
                _ if w.secret => Ok(vec![false.into()]),
                "InsertText" => {
                    let [a, b] = without(byte(int(0)), byte(int(0)));
                    ask(Ask::Write([a, m.text(1), b].concat()))
                }
                "DeleteText" => ask(Ask::Write(without(byte(int(0)), byte(int(1))).concat())),
                _ => Ok(vec![false.into()]),
            }
        }
        (_, member) => Err(Error::unknown(member)),
    }
}

/// Texts by their name.
fn names<'a>(all: impl IntoIterator<Item = (&'a str, &'a str)>) -> Value {
    Value::Map("ss".into(), all.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
}
fn four(all: [i32; 4]) -> Value {
    Value::Struct(all.map(Value::from).to_vec())
}
fn has([x, y, w, h]: [i32; 4], px: i32, py: i32) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// The innermost one that is there; the last ones are above.
fn under(s: &State, w: &Shown, node: u64, at: [i32; 2], kind: i32) -> Option<u64> {
    let n = w.nodes.get(&node)?;
    n.children.iter().rev().find_map(|c| under(s, w, *c, at, kind)).or_else(|| {
        // (From the start of its parent: a question for that one only.)
        let place = s.place(w, n, if kind == 2 { 1 } else { kind });
        has(place, at[0], at[1]).then_some(node)
    })
}

impl State {
    /// Where one is: on the screen (0), in its window (1) or in its parent (2).
    fn place(&self, w: &Shown, n: &Node, kind: i32) -> [i32; 4] {
        let [x, y, width, height] = n.place;
        let from = match kind {
            0 => [-w.at[0], -w.at[1]],
            2 => w.nodes.get(&n.parent).map_or([0, 0], |p| [p.place[0], p.place[1]]),
            _ => [0, 0],
        };
        [x - from[0], y - from[1], width, height]
    }
}

fn root(s: &State, m: &Message) -> Answer {
    let windows = || s.windows.keys().map(|w| s.at(*w, WINDOW));
    Ok(vec![match &*m.member {
        "GetChildAtIndex" => {
            let found = usize::try_from(m.int(0)).ok().and_then(|i| windows().nth(i));
            found.unwrap_or_else(|| address_of("", NOTHING))
        }
        "GetChildren" => Value::List("(so)".into(), windows().collect()),
        "GetIndexInParent" => (-1).into(),
        "GetRelationSet" => Value::List("(ua(so))".into(), vec![]),
        "GetRole" => 75u32.into(),
        "GetRoleName" | "GetLocalizedRoleName" => "application".into(),
        "GetState" => states_value(0),
        "GetAttributes" => names([]),
        "GetApplication" => s.root(),
        "GetInterfaces" => Value::texts(["org.a11y.atspi.Accessible", "org.a11y.atspi.Application"]),
        "GetLocale" => "".into(),
        other => return Err(Error::unknown(other)),
    }])
}

fn property(m: &Message) -> Answer {
    let mut s = state();
    let interface = m.text(0).strip_prefix("org.a11y.atspi.").unwrap_or_default();
    let what = m.text(1);
    if m.member == "Set" {
        let to = m.body.get(2).and_then(Value::float).unwrap_or(0.0);
        return match (interface, what, named(&m.path)) {
            ("Application", "Id", _) => {
                s.number = to as i32;
                Ok(vec![])
            }
            ("Value", "CurrentValue", Some((window, node))) => {
                let wish = s.wish;
                wish(Wish::Do { window, node, ask: Ask::Move(to) });
                Ok(vec![])
            }
            _ => Err(Error::unknown(what)),
        };
    }
    let one = |what: &str| -> Option<Value> {
        if m.path == ROOT {
            return Some(match (interface, what) {
                (_, "Name") => program().into(),
                ("Accessible", "Description" | "Locale" | "AccessibleId" | "HelpText") => "".into(),
                ("Accessible", "Parent") if s.desktop.0.is_empty() => address_of("", NOTHING),
                ("Accessible", "Parent") => address_of(&s.desktop.0, &s.desktop.1),
                ("Accessible", "ChildCount") => (s.windows.len() as i32).into(),
                ("Application", "ToolkitName") => "axiokyn-gui".into(),
                ("Application", "Version" | "ToolkitVersion") => env!("CARGO_PKG_VERSION").into(),
                ("Application", "AtspiVersion") => "2.1".into(),
                ("Application", "Id") => s.number.into(),
                _ => return None,
            });
        }
        let (window, node) = named(&m.path)?;
        let n = s.windows.get(&window)?.nodes.get(&node)?;
        let range = |f: fn(&Range) -> f64| n.range.as_ref().map(f).unwrap_or_default().into();
        Some(match (interface, what) {
            ("Accessible", "Name") => n.name.as_str().into(),
            ("Accessible", "Description") => about(n).into(),
            ("Accessible", "Parent") => s.parent(window, node),
            ("Accessible", "ChildCount") => (n.children.len() as i32).into(),
            ("Accessible", "Locale" | "AccessibleId" | "HelpText") => "".into(),
            ("Action", "NActions") => i32::from(n.pressable).into(),
            ("Text", "CharacterCount") => (text_of(n)?.chars().count() as i32).into(),
            ("Text", "CaretOffset") => n.writing.as_ref().map_or(-1, |w| letter_at(&w.text, w.selected[1])).into(),
            ("Value", "MinimumValue") => range(|r| r.least),
            ("Value", "MaximumValue") => range(|r| r.most),
            ("Value", "MinimumIncrement") => range(|r| r.step),
            ("Value", "CurrentValue") => range(|r| r.now),
            ("Value", "Text") => n.value.as_str().into(),
            _ => return None,
        })
    };
    if m.member == "GetAll" {
        const ALL: [&str; 20] = [
            "Name",
            "Description",
            "Parent",
            "ChildCount",
            "Locale",
            "AccessibleId",
            "HelpText",
            "ToolkitName",
            "Version",
            "ToolkitVersion",
            "AtspiVersion",
            "Id",
            "NActions",
            "CharacterCount",
            "CaretOffset",
            "MinimumValue",
            "MaximumValue",
            "MinimumIncrement",
            "CurrentValue",
            "Text",
        ];
        return Ok(vec![Value::map(ALL.iter().filter_map(|p| Some((*p, one(p)?))))]);
    }
    Ok(vec![Value::any(one(what).ok_or_else(|| Error::unknown(what))?)])
}

// ------------------------------------------------------ the letters of a text

fn byte_at(text: &str, letter: i32) -> usize {
    let n = if letter < 0 { usize::MAX } else { letter as usize };
    text.char_indices().nth(n).map_or(text.len(), |(b, _)| b)
}
fn letter_at(text: &str, byte: usize) -> i32 {
    text[..text.floor_char_boundary(byte)].chars().count() as i32
}

/// The piece a byte is in: a letter (0), a word (1), a sentence (2), a line
/// (3) or a paragraph (4), with what comes after it.
fn piece(text: &str, at: usize, kind: u32) -> std::ops::Range<usize> {
    fn hold<'a>(mut all: impl Iterator<Item = (usize, &'a str)>, at: usize) -> Option<std::ops::Range<usize>> {
        all.find(|(b, s)| (*b..b + s.len()).contains(&at)).map(|(b, s)| b..b + s.len())
    }
    let found = match kind {
        0 => hold(unicode::graphemes(text), at),
        1 => {
            // From where a word starts to where the next one does.
            let mut starts = unicode::words(text).map(|(b, _)| b);
            let mut from = 0;
            let to = loop {
                match starts.next() {
                    Some(b) if b <= at => from = b,
                    Some(b) => break b,
                    None => break text.len(),
                }
            };
            (at < text.len()).then_some(from..to)
        }
        2 => hold(unicode::sentences(text), at),
        _ => {
            let from = text[..at].rfind('\n').map_or(0, |b| b + 1);
            let to = text[at..].find('\n').map_or(text.len(), |b| at + b + 1);
            (from < to).then_some(from..to)
        }
    };
    found.unwrap_or(text.len()..text.len())
}

fn letters(s: &State, w: &Shown, n: &Node, member: &str, m: &Message) -> Option<Answer> {
    let text = text_of(n)?;
    let int = |i: usize| m.int(i) as i32;
    let own = |r: std::ops::Range<usize>| -> Vec<Value> {
        vec![text[r.clone()].into(), letter_at(text, r.start).into(), letter_at(text, r.end).into()]
    };
    let window = named(&m.path)?;
    let select = |from: usize, to: usize| {
        let wish = s.wish;
        wish(Wish::Do { window: window.0, node: window.1, ask: Ask::Select(from, to) });
        Ok(vec![true.into()])
    };
    let selected = n.writing.as_ref().map(|w| w.selected).filter(|s| s[0] != s[1]).map(|[a, b]| [a.min(b), a.max(b)]);
    let byte = |i: usize| byte_at(text, int(i));
    // The kinds of borders of the old questions: a letter, a word (from its
    // start or from its end), a sentence, a line.
    let old = |i: usize| [0, 1, 1, 2, 2, 3, 3].get(int(i) as usize).copied().unwrap_or(4);
    let everything = || Ok(vec![names([]), 0.into(), (text.chars().count() as i32).into()]);
    Some(match member {
        "GetText" => {
            let (from, to) = (byte(0), byte(1));
            Ok(vec![text[from.min(to)..to].into()])
        }
        "SetCaretOffset" => select(byte(0), byte(0)),
        "GetStringAtOffset" => Ok(own(piece(text, byte(0), int(1) as u32))),
        "GetTextAtOffset" => Ok(own(piece(text, byte(0), old(1)))),
        "GetTextBeforeOffset" => {
            let now = piece(text, byte(0), old(1)).start;
            Ok(own(if now == 0 { 0..0 } else { piece(text, text.floor_char_boundary(now - 1), old(1)) }))
        }
        "GetTextAfterOffset" => Ok(own(piece(text, piece(text, byte(0), old(1)).end, old(1)))),
        "GetCharacterAtOffset" => Ok(vec![(text[byte(0)..].chars().next().map_or(0, |c| c as i32)).into()]),
        "GetNSelections" => Ok(vec![i32::from(selected.is_some()).into()]),
        "GetSelection" => {
            let [from, to] = selected.unwrap_or_default().map(|b| letter_at(text, b));
            Ok(vec![from.into(), to.into()])
        }
        "AddSelection" => select(byte(0), byte(1)),
        "SetSelection" => select(byte(1), byte(2)),
        "RemoveSelection" => {
            let caret = n.writing.as_ref().map_or(0, |w| w.selected[1]);
            select(caret, caret)
        }
        // No nearer than the whole of it.
        "GetCharacterExtents" => Ok(s.place(w, n, int(1)).map(Value::from).to_vec()),
        "GetRangeExtents" => Ok(s.place(w, n, int(2)).map(Value::from).to_vec()),
        "GetOffsetAtPoint" => Ok(vec![(-1).into()]),
        "GetAttributes" | "GetAttributeRun" => everything(),
        "GetAttributeValue" => Ok(vec!["".into()]),
        "GetDefaultAttributes" | "GetDefaultAttributeSet" => Ok(vec![names([])]),
        "ScrollSubstringTo" | "ScrollSubstringToPoint" => Ok(vec![false.into()]),
        _ => return None,
    })
}

// ----------------------------------------------------- what the windows tell

fn event(bus: &Bus, at: &str, kind: &str, name: &str, detail: (&str, i32, i32), what: Value) {
    let body = vec![detail.0.into(), detail.1.into(), detail.2.into(), Value::any(what), Value::map([])];
    let _ = bus.signal(at, &format!("org.a11y.atspi.Event.{kind}"), name, body);
}

/// How a window is now; the readers are told what changed.
pub fn tell(window: u32, nodes: Nodes, focus: u64) {
    let mut s = state();
    let Some(bus) = s.bus.clone() else { return };
    let old = s.windows.get(&window).map(|w| (w.active, w.at));
    let new = old.is_none();
    let (active, at) = old.unwrap_or_default();
    let old = s.windows.insert(window, Shown { nodes, focus, active, at });
    let s = &*s;
    let now = &s.windows[&window].nodes;
    let object = |at: &str, name: &str, detail: (&str, i32, i32), what| event(&bus, at, "Object", name, detail, what);
    let nobody = Nodes::new();
    let before = old.as_ref().map_or(&nobody, |o| &o.nodes);
    let cached = |name: &str, what| drop(bus.signal(CACHE, "org.a11y.atspi.Cache", name, vec![what]));
    // Those that go, before those that take their place.
    for (id, was) in before {
        for (i, c) in was.children.iter().enumerate() {
            // (Of one that goes too, that is enough.)
            if now.get(id).is_some_and(|n| !n.children.contains(c)) {
                object(&path(window, *id), "ChildrenChanged", ("remove", i as i32, 0), s.at(window, *c));
            }
        }
        if !now.contains_key(id) {
            object(&path(window, *id), "StateChanged", ("defunct", 1, 0), 0.into());
            cached("RemoveAccessible", s.at(window, *id));
        }
    }
    for id in now.keys().filter(|id| !before.contains_key(id)) {
        s.item(window, *id).into_iter().for_each(|item| cached("AddAccessible", item));
    }
    if new {
        let mine = (window as i32).min(s.windows.len() as i32 - 1);
        object(ROOT, "ChildrenChanged", ("add", mine, 0), s.at(window, WINDOW));
        event(&bus, &path(window, WINDOW), "Window", "Create", ("", 0, 0), now[&WINDOW].name.as_str().into());
    }
    for (id, n) in now {
        let me = path(window, *id);
        let was = before.get(id);
        for (i, c) in n.children.iter().enumerate() {
            if was.is_some_and(|w| !w.children.contains(c)) {
                object(&me, "ChildrenChanged", ("add", i as i32, 0), s.at(window, *c));
            }
        }
        let Some(was) = was else {
            if n.role == Role::Alert && !new {
                object(&me, "Announcement", ("", 1, 0), n.name.as_str().into());
            }
            continue;
        };
        changed(was, n, |name, detail, what| object(&me, name, detail, what));
    }
    // Last: who hears it asks about the one that has it.
    let was = old.map_or(0, |o| o.focus);
    if was != focus {
        if now.contains_key(&was) {
            object(&path(window, was), "StateChanged", ("focused", 0, 0), 0.into());
        }
        if active {
            object(&path(window, focus), "StateChanged", ("focused", 1, 0), 0.into());
        }
    }
}

/// What is told of one that was there.
fn changed(was: &Node, n: &Node, tell: impl Fn(&str, (&str, i32, i32), Value)) {
    let property = |name, what| tell("PropertyChange", (name, 0, 0), what);
    if was.name != n.name {
        property("accessible-name", n.name.as_str().into());
    }
    if about(was) != about(n) {
        property("accessible-description", about(n).into());
    }
    if role(was) != role(n) {
        property("accessible-role", role(n).0.into());
    }
    if let Some(r) = n.range.filter(|r| was.range.is_none_or(|w| w.now != r.now)) {
        property("accessible-value", r.now.into());
    }
    let (a, b) = (states(was, false, false), states(n, false, false));
    for (bit, name) in is::TOLD.iter().filter(|(bit, _)| (a ^ b) >> bit & 1 == 1) {
        tell("StateChanged", (name, (b >> bit & 1) as i32, 0), 0.into());
    }
    if let (Some(a), Some(b)) = (text_of(was), text_of(n)) {
        let (at, gone, come) = difference(a, b);
        let letters = |t: &str| t.chars().count() as i32;
        if !gone.is_empty() {
            tell("TextChanged", ("delete", letters(&a[..at]), letters(gone)), gone.into());
        }
        if !come.is_empty() {
            tell("TextChanged", ("insert", letters(&b[..at]), letters(come)), come.into());
        }
    }
    if let (Some(a), Some(b)) = (&was.writing, &n.writing) {
        written(a, b, &tell);
    }
}

fn written(a: &Writing, b: &Writing, tell: &impl Fn(&str, (&str, i32, i32), Value)) {
    if a.selected == b.selected {
        return;
    }
    if a.selected[1] != b.selected[1] {
        tell("TextCaretMoved", ("", letter_at(&b.text, b.selected[1]), 0), 0.into());
    }
    let any = |s: [usize; 2]| s[0] != s[1];
    if any(a.selected) || any(b.selected) {
        tell("TextSelectionChanged", ("", 0, 0), 0.into());
    }
}

/// Where two texts start to be another, what one had there and what the
/// other has.
fn difference<'a>(a: &'a str, b: &'a str) -> (usize, &'a str, &'a str) {
    let same = a.char_indices().zip(b.chars()).find(|((_, x), y)| x != y).map(|((i, _), _)| i);
    let from = same.unwrap_or(a.len().min(b.len()));
    let (x, y) = (&a[from..], &b[from..]);
    let tail: usize = x.chars().rev().zip(y.chars().rev()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
    (from, &x[..x.len() - tail], &y[..y.len() - tail])
}

/// It has the keyboard, or not any more.
pub fn active(window: u32, on: bool) {
    let mut s = state();
    let Some(bus) = s.bus.clone() else { return };
    let Some(w) = s.windows.get_mut(&window).filter(|w| w.active != on) else { return };
    w.active = on;
    let (me, focus) = (path(window, WINDOW), path(window, w.focus));
    let name = w.nodes.get(&WINDOW).map(|n| n.name.clone()).unwrap_or_default();
    event(&bus, &me, "Window", if on { "Activate" } else { "Deactivate" }, ("", 0, 0), name.into());
    event(&bus, &me, "Object", "StateChanged", ("active", on.into(), 0), 0.into());
    event(&bus, &focus, "Object", "StateChanged", ("focused", on.into(), 0), 0.into());
}

/// Where it is on the screen.
pub fn moved(window: u32, at: [i32; 2]) {
    if let Some(w) = state().windows.get_mut(&window) {
        w.at = at;
    }
}

pub fn gone(window: u32) {
    let mut s = state();
    let i = s.windows.keys().position(|w| *w == window);
    let (Some(bus), Some(i)) = (s.bus.clone(), i) else { return };
    let me = s.at(window, WINDOW);
    let old = s.windows.remove(&window);
    drop(s);
    let title = old.and_then(|mut o| o.nodes.remove(&WINDOW)).map(|n| n.name).unwrap_or_default();
    event(&bus, &path(window, WINDOW), "Window", "Destroy", ("", 0, 0), title.into());
    event(&bus, ROOT, "Object", "ChildrenChanged", ("remove", i as i32, 0), me);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changed_in_a_text() {
        assert_eq!(difference("uno", "uno dos"), (3, "", " dos"));
        assert_eq!(difference("aña", "aa"), (1, "ñ", ""));
        assert_eq!(difference("aaa", "aa"), (2, "a", ""));
        assert_eq!(difference("abc", "axc"), (1, "b", "x"));
        assert_eq!(difference("", "é"), (0, "", "é"));
    }

    #[test]
    fn pieces_of_a_text() {
        let t = "Uno, dos.\nY él fue.";
        let at = |i, kind| &t[piece(t, byte_at(t, i), kind)];
        assert_eq!((at(0, 0), at(5, 1), at(3, 1)), ("U", "dos.\n", "Uno, "));
        assert_eq!((at(12, 1), at(12, 0)), ("él ", "é"));
        assert_eq!((at(5, 3), at(14, 3)), ("Uno, dos.\n", "Y él fue."));
        assert_eq!(at(99, 1), "");
        assert_eq!(letter_at(t, byte_at(t, 14)), 14);
    }

    #[test]
    fn paths() {
        assert_eq!(named(&path(3, 1 << 40)), Some((3, 1 << 40)));
        assert_eq!(named(ROOT), None);
        assert_eq!(axiokyn_base::bus::types(ITEM).len(), 1);
    }
}
