//! One frame: the tree the views give is completed, measured, put in its place
//! and painted.

use crate::app::App;
use crate::color::Hsla;
use crate::element::{Act, Anchor, AnyElement, AnyView, ElementId, IntoElement, Kind, Node, Path};
use crate::geometry::{Bounds, point, px, shared};
use crate::layout::{Layout, Room, children, fit_radii, snap, snap_line};
use crate::list::{ListSpec, ListState, RowsSpec, ScrollHandle};
use crate::style::{Overflow, StyleRefinement, TextStyle};
use crate::window::Window;
use crate::{CursorStyle, picture};
use gui::path::Fit;
use std::borrow::Cow;
use std::rc::Rc;

/// Somewhere the mouse can be felt.
pub(crate) struct Spot {
    pub path: Path,
    pub parent: Option<usize>,
    pub rect: [f32; 4],
    pub clip: [f32; 4],
    pub act: Rc<Act>,
    pub cursor: Option<CursorStyle>,
    pub wheel: Option<Wheel>,
    /// The field it is.
    pub field: Option<i32>,
    /// It was painted, so it hears.
    pub alive: bool,
    pub hot: bool,
}

/// What the wheel moves there.
pub(crate) enum Wheel {
    /// And whether it goes across and down.
    Box(ScrollHandle, [bool; 2]),
    List(ListState),
}

/// Something that goes over everything else.
pub(crate) struct Front {
    priority: usize,
    node: Box<Node>,
    from: [f32; 2],
    moved: [f32; 2],
    parent: Option<usize>,
}

/// What a text takes from those around it when it is painted, as the mouse
/// changes it.
#[derive(Clone, Copy)]
struct Ink {
    color: Hsla,
    underline: bool,
    struck: bool,
}

impl Ink {
    fn of(t: &TextStyle) -> Self {
        Self { color: t.color, underline: t.underline, struck: t.struck }
    }
    fn with(self, s: &StyleRefinement) -> Self {
        let t = &s.text;
        Self {
            color: t.color.unwrap_or(self.color),
            underline: t.underline.unwrap_or(self.underline),
            struck: t.struck.unwrap_or(self.struck),
        }
    }
}

/// Everything that goes with an element that is over the others.
struct Tree(Box<Node>);

impl Window {
    /// Makes what `root` shows. `false` if it has to be done again, as it
    /// changed the size of everything.
    pub(crate) fn draw(&mut self, root: AnyView, cx: &mut App) -> bool {
        cx.texts.begin_frame();
        picture::begin_frame();
        self.front.clear();
        let (zoom, size) = (self.zoom, self.size);
        let base = Rc::new(TextStyle::default());
        let mut n = root.into_element().0;
        self.resolve(&mut n, Path::default(), &base, cx);
        if self.zoom != zoom {
            return false;
        }
        self.spots.clear();
        let window = [0.0, 0.0, size[0], size[1]];
        self.lay_alone(&mut n, size.map(Room::Of), cx);
        self.place(&mut n, [0.0; 2], [0.0; 2], window, None, cx);

        let mut over = Vec::new();
        self.place_front(&mut over, window, cx);
        if let Some(tip) = self.tip.as_ref().and_then(|t| Some((t.shown.clone()?, t.at))) {
            over.push(Tree(self.place_tip(tip.0, tip.1, &base, cx)));
        }
        self.hit();
        self.paint(&mut n, Ink::of(&base), cx);
        for t in &mut over {
            let ink = Ink::of(&t.0.text);
            self.paint(&mut t.0, ink, cx);
        }
        true
    }

    /// What was left for later, the highest on top.
    fn place_front(&mut self, over: &mut Vec<Tree>, window: [f32; 4], cx: &mut App) {
        let mut all: Vec<(usize, Tree)> = Vec::new();
        loop {
            let mut front = std::mem::take(&mut self.front);
            if front.is_empty() {
                break;
            }
            front.sort_by_key(|f| f.priority);
            for mut f in front {
                self.place(&mut f.node, f.from, f.moved, window, f.parent, cx);
                all.push((f.priority, Tree(f.node)));
            }
        }
        all.sort_by_key(|(p, _)| *p);
        over.extend(all.into_iter().map(|(_, t)| t));
    }

    fn place_tip(&mut self, view: AnyView, at: [f32; 2], base: &Rc<TextStyle>, cx: &mut App) -> Box<Node> {
        let mut n = view.into_element().0;
        self.resolve(&mut n, Path::default().with(&ElementId::Name("tip".into())), base, cx);
        self.lay_alone(&mut n, [Room::Any; 2], cx);
        let own = n.flow.size;
        let place = [0, 1].map(|i| {
            let there = at[i] + 1.0;
            match there + own[i] > self.size[i] {
                true => (at[i] - own[i] - 1.0).max(0.0),
                false => there,
            }
        });
        let window = [0.0, 0.0, self.size[0], self.size[1]];
        self.place(&mut n, [0.0; 2], place.map(|v| snap(v, self.scale)), window, None, cx);
        n
    }

    // ------------------------------------------------------------ the tree

    /// Every view, and everything that is known only now, turned into plain
    /// elements; and what each text looks like.
    pub(crate) fn resolve(&mut self, n: &mut Box<Node>, mut path: Path, text: &Rc<TextStyle>, cx: &mut App) {
        let mut front = n.front;
        loop {
            let new = match &mut n.kind {
                Kind::View(v) => {
                    let v = v.clone();
                    path = path.with(&ElementId::View(v.entity_id()));
                    self.path = path;
                    v.draw(self, cx)
                }
                Kind::Later(f) => {
                    let Some(f) = f.take() else { break };
                    self.path = path;
                    f(self, cx)
                }
                Kind::Deferred { child, priority } => {
                    front = Some(*priority);
                    let Some(c) = child.take() else { break };
                    c
                }
                _ => break,
            };
            *n = new.0;
        }
        n.front = front;
        n.path = n.id.as_ref().map_or(path, |id| path.with(id));
        n.text = if n.style.text.is_empty() { text.clone() } else { Rc::new(text.with(&n.style.text)) };
        let (path, text) = (n.path, n.text.clone());
        for c in children(&mut n.kind).into_iter().flatten() {
            self.resolve(&mut c.0, path, &text, cx);
        }
    }

    /// Something with nothing around it but this room.
    fn lay_alone(&mut self, n: &mut Node, room: [Room; 2], cx: &mut App) {
        let mut l = Layout::new(&mut cx.texts, self.scale);
        let size = l.measure(n, room);
        l.lay(n, size, room.map(Room::known));
    }

    // ------------------------------------------------------------ its place

    /// `from`: where the one it is in starts, as if nothing moved; `moved`: how
    /// far everything around it moved it, in whole pixels.
    fn place(
        &mut self,
        n: &mut Box<Node>,
        from: [f32; 2],
        moved: [f32; 2],
        clip: [f32; 4],
        parent: Option<usize>,
        cx: &mut App,
    ) {
        if let Some(priority) = n.front.take() {
            let node = std::mem::replace(n, Node::new(Kind::Box(Vec::new())));
            self.front.push(Front { priority, node, from, moved, parent });
            return;
        }
        let s = self.scale;
        let [w, h] = n.flow.size;
        let at = [from[0] + n.flow.at[0], from[1] + n.flow.at[1]];
        let start = at.map(|v| snap(v, s));
        let end = [snap(at[0] + w, s), snap(at[1] + h, s)];
        let mut moved = moved;
        if let Kind::Anchored { at: to, by, margin, corner, children } = &n.kind {
            let to = to.map_or([start[0] + moved[0], start[1] + moved[1]], |p| [p.x.0, p.y.0]);
            let to = [to[0] + by.x.0, to[1] + by.y.0];
            let place = self.anchor(to, *margin, *corner, children);
            moved = [0, 1].map(|i| snap(place[i] - at[i], s));
        }
        let rect = [start[0] + moved[0], start[1] + moved[1], end[0] - start[0], end[1] - start[1]];
        n.flow.rect = rect;
        n.clip = clip;
        n.spot = None;

        let mut parent = parent;
        if n.act.is_some() || n.style.cursor.is_some() {
            let spot = Spot {
                path: n.path,
                parent,
                rect,
                clip,
                act: n.act.clone().unwrap_or_default(),
                cursor: n.style.cursor,
                wheel: None,
                field: None,
                alive: false,
                hot: false,
            };
            n.spot = Some(self.spots.len());
            parent = n.spot;
            self.spots.push(spot);
        }

        let inner = shared(clip, self.inside(&n.style, rect).unwrap_or(clip));
        match &mut n.kind {
            Kind::Canvas(before) => {
                if let Some(f) = before.take() {
                    self.path = n.path;
                    let paint = f(Bounds::of(rect), self, cx);
                    n.kind = Kind::Painted(Some(paint));
                }
                return;
            }
            Kind::Field(f) => {
                if let Some(s) = n.spot.and_then(|i| self.spots.get_mut(i)) {
                    s.field = Some(f.link.id);
                }
                return;
            }
            Kind::Rows(_) | Kind::List(_) => return self.place_rows(n, inner, parent, cx),
            _ => {}
        }
        if n.act.as_ref().is_some_and(|a| a.scrolls || a.scroll.is_some()) {
            let by = self.scroll(n, at, moved);
            moved = [moved[0] + by[0], moved[1] + by[1]];
        }
        for c in children(&mut n.kind).into_iter().flatten() {
            self.place(&mut c.0, at, moved, inner, parent, cx);
        }
    }

    /// Where what is inside can be seen, if it is less than everywhere.
    fn inside(&self, s: &StyleRefinement, [x, y, w, h]: [f32; 4]) -> Option<[f32; 4]> {
        let [across, down] = s.overflow.map(|o| o.unwrap_or_default() == Overflow::Visible);
        if across && down {
            return None;
        }
        let line = |v: Option<f32>| {
            let seen = s.border_color.is_some_and(|c| c.a > 0.0);
            if seen { snap_line(v.unwrap_or(0.0), self.scale) } else { 0.0 }
        };
        let b = &s.border;
        let (l, r, t, d) = (line(b.left), line(b.right), line(b.top), line(b.bottom));
        let cut = [x + l, y + t, w - l - r, h - t - d];
        Some(match (across, down) {
            (true, false) => [cut[0], y, cut[2], h],
            (false, true) => [x, cut[1], w, cut[3]],
            _ => cut,
        })
    }

    /// Where the corner of something that goes to a place ends up: inside the
    /// window if it can be.
    fn anchor(&self, to: [f32; 2], margin: Option<f32>, corner: Anchor, inside: &[AnyElement]) -> [f32; 2] {
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for c in inside {
            let f = &c.0.flow;
            low = [0, 1].map(|i| low[i].min(f.at[i]));
            high = [0, 1].map(|i| high[i].max(f.at[i] + f.size[i]));
        }
        let own = if inside.is_empty() { [0.0; 2] } else { [0, 1].map(|i| high[i] - low[i]) };
        let after = [
            matches!(corner, Anchor::TopRight | Anchor::BottomRight),
            matches!(corner, Anchor::BottomLeft | Anchor::BottomRight),
        ];
        [0, 1].map(|i| {
            let limit = self.size[i];
            let place = |after: bool| if after { to[i] - own[i] } else { to[i] };
            let fits = |v: f32| v >= 0.0 && v + own[i] <= limit;
            let mut v = place(after[i]);
            if margin.is_none() && !fits(v) && fits(place(!after[i])) {
                v = place(!after[i]);
            }
            let margin = margin.unwrap_or(0.0);
            if v + own[i] > limit {
                v = limit - own[i] - margin;
            }
            if v < 0.0 { margin } else { v }
        })
    }

    /// How far what is inside is moved, in whole pixels, once it has moved what
    /// it has to for this frame.
    fn scroll(&mut self, n: &mut Node, at: [f32; 2], moved: [f32; 2]) -> [f32; 2] {
        let handle = match n.act.as_ref().and_then(|a| a.scroll.clone()) {
            Some(h) => h,
            None => self.state::<ScrollHandle>(n.path),
        };
        let size = n.flow.size;
        let axes = n.overflow().map(|o| o == Overflow::Scroll);
        let pads = {
            let texts = &mut Default::default();
            Layout::new(texts, self.scale).paddings(&n.style, Some(size[0]))
        };
        let (mut low, mut high) = ([f32::MAX; 2], [0.0f32; 2]);
        let mut places = Vec::new();
        for c in children(&mut n.kind).into_iter().flatten() {
            let f = &c.0.flow;
            low = [0, 1].map(|i| low[i].min(f.at[i]));
            high = [0, 1].map(|i| high[i].max(f.at[i] + f.size[i]));
            places.push([at[0] + f.at[0] + moved[0], at[1] + f.at[1] + moved[1], f.size[0], f.size[1]]);
        }
        let content = if places.is_empty() { size } else { [0, 1].map(|i| high[i] - low[i]) };
        let most = [0, 1].map(|i| {
            let far = content[i] + pads[i][0] + pads[i][1] - size[i];
            if axes[i] { ((far * 100.0).round() / 100.0).max(0.0) } else { 0.0 }
        });
        if let Some(s) = n.spot.and_then(|i| self.spots.get_mut(i)) {
            s.wheel = Some(Wheel::Box(handle.clone(), axes));
        }
        let mut s = handle.0.borrow_mut();
        (s.rect, s.most, s.children) = (n.flow.rect, most, places);
        let goes_on = s.advance(gui::timer::clock());
        let by = s.offset.map(|v| snap(v, self.scale));
        drop(s);
        if goes_on {
            self.again = true;
        }
        by
    }

    // ------------------------------------------------------------ long lists

    fn place_rows(&mut self, n: &mut Box<Node>, clip: [f32; 4], parent: Option<usize>, cx: &mut App) {
        let rect = n.flow.rect;
        let (pads, borders) = {
            let l = Layout::new(&mut cx.texts, self.scale);
            (l.paddings(&n.style, Some(rect[2])), l.borders(&n.style))
        };
        let edge = [0, 1].map(|a| [pads[a][0] + borders[a][0], pads[a][1] + borders[a][1]]);
        let inner = [
            rect[0] + edge[0][0],
            rect[1] + edge[1][0],
            (rect[2] - edge[0][0] - edge[0][1]).max(0.0),
            (rect[3] - edge[1][0] - edge[1][1]).max(0.0),
        ];
        let (path, text) = (n.path, n.text.clone());
        let handle = match n.act.as_ref().and_then(|a| a.scroll.clone()) {
            Some(h) => h,
            None => self.state::<ScrollHandle>(path),
        };
        let wheel = match &mut n.kind {
            Kind::Rows(spec) => {
                self.place_uniform(spec, &handle, rect, inner, edge[1], clip, parent, (path, &text), cx);
                Wheel::Box(handle, [false, true])
            }
            Kind::List(spec) => {
                self.place_list(spec, rect, inner, edge[1], clip, parent, (path, &text), cx);
                Wheel::List(spec.state.clone())
            }
            _ => return,
        };
        if let Some(s) = parent.and_then(|i| self.spots.get_mut(i)) {
            s.wheel = Some(wheel);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_uniform(
        &mut self,
        spec: &mut RowsSpec,
        handle: &ScrollHandle,
        rect: [f32; 4],
        inner: [f32; 4],
        edge: [f32; 2],
        clip: [f32; 4],
        parent: Option<usize>,
        (path, text): (Path, &Rc<TextStyle>),
        cx: &mut App,
    ) {
        if spec.count == 0 {
            let mut s = handle.0.borrow_mut();
            (s.rect, s.most, s.offset) = (rect, [0.0; 2], [0.0; 2]);
            return;
        }
        let height = {
            self.path = path;
            let mut first = (spec.make)(0..1, self, cx);
            let Some(first) = first.first_mut() else { return };
            self.resolve(&mut first.0, path, text, cx);
            self.lay_alone(&mut first.0, [Room::Of(inner[2]), Room::Least], cx);
            first.0.flow.size[1]
        };
        if height <= 0.0 {
            return;
        }
        let whole = height * spec.count as f32 + edge[0] + edge[1];
        let goes_on = {
            let mut s = handle.0.borrow_mut();
            s.rect = rect;
            s.most = [0.0, (whole - rect[3]).max(0.0)];
            s.clamp();
            drop(s);
            if let Some(h) = &spec.handle {
                h.0.borrow_mut().settle(spec.count, height);
            }
            handle.0.borrow_mut().advance(gui::timer::clock())
        };
        self.again |= goes_on;
        let down = snap(handle.0.borrow().offset[1], self.scale);
        let top = -down;
        let first = (((top - edge[0]) / height).floor().max(0.0) as usize).min(spec.count);
        let last = (((top + inner[3]) / height).ceil().max(0.0) as usize).min(spec.count).max(first);
        self.path = path;
        let mut rows = (spec.make)(first..last, self, cx);
        for (row, i) in rows.iter_mut().zip(first..) {
            self.resolve(&mut row.0, path, text, cx);
            self.lay_alone(&mut row.0, [Room::Of(inner[2]), Room::Of(height)], cx);
            let at = [inner[0], inner[1] + height * i as f32 - top].map(|v| snap(v, self.scale));
            self.place(&mut row.0, [0.0; 2], at, clip, parent, cx);
        }
        spec.first = first;
        spec.rows = rows;
        // What goes over them has the size of the list, and moves with them.
        let area = [inner[0], inner[1] + down, inner[2], inner[3]];
        for o in std::mem::take(&mut spec.over) {
            self.path = path;
            let offset = point(px(0.0), px(down));
            let mut e = o.compute(first..last, Bounds::of(area), offset, px(height), spec.count, self, cx);
            self.resolve(&mut e.0, path, text, cx);
            self.lay_alone(&mut e.0, [Room::Of(inner[2]), Room::Of(inner[3])], cx);
            self.place(&mut e.0, [0.0; 2], [area[0], area[1]].map(|v| snap(v, self.scale)), clip, parent, cx);
            spec.rows.push(e);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_list(
        &mut self,
        spec: &mut ListSpec,
        rect: [f32; 4],
        inner: [f32; 4],
        edge: [f32; 2],
        clip: [f32; 4],
        parent: Option<usize>,
        (path, text): (Path, &Rc<TextStyle>),
        cx: &mut App,
    ) {
        let state = spec.state.clone();
        let (count, more) = {
            let mut s = state.0.borrow_mut();
            s.rect = rect;
            s.pads = edge;
            s.set_width(inner[2]);
            let goes_on = s.advance(gui::timer::clock());
            self.again |= goes_on;
            (s.count(), s.more)
        };
        // The rows are made from the first one that is seen, down to the end
        // of what is; and then up, for what is left.
        let mut made: Vec<(usize, f32, AnyElement)> = Vec::new();
        let make = |w: &mut Self, i: usize, cx: &mut App| {
            w.path = path;
            let mut e = (spec.make)(i, w, cx);
            w.resolve(&mut e.0, path, text, cx);
            w.lay_alone(&mut e.0, [Room::Of(inner[2]), Room::Least], cx);
            let h = e.0.flow.size[1];
            state.0.borrow_mut().learn(i, h);
            (i, h, e)
        };
        let page = rect[3];
        let (mut top, mut hidden) = {
            let t = state.0.borrow().top;
            (t.item_ix.min(count), t.offset_in_item.0)
        };
        let mut seen = edge[0] - hidden;
        for i in top..count {
            if seen >= page + more {
                break;
            }
            let row = make(self, i, cx);
            if i == top && hidden > row.1 {
                seen += hidden - row.1;
                hidden = row.1;
            }
            seen += row.1;
            made.push(row);
        }
        let at_end = made.last().map_or(top, |r| r.0 + 1) >= count;
        if at_end && seen + edge[1] < page {
            // There is room below the last one: everything goes down.
            let mut room = page - seen - edge[1];
            let back = room.min(hidden);
            hidden -= back;
            room -= back;
            while room > 0.0 && top > 0 {
                top -= 1;
                let row = make(self, top, cx);
                hidden = (row.1 - room).max(0.0);
                room -= row.1;
                made.insert(0, row);
            }
        }
        state.0.borrow_mut().top = crate::ListOffset { item_ix: top, offset_in_item: px(hidden) };
        // Some more above, for the wheel to know what comes.
        let mut above = edge[0] - hidden;
        let mut first = top;
        while first > 0 && above > -more {
            first -= 1;
            let row = make(self, first, cx);
            above -= row.1;
            made.insert(0, row);
        }
        let mut y = rect[1] + above;
        let mut shown = Vec::new();
        for (i, h, mut e) in made {
            shown.push((i, [inner[0], y, inner[2], h]));
            if y + h > rect[1] && y < rect[1] + page {
                let at = [inner[0], y].map(|v| snap(v, self.scale));
                self.place(&mut e.0, [0.0; 2], at, clip, parent, cx);
                spec.rows.push(e);
            }
            y += h;
        }
        state.0.borrow_mut().shown = shown;
    }

    // ------------------------------------------------------------ painting

    /// How an element looks now, with what the mouse changes.
    fn look<'a>(&self, n: &'a Node) -> Cow<'a, StyleRefinement> {
        let mut look = Cow::Borrowed(&n.style);
        let Some((act, spot)) = n.act.as_ref().zip(n.spot.and_then(|i| self.spots.get(i))) else { return look };
        // Whoever is around with that name.
        let group = |name: &str, f: &dyn Fn(&Spot) -> bool| {
            let mut up = spot.parent;
            while let Some(s) = up.and_then(|i| self.spots.get(i)) {
                if s.act.group.as_deref() == Some(name) {
                    return f(s);
                }
                up = s.parent;
            }
            false
        };
        if self.dropping.is_none() {
            for (name, s) in &act.group_hover {
                if group(name, &|s| s.hot) {
                    look.to_mut().refine(s);
                }
            }
            if let Some(s) = act.hover.as_ref().filter(|_| spot.hot) {
                look.to_mut().refine(s);
            }
        } else {
            for (_, s) in &act.group_drag {
                look.to_mut().refine(s);
            }
            if let Some(s) = &act.drag_over {
                look.to_mut().refine(s);
            }
        }
        for (name, s) in &act.group_active {
            if group(name, &|s| self.is_down(s.path)) {
                look.to_mut().refine(s);
            }
        }
        if let Some(s) = act.active.as_ref().filter(|_| self.is_down(spot.path)) {
            look.to_mut().refine(s);
        }
        look
    }

    fn paint(&mut self, n: &mut Node, ink: Ink, cx: &mut App) {
        let look = self.look(n).into_owned();
        if look.hidden == Some(true) {
            return;
        }
        let alpha = self.painter.alpha;
        self.painter.alpha = alpha * look.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
        if let Some(s) = n.spot.and_then(|i| self.spots.get_mut(i)) {
            s.alive = true;
            s.cursor = look.cursor;
        }
        let ink = ink.with(&look);
        let rect = n.flow.rect;
        let size = [rect[2], rect[3]];
        let radii = fit_radii(&look.radii, size);
        self.painter.clip = n.clip;
        for s in look.shadows.iter().flatten() {
            self.painter.shadow(rect, radii, s);
        }
        if let Some(b) = &look.background {
            self.painter.fill(rect, radii, b);
        }
        self.content(n, &look, ink, radii, cx);
        self.painter.clip = n.clip;
        if let Some(color) = look.border_color {
            let b = &look.border;
            let widths = [b.left, b.right, b.top, b.bottom].map(|v| snap_line(v.unwrap_or(0.0), self.scale));
            self.painter.border(rect, radii, widths, color, look.dashed == Some(true));
        }
        self.painter.alpha = alpha;
    }

    fn content(&mut self, n: &mut Node, look: &StyleRefinement, ink: Ink, radii: [f32; 4], cx: &mut App) {
        let rect = n.flow.rect;
        let scale = self.scale;
        match &mut n.kind {
            Kind::Box(all) | Kind::Anchored { children: all, .. } => {
                for c in all {
                    self.paint(&mut c.0, ink, cx);
                }
            }
            Kind::Rows(spec) => spec.rows.iter_mut().for_each(|c| self.paint(&mut c.0, ink, cx)),
            Kind::List(spec) => spec.rows.iter_mut().for_each(|c| self.paint(&mut c.0, ink, cx)),
            Kind::Painted(f) => {
                if let Some(f) = f.take() {
                    self.painter.clip = shared(n.clip, self.inside(&n.style, rect).unwrap_or(n.clip));
                    f(self, cx);
                }
            }
            Kind::Svg { source: Some(file), how } => {
                if let Some(c) = look.text.color {
                    let [w, h] = [rect[2] * how.scale[0], rect[3] * how.scale[1]];
                    let place = [rect[0] + (rect[2] - w) / 2.0, rect[1] + (rect[3] - h) / 2.0, w, h];
                    self.painter.picture(place, picture::file(file), Some(c), Fit::Contain, how.turn);
                }
            }
            Kind::Img { source, fallback } => {
                let size = [rect[2] * scale, rect[3] * scale].map(|v| v.round().max(0.0) as u32);
                let image = picture::round(source, size, radii.map(|r| r * scale));
                if image.dims() != [0; 2] {
                    return self.painter.picture(rect, image, None, Fit::Contain, 0.0);
                }
                let Some(mut e) = fallback.as_ref().map(|f| f()) else { return };
                let text = n.text.clone();
                self.resolve(&mut e.0, n.path, &text, cx);
                self.lay_alone(&mut e.0, [Room::Of(rect[2]), Room::Of(rect[3])], cx);
                self.place(&mut e.0, [0.0; 2], [rect[0], rect[1]], n.clip, None, cx);
                self.paint(&mut e.0, ink, cx);
            }
            Kind::Text { text, marks } => {
                let s = &n.text;
                let mark = marks.first();
                let marked = mark.map_or(0..0, |m| m.0.clone());
                // (the size it was given: the one in whole pixels can be one less, and a word would not fit)
                let laid = cx.texts.place(text, s, n.flow.size, &marked, scale);
                let [inside, behind] = mark.map_or([None; 2], |m| [m.1.color, m.1.background_color]);
                self.painter.text([rect[0], rect[1] + laid.lower], text, &laid, ink.color, inside, behind);
                if ink.underline || ink.struck {
                    self.lines(text, s, rect, ink, cx);
                }
            }
            Kind::Field(f) => {
                let mut link = f.link.clone();
                link.can_move = link.many && f.tall > rect[3] + 0.5;
                let asked = if link.enabled { self.asked_focus(&link.focus) } else { 0 };
                let field = f.design(&n.text, ink.color, scale, asked);
                self.painter.field(rect, field);
                self.links.push(link);
            }
            _ => {}
        }
    }

    /// Under a text, or through it.
    fn lines(&mut self, text: &crate::SharedString, s: &TextStyle, rect: [f32; 4], ink: Ink, cx: &mut App) {
        let style = gui::text::Style {
            family: s.family.clone(),
            weight: s.weight as i32,
            size: s.size,
            spacing: 0.0,
            line: None,
        };
        let [ascent, _, descent, _] = gui::text::metrics(&style);
        let line = snap(s.line_height(), self.scale);
        let above = (line - ascent + descent) / 2.0;
        let own = cx.texts.width(text, s, self.scale).min(rect[2]);
        let from = match s.align {
            crate::TextAlign::Left => 0.0,
            crate::TextAlign::Center => (rect[2] - own) / 2.0,
            crate::TextAlign::Right => rect[2] - own,
        };
        let mut each = |y: f32| {
            for i in 0..((rect[3] / line).round() as usize).max(1) {
                let y = snap(rect[1] + line * i as f32 + y, self.scale);
                self.painter.fill([rect[0] + from, y, own, 1.0], [0.0; 4], &ink.color.into());
            }
        };
        if ink.underline {
            each(above + ascent - descent * 0.618);
        }
        if ink.struck {
            each((ascent * 0.5 + above + ascent) * 0.5);
        }
    }
}
