//! The elements of an XML file, with what they say; its texts are left out, but
//! the one of a style sheet.

pub struct Element {
    pub name: String,
    says: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
}

impl Element {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.says.iter().find(|s| s.0 == name).map(|s| &*s.1)
    }
    pub fn set(&mut self, name: &str, value: String) {
        match self.says.iter_mut().find(|s| s.0 == name) {
            Some(s) => s.1 = value,
            None => self.says.push((name.into(), value)),
        }
    }
}

/// One inside of the other only so far: each one takes room on the stack.
const DEEP: usize = 400;

/// The first element, when the file is whole.
pub fn read(mut text: &str) -> Option<Element> {
    // Those that are open, one inside of the other.
    let mut open: Vec<Element> = Vec::new();
    let mut names = Names::default();
    let keep = |open: &mut Vec<Element>, text: &str| {
        if let Some(e) = open.last_mut().filter(|e| e.name == "style") {
            e.text.push_str(text);
        }
    };
    loop {
        let at = text.find('<')?;
        keep(&mut open, &text[..at]);
        text = &text[at..];
        if let Some(rest) = text.strip_prefix("<!--") {
            text = &rest[rest.find("-->")? + 3..];
        } else if let Some(rest) = text.strip_prefix("<![CDATA[") {
            let end = rest.find("]]>")?;
            keep(&mut open, &rest[..end]);
            text = &rest[end + 3..];
        } else if text.starts_with("<?") {
            text = &text[text.find("?>")? + 2..];
        } else if text.starts_with("<!") {
            // What it says of its kind, which may have more in brackets: there
            // a file gives names to texts that it writes many times.
            let end = text.find('>')?;
            text = match text[..end].find('[') {
                Some(at) => {
                    let end = at + text[at..].find(']')?;
                    names.read(&text[at..end]);
                    &text[end..]
                }
                None => &text[end..],
            };
        } else if let Some(rest) = text.strip_prefix("</") {
            let end = rest.find('>')?;
            let done = open.pop().filter(|e| e.name == own(rest[..end].trim_end()))?;
            text = &rest[end + 1..];
            match open.last_mut() {
                Some(e) => e.children.push(done),
                None => return Some(done),
            }
        } else {
            let (e, empty, rest) = element(&text[1..], &names)?;
            text = rest;
            if open.len() == DEEP {
                return None;
            }
            match open.last_mut() {
                _ if !empty => open.push(e),
                Some(over) => over.children.push(e),
                None => return Some(e),
            }
        }
    }
}

/// The names of an SVG may be written with whose they are.
fn own(name: &str) -> &str {
    name.strip_prefix("svg:").unwrap_or(name)
}

fn element<'a>(text: &'a str, names: &Names) -> Option<(Element, bool, &'a str)> {
    let end = text.find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
    let mut e = Element { name: own(&text[..end]).into(), says: Vec::new(), children: Vec::new(), text: String::new() };
    let mut text = text[end..].trim_start();
    loop {
        if let Some(rest) = text.strip_prefix("/>") {
            return Some((e, true, rest));
        }
        if let Some(rest) = text.strip_prefix('>') {
            return Some((e, false, rest));
        }
        let (name, rest) = text.split_once('=')?;
        let rest = rest.trim_start();
        let mark = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, rest) = rest[1..].split_once(mark)?;
        e.says.push((name.trim_end().into(), plain(value, names)));
        text = rest.trim_start();
    }
}

/// The texts the file has a name for.
#[derive(Default)]
struct Names<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Names<'a> {
    fn read(&mut self, text: &'a str) {
        for one in text.split("<!ENTITY").skip(1) {
            let mut parts = one.trim_start().splitn(2, |c: char| c.is_whitespace());
            let (Some(name), Some(rest)) = (parts.next(), parts.next()) else { continue };
            let rest = rest.trim_start();
            let Some(mark) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
            // One made of others is left out: a few of those can be endless.
            if let Some((value, _)) = rest[1..].split_once(mark).filter(|v| !v.0.contains('&') && v.0.len() < 1000) {
                self.0.push((name, value));
            }
        }
    }
}

/// With its "&…;" as what they stand for.
fn plain(text: &str, names: &Names) -> String {
    let mut out = String::new();
    let mut parts = text.split('&');
    out.push_str(parts.next().unwrap_or(""));
    for part in parts {
        let Some((name, rest)) = part.split_once(';') else {
            out.push('&');
            out.push_str(part);
            continue;
        };
        let number = || {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => n.parse(),
            };
            char::from_u32(code.ok()?)
        };
        match name {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => match (number(), names.0.iter().find(|n| n.0 == name)) {
                (Some(c), _) => out.push(c),
                (_, Some((_, value))) => out.push_str(value),
                _ => {
                    out.push('&');
                    out.push_str(name);
                    out.push(';');
                }
            },
        }
        out.push_str(rest);
    }
    out
}
