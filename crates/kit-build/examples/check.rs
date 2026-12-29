//! Compiles a design without building the app, to see its first mistake:
//! `cargo run -q -p axiokyn-kit-build --example check -- gallery/ui/ui/main.ui [i18n] [icons]`

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize, or: &str| args.get(i).cloned().unwrap_or(or.to_owned());
    let (main, i18n, icons) =
        (arg(0, "gallery/ui/ui/main.ui"), arg(1, "gallery/i18n"), arg(2, "gallery/packaging/icons"));
    let sources = axiokyn_kit_build::sources(Path::new(&main), Path::new(&i18n), Path::new(&icons));
    match axiokyn_gui_build::compile(&sources) {
        Ok((done, read)) => println!("{} files, {} KB of interface", read.len(), done.words.len() * 4 / 1024),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
