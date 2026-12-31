//! Drawings in SVG files, as icons are: shapes, lines, groups, pictures,
//! gradients, clips, masks, the usual filters and simple style sheets. Texts,
//! patterns and marks at the ends of lines are not read.

mod colour;
mod filter;
mod paint;
mod sheet;
mod xml;

use crate::gradient::{Gradient, Spread, full};
use crate::path::{self, Builder, Numbers, Step, Transform};
use crate::picture::{self, Picture};
use crate::raster::{Cap, Join, Rule, Stroke, Style};
use filter::Filter;
use paint::paint;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use xml::Element;

/// A drawing, ready to paint at any size.
pub struct Drawing {
    pub width: f32,
    pub height: f32,
    parts: Vec<Part>,
}

enum Part {
    Shape {
        steps: Arc<[Step]>,
        style: Style,
        paint: Paint,
        place: Transform,
    },
    /// Its pixels, to where they go; and how opaque.
    Picture {
        picture: Picture,
        place: Transform,
        by: f32,
    },
    Group(Group),
}

/// Painted on its own and then put on the rest.
struct Group {
    parts: Vec<Part>,
    opacity: f32,
    clip: Option<Arc<[Clip]>>,
    /// What says how much is seen of it: as bright as it is, or as opaque.
    mask: Option<Box<(Group, bool)>>,
    filter: Option<Filter>,
}

struct Clip {
    steps: Arc<[Step]>,
    rule: Rule,
    place: Transform,
}

#[derive(Clone)]
enum Paint {
    Plain([f32; 4]),
    Gradient(Arc<Gradient>, f32),
}

/// Inside of other things only so far, and only so many things: a drawing that
/// uses itself would not end.
const DEEP: usize = 60;
const MANY: u32 = 50_000;
/// Those that go over all the pixels: groups, clips, masks and filters.
const LAYERS: u32 = 4000;
/// No drawing is longer, once it is not packed.
const LONG: usize = 1 << 26;

/// What the things inside of a group take from it.
#[derive(Clone)]
struct Look<'a> {
    fill: &'a str,
    stroke: &'a str,
    color: &'a str,
    fill_opacity: f32,
    stroke_opacity: f32,
    rule: Rule,
    clip_rule: Rule,
    line: Stroke,
    dash: &'a str,
    dash_from: &'a str,
    /// The line under what is filled.
    line_first: bool,
    hidden: bool,
}

impl Default for Look<'_> {
    fn default() -> Self {
        Self {
            fill: "#000",
            stroke: "none",
            color: "#000",
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            rule: Rule::NonZero,
            clip_rule: Rule::NonZero,
            line: Stroke::default(),
            dash: "none",
            dash_from: "0",
            line_first: false,
            hidden: false,
        }
    }
}

/// What a thing says of itself: in its style, or on its own.
fn said<'a>(e: &'a Element, name: &str) -> Option<&'a str> {
    let inside = e.get("style").and_then(|s| {
        s.split(';').rev().filter_map(|p| p.split_once(':')).find(|p| p.0.trim() == name).map(|p| {
            let value = p.1.trim();
            value.strip_suffix("!important").map_or(value, str::trim_end)
        })
    });
    inside.or_else(|| e.get(name)).filter(|v| *v != "inherit")
}

/// A length in pixels; of a "%", the part it is of `whole`.
fn length(text: &str, whole: f32) -> Option<f32> {
    let mut n = Numbers(text.trim().as_bytes());
    let v = n.next()?;
    Some(match n.0 {
        b"%" => v / 100.0 * whole,
        b"pt" => v * 4.0 / 3.0,
        b"pc" | b"em" => v * 16.0,
        b"mm" => v * 96.0 / 25.4,
        b"cm" => v * 96.0 / 2.54,
        b"in" => v * 96.0,
        _ => v,
    })
}

fn part(text: Option<&str>, or: f32) -> f32 {
    text.and_then(|t| length(t, 1.0)).unwrap_or(or).clamp(0.0, 1.0)
}

impl<'a> Look<'a> {
    fn of(&self, e: &'a Element, whole: f32) -> Self {
        let mut n = self.clone();
        let text = |name| said(e, name);
        let rule = |name, or| match text(name) {
            Some("evenodd") => Rule::EvenOdd,
            Some("nonzero") => Rule::NonZero,
            _ => or,
        };
        n.fill = text("fill").unwrap_or(self.fill);
        n.stroke = text("stroke").unwrap_or(self.stroke);
        n.color = text("color").filter(|c| !c.eq_ignore_ascii_case("currentcolor")).unwrap_or(self.color);
        n.fill_opacity = part(text("fill-opacity"), self.fill_opacity);
        n.stroke_opacity = part(text("stroke-opacity"), self.stroke_opacity);
        n.rule = rule("fill-rule", self.rule);
        n.clip_rule = rule("clip-rule", self.clip_rule);
        n.line.width = text("stroke-width").and_then(|t| length(t, whole)).unwrap_or(self.line.width);
        n.line.miter = text("stroke-miterlimit").and_then(|t| length(t, 1.0)).unwrap_or(self.line.miter);
        n.line.cap = match text("stroke-linecap") {
            Some("butt") => Cap::Butt,
            Some("round") => Cap::Round,
            Some("square") => Cap::Square,
            _ => self.line.cap,
        };
        n.line.join = match text("stroke-linejoin") {
            Some("miter" | "miter-clip" | "arcs") => Join::Miter,
            Some("round") => Join::Round,
            Some("bevel") => Join::Bevel,
            _ => self.line.join,
        };
        n.dash = text("stroke-dasharray").unwrap_or(self.dash);
        n.dash_from = text("stroke-dashoffset").unwrap_or(self.dash_from);
        n.line_first = text("paint-order")
            .map_or(self.line_first, |v| v.split_ascii_whitespace().find(|w| *w != "markers") == Some("stroke"));
        n.hidden = text("visibility").map_or(self.hidden, |v| v != "visible");
        n
    }
}

struct Reader<'a> {
    /// The things that have a name.
    names: HashMap<&'a str, &'a Element>,
    /// The size of what is drawn, for the "%".
    size: [f32; 2],
    seen: Cell<u32>,
    layers: Cell<u32>,
    /// If the pictures in it are read.
    pictures: bool,
}

impl Drawing {
    /// From a file, that can be packed ("svgz").
    pub fn read(file: &[u8]) -> Option<Self> {
        Self::read_styled(file, "")
    }

    /// The same, without the pictures there are in it. For what comes from
    /// others: it can have many, each one enormous.
    pub fn read_drawn(file: &[u8]) -> Option<Self> {
        Self::read_with(file, "", false)
    }

    /// The same, with a style sheet more over the ones it has: the icons of a
    /// theme take their colours from one of the desktop.
    pub fn read_styled(file: &[u8], sheet: &str) -> Option<Self> {
        Self::read_with(file, sheet, true)
    }

    fn read_with(file: &[u8], sheet: &str, pictures: bool) -> Option<Self> {
        let own;
        let file = if file.starts_with(&[0x1f, 0x8b]) {
            own = crate::deflate::unzip(file, LONG)?;
            &own
        } else {
            file
        };
        let mut root = xml::read(std::str::from_utf8(file).ok()?)?;
        if root.name != "svg" {
            return None;
        }
        let mut sheets = Vec::new();
        fn all<'a>(e: &'a Element, sheets: &mut Vec<&'a str>) {
            if e.name == "style" {
                sheets.push(&e.text);
            }
            e.children.iter().for_each(|c| all(c, sheets));
        }
        all(&root, &mut sheets);
        sheets.push(sheet);
        sheet::Sheet::read(&sheets).apply(&mut root);

        let view = view_box(&root);
        let size = |name, i: usize| {
            let whole = view.map_or(100.0, |v| v[i]);
            root.get(name).and_then(|t| length(t, whole)).or(view.map(|v| v[i])).unwrap_or(100.0)
        };
        let (width, height) = (size("width", 2), size("height", 3));
        if !(width > 0.0 && height > 0.0 && width < 1e6 && height < 1e6) {
            return None;
        }
        let [_, _, w, h] = view.unwrap_or([0.0, 0.0, width, height]);
        let place = viewed(&root, [width, height]);
        fn named<'a>(e: &'a Element, names: &mut HashMap<&'a str, &'a Element>) {
            if let Some(id) = e.get("id") {
                names.entry(id).or_insert(e);
            }
            e.children.iter().for_each(|c| named(c, names));
        }
        let mut reader =
            Reader { names: HashMap::new(), size: [w, h], seen: Cell::new(0), layers: Cell::new(0), pictures };
        named(&root, &mut reader.names);
        let look = Look::default().of(&root, reader.across());
        let mut parts = Vec::new();
        for e in &root.children {
            reader.add(e, &look, &place, &mut parts, 0);
        }
        Some(Self { width, height, parts })
    }

    /// The size it is painted in, to fit in another as it is.
    pub fn fitted(&self, [w, h]: [u32; 2]) -> [u32; 2] {
        let [own_w, own_h] = self.dims().map(|v| v as f32);
        let across = (h as f32 * own_w / own_h).ceil() as u32;
        if across < w { [across, h] } else { [w, (w as f32 * own_h / own_w).ceil() as u32] }
    }

    /// Its own size, in whole pixels.
    pub fn dims(&self) -> [u32; 2] {
        [self.width, self.height].map(|v| v.round().max(1.0) as u32)
    }

    /// Its pixels in a size, turned around the middle some degrees: red, green
    /// and blue multiplied by how opaque it is, and that.
    pub fn paint(&self, [w, h]: [u32; 2], turn: f32) -> Vec<u8> {
        let (across, down) = (w as f32, h as f32);
        let mut place = Transform::sized(across / self.width, down / self.height);
        if turn != 0.0 {
            place = place
                .then(&Transform::moved(-across / 2.0, -down / 2.0))
                .then(&Transform::turned(turn))
                .then(&Transform::moved(across / 2.0, down / 2.0));
        }
        self.paint_at(&place, [w, h])
    }

    /// The same, as big as it fits without stretching it, and in the middle.
    pub fn paint_inside(&self, [w, h]: [u32; 2]) -> Vec<u8> {
        let (across, down) = (w as f32, h as f32);
        let by = (across / self.width).min(down / self.height);
        let (left, top) = ((across - self.width * by) / 2.0, (down - self.height * by) / 2.0);
        self.paint_at(&Transform::sized(by, by).then(&Transform::moved(left, top)), [w, h])
    }

    fn paint_at(&self, place: &Transform, [w, h]: [u32; 2]) -> Vec<u8> {
        let mut out = vec![[0.0; 4]; w as usize * h as usize];
        paint(&self.parts, place, [w, h], &mut out);
        let mut bytes = vec![0; out.len() * 4];
        for (to, p) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(&out).filter(|x| x.1[3] > 0.0) {
            *to = p.map(|v| (v * 255.0 + 0.5) as u8);
        }
        bytes
    }
}

impl<'a> Reader<'a> {
    /// What a "%" of no side is of.
    fn across(&self) -> f32 {
        ((self.size[0] * self.size[0] + self.size[1] * self.size[1]) / 2.0).sqrt()
    }

    /// The one named in "url(#…)", or in a link.
    fn linked(&self, text: Option<&str>) -> Option<&'a Element> {
        let text = text?.trim();
        let id = match text.strip_prefix("url(") {
            Some(t) => t.split(')').next()?.trim().trim_matches(['"', '\'']),
            None => text,
        };
        self.names.get(id.strip_prefix('#')?).copied()
    }
    /// What it uses, or takes what it does not say from.
    fn used(&self, e: &Element) -> Option<&'a Element> {
        self.linked(e.get("href").or_else(|| e.get("xlink:href")))
    }

    fn add(&self, e: &'a Element, look: &Look<'a>, place: &Transform, out: &mut Vec<Part>, deep: usize) {
        self.seen.set(self.seen.get() + 1);
        if deep > DEEP || self.seen.get() > MANY || said(e, "display") == Some("none") {
            return;
        }
        let look = look.of(e, self.across());
        let place = e.get("transform").and_then(transform).unwrap_or_default().then(place);
        let mut own = Vec::new();
        match &*e.name {
            "g" | "a" | "switch" => {
                e.children.iter().for_each(|c| self.add(c, &look, &place, &mut own, deep + 1));
            }
            "svg" => {
                let size = ["width", "height"].map(|n| e.get(n));
                let place = viewed(e, self.sized(size)).then(&self.moved(e)).then(&place);
                e.children.iter().for_each(|c| self.add(c, &look, &place, &mut own, deep + 1));
            }
            "use" => {
                if let Some(of) = self.used(e) {
                    let place = self.moved(e).then(&place);
                    if of.name == "symbol" {
                        let size = ["width", "height"].map(|n| e.get(n));
                        let place = viewed(of, self.sized(size)).then(&place);
                        of.children.iter().for_each(|c| self.add(c, &look, &place, &mut own, deep + 1));
                    } else {
                        self.add(of, &look, &place, &mut own, deep + 1);
                    }
                }
            }
            _ if look.hidden => {}
            "image" if self.pictures => own.extend(self.picture(e, &place)),
            _ => {
                let Some(steps) = self.shape(e) else { return };
                let steps: Arc<[Step]> = steps.into();
                let mut add = |text, by, style, along: &Arc<[Step]>| {
                    if let Some(paint) = self.paint(text, &look, by, &steps) {
                        own.push(Part::Shape { steps: along.clone(), style, paint, place });
                    }
                };
                add(look.fill, look.fill_opacity, Style::Fill(look.rule), &steps);
                if look.line.width > 0.0 {
                    let dash = look.dash.split([',', ' ']).filter(|t| !t.is_empty());
                    let dash: Option<Vec<f32>> = dash.map(|t| length(t, self.across())).collect();
                    let from = length(look.dash_from, self.across()).unwrap_or(0.0);
                    let along = dash.map_or(steps.clone(), |d| path::dashed(&steps, &d, from).into());
                    add(look.stroke, look.stroke_opacity, Style::Stroke(look.line), &along);
                    if look.line_first && own.len() == 2 {
                        own.swap(0, 1);
                    }
                }
            }
        }
        let opacity = part(said(e, "opacity"), 1.0);
        let linked = |name, kind| self.linked(said(e, name)).filter(|l| l.name == kind);
        let (clip, mask) = (linked("clip-path", "clipPath"), linked("mask", "mask"));
        let filter = linked("filter", "filter");
        if own.is_empty() {
            return;
        }
        if clip.is_none() && mask.is_none() && filter.is_none() && opacity == 1.0 {
            return out.append(&mut own);
        }
        if self.layers.get() > LAYERS {
            return;
        }
        // Where it is, for what goes by its size.
        let bounds = place.back().and_then(|back| extent(&own, &back));
        let clip = clip.map(|c| self.clip(c, &place, bounds));
        let mask = mask.map(|m| Box::new(self.mask(m, &place, bounds, deep)));
        let filter = filter.and_then(|f| Filter::read(f, bounds, self.size, &place));
        match &mut own[..] {
            [Part::Shape { paint, .. }] if clip.is_none() && mask.is_none() && filter.is_none() => {
                match paint {
                    Paint::Plain(c) => *c = c.map(|v| v * opacity),
                    Paint::Gradient(_, by) => *by *= opacity,
                }
                out.append(&mut own);
            }
            _ => {
                let more = clip.as_ref().map_or(0, |c| c.len() as u32) + filter.as_ref().map_or(0, Filter::cost);
                self.layers.set(self.layers.get().saturating_add(1 + more));
                if self.layers.get() <= LAYERS {
                    out.push(Part::Group(Group { parts: own, opacity, clip, mask, filter }));
                }
            }
        }
    }

    fn moved(&self, e: &Element) -> Transform {
        let at = |name, i: usize| e.get(name).and_then(|t| length(t, self.size[i])).unwrap_or(0.0);
        Transform::moved(at("x", 0), at("y", 1))
    }
    fn sized(&self, size: [Option<&str>; 2]) -> [f32; 2] {
        [0, 1].map(|i| size[i].and_then(|t| length(t, self.size[i])).unwrap_or(self.size[i]))
    }

    fn clip(&self, e: &'a Element, place: &Transform, bounds: Option<[f32; 4]>) -> Arc<[Clip]> {
        let mut base = e.get("transform").and_then(transform).unwrap_or_default().then(place);
        if e.get("clipPathUnits") == Some("objectBoundingBox") {
            let Some(bounds) = bounds else { return Arc::new([]) };
            base = unit(bounds).then(&base);
        }
        let own = Look::default().of(e, 1.0);
        let all = e.children.iter().filter(|c| said(c, "display") != Some("none")).filter_map(|c| {
            let mut place = c.get("transform").and_then(transform).unwrap_or_default().then(&base);
            let mut look = own.of(c, 1.0);
            let mut of = c;
            if c.name == "use" {
                place = self.moved(c).then(&place);
                of = self.used(c)?;
                place = of.get("transform").and_then(transform).unwrap_or_default().then(&place);
                look = look.of(of, 1.0);
            }
            Some(Clip { steps: self.shape(of)?.into(), rule: look.clip_rule, place })
        });
        all.collect()
    }

    fn mask(&self, e: &'a Element, place: &Transform, bounds: Option<[f32; 4]>, deep: usize) -> (Group, bool) {
        let area = filter::area(e, "maskUnits", "objectBoundingBox", bounds, self.size, filter::MORE);
        let clip = area.map(|[x0, y0, x1, y1]| {
            let mut b = Builder::default();
            b.rect([x0, y0, x1 - x0, y1 - y0], [0.0; 2]);
            Clip { steps: b.build().into(), rule: Rule::NonZero, place: *place }
        });
        let inside = match bounds.filter(|_| e.get("maskContentUnits") == Some("objectBoundingBox")) {
            Some(bounds) => unit(bounds).then(place),
            None => *place,
        };
        let look = Look::default().of(e, self.across());
        let mut parts = Vec::new();
        e.children.iter().for_each(|c| self.add(c, &look, &inside, &mut parts, deep + 1));
        let group = Group { parts, opacity: 1.0, clip: Some(clip.into_iter().collect()), mask: None, filter: None };
        (group, said(e, "mask-type") == Some("alpha"))
    }

    /// One that is inside of the file.
    fn picture(&self, e: &Element, place: &Transform) -> Option<Part> {
        let text = e.get("href").or_else(|| e.get("xlink:href"))?;
        let (_, bytes) = text.strip_prefix("data:")?.split_once(";base64,")?;
        let picture = picture::read_within(&from_base64(bytes)?, 1 << 24)?;
        let own = [picture.width as f32, picture.height as f32];
        let size = [0, 1].map(|i| e.get(["width", "height"][i]).and_then(|t| length(t, self.size[i])));
        let [w, h] = match size {
            [Some(w), Some(h)] => [w, h],
            [Some(w), None] => [w, w * own[1] / own[0]],
            [None, Some(h)] => [h * own[0] / own[1], h],
            [None, None] => own,
        };
        let place = fit([0.0, 0.0, own[0], own[1]], [w, h], e).then(&self.moved(e)).then(place);
        Some(Part::Picture { picture, place, by: 1.0 })
    }

    fn shape(&self, e: &Element) -> Option<Vec<Step>> {
        let maybe = |name, i: usize| {
            let whole = if i < 2 { self.size[i] } else { self.across() };
            e.get(name).and_then(|t| length(t, whole))
        };
        let at = |name, i| maybe(name, i).unwrap_or(0.0);
        let mut b = Builder::default();
        match &*e.name {
            "path" => return e.get("d").map(|d| path::parse(d).0),
            "rect" => {
                let (w, h) = (at("width", 0), at("height", 1));
                let (rx, ry) = (maybe("rx", 0), maybe("ry", 1));
                if w <= 0.0 || h <= 0.0 {
                    return None;
                }
                b.rect([at("x", 0), at("y", 1), w, h], [rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0)]);
            }
            "circle" | "ellipse" => {
                let (rx, ry) = match maybe("r", 2) {
                    Some(r) if e.name == "circle" => (r, r),
                    _ => (at("rx", 0), at("ry", 1)),
                };
                if rx <= 0.0 || ry <= 0.0 {
                    return None;
                }
                b.ellipse(at("cx", 0), at("cy", 1), rx, ry);
            }
            "line" => {
                b.start(at("x1", 0), at("y1", 1));
                b.line(at("x2", 0), at("y2", 1));
            }
            "polyline" | "polygon" => {
                let mut n = Numbers(e.get("points")?.as_bytes());
                b.start(n.next()?, n.next()?);
                while let (Some(x), Some(y)) = (n.next(), n.next()) {
                    b.line(x, y);
                }
                if e.name == "polygon" {
                    b.close();
                }
            }
            _ => return None,
        }
        Some(b.build())
    }

    fn paint(&self, text: &str, look: &Look, by: f32, steps: &[Step]) -> Option<Paint> {
        let text = text.trim();
        let plain = |text: &str| {
            let text = if text.eq_ignore_ascii_case("currentcolor") { look.color } else { text };
            colour::read(text).map(|c| Paint::Plain(full(c).map(|v| v * by)))
        };
        if !text.starts_with("url(") {
            return plain(text);
        }
        let Some(e) = self.linked(Some(text)).filter(|e| e.name.ends_with("Gradient")) else {
            return plain(text.split_once(')')?.1.trim());
        };
        // It takes what it does not say from the one it is linked to.
        let mut line = vec![e];
        while let Some(next) = self.used(line[line.len() - 1]) {
            if line.len() > 8 {
                break;
            }
            line.push(next);
        }
        let get = |name: &str| line.iter().find_map(|e| e.get(name));
        let own = get("gradientUnits") != Some("userSpaceOnUse");
        let size = if own { [1.0; 2] } else { self.size };
        let at = |name, i: usize, or: f32| {
            let whole = if i < 2 {
                size[i]
            } else if own {
                1.0
            } else {
                self.across()
            };
            get(name).and_then(|t| length(t, whole)).unwrap_or(or * whole)
        };
        let round = (e.name == "radialGradient").then(|| {
            let (r, x, y) = (at("r", 2, 0.5), at("cx", 0, 0.5), at("cy", 1, 0.5));
            let from = |name, i, or| get(name).map_or(0.0, |_| (at(name, i, 0.0) - or) / r);
            let [x, y] = [from("fx", 0, x), from("fy", 1, y)];
            // Always inside of the circle.
            let far = crate::maths::hypot(x, y);
            let by = if far > 0.99 { 0.99 / far } else { 1.0 };
            if far.is_finite() { [x * by, y * by] } else { [0.0; 2] }
        });
        // A place of its line, from 0 to 1; or of its circle, of 1.
        let along = if round.is_some() {
            Transform([at("r", 2, 0.5), 0.0, 0.0, at("r", 2, 0.5), at("cx", 0, 0.5), at("cy", 1, 0.5)])
        } else {
            let (x1, y1, x2, y2) = (at("x1", 0, 0.0), at("y1", 1, 0.0), at("x2", 0, 1.0), at("y2", 1, 0.0));
            Transform([x2 - x1, y2 - y1, y1 - y2, x2 - x1, x1, y1])
        };
        let mut place = along.then(&get("gradientTransform").and_then(transform).unwrap_or_default());
        if own {
            let [x0, y0, x1, y1] = path::bounds(steps)?;
            place = place.then(&unit([x0, y0, x1, y1]));
        }
        let mut stops: Vec<(f32, [f32; 4])> = Vec::new();
        let all = line.iter().find(|e| e.children.iter().any(|c| c.name == "stop"));
        for s in all.into_iter().flat_map(|e| &e.children).filter(|c| c.name == "stop") {
            let mut own = said(s, "stop-color").unwrap_or("#000");
            if own.eq_ignore_ascii_case("currentcolor") {
                own = said(s, "color").or_else(|| said(e, "color")).unwrap_or("#000");
            }
            let mut c = colour::read(own).unwrap_or([0.0, 0.0, 0.0, 1.0]);
            c[3] *= part(said(s, "stop-opacity"), 1.0);
            let from = stops.last().map_or(0.0, |s| s.0);
            stops.push((part(s.get("offset"), 0.0).max(from), c));
        }
        let last = stops.last()?.1;
        let Some(back) = place.back() else { return Some(Paint::Plain(full(last).map(|v| v * by))) };
        let spread = match get("spreadMethod") {
            Some("reflect") => Spread::Reflect,
            Some("repeat") => Spread::Repeat,
            _ => Spread::Pad,
        };
        Some(Paint::Gradient(Arc::new(Gradient { round, back, spread, stops }), by))
    }
}

/// What is from 0 to 1, as large as some bounds.
fn unit([x0, y0, x1, y1]: [f32; 4]) -> Transform {
    Transform([x1 - x0, 0.0, 0.0, y1 - y0, x0, y0])
}

/// The bounds of what is filled, once each one is put `to` there.
fn extent(parts: &[Part], to: &Transform) -> Option<[f32; 4]> {
    let all = parts.iter().filter_map(|part| match part {
        Part::Shape { steps, place, .. } => {
            let place = place.then(to);
            let there: Vec<Step> = steps.iter().map(|s| s.map(|p| place.of(p))).collect();
            path::bounds(&there)
        }
        Part::Picture { picture, place, .. } => {
            let (w, h, place) = (picture.width as f32, picture.height as f32, place.then(to));
            Some(path::around([[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]].map(|p| place.of(p))))
        }
        Part::Group(g) => extent(&g.parts, to),
    });
    all.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// The part of a drawing that it shows.
fn view_box(e: &Element) -> Option<[f32; 4]> {
    let mut n = Numbers(e.get("viewBox")?.as_bytes());
    Some([n.next()?, n.next()?, n.next()?, n.next()?]).filter(|v| v[2] > 0.0 && v[3] > 0.0)
}

/// What it shows, to a size.
fn viewed(e: &Element, size: [f32; 2]) -> Transform {
    view_box(e).map_or_else(Transform::default, |view| fit(view, size, e))
}

fn fit([x, y, w, h]: [f32; 4], size: [f32; 2], e: &Element) -> Transform {
    let mut by = [size[0] / w, size[1] / h];
    if e.get("preserveAspectRatio").is_none_or(|v| v.trim() != "none") {
        by = [by[0].min(by[1]); 2];
    }
    let [to_x, to_y] = [(size[0] - w * by[0]) / 2.0 - x * by[0], (size[1] - h * by[1]) / 2.0 - y * by[1]];
    Transform([by[0], 0.0, 0.0, by[1], to_x, to_y])
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut have) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, have) = (bits << 6 | v as u32, have + 6);
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

fn transform(text: &str) -> Option<Transform> {
    let mut all = Transform::default();
    for part in text.split(')') {
        let Some((name, numbers)) = part.split_once('(') else { break };
        let mut n = Numbers(numbers.as_bytes());
        let v: Vec<f32> = std::iter::from_fn(|| n.next()).collect();
        let around = |t: Transform, x: f32, y: f32| Transform::moved(-x, -y).then(&t).then(&Transform::moved(x, y));
        let one = match (name.trim_matches([' ', ',', '\n', '\t', '\r']), &v[..]) {
            ("matrix", &[a, b, c, d, e, f]) => Transform([a, b, c, d, e, f]),
            ("translate", &[x]) => Transform::moved(x, 0.0),
            ("translate", &[x, y]) => Transform::moved(x, y),
            ("scale", &[v]) => Transform::sized(v, v),
            ("scale", &[x, y]) => Transform::sized(x, y),
            ("rotate", &[a]) => Transform::turned(a),
            ("rotate", &[a, x, y]) => around(Transform::turned(a), x, y),
            ("skewX", &[a]) => Transform([1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", &[a]) => Transform([1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            _ => return None,
        };
        all = one.then(&all);
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(inside: &str, size: u32) -> Vec<[u8; 4]> {
        let file = format!(r#"<?xml version="1.0"?><!-- one --><svg xmlns="x" viewBox="0 0 8 8">{inside}</svg>"#);
        let d = Drawing::read(file.as_bytes()).expect("a drawing");
        assert_eq!(d.dims(), [8, 8]);
        d.paint([size; 2], 0.0).as_chunks().0.to_vec()
    }
    fn at(inside: &str, x: usize, y: usize) -> [u8; 4] {
        pixels(inside, 8)[y * 8 + x]
    }

    #[test]
    fn shapes_and_what_they_take_from_their_group() {
        let blue = [0, 0, 255, 255];
        assert_eq!(at(r##"<g fill="#00f"><rect width="4" height="4"/></g>"##, 3, 3), blue);
        assert_eq!(at(r##"<g fill="#00f"><rect width="4" height="4"/></g>"##, 4, 3), [0; 4]);
        assert_eq!(at(r#"<g fill="red"><circle style="fill: blue" cx="50%" cy="4" r="4"/></g>"#, 4, 4), blue);
        assert_eq!(at(r#"<line x1="0" y1="4" x2="8" y2="4" stroke="blue" stroke-width="2"/>"#, 5, 3), blue);
        assert_eq!(at(r#"<polygon points="0,0 8,0 8,8 0,8" transform="translate(4)" fill="blue"/>"#, 3, 3), [0; 4]);
        assert_eq!(at(r#"<g transform="translate(4 0) scale(2)"><path fill="blue" d="M0 0h1v1H0z"/></g>"#, 5, 1), blue);
        assert_eq!(
            at(r##"<defs><rect id="a" width="2" height="2"/></defs><use href="#a" x="4" fill="blue"/>"##, 5, 1),
            blue
        );
        assert_eq!(
            at(r#"<rect width="8" height="8" fill="none"/><rect width="8" height="8" display="none"/>"#, 2, 2),
            [0; 4]
        );
        let dashes = r#"<g stroke-dasharray="3,2"><path d="M0 4h8" stroke="blue" stroke-width="2"/></g>"#;
        assert_eq!([2, 3, 5].map(|x| at(dashes, x, 4)), [blue, [0; 4], blue]);
        // Half of a red and a blue one over the other: as one group, or each.
        let both = r#"<rect width="8" height="8" fill="red"/><rect width="8" height="8" fill="blue"/>"#;
        assert_eq!(at(&format!(r#"<g opacity="0.5">{both}</g>"#), 2, 2), [0, 0, 128, 128]);
        assert_eq!(at(r#"<rect width="8" height="8" fill="blue" fill-opacity=".5"/>"#, 2, 2), [0, 0, 128, 128]);
        let clip = r#"<clipPath id="c"><rect width="4" height="8"/></clipPath><g clip-path="url(#c)">"#;
        assert_eq!(at(&format!("{clip}{both}</g>"), 3, 2), blue);
        assert_eq!(at(&format!("{clip}{both}</g>"), 4, 2), [0; 4]);
    }

    #[test]
    fn gradients() {
        let g = r##"<defs><linearGradient id="a"><stop offset="0" stop-color="white"/><stop offset="100%" stop-color="black"/>
            </linearGradient><radialGradient id="b" href="#a" xlink:href="#a"/></defs>"##;
        let row: Vec<u8> =
            (0..8).map(|x| at(&format!(r#"{g}<rect width="8" height="8" fill="url(#a)"/>"#), x, 3)[0]).collect();
        assert_eq!(row, [239, 207, 175, 143, 112, 80, 48, 16]);
        let round = format!(r#"{g}<rect width="8" height="8" fill="url(#b)"/>"#);
        assert!(at(&round, 4, 4)[0] > 200 && at(&round, 0, 0)[0] == 0 && at(&round, 4, 0)[0] < 40);
        assert_eq!(at(r#"<rect width="8" height="8" fill="url(#no) blue"/>"#, 2, 2), [0, 0, 255, 255]);
    }

    #[test]
    fn a_gradient_that_begins_out_of_its_middle() {
        let of = |from: &str| {
            let g = r#"<radialGradient id="a" gradientUnits="userSpaceOnUse" cx="4" cy="4" r="4""#;
            let stops = r##"<stop stop-color="#fff"/><stop offset="1"/></radialGradient>"##;
            pixels(&format!(r#"{g} {from}>{stops}<rect width="8" height="8" fill="url(#a)"/>"#), 8)
        };
        let brightest = |p: Vec<[u8; 4]>| (0..64).max_by_key(|i| p[*i][0]).unwrap();
        assert_eq!(of(""), of(r#"fx="4" fy="4""#));
        assert_eq!(brightest(of(r#"fx="1.5" fy="4.5""#)), 4 * 8 + 1);
        // One out of the circle is taken to its edge: and all is a colour.
        assert!(of(r#"fx="40" fy="4""#).iter().all(|c| c[3] == 255));
    }

    #[test]
    fn colours_of_a_sheet() {
        let icon = |sheet: &str| {
            let file = r#"<svg viewBox="0 0 2 2"><defs><style>/* a */.Text{color:#f00}</style></defs>
                <path class="Text" style="fill:currentColor" d="M0 0h2v2H0z"/></svg>"#;
            Drawing::read_styled(file.as_bytes(), sheet).unwrap().paint([1, 1], 0.0)
        };
        assert_eq!(icon(""), [255, 0, 0, 255]);
        assert_eq!(icon(".Text { color: #00f !important; }"), [0, 0, 255, 255]);
        assert_eq!(icon(".Other { color: #00f !important; }"), [255, 0, 0, 255]);
        // "The colour of here" as a colour is the one it had.
        let own = r#"<g color="blue"><rect width="8" height="8" style="color:currentColor;fill:currentColor"/></g>"#;
        assert_eq!(at(own, 2, 2), [0, 0, 255, 255]);
        assert_eq!(at(r#"<rect width="8" height="8" style="fill:red !important"/>"#, 2, 2), [255, 0, 0, 255]);
    }

    #[test]
    fn names_of_the_file_and_packed_ones() {
        let file = br#"<!DOCTYPE svg [ <!ENTITY a "fill:"> <!ENTITY b '#0f0'> <!ENTITY c "&a;&a;"> ]>
            <svg:svg viewBox="0 0 1 1"><svg:g><svg:path style="&a;&b;" d="M0 0h1v1H0&#122;"/></svg:g></svg:svg>"#;
        assert_eq!(Drawing::read(file).unwrap().paint([1, 1], 0.0), [0, 255, 0, 255]);
        let packed = crate::deflate::pack(file);
        let packed = [&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3], &packed[2..packed.len() - 4], &[0; 8]].concat();
        assert_eq!(Drawing::read(&packed).unwrap().paint([1, 1], 0.0), [0, 255, 0, 255]);
        assert!(Drawing::read(&packed[..20]).is_none());
    }

    #[test]
    fn masks_and_clips_of_a_part() {
        let blue = r#"<rect x="2" width="4" height="8" fill="blue" "#;
        // As much as it is seen; and nothing where there is no mask.
        let mask = r#"<mask id="m"><rect width="4" height="8" fill="white" fill-opacity=".4"/></mask>"#;
        let row = |inside: &str| pixels(inside, 8)[..8].iter().map(|p| p[3]).collect::<Vec<_>>();
        assert_eq!(row(&format!(r#"{mask}{blue} mask="url(#m)"/>"#)), [0, 0, 102, 102, 0, 0, 0, 0]);
        let black = r#"<mask id="m" mask-type="alpha"><rect width="4" height="8"/></mask>"#;
        assert_eq!(row(&format!(r#"{black}{blue} mask="url(#m)"/>"#)), [0, 0, 255, 255, 0, 0, 0, 0]);
        // Of the size of the thing: its second half.
        let own =
            r#"<clipPath id="c" clipPathUnits="objectBoundingBox"><rect x=".5" width=".5" height="1"/></clipPath>"#;
        assert_eq!(row(&format!(r#"{own}{blue} clip-path="url(#c)"/>"#)), [0, 0, 0, 0, 255, 255, 0, 0]);
        let own =
            r#"<mask id="m" maskContentUnits="objectBoundingBox"><rect width=".5" height="1" fill="white"/></mask>"#;
        assert_eq!(row(&format!(r#"{own}{blue} mask="url(#m)"/>"#)), [0, 0, 255, 255, 0, 0, 0, 0]);
        let used = r##"<rect id="r" width="1" height="8"/><clipPath id="c"><use href="#r" x="3"/></clipPath>"##;
        assert_eq!(row(&format!(r#"<defs>{used}</defs>{blue} clip-path="url(#c)"/>"#)), [0, 0, 0, 255, 0, 0, 0, 0]);
        // One that is its own.
        let round = r#"<mask id="m"><rect width="8" height="8" mask="url(#m)"/></mask>"#;
        assert_eq!(row(&format!(r#"{round}{blue} mask="url(#m)"/>"#)), [0; 8]);
    }

    #[test]
    fn a_picture_inside() {
        let png = crate::png::write(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
        const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for part in png.chunks(3) {
            let v = (0..3).fold(0u32, |v, i| v << 8 | part.get(i).copied().unwrap_or(0) as u32);
            text.extend((0..4).map(|i| LETTERS[(v >> (18 - i * 6)) as usize & 63] as char));
        }
        let image = |more: &str| format!(r#"<image {more} href="data:image/png;base64,{text}"/>"#);
        let row = |p: Vec<[u8; 4]>| p[..8].iter().map(|p| (p[0], p[2])).collect::<Vec<_>>();
        let out = row(pixels(&image(r#"x="2" width="4" height="2" preserveAspectRatio="none""#), 8));
        assert_eq!((out[1], out[2], out[5], out[6]), ((0, 0), (255, 0), (0, 255), (0, 0)));
        // With its shape, in the middle of where it goes.
        let out = pixels(&image(r#"width="8" height="8""#), 8);
        assert_eq!([0, 1, 2, 5, 6].map(|y| out[y * 8][3]), [0, 0, 255, 255, 0]);
        assert_eq!(at(r#"<image width="8" height="8" href="other.png"/>"#, 1, 1), [0; 4]);
    }

    #[test]
    fn drawings_inside_and_the_line_first() {
        let inner = r#"<svg x="4" width="4" height="4" viewBox="0 0 1 1"><path fill="blue" d="M0 0h1v1H0z"/></svg>"#;
        assert_eq!([3, 4, 7].map(|x| at(inner, x, 3)[2]), [0, 255, 255]);
        assert_eq!(at(inner, 5, 4), [0; 4]);
        let symbol = r##"<symbol id="s" viewBox="0 0 1 1"><path d="M0 0h1v1H0z"/></symbol>"##;
        assert_eq!(at(&format!(r##"{symbol}<use href="#s" width="2" height="2" x="3"/>"##), 4, 1)[3], 255);
        assert_eq!(at(&format!(r##"{symbol}<use href="#s" width="2" height="2" x="3"/>"##), 5, 1)[3], 0);
        let square = r#"<rect x="2" y="2" width="4" height="4" fill="blue" stroke="red" stroke-width="2""#;
        assert_eq!(at(&format!("{square}/>"), 2, 4), [255, 0, 0, 255]);
        assert_eq!(at(&format!(r#"{square} paint-order="stroke"/>"#), 2, 4), [0, 0, 255, 255]);
    }

    #[test]
    fn what_is_wrong_is_no_drawing() {
        for t in ["", "<", "<svg", "<svg>", "<html/>", "<svg><g></svg>", "<svg width='0'/>", "\u{0}"] {
            assert!(Drawing::read(t.as_bytes()).is_none(), "{t}");
        }
        let one = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8"><g a='1'><path d="M0 0h1"/></g></svg>"##;
        (0..one.len()).for_each(|n| assert!(Drawing::read(&one.as_bytes()[..n]).is_none()));
        assert!(Drawing::read(one.as_bytes()).is_some());
        // It uses itself.
        let round = r##"<svg><g id="a"><use href="#a"/><use href="#a"/></g></svg>"##;
        assert!(Drawing::read(round.as_bytes()).is_some());
    }

    #[test]
    fn what_wants_too_much() {
        let paint = |inside: &str| {
            let file = format!(r#"<svg viewBox="0 0 8 8">{inside}</svg>"#);
            Drawing::read(file.as_bytes()).map(|d| d.paint([8; 2], 0.0))
        };
        // Many things inside of others, closed or not.
        assert!(paint(&("<g>".repeat(100_000) + &"</g>".repeat(100_000))).is_none());
        assert!(paint(&("<g>".repeat(300) + &"</g>".repeat(300))).is_some());
        // Masks and filters that use themselves many times.
        let own = r##"<mask id="m">"##.to_string() + &r##"<path d="M0 0h8v8" mask="url(#m)"/>"##.repeat(9) + "</mask>";
        assert!(paint(&(own + r##"<path d="M0 0h8v8" mask="url(#m)"/>"##)).is_some());
        let steps = r#"<feOffset dx="1e30" dy="-1e38"/><feGaussianBlur stdDeviation="1e30"/>"#.repeat(9000);
        let filter = |inside: &str| {
            paint(&format!(r##"<filter id="f">{inside}</filter><path d="M0 0h8v8" filter="url(#f)"/>"##))
        };
        assert!(filter(&steps).is_some());
        for wrong in [r#"<feGaussianBlur stdDeviation="nan inf"/>"#, r#"<feOffset dx="1e38" dy="1e38"/>"#] {
            assert!(filter(wrong).is_some());
        }
        // A sheet that says a lot of everything.
        let sheet = format!("<style>{}{{{}}}</style>", ".a,".repeat(5000), "d:1;".repeat(9000));
        assert!(paint(&(sheet + &r#"<g class="a"/>"#.repeat(20_000))).is_some());
        // Clips and layers over and over.
        let clip = r##"<clipPath id="c">"##.to_string() + &r#"<path d="M0 0h8v8"/>"#.repeat(900) + "</clipPath>";
        assert!(paint(&(clip + &r##"<path d="M0 0h8v8" clip-path="url(#c)"/>"##.repeat(9000))).is_some());
    }
}
