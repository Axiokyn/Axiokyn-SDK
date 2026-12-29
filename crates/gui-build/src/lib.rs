// SPDX-License-Identifier: GPL-3.0-or-later
//! Builds the interface of axiokyn-gui from the design files.
//!
//! They are read (`lex`, `parse`), their components unfolded (`design`,
//! `expand`), every name found (`resolve`), sizes and places worked out
//! (`lower`), what is of no use taken away (`simplify`) and the rest written
//! down (`encode`, `api`).

pub mod api;
#[path = "../../gui/src/defs.rs"]
#[allow(dead_code)]
pub mod defs;
pub mod design;
pub mod encode;
mod expand;
mod ir;
mod lex;
mod lower;
mod parse;
mod po;
mod resolve;
pub mod simplify;
mod types;

use encode::{Encoded, Encoder};
use std::path::{Path, PathBuf};

/// What an interface is made from.
#[derive(Default)]
pub struct Sources {
    /// The main design file: what it exports is what the app sees.
    pub main: PathBuf,
    /// The folders of the `.po` files; a text two of them translate is the
    /// first one's.
    pub i18n: Vec<PathBuf>,
    /// Folders the design names as `@name/file`; `@name` is `name.ui` there.
    pub libraries: Vec<(String, PathBuf)>,
    /// A file whose exports are the app's too, where it has none by that name.
    pub also: Option<PathBuf>,
    /// Rust code to add after the interface's.
    pub code: String,
}

/// The interface of a design, and the files it is made of.
pub fn compile(sources: &Sources) -> Result<(Encoded, Vec<PathBuf>), String> {
    let mut read = Vec::new();
    let mut compile = || -> lex::Result<Encoded> {
        let mut d = design::load(&sources.main, &sources.libraries, sources.also.as_deref())?;
        let (texts, files) = po::Texts::load(&sources.i18n)?;
        d.texts = texts;
        d.resolve()?;
        d.lower()?;
        let plan = d.simplify();
        read = files;
        read.append(&mut d.read);
        Ok(Encoder::new(&d, &plan).encode())
    };
    let done = compile().map_err(|e| e.to_string())?;
    Ok((done, read))
}

/// For a build script: reads the design and leaves in OUT_DIR `ui.rs`, the
/// code to include, and what it needs.
pub fn build(sources: &Sources) {
    let out = std::env::var("OUT_DIR").expect("run by cargo");
    let out = Path::new(&out);
    for folder in &sources.i18n {
        println!("cargo:rerun-if-changed={}", folder.display());
    }
    let (done, read) = compile(sources).unwrap_or_else(|e| {
        // Cargo shows this alone, without the panic's own lines.
        for line in e.lines() {
            println!("cargo::error={line}");
        }
        std::process::exit(1);
    });
    for f in read {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    let write = |name: &str, bytes: &[u8]| std::fs::write(out.join(name), bytes).expect(name);
    write("ui.bin", &done.words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
    let mut code = String::from("use axiokyn_gui as gui;\n");
    code += "gui::interface!(\"ui.bin\", [";
    for (i, r) in done.resources.iter().enumerate() {
        write(&format!("r{i}"), &encode::bytes(r));
        code += &format!("\"r{i}\", ");
    }
    code += "]);\n";
    code += &done.api;
    code += &sources.code;
    write("ui.rs", code.as_bytes());
}
