//! Compiles a design that stands on the engine alone, to see its first mistake:
//! `cargo run -q -p axiokyn-gui-build --example design -- crates/app/ui/main.ui [i18n] [name=folder]`
//! (One with the kit: the example `check` of axiokyn-kit-build.)

fn main() {
    let mut args = std::env::args().skip(1);
    let mut sources =
        axiokyn_gui_build::Sources { main: args.next().expect("the design").into(), ..Default::default() };
    for a in args {
        match a.split_once('=') {
            Some((library, folder)) => sources.libraries.push((library.into(), folder.into())),
            None => sources.i18n.push(a.into()),
        }
    }
    match axiokyn_gui_build::compile(&sources) {
        Ok((done, read)) => println!("{} files, {} KB of interface", read.len(), done.words.len() * 4 / 1024),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
