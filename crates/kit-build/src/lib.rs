// SPDX-License-Identifier: GPL-3.0-or-later
//! What the build script of an app's interface crate calls:
//!
//! ```no_run
//! // gallery/ui/build.rs
//! axiokyn_kit_build::build("ui/main.ui", "../i18n", "../packaging/icons");
//! ```
//!
//! It compiles the design, where `@kit` is the kit's and `@app` the folder of
//! the app's icons, and adds to the code to include the module `kit`: the
//! Rust side of the kit, written against that interface.

use axiokyn_gui_build::Sources;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Compiles `main` with the texts of the folder `i18n` (its `<lang>.po` are
/// the languages the app offers) and the app's icon, `icons`/icon.svg. The
/// three are relative to the crate's folder.
pub fn build(main: &str, i18n: &str, icons: &str) {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("run by cargo"));
    let sources = sources(&here.join(main), &here.join(i18n), &here.join(icons));
    axiokyn_gui_build::build(&sources);
    // The module is compiled inside the app's crate, whose cargo does not
    // know where it comes from.
    println!("cargo:rerun-if-changed={}", kit().join("glue").display());
}

/// The kit's folder.
pub fn kit() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().expect("crates/").join("kit")
}

/// What [`build`] compiles.
pub fn sources(main: &Path, i18n: &Path, icons: &Path) -> Sources {
    let kit = kit();
    Sources {
        main: main.to_owned(),
        i18n: vec![i18n.to_owned(), kit.join("i18n")],
        libraries: vec![("kit".into(), kit.join("ui")), ("app".into(), icons.to_owned())],
        also: Some(kit.join("ui/exports.ui")),
        code: code(&kit, i18n),
    }
}

/// The module `kit` and the languages there are: those the app has a file
/// for, with the kit's file for each.
fn code(kit: &Path, i18n: &Path) -> String {
    let mut code = format!("\n#[path = {:?}]\npub mod kit;\n", kit.join("glue/mod.rs"));
    code += "/// The languages of the app: its texts, then the kit's.\n";
    code += "pub static LANGUAGES: &[axiokyn_kit::i18n::Language] = &[\n";
    for language in languages(i18n) {
        write!(code, "    ({language:?}, &[").unwrap();
        for folder in [i18n, &kit.join("i18n")] {
            let file = folder.join(format!("{language}.po"));
            if file.is_file() {
                // Without `..`: the path is written in the program's own code.
                let file = file.canonicalize().unwrap_or(file);
                write!(code, "include_str!({file:?}), ").unwrap();
            }
        }
        code += "]),\n";
    }
    code + "];\n"
}

fn languages(folder: &Path) -> BTreeSet<String> {
    let Ok(files) = std::fs::read_dir(folder) else { return BTreeSet::new() };
    let po = |f: std::fs::DirEntry| f.file_name().to_str()?.strip_suffix(".po").map(str::to_owned);
    files.flatten().filter_map(po).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_languages_are_the_apps() {
        let folder = std::env::temp_dir().join(format!("axiokyn-kit-build-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for f in ["es.po", "xx.po", "update.py"] {
            std::fs::write(folder.join(f), "").unwrap();
        }
        let code = code(&kit(), &folder);
        std::fs::remove_dir_all(&folder).unwrap();
        let line = |l: &str| {
            code.lines().find(|s| s.contains(&format!("(\"{l}\""))).map(|s| s.matches("include_str!").count())
        };
        assert_eq!(line("es"), Some(2), "the app's and the kit's\n{code}");
        assert_eq!(line("xx"), Some(1), "one the kit does not have\n{code}");
        assert_eq!(line("de"), None, "one the app does not have\n{code}");
    }
}
