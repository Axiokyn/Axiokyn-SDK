//! Drawings in SVG files: shapes, lines, groups, gradients and clips. Texts,
//! filters, masks, patterns and style sheets are not read.

mod xml;

use crate::path::{self, Builder, Numbers, Step, Transform};
use crate::raster::{self, Cap, Join, Rule, Stroke, Style};
use std::cell::Cell;
use std::rc::Rc;
use xml::Element;

/// A drawing, ready to paint at any size.
pub struct Drawing {
    pub width: f32,
    pub height: f32,
    parts: Vec<Part>,
}

enum Part {
    Shape {
        steps: Rc<[Step]>,
        style: Style,
        paint: Paint,
        place: Transform,
    },
    /// Painted on its own and then put on the rest.
    Group {
        parts: Vec<Part>,
        opacity: f32,
        clip: Option<Rc<[Clip]>>,
    },
}

struct Clip {
    steps: Rc<[Step]>,
    rule: Rule,
    place: Transform,
}

#[derive(Clone)]
enum Paint {
    Plain([f32; 4]),
    Gradient(Rc<Gradient>, f32),
}

struct Gradient {
    round: bool,
    /// From the drawing to the gradient: along x from 0 to 1, or the distance
    /// to the middle.
    back: Transform,
    spread: Spread,
    stops: Vec<(f32, [f32; 4])>,
}

#[derive(Clone, Copy, PartialEq)]
enum Spread {
    Pad,
    Reflect,
    Repeat,
}

/// Inside of other things only so far, and only so many things: a drawing that
/// uses itself would not end.
const DEEP: usize = 60;
const MANY: u32 = 50_000;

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
            hidden: false,
        }
    }
}

/// What a thing says of itself: in its style, or on its own.
fn said<'a>(e: &'a Element, name: &str) -> Option<&'a str> {
    let inside = e.get("style").and_then(|s| {
        s.split(';').rev().filter_map(|p| p.split_once(':')).find(|p| p.0.trim() == name).map(|p| p.1.trim())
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
        n.color = text("color").unwrap_or(self.color);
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
        n.hidden = text("visibility").map_or(self.hidden, |v| v != "visible");
        n
    }
}

struct Reader<'a> {
    root: &'a Element,
    /// The size of what is drawn, for the "%".
    size: [f32; 2],
    seen: Cell<u32>,
}

impl Drawing {
    pub fn read(file: &[u8]) -> Option<Self> {
        let root = xml::read(std::str::from_utf8(file).ok()?)?;
        if root.name != "svg" {
            return None;
        }
        let view = root.get("viewBox").and_then(|v| {
            let mut n = Numbers(v.as_bytes());
            Some([n.next()?, n.next()?, n.next()?, n.next()?]).filter(|v| v[2] > 0.0 && v[3] > 0.0)
        });
        let size = |name, i: usize| {
            let whole = view.map_or(100.0, |v| v[i]);
            root.get(name).and_then(|t| length(t, whole)).or(view.map(|v| v[i])).unwrap_or(100.0)
        };
        let (width, height) = (size("width", 2), size("height", 3));
        if !(width > 0.0 && height > 0.0 && width < 1e6 && height < 1e6) {
            return None;
        }
        let [x, y, w, h] = view.unwrap_or([0.0, 0.0, width, height]);
        let by = if root.get("preserveAspectRatio").is_some_and(|v| v.trim() == "none") {
            [width / w, height / h]
        } else {
            [(width / w).min(height / h); 2]
        };
        let place = Transform([
            by[0],
            0.0,
            0.0,
            by[1],
            (width - w * by[0]) / 2.0 - x * by[0],
            (height - h * by[1]) / 2.0 - y * by[1],
        ]);
        let reader = Reader { root: &root, size: [w, h], seen: Cell::new(0) };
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
        let mut out = vec![[0.0; 4]; w as usize * h as usize];
        paint(&self.parts, &place, [w, h], &mut out);
        out.iter().flat_map(|p| p.map(|v| (v * 255.0 + 0.5) as u8)).collect()
    }
}

/// Colours are multiplied by how opaque they are.
type Colour = [f32; 4];

fn paint(parts: &[Part], place: &Transform, [w, h]: [u32; 2], out: &mut [Colour]) {
    for part in parts {
        match part {
            Part::Shape { steps, style, paint, place: own } => {
                let place = own.then(place);
                let mask = raster::mask(steps, *style, &place, w, h);
                let back = place.back();
                for (i, (p, m)) in out.iter_mut().zip(&mask).enumerate().filter(|x| *x.1.1 > 0) {
                    let at = || back.map(|b| b.of([(i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5]));
                    let c = match paint {
                        Paint::Plain(c) => *c,
                        Paint::Gradient(g, by) => at().map_or([0.0; 4], |p| g.at(p).map(|v| v * by)),
                    };
                    over(p, c, *m as f32 / 255.0);
                }
            }
            Part::Group { parts, opacity, clip } => {
                let mut own = vec![[0.0; 4]; out.len()];
                paint(parts, place, [w, h], &mut own);
                let mask = clip.as_ref().map(|clip| {
                    let mut all = vec![0u8; out.len()];
                    for c in clip.iter() {
                        let m = raster::mask(&c.steps, Style::Fill(c.rule), &c.place.then(place), w, h);
                        all.iter_mut().zip(m).for_each(|(a, m)| *a = (*a).max(m));
                    }
                    all
                });
                for (i, (p, c)) in out.iter_mut().zip(own).enumerate() {
                    over(p, c, mask.as_ref().map_or(1.0, |m| m[i] as f32 / 255.0) * opacity);
                }
            }
        }
    }
}

fn over(under: &mut Colour, c: Colour, by: f32) {
    let rest = 1.0 - c[3] * by;
    (0..4).for_each(|i| under[i] = under[i] * rest + c[i] * by);
}

impl Gradient {
    fn at(&self, p: [f32; 2]) -> Colour {
        let [x, y] = self.back.of(p);
        let t = if self.round { (x * x + y * y).sqrt() } else { x };
        let t = match self.spread {
            Spread::Pad => t.clamp(0.0, 1.0),
            Spread::Repeat => t.rem_euclid(1.0),
            Spread::Reflect => 1.0 - (t.rem_euclid(2.0) - 1.0).abs(),
        };
        let i = self.stops.partition_point(|s| s.0 <= t);
        let c = match (i.checked_sub(1).map(|i| self.stops[i]), self.stops.get(i)) {
            (Some((from, a)), Some((to, b))) => {
                let part = (t - from) / (to - from);
                std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
            }
            (Some((_, c)), None) | (None, Some(&(_, c))) => c,
            (None, None) => [0.0; 4],
        };
        full(c)
    }
}

fn full([r, g, b, a]: Colour) -> Colour {
    [r * a, g * a, b * a, a]
}

impl<'a> Reader<'a> {
    /// What a "%" of no side is of.
    fn across(&self) -> f32 {
        ((self.size[0] * self.size[0] + self.size[1] * self.size[1]) / 2.0).sqrt()
    }

    fn find(&self, id: &str) -> Option<&'a Element> {
        fn inside<'a>(e: &'a Element, id: &str) -> Option<&'a Element> {
            if e.get("id") == Some(id) { Some(e) } else { e.children.iter().find_map(|c| inside(c, id)) }
        }
        inside(self.root, id)
    }
    /// The one named in "url(#…)", or in a link.
    fn linked(&self, text: Option<&str>) -> Option<&'a Element> {
        let text = text?.trim();
        let id = match text.strip_prefix("url(") {
            Some(t) => t.split(')').next()?.trim().trim_matches(['"', '\'']),
            None => text,
        };
        self.find(id.strip_prefix('#')?)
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
            "g" | "a" | "svg" | "switch" => {
                e.children.iter().for_each(|c| self.add(c, &look, &place, &mut own, deep + 1));
            }
            "use" => {
                if let Some(of) = self.linked(e.get("href").or_else(|| e.get("xlink:href"))) {
                    let at = |name, i: usize| e.get(name).and_then(|t| length(t, self.size[i])).unwrap_or(0.0);
                    let place = Transform::moved(at("x", 0), at("y", 1)).then(&place);
                    if of.name == "symbol" {
                        of.children.iter().for_each(|c| self.add(c, &look, &place, &mut own, deep + 1));
                    } else {
                        self.add(of, &look, &place, &mut own, deep + 1);
                    }
                }
            }
            _ if look.hidden => {}
            _ => {
                let Some(steps) = self.shape(e) else { return };
                let steps: Rc<[Step]> = steps.into();
                let mut add = |text, by, style| {
                    if let Some(paint) = self.paint(text, &look, by, &steps) {
                        own.push(Part::Shape { steps: steps.clone(), style, paint, place });
                    }
                };
                add(look.fill, look.fill_opacity, Style::Fill(look.rule));
                if look.line.width > 0.0 {
                    add(look.stroke, look.stroke_opacity, Style::Stroke(look.line));
                }
            }
        }
        let opacity = part(said(e, "opacity"), 1.0);
        let clip = self.linked(said(e, "clip-path")).filter(|c| c.name == "clipPath").map(|c| self.clip(c, &place));
        match &mut own[..] {
            [] => {}
            [Part::Shape { paint, .. }] if clip.is_none() => {
                match paint {
                    Paint::Plain(c) => *c = c.map(|v| v * opacity),
                    Paint::Gradient(_, by) => *by *= opacity,
                }
                out.append(&mut own);
            }
            _ if opacity == 1.0 && clip.is_none() => out.append(&mut own),
            _ => out.push(Part::Group { parts: own, opacity, clip }),
        }
    }

    fn clip(&self, e: &'a Element, place: &Transform) -> Rc<[Clip]> {
        let base = e.get("transform").and_then(transform).unwrap_or_default().then(place);
        let own = Look::default().of(e, 1.0);
        let all = e.children.iter().filter_map(|c| {
            let place = c.get("transform").and_then(transform).unwrap_or_default().then(&base);
            Some(Clip { steps: self.shape(c)?.into(), rule: own.of(c, 1.0).clip_rule, place })
        });
        all.collect()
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
            colour(text).map(|c| Paint::Plain(full(c).map(|v| v * by)))
        };
        if !text.starts_with("url(") {
            return plain(text);
        }
        let Some(e) = self.linked(Some(text)).filter(|e| e.name.ends_with("Gradient")) else {
            return plain(text.split_once(')')?.1.trim());
        };
        // It takes what it does not say from the one it is linked to.
        let mut line = vec![e];
        while let Some(next) =
            self.linked(line[line.len() - 1].get("href").or_else(|| line[line.len() - 1].get("xlink:href")))
        {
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
        let round = e.name == "radialGradient";
        // A place of its line, from 0 to 1; or of its circle, of 1.
        let along = if round {
            Transform([at("r", 2, 0.5), 0.0, 0.0, at("r", 2, 0.5), at("cx", 0, 0.5), at("cy", 1, 0.5)])
        } else {
            let (x1, y1, x2, y2) = (at("x1", 0, 0.0), at("y1", 1, 0.0), at("x2", 0, 1.0), at("y2", 1, 0.0));
            Transform([x2 - x1, y2 - y1, y1 - y2, x2 - x1, x1, y1])
        };
        let mut place = along.then(&get("gradientTransform").and_then(transform).unwrap_or_default());
        if own {
            let [x0, y0, x1, y1] = path::bounds(steps)?;
            place = place.then(&Transform([x1 - x0, 0.0, 0.0, y1 - y0, x0, y0]));
        }
        let mut stops: Vec<(f32, [f32; 4])> = Vec::new();
        let all = line.iter().find(|e| e.children.iter().any(|c| c.name == "stop"));
        for s in all.into_iter().flat_map(|e| &e.children).filter(|c| c.name == "stop") {
            let mut c = colour(said(s, "stop-color").unwrap_or("#000")).unwrap_or([0.0, 0.0, 0.0, 1.0]);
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
        Some(Paint::Gradient(Rc::new(Gradient { round, back, spread, stops }), by))
    }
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

/// Red, green, blue and how opaque, from 0 to 1.
fn colour(text: &str) -> Option<[f32; 4]> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16).ok()?;
        let all = match hex.len() {
            3 | 4 => {
                let v = if hex.len() == 3 { v << 4 | 15 } else { v };
                [v >> 12, v >> 8 & 15, v >> 4 & 15, v & 15].map(|v| v * 17)
            }
            6 => [v >> 16, v >> 8 & 255, v & 255, 255],
            8 => [v >> 24, v >> 16 & 255, v >> 8 & 255, v & 255],
            _ => return None,
        };
        return Some(all.map(|v| v as f32 / 255.0));
    }
    let lower = text.to_ascii_lowercase();
    if let Some(all) = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("rgb(")) {
        let mut out = [0.0, 0.0, 0.0, 1.0];
        let parts = all.trim_end_matches(')').split([',', ' ', '/']).filter(|p| !p.is_empty());
        let mut n = 0;
        for (i, p) in parts.enumerate().take(4) {
            let whole = if i < 3 && !p.ends_with('%') { 255.0 } else { 1.0 };
            out[i] = (length(p, 1.0)? / whole).clamp(0.0, 1.0);
            n = i + 1;
        }
        return (n >= 3).then_some(out);
    }
    if lower == "transparent" {
        return Some([0.0; 4]);
    }
    let i = NAMES.binary_search_by_key(&&*lower, |n| n.0).ok()?;
    let v = NAMES[i].1;
    Some([v >> 16, v >> 8 & 255, v & 255, 255].map(|v| v as f32 / 255.0))
}

/// The colours that have a name, in order.
#[rustfmt::skip]
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000),
    ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff), ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00), ("chocolate", 0xd2691e),
    ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c),
    ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b), ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b), ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f), ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493), ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700),
    ("goldenrod", 0xdaa520), ("gray", 0x808080), ("green", 0x008000), ("greenyellow", 0xadff2f),
    ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5), ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00), ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3), ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6), ("olive", 0x808000),
    ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500), ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb),
    ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399),
    ("red", 0xff0000), ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d), ("silver", 0xc0c0c0), ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd),
    ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4), ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee), ("wheat", 0xf5deb3),
    ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
];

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
    fn colours() {
        assert!(NAMES.is_sorted());
        let all = [("#f00", 0), ("red", 0), ("RGB(255,0,0)", 0), ("rgb(100% 0% 0% / 1)", 0), ("#ff0000ff", 0)];
        all.iter().for_each(|(c, _)| assert_eq!(colour(c), Some([1.0, 0.0, 0.0, 1.0]), "{c}"));
        assert!(["", "#12", "no", "rgb(1,2)", "none"].iter().all(|c| colour(c).is_none()));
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
}
