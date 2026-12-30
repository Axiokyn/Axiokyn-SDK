//! Style sheets, as far as drawings use them: what the things of some name,
//! class or id say. Those that depend on where a thing is ("a b", "a:hover",
//! "@media") are left out.

use super::xml::Element;

#[derive(Default)]
pub struct Sheet(Vec<Rule>);

/// Of a sheet this much is read, and this much is written in all the things: a
/// short file could ask for more than the memory there is.
const LONG: usize = 1 << 16;
const MANY: usize = 500;
const WRITTEN: usize = 1 << 24;

struct Rule {
    name: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    /// What it says, and what it says over everything else ("!important").
    says: String,
    strong: String,
}

impl Sheet {
    /// All of them as one: the last ones are over the first ones.
    pub fn read(texts: &[&str]) -> Self {
        let mut rules = Vec::new();
        for text in texts {
            if text.len() <= LONG {
                read(&without_notes(text), &mut rules);
            }
        }
        // Those that say more of the thing are over the others.
        rules.sort_by_key(|r| (r.id.is_some(), r.classes.len(), r.name.is_some()));
        Self(rules)
    }

    /// Writes in each thing what the sheet says of it.
    pub fn apply(&self, root: &mut Element) {
        if !self.0.is_empty() {
            self.write(root, &mut WRITTEN.clone());
        }
    }

    fn write(&self, e: &mut Element, left: &mut usize) {
        if *left == 0 {
            return;
        }
        let (mut says, mut strong) = (String::new(), String::new());
        for r in self.0.iter().filter(|r| r.is_of(e)) {
            says.push_str(&r.says);
            strong.push_str(&r.strong);
        }
        if !says.is_empty() || !strong.is_empty() {
            // The last one is the one that counts.
            let own = e.get("style").unwrap_or("");
            let all = format!("{says}{own};{strong}");
            *left = left.saturating_sub(all.len());
            if *left == 0 {
                return;
            }
            e.set("style", all);
        }
        e.children.iter_mut().for_each(|c| self.write(c, left));
    }
}

impl Rule {
    fn is_of(&self, e: &Element) -> bool {
        let class = e.get("class").unwrap_or("");
        self.name.as_ref().is_none_or(|n| *n == e.name)
            && self.id.as_ref().is_none_or(|n| e.get("id") == Some(n))
            && self.classes.iter().all(|n| class.split_ascii_whitespace().any(|c| c == n))
    }

    /// The thing named by "name", ".class", "#id" or some of them together.
    fn of(text: &str) -> Option<Self> {
        let known = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '#' | '*');
        if text.is_empty() || !text.chars().all(known) {
            return None;
        }
        let mut r = Self { name: None, id: None, classes: Vec::new(), says: String::new(), strong: String::new() };
        let mut rest = text;
        while !rest.is_empty() {
            let (mark, own) = match rest.strip_prefix(['.', '#']) {
                Some(own) => (rest.as_bytes()[0], own),
                None => (0, rest),
            };
            let end = own.find(['.', '#']).unwrap_or(own.len());
            let name = own[..end].to_string();
            rest = &own[end..];
            match mark {
                _ if name.is_empty() => return None,
                b'.' => r.classes.push(name),
                b'#' => r.id = Some(name),
                _ if name == "*" => {}
                _ => r.name = Some(name),
            }
        }
        Some(r)
    }
}

fn without_notes(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, note)) = rest.split_once("/*") {
        out.push_str(before);
        rest = note.split_once("*/").map_or("", |p| p.1);
    }
    out + rest
}

fn read(mut text: &str, rules: &mut Vec<Rule>) {
    loop {
        text = text.trim_start();
        let Some(end) = text.find(['{', ';']).filter(|_| rules.len() < MANY) else { return };
        if text.starts_with('@') || text.as_bytes()[end] == b';' {
            // Something else: all that is inside of it.
            let mut deep = 0;
            let end = text.char_indices().find(|(_, c)| {
                deep += (*c == '{') as i32 - (*c == '}') as i32;
                deep <= 0 && matches!(c, '}' | ';')
            });
            let Some((at, _)) = end else { return };
            text = &text[at + 1..];
            continue;
        }
        let (of, rest) = (&text[..end], &text[end + 1..]);
        let (inside, rest) = rest.split_once('}').unwrap_or((rest, ""));
        text = rest;
        let (mut says, mut strong) = (String::new(), String::new());
        for one in inside.split(';').map(str::trim).filter(|o| o.contains(':')) {
            let (to, one) = match one.strip_suffix("!important") {
                Some(one) => (&mut strong, one),
                None => (&mut says, one),
            };
            to.push_str(one);
            to.push(';');
        }
        let all = of.split(',').filter_map(|of| Rule::of(of.trim()));
        rules.extend(all.take(MANY).map(|r| Rule { says: says.clone(), strong: strong.clone(), ..r }));
    }
}

#[cfg(test)]
mod tests {
    use super::super::xml;
    use super::*;

    #[test]
    fn what_a_sheet_says_of_each_thing() {
        let style = |thing: &str, sheet: &[&str]| {
            let mut e = xml::read(thing).unwrap();
            Sheet::read(sheet).apply(&mut e);
            e.get("style").unwrap_or("").to_string()
        };
        let thing = r#"<path id="one" class="a b" style="d:4"/>"#;
        assert_eq!(style(thing, &["#one{d:3} .a.b{d:2;e:1} path , g {d:1}"]), "d:1;d:2;e:1;d:3;d:4;");
        assert_eq!(style(thing, &[".a{d:1!important}", ".b { d : 2 ; }"]), "d : 2;d:4;d:1;");
        let none = "/* .a{d:1} */ g{d:1} .c{d:1} .a.c{d:1} #two{d:1} .a .b{d:1} .a:hover{d:1} g>.a{d:1}";
        assert_eq!(style(thing, &[none]), "d:4");
        assert_eq!(style(thing, &["@import url(x); @media print { .a{d:1} .b{d:1} } *{d:5}"]), "d:5;d:4;");
        // What is wrong is left out.
        for wrong in ["", "{", "}", ".a", ".a{", "@", "@media{", ".{d:1}", "/*", "}{}", ";;"] {
            assert_eq!(style(thing, &[wrong]), "d:4", "{wrong}");
        }
        let mut deep = xml::read(r#"<g><g><path class="a"/></g></g>"#).unwrap();
        Sheet::read(&[".a{d:1}"]).apply(&mut deep);
        assert_eq!(deep.children[0].children[0].get("style"), Some("d:1;;"));
    }
}
