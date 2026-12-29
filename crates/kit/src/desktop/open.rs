// SPDX-License-Identifier: GPL-3.0-or-later
//! Links, files and folders opened with the desktop's own programs. Each
//! returns at once: the work goes on a thread of its own.

use std::path::Path;
use std::process::Command;

/// Opens a web or mail address in the person's browser. Anything else is
/// refused: a "file:" or an unknown scheme from outside could start a program.
pub fn link(address: &str) -> bool {
    let known = ["https://", "http://", "mailto:"];
    if !known.iter().any(|k| address.get(..k.len()).is_some_and(|a| a.eq_ignore_ascii_case(k))) {
        return false;
    }
    if address.chars().any(|c| c.is_control() || c == ' ' || c == '"') {
        return false;
    }
    start(address.to_owned());
    true
}

/// The file manager at a folder, or at the folder a file is in.
pub fn folder(path: &Path) {
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    start(dir.to_string_lossy().into_owned());
}

/// A file, with the program the desktop has for its type.
pub fn file(path: &Path) {
    start(path.to_string_lossy().into_owned());
}

fn start(what: String) {
    std::thread::spawn(move || {
        #[cfg(windows)]
        let mut command = {
            // Explorer opens a folder, a file or an address by its handler,
            // without a shell in between to read the text as a command.
            let mut c = Command::new("explorer");
            c.arg(what.replace('/', if what.contains("://") { "/" } else { "\\" }));
            c
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut c = Command::new("xdg-open");
            c.arg(&what);
            without_appimage(&mut c);
            c
        };
        // Waited for: a child never waited for stays a zombie.
        if let Err(e) = command.spawn().and_then(|mut child| child.wait()) {
            eprintln!("{}: could not open {what}: {e}", crate::app::app().binary);
        }
    });
}

/// Another program must not get the libraries of the AppImage this one runs
/// from.
#[cfg(not(windows))]
fn without_appimage(command: &mut Command) {
    let Some(mount) = std::env::var_os("APPDIR").map(|d| d.to_string_lossy().into_owned()).filter(|d| !d.is_empty())
    else {
        return;
    };
    for name in ["LD_LIBRARY_PATH", "PATH", "XDG_DATA_DIRS"] {
        if let Ok(value) = std::env::var(name) {
            let kept: Vec<&str> = value.split(':').filter(|p| !p.starts_with(&mount)).collect();
            if kept.is_empty() {
                command.env_remove(name);
            } else {
                command.env(name, kept.join(":"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_addresses_are_links() {
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "/home",
            "",
            "https",
            "http://a b",
            "https://a\nb",
            "ñhttp://",
        ] {
            assert!(!super::link(refused), "{refused:?}");
        }
    }
}
