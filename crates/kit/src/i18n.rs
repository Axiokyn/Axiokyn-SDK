// SPDX-License-Identifier: GPL-3.0-or-later
//! The languages. The texts made in Rust ask [`tr`]; the design's `@say`
//! texts read the same .po files, bundled when the app is built. An app's
//! own i18n/<lang>.po goes over the kit's. Placeholders: {0}, {1}…, with
//! literal braces doubled in the files.

use std::collections::HashMap;
use std::sync::OnceLock;

/// A language ("es", "pt_BR") and its .po files, the first one's texts
/// winning. `kit::LANGUAGES`, in an app's interface crate, is made from the
/// files there are.
pub type Language = (&'static str, &'static [&'static str]);

static FILES: OnceLock<&'static [Language]> = OnceLock::new();
static TABLE: OnceLock<HashMap<(String, String), String>> = OnceLock::new();
static LANG: OnceLock<String> = OnceLock::new();

fn files() -> &'static [Language] {
    FILES.get().copied().unwrap_or(&[])
}

/// The languages there are, English first: what is stored and the name each
/// one gives itself.
pub fn choices() -> Vec<(&'static str, &'static str)> {
    let mut all = vec![("en", "English")];
    all.extend(files().iter().map(|(l, _)| (*l, own_name(l))));
    all[1..].sort_by_key(|(_, name)| name.to_lowercase());
    all
}

fn own_name(lang: &'static str) -> &'static str {
    match lang {
        "ca" => "Català",
        "de" => "Deutsch",
        "es" => "Español",
        "eu" => "Euskara",
        "fr" => "Français",
        "gl" => "Galego",
        "it" => "Italiano",
        "ja" => "日本語",
        "nl" => "Nederlands",
        "pl" => "Polski",
        "pt" | "pt_PT" => "Português",
        "pt_BR" => "Português (Brasil)",
        "ru" => "Русский",
        "tr" => "Türkçe",
        "uk" => "Українська",
        "zh_CN" => "简体中文",
        other => other,
    }
}

/// The language to show: general/language, else the system's ($LANG…).
pub fn language(setting: &str) -> String {
    if !setting.is_empty() {
        return setting.to_owned();
    }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            let v = v.split(['.', '@']).next().unwrap_or("").to_owned();
            if !v.is_empty() && v != "C" && v != "POSIX" {
                return v;
            }
        }
    }
    "en".into()
}

/// The file for `lang` ("es_AR" falls back to "es", "pt" to "pt_BR").
pub fn file_language(lang: &str) -> Option<&'static str> {
    files().iter().map(|(l, _)| *l).find(|l| *l == lang).or_else(|| {
        let base = lang.split('_').next().unwrap_or(lang);
        files().iter().map(|(l, _)| *l).find(|l| l.split('_').next() == Some(base))
    })
}

/// Loads the texts of `lang` out of `languages` (once, at start-up).
pub fn load(languages: &'static [Language], lang: &str) {
    let _ = FILES.set(languages);
    let _ = LANG.set(lang.to_owned());
    let mut table = HashMap::new();
    if let Some((_, files)) = file_language(lang).and_then(|l| languages.iter().find(|(f, _)| *f == l)) {
        for po in files.iter().rev() {
            table.extend(parse(po));
        }
    }
    let _ = TABLE.set(table);
}

/// The language this run shows ("en" when none was loaded).
pub fn loaded() -> &'static str {
    LANG.get().and_then(|l| file_language(l)).unwrap_or("en")
}

/// Whether general/language set to `setting` shows another language
/// than this run's (the change waits for a restart: an app's texts made in
/// Rust are made once, at start-up).
pub fn differs_from_loaded(setting: &str) -> bool {
    file_language(&language(setting)).unwrap_or("en") != loaded()
}

/// The design's texts (@say) in the loaded language. Call it after the first
/// component is created: before that there is no bundle to pick from
/// (NoTranslationsBundled) and keeps the system's language.
pub fn select_interface() {
    let lang = LANG.get().map(String::as_str).unwrap_or("en");
    let result = match file_language(lang) {
        Some(file) => gui::use_language(file),
        // English: the texts as written.
        None => gui::use_language(""),
    };
    if let Err(e) = result {
        eprintln!("{}: interface language {lang}: {e}", crate::app::app().binary);
    }
}

/// The language writes decimals with a comma.
pub fn decimal_comma() -> bool {
    LANG.get().is_some_and(|l| {
        ["ca", "de", "es", "eu", "fr", "gl", "it", "nl", "pl", "pt", "ru", "tr", "uk"]
            .contains(&l.split('_').next().unwrap_or(""))
    })
}

/// A number typed in a field, or sent by the interface (which writes the language's
/// decimal comma): "3,5" and "3.5" alike. These fields never group thousands.
pub fn parse_number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// `value` with `decimals` digits as the language writes it.
pub fn locale_number(value: f64, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    if decimal_comma() { s.replace('.', ",") } else { s }
}

/// The 'g' format at precision 6: up to six significant digits, no
/// trailing zeros (44.1, 96, 2.8224); `locale` writes the language's comma.
pub fn number_g(value: f64, locale: bool) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".into();
    }
    let digits = value.abs().log10().floor() as i32 + 1;
    let decimals = (6 - digits).max(0) as usize;
    let mut s = format!("{value:.decimals$}");
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    if locale && decimal_comma() { s.replace('.', ",") } else { s }
}

/// `text` of context `context`, translated (else as it is).
pub fn tr(context: &str, text: &str) -> String {
    TABLE.get().and_then(|t| t.get(&(context.to_owned(), text.to_owned()))).cloned().unwrap_or_else(|| text.to_owned())
}

/// tr() with {0}, {1}… replaced. (In one go: what is put in a text is not
/// looked into, it may be a file called "{1}".)
pub fn trf(context: &str, text: &str, args: &[&str]) -> String {
    fill(&tr(context, text), args)
}

fn fill(text: &str, args: &[&str]) -> String {
    let mut parts = text.split('{');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let known = part.split_once('}').and_then(|(n, rest)| Some((args.get(n.parse::<usize>().ok()?)?, rest)));
        match known {
            Some((arg, rest)) => {
                out.push_str(arg);
                out.push_str(rest);
            }
            None => {
                out.push('{');
                out.push_str(part);
            }
        }
    }
    out
}

/// A .po string: the quoted parts of its lines joined, escapes resolved.
fn po_string(lines: &[&str]) -> String {
    let mut out = String::new();
    for line in lines {
        let quoted = line.trim().trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '_' || c == ' ');
        let Some(body) = quoted.strip_prefix('"').and_then(|q| q.strip_suffix('"')) else { continue };
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        }
    }
    out
}

/// (msgctxt, msgid) -> msgstr, with the design's doubled braces made single, as
/// the Rust texts write them. Untranslated entries are left out.
fn parse(po: &str) -> HashMap<(String, String), String> {
    // Entries end at a blank line. Line by line, so "\r\n" (a Windows
    // checkout) reads as well: splitting on "\n\n" found a single entry.
    let mut entries: Vec<Vec<&str>> = vec![Vec::new()];
    for line in po.lines() {
        let line = line.trim();
        if line.is_empty() {
            entries.push(Vec::new());
        } else if let Some(entry) = entries.last_mut() {
            entry.push(line);
        }
    }
    let mut table = HashMap::new();
    for entry in entries {
        let (mut ctx, mut id, mut text) = (Vec::new(), Vec::new(), Vec::new());
        let mut field = None;
        for line in entry {
            if line.starts_with('#') {
                continue;
            }
            if line.starts_with("msgctxt ") {
                field = Some(0);
            } else if line.starts_with("msgid ") {
                field = Some(1);
            } else if line.starts_with("msgstr ") {
                field = Some(2);
            }
            match field {
                Some(0) => ctx.push(line),
                Some(1) => id.push(line),
                Some(2) => text.push(line),
                _ => {}
            }
        }
        let single = |s: String| s.replace("{{", "{").replace("}}", "}");
        let (ctx, id, text) = (po_string(&ctx), single(po_string(&id)), single(po_string(&text)));
        if !id.is_empty() && !text.is_empty() {
            table.insert((ctx, id), text);
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_a_text() {
        assert_eq!(fill("{0} of {1}", &["2", "5"]), "2 of 5");
        assert_eq!(fill("{1}, {0}", &["{1}", "b"]), "b, {1}", "what is put in is left as it is");
        assert_eq!(fill("{0", &["2"]), "{0");
        assert_eq!(fill("{x} {3} {}", &["2"]), "{x} {3} {}");
    }

    #[test]
    fn numbers_with_a_comma_or_a_point() {
        assert_eq!(parse_number("-3,5"), Some(-3.5));
        assert_eq!(parse_number(" 2.25 "), Some(2.25));
        assert_eq!(parse_number("12"), Some(12.0));
        assert_eq!(parse_number("1,2,3"), None);
        assert_eq!(parse_number("inf"), None);
        assert_eq!(parse_number(""), None);
    }

    #[test]
    fn po_entries_with_escapes_and_continued_lines() {
        let po = "msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n\
                  msgctxt \"Ctx\"\nmsgid \"Say \\\"{0}\\\"\\nnow {{x}}\"\nmsgstr \"Decí \\\"{0}\\\"\\n\"\n\"ya {{x}}\"\n\n\
                  msgctxt \"Ctx\"\nmsgid \"Untranslated\"\nmsgstr \"\"\n";
        let t = parse(po);
        assert_eq!(t.len(), 1);
        assert_eq!(t[&("Ctx".into(), "Say \"{0}\"\nnow {x}".into())], "Decí \"{0}\"\nya {x}");
    }

    #[test]
    fn a_windows_checkout_reads_alike() {
        let po = "msgid \"\"\nmsgstr \"\"\n\nmsgctxt \"A\"\nmsgid \"Copy\"\nmsgstr \"Copiar\"\n\nmsgctxt \"A\"\nmsgid \"Cut\"\nmsgstr \"Cortar\"\n";
        assert_eq!(parse(po).len(), 2);
        assert_eq!(parse(&po.replace('\n', "\r\n")), parse(po));
    }

    /// One test, as the languages are loaded once per run.
    #[test]
    fn the_apps_texts_go_over_the_kits() {
        const APP: &str = "msgctxt \"A\"\nmsgid \"Copy\"\nmsgstr \"Copiá\"\n";
        const KIT: &str = "msgctxt \"A\"\nmsgid \"Copy\"\nmsgstr \"Copiar\"\n\nmsgctxt \"A\"\nmsgid \"Cut {0}\"\nmsgstr \"Cortar {0}\"\n";
        load(&[("pt_BR", &[]), ("es", &[APP, KIT])], "es_AR");
        assert_eq!(tr("A", "Copy"), "Copiá");
        assert_eq!(trf("A", "Cut {0}", &["x"]), "Cortar x");
        assert_eq!(tr("B", "Copy"), "Copy", "another context");
        assert_eq!(loaded(), "es");
        assert_eq!(file_language("pt"), Some("pt_BR"));
        assert_eq!(file_language("ja"), None);
        assert!(!differs_from_loaded("es_MX"));
        assert!(differs_from_loaded("en"));
        assert_eq!(choices(), [("en", "English"), ("es", "Español"), ("pt_BR", "Português (Brasil)")]);
        assert_eq!(locale_number(3.5, 1), "3,5");
    }
}
