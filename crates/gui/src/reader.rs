//! What a screen reader is told of a window: the controls (what the design
//! says with `reader-role` and the others), the texts that are seen, and the
//! fields that are written with their caret. The host gives it to the desktop.

use crate::defs::REPEATER;
use crate::defs::item::{self, input as field, text as letters};
use crate::defs::told::{NAMES, ROLES};
use crate::graph;
use crate::input::{Held, Item, Reason};
use crate::tree::Tree;
use crate::value::Value;
use crate::window::Window;
use std::collections::HashMap;
use std::rc::Rc;

/// The window itself.
pub const WINDOW: u64 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Role {
    #[default]
    None,
    Button,
    Checkbox,
    Switch,
    Radio,
    Choice,
    Tab,
    Tabs,
    List,
    Row,
    Table,
    Image,
    Slider,
    Progress,
    Link,
    Menu,
    MenuItem,
    Heading,
    Text,
    Group,
    Dialog,
    Alert,
    Tip,
    /// These two are not said in the design.
    Field,
    Window,
}

/// In the order of `told::ROLES`.
const SAID: [Role; ROLES.len()] = {
    use Role::*;
    [
        None, Button, Checkbox, Switch, Radio, Choice, Tab, Tabs, List, Row, Table, Image, Slider, Progress, Link,
        Menu, MenuItem, Heading, Text, Group, Dialog, Alert, Tip,
    ]
};

impl Role {
    /// One thing, which is called as the texts it has.
    fn is_one(self) -> bool {
        use Role::*;
        !matches!(self, None | Tabs | List | Table | Menu | Group | Dialog | Field | Window)
    }
    /// The texts in it are what it has now, not how it is called.
    fn has_value(self) -> bool {
        matches!(self, Role::Choice | Role::Slider | Role::Progress)
    }
    /// It is only read.
    fn is_text(self) -> bool {
        matches!(self, Role::Text | Role::Heading | Role::Image)
    }
}

/// A text that is written, and what is selected of it: where it starts and
/// where the caret is, in bytes.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Writing {
    pub text: String,
    pub selected: [usize; 2],
    pub lines: bool,
    pub read_only: bool,
    /// Its text is only how long it is.
    pub secret: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Range {
    pub now: f64,
    pub least: f64,
    pub most: f64,
    pub step: f64,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Node {
    pub role: Role,
    pub parent: u64,
    pub children: Vec<u64>,
    pub name: String,
    pub about: String,
    /// What it says it has now: the one chosen.
    pub value: String,
    /// In pixels, from the start of the window: x, y, width and height.
    pub place: [i32; 4],
    /// Scrolled away: it is there, and not seen.
    pub outside: bool,
    pub writing: Option<Writing>,
    pub range: Option<Range>,
    /// What it cannot be is none.
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub open: Option<bool>,
    pub disabled: bool,
    pub focusable: bool,
    pub pressable: bool,
    /// Its value can be moved.
    pub movable: bool,
    /// Of a list that has the keyboard, the one it is at.
    pub current: bool,
}

pub type Nodes = HashMap<u64, Node>;

/// What a reader asks of one of them.
#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Focus,
    Press,
    Move(f64),
    Write(String),
    /// From and to, in bytes of its text.
    Select(usize, usize),
}

/// A window as a reader sees it.
#[derive(Default)]
pub struct Seen {
    pub nodes: Nodes,
    pub focus: u64,
    who: HashMap<u64, Held>,
}

/// The number of an element. A tree that comes takes the numbers of one that
/// went: then it is told as a change of the old one.
fn id(t: &Tree, node: u32) -> u64 {
    ((t.base as u64 + 1) << 20) | node as u64
}

impl Seen {
    pub fn new(w: &Rc<Window>) -> Self {
        graph::untracked(|| {
            let [width, height] = w.pixels();
            let scale = w.scale();
            let view = [0.0, 0.0, width as f32 / scale, height as f32 / scale];
            let (seen, groups) = (Self::default(), vec![Default::default()]);
            let mut all = Making { scale, seen, groups, clip: EVERYWHERE, view };
            let mut children = Vec::new();
            let mut name = String::new();
            let first = w.tree.borrow().clone();
            if let Some(t) = &first {
                name = t.string(0, item::window::TITLE).as_str().to_owned();
            }
            let popups: Vec<_> = w.popups.borrow().iter().map(|p| (p.tree.clone(), p.at.get())).collect();
            for (t, at) in first.map(|t| (t, [0.0; 2])).into_iter().chain(popups) {
                all.element(&t, 0, at, WINDOW, &mut children);
            }
            let place = [0, 0, width, height];
            let window = Node { role: Role::Window, name, children, place, ..Node::default() };
            let mut seen = all.seen;
            seen.nodes.insert(WINDOW, window);
            seen.focus = w.focused().map_or(WINDOW, |i| seen.focused(i));
            seen
        })
    }

    /// What has the keyboard may be inside of what is told, or around it:
    /// a list. Of those it has, one is where the keyboard is.
    fn focused(&self, i: Item) -> u64 {
        let mut out = self.holder(&i.tree, i.node);
        let mut up = Some(i);
        while let (None, Some(i)) = (out, &up) {
            let me = id(&i.tree, i.node);
            out = self.nodes.contains_key(&me).then_some(me);
            up = i.up();
        }
        let me = out.unwrap_or(WINDOW);
        self.current(me).filter(|_| me != WINDOW).unwrap_or(me)
    }
    fn holder(&self, t: &Rc<Tree>, node: u32) -> Option<u64> {
        let def = t.node(node);
        let mut out = None;
        if def.class == REPEATER {
            t.each_row(def.geom, |row| out = out.or_else(|| self.holder(row, 0)));
            return out;
        }
        let me = id(t, node);
        if let Some(n) = self.nodes.get(&me) {
            use Role::*;
            return matches!(n.role, Tabs | List | Table | Menu | Dialog).then_some(me);
        }
        let mut i = node + 1;
        while i < def.end && out.is_none() {
            out = self.holder(t, i);
            i = t.node(i).end;
        }
        out
    }
    fn current(&self, of: u64) -> Option<u64> {
        let n = self.nodes.get(&of)?;
        // (The last one: of a menu, the one open from another.)
        n.children.iter().rev().find_map(|c| self.current(*c).or_else(|| self.nodes.get(c)?.current.then_some(*c)))
    }

    /// Does what a reader asks of one of them.
    pub fn act(&self, w: &Rc<Window>, node: u64, ask: Ask) {
        let Some(i) = self.who.get(&node).and_then(Held::get) else { return };
        graph::untracked(|| act(w, &i, ask));
        crate::tree::settle();
    }
}

fn act(w: &Rc<Window>, i: &Item, ask: Ask) {
    let t = &i.tree;
    let is_field = t.node(i.node).class == item::FIELD;
    if is_field && !t.flag(i.node, field::ENABLED) || told(t, i.node, "enabled") == Some(Value::Bool(false)) {
        return;
    }
    let writable = is_field && !t.flag(i.node, field::READ_ONLY);
    match ask {
        Ask::Focus => {
            if let Some(i) = keyboard(t, i.node) {
                w.set_focus(&i, true, Reason::Program);
            }
        }
        Ask::Press if is_field => w.set_focus(i, true, Reason::Program),
        Ask::Press => drop(told(t, i.node, "press")),
        Ask::Move(to) => drop(told_with(t, i.node, "move-to", &[Value::Num(to)])),
        Ask::Write(text) if writable => {
            t.set(i.node, field::TEXT, Value::Str(text.into()));
            t.call(i.node, field::EDITED, &[]);
        }
        Ask::Select(from, to) if is_field => {
            let [from, to] = [from, to].map(|at| crate::field::told(t, i.node, at) as i32);
            crate::field::select(w, i, from, to);
        }
        _ => {}
    }
}

/// What the design says of an element for a reader, if it says it.
fn told(t: &Rc<Tree>, node: u32, what: &str) -> Option<Value> {
    told_with(t, node, what, &[])
}
fn told_with(t: &Rc<Tree>, node: u32, what: &str, args: &[Value]) -> Option<Value> {
    let def = find(t, node, what)?;
    Some(t.run(def.inst, def.code, args))
}
fn find(t: &Tree, node: u32, what: &str) -> Option<&'static crate::defs::AccessDef> {
    if t.node(node).accessible == 0 {
        return None;
    }
    t.def.access.iter().find(|a| a.node == node && NAMES[a.what as usize] == what)
}

/// The first one, of it and what it has, that takes the keyboard.
fn keyboard(t: &Rc<Tree>, node: u32) -> Option<Item> {
    let def = t.node(node);
    match def.class {
        REPEATER => {
            let mut out = None;
            t.each_row(def.geom, |row| out = out.take().or_else(|| keyboard(row, 0)));
            return out;
        }
        item::LISTENER if t.flag(node, item::focus::ENABLED) => {
            return Some(Item { tree: t.clone(), node });
        }
        item::FIELD if t.flag(node, field::ENABLED) => return Some(Item { tree: t.clone(), node }),
        _ => {}
    }
    let mut i = node + 1;
    while i < def.end {
        if let Some(found) = keyboard(t, i) {
            return Some(found);
        }
        i = t.node(i).end;
    }
    None
}

struct Making {
    scale: f32,
    seen: Seen,
    /// How the groups around are called, and what is said about them.
    groups: Vec<[String; 2]>,
    /// What can be shown there, and what is now: the rest of what scrolls is
    /// told too. From x and y to x and y.
    clip: [f32; 4],
    view: [f32; 4],
}

const EVERYWHERE: [f32; 4] = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];

fn shared(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}
fn is_some(a: [f32; 4]) -> bool {
    a[0] < a[2] && a[1] < a[3]
}

impl Making {
    fn element(&mut self, t: &Rc<Tree>, node: u32, at: [f32; 2], parent: u64, out: &mut Vec<u64>) {
        let def = t.node(node);
        if def.class == REPEATER {
            return t.each_row(def.geom, |row| self.element(row, 0, at, parent, out));
        }
        let g = t.geometry(node);
        let at = [at[0] + g[0], at[1] + g[1]];
        let area = [at[0], at[1], at[0] + g[2], at[1] + g[3]];
        let (clip, view) = (self.clip, self.view);
        match def.class {
            item::CLIP if t.flag(node, item::clip::CLIP) => {
                if t.flag(node, item::clip::VISIBILITY) {
                    return;
                }
                (self.clip, self.view) = (shared(clip, area), shared(view, area));
            }
            item::MOVER => (self.clip, self.view) = (EVERYWHERE, shared(view, area)),
            item::OPACITY if t.num(node, 0) <= 0.0 => return,
            _ => {}
        }
        if is_some(self.clip) {
            self.one(t, node, at, area, parent, out);
        }
        (self.clip, self.view) = (clip, view);
    }

    fn one(&mut self, t: &Rc<Tree>, node: u32, at: [f32; 2], area: [f32; 4], parent: u64, out: &mut Vec<u64>) {
        let def = t.node(node);
        let visible = is_some(shared(self.clip, area));
        let me = id(t, node);
        let mut n = match def.class {
            _ if def.accessible != 0 && told(t, node, "role").is_some() => {
                let role = SAID.get(told(t, node, "role").map_or(0.0, |v| v.num()) as usize).copied();
                match role {
                    // Neither it nor what it has.
                    None | Some(Role::None) => return,
                    Some(role) => self.said(t, node, role),
                }
            }
            item::TEXT if visible => {
                let s = t.string(node, letters::TEXT);
                if s.trim().is_empty() {
                    return self.inside(t, node, at, parent, out);
                }
                Node { role: Role::Text, name: s.as_str().to_owned(), ..Node::default() }
            }
            item::FIELD if visible => self.field(t, node),
            _ => return self.inside(t, node, at, parent, out),
        };
        if !visible {
            return;
        }
        // Its edges as they are painted.
        let [x0, y0, x1, y1] = area.map(|v| (v * self.scale).round() as i32);
        n.outside = !is_some(shared(self.view, area));
        n.place = [x0, y0, x1 - x0, y1 - y0];
        n.parent = parent;
        let group = n.role == Role::Group;
        if group {
            self.called(&mut n);
            self.groups.push([n.name.clone(), n.about.clone()]);
        }
        let mut children = Vec::new();
        self.inside(t, node, at, me, &mut children);
        if group {
            self.groups.pop();
        }
        if n.role.is_one() && n.role != Role::Text {
            let mut texts = Vec::new();
            for c in children {
                self.join(c, &mut texts, &mut n.children);
            }
            for c in &n.children {
                self.seen.nodes.get_mut(c).into_iter().for_each(|c| c.parent = me);
            }
            let to = if n.role.has_value() { &mut n.value } else { &mut n.name };
            if to.is_empty() {
                *to = texts.join(" ");
            }
            self.called(&mut n);
        } else {
            n.children = children;
        }
        self.seen.nodes.insert(me, n);
        self.seen.who.insert(me, Held::new(t, node));
        out.push(me);
    }

    /// What has no name is called as the group it is in.
    fn called(&self, n: &mut Node) {
        if let (true, Some([name, about])) = (n.name.is_empty(), self.groups.last()) {
            n.name.clone_from(name);
            if n.about.is_empty() {
                n.about.clone_from(about);
            }
        }
    }

    /// Takes the texts out of what is inside of one thing; the controls it
    /// has stay in it: a button in a row.
    fn join(&mut self, id: u64, texts: &mut Vec<String>, rest: &mut Vec<u64>) {
        if !self.seen.nodes.get(&id).is_some_and(|n| n.role.is_text()) {
            return rest.push(id);
        }
        self.seen.who.remove(&id);
        let Some(n) = self.seen.nodes.remove(&id) else { return };
        if !n.name.is_empty() {
            texts.push(n.name);
        }
        n.children.into_iter().for_each(|c| self.join(c, texts, rest));
    }

    fn inside(&mut self, t: &Rc<Tree>, node: u32, at: [f32; 2], parent: u64, out: &mut Vec<u64>) {
        let mut i = node + 1;
        while i < t.node(node).end {
            self.element(t, i, at, parent, out);
            i = t.node(i).end;
        }
    }

    fn said(&mut self, t: &Rc<Tree>, node: u32, role: Role) -> Node {
        let text = |what| match told(t, node, what) {
            Some(Value::Str(s)) => s.as_str().to_owned(),
            _ => String::new(),
        };
        let flag = |what| told(t, node, what).map(|v| v == Value::Bool(true));
        let number = |what| told(t, node, what).map(|v| v.num());
        let range = number("now").map(|now| Range {
            now,
            least: number("least").unwrap_or(0.0),
            most: number("most").unwrap_or(1.0),
            step: number("step").unwrap_or(0.0),
        });
        // Below its least, nobody knows how much is done.
        let range = range.filter(|r| role != Role::Progress || r.now >= r.least);
        let enabled = flag("enabled") != Some(false);
        let mut name = text("name");
        if name.is_empty() && t.node(node).class == item::TEXT {
            name = t.string(node, letters::TEXT).as_str().to_owned();
        }
        Node {
            role,
            name,
            about: text("about"),
            value: text("value"),
            range,
            checked: flag("checked"),
            // (What is made as another thing may say more than it is.)
            selected: flag("selected").filter(|_| role != Role::Button),
            open: flag("open"),
            disabled: !enabled,
            focusable: enabled && role.is_one() && keyboard(t, node).is_some(),
            pressable: enabled && find(t, node, "press").is_some(),
            current: flag("current") == Some(true),
            movable: enabled && find(t, node, "move-to").is_some(),
            ..Node::default()
        }
    }

    fn field(&mut self, t: &Rc<Tree>, node: u32) -> Node {
        let enabled = t.flag(node, field::ENABLED);
        let secret = t.flag(node, field::SECRET);
        let text = if secret { crate::field::seen(t, node) } else { t.string(node, field::TEXT) };
        let text = text.as_str().to_owned();
        let (from, to) = crate::field::selection(t, node);
        let name = match told(t, node, "name") {
            Some(Value::Str(s)) => s.as_str().to_owned(),
            _ => String::new(),
        };
        let mut n = Node {
            role: Role::Field,
            name,
            writing: Some(Writing {
                selected: [from, to].map(|at| text.floor_char_boundary(at)),
                text,
                lines: !t.flag(node, field::SINGLE_LINE),
                read_only: t.flag(node, field::READ_ONLY),
                secret,
            }),
            disabled: !enabled,
            focusable: enabled,
            ..Node::default()
        };
        self.called(&mut n);
        n
    }
}
