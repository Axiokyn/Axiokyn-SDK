//! The elements of an XML file, with what they say; its texts are left out.

pub struct Element {
    pub name: String,
    says: Vec<(String, String)>,
    pub children: Vec<Element>,
}

impl Element {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.says.iter().find(|s| s.0 == name).map(|s| &*s.1)
    }
}

/// The first element, when the file is whole.
pub fn read(mut text: &str) -> Option<Element> {
    // Those that are open, one inside of the other.
    let mut open: Vec<Element> = Vec::new();
    loop {
        text = &text[text.find('<')?..];
        if let Some(rest) = text.strip_prefix("<!--") {
            text = &rest[rest.find("-->")? + 3..];
        } else if let Some(rest) = text.strip_prefix("<![CDATA[") {
            text = &rest[rest.find("]]>")? + 3..];
        } else if text.starts_with("<?") {
            text = &text[text.find("?>")? + 2..];
        } else if text.starts_with("<!") {
            // What it says of its kind, which may have more in brackets.
            let end = text.find('>')?;
            text = match text[..end].find('[') {
                Some(at) => &text[at + text[at..].find("]")?..],
                None => &text[end..],
            };
        } else if let Some(rest) = text.strip_prefix("</") {
            let end = rest.find('>')?;
            let done = open.pop().filter(|e| e.name == rest[..end].trim_end())?;
            text = &rest[end + 1..];
            match open.last_mut() {
                Some(e) => e.children.push(done),
                None => return Some(done),
            }
        } else {
            let (e, empty, rest) = element(&text[1..])?;
            text = rest;
            match open.last_mut() {
                _ if !empty => open.push(e),
                Some(over) => over.children.push(e),
                None => return Some(e),
            }
        }
    }
}

fn element(text: &str) -> Option<(Element, bool, &str)> {
    let end = text.find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
    // The names of an SVG may be written with whose they are.
    let name = text[..end].strip_prefix("svg:").unwrap_or(&text[..end]);
    let mut e = Element { name: name.into(), says: Vec::new(), children: Vec::new() };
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
        e.says.push((name.trim_end().into(), plain(value)));
        text = rest.trim_start();
    }
}

/// With its "&…;" as what they stand for.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut parts = text.split('&');
    out.push_str(parts.next().unwrap_or(""));
    for part in parts {
        let known = part.split_once(';').and_then(|(name, rest)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => n.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((c, rest))
        });
        match known {
            Some((c, rest)) => {
                out.push(c);
                out.push_str(rest);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}
