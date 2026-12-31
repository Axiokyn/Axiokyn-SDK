// SPDX-License-Identifier: GPL-3.0-or-later
//! Links, files and folders opened with the desktop's own programs. Each
//! returns at once: the work goes on a thread of its own.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Opens a web or mail address in the person's browser. Anything else is
/// refused: a "file:" or an unknown scheme from outside could start a program.
pub fn link(address: &str) -> bool {
    link_with(address, None)
}

/// The same, asked in a window: the browser comes in front of it.
pub fn link_from(address: &str, from: &gui::Window) -> bool {
    use gui::native::DesktopWindow;
    if !is_link(address) {
        return false;
    }
    let to = address.to_owned();
    let asked = from.with_desktop_window(move |w| w.let_pass(move |token| start(to, token)));
    if asked.is_none() {
        start(address.to_owned(), None);
    }
    true
}

/// The same, with what the desktop gave so that the browser comes to the
/// front (`Window::let_pass`).
pub fn link_with(address: &str, token: Option<String>) -> bool {
    let is = is_link(address);
    if is {
        start(address.to_owned(), token);
    }
    is
}

fn is_link(address: &str) -> bool {
    let known = ["https://", "http://", "mailto:"];
    known.iter().any(|k| address.get(..k.len()).is_some_and(|a| a.eq_ignore_ascii_case(k)))
        && !address.chars().any(|c| c.is_control() || c == ' ' || c == '"')
}

/// The file manager at a folder, or at the folder a file is in.
pub fn folder(path: &Path) {
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    start(dir.to_string_lossy().into_owned(), None);
}

/// The file manager at the folder `path` is in, with it chosen there; at the
/// folder alone if the desktop has no way to. `from`: the window it is asked
/// in, so that the other one comes in front of it.
pub fn show(path: &Path, from: &gui::Window) {
    use gui::native::DesktopWindow;
    let here = path.to_owned();
    let asked = from.with_desktop_window(move |w| w.let_pass(move |token| choose(here, token)));
    if asked.is_none() {
        choose(path.to_owned(), None);
    }
}

#[cfg(windows)]
fn choose(path: PathBuf, _token: Option<String>) {
    use std::os::windows::process::CommandExt;
    // Explorer reads `/select,"<path>"`, not the argument quoted whole.
    let mut command = Command::new("explorer");
    command.raw_arg(format!("/select,\"{}\"", path.to_string_lossy().replace('/', "\\")));
    std::thread::spawn(move || command.spawn().and_then(|mut child| child.wait()));
}

#[cfg(not(windows))]
fn choose(path: PathBuf, token: Option<String>) {
    std::thread::spawn(move || {
        #[cfg(target_os = "linux")]
        if super::bus::Bus::session().and_then(|bus| ask_manager(&bus, &path, token.as_deref())).is_ok() {
            return;
        }
        let _ = token;
        folder(path.parent().unwrap_or(&path));
    });
}

/// The file managers' own interface (Dolphin, Nautilus, Nemo, Thunar…).
#[cfg(target_os = "linux")]
fn ask_manager(bus: &super::bus::Bus, path: &Path, token: Option<&str>) -> Result<(), super::bus::Error> {
    use super::bus::{To, Value};
    let manager = To {
        name: "org.freedesktop.FileManager1",
        path: "/org/freedesktop/FileManager1",
        interface: "org.freedesktop.FileManager1",
    };
    let body = vec![Value::texts([super::url::file_url(path)]), token.unwrap_or_default().into()];
    // It may have to start.
    bus.call_within(std::time::Duration::from_secs(15), manager, "ShowItems", body).map(|_| ())
}

/// A file, with the program the desktop has for its type.
pub fn file(path: &Path) {
    start(path.to_string_lossy().into_owned(), None);
}

fn start(what: String, token: Option<String>) {
    std::thread::spawn(move || {
        #[cfg(windows)]
        let _ = token;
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
            // It goes from one to the next, up to the one that opens it.
            if let Some(t) = &token {
                c.env("XDG_ACTIVATION_TOKEN", t).env("DESKTOP_STARTUP_ID", t);
            }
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
    #[cfg(target_os = "linux")]
    fn a_file_is_chosen_in_the_file_manager() {
        use crate::desktop::bus::{Bus, Interface};
        use std::sync::mpsc;
        let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        let (manager, app) = (Bus::over(a).unwrap(), Bus::over(b).unwrap());
        let (tx, rx) = mpsc::channel();
        let shows = Interface::new("org.freedesktop.FileManager1").method("ShowItems", "ass", "", move |m| {
            let files: Vec<String> = m.body[0].all().iter().filter_map(|u| u.text().map(str::to_owned)).collect();
            tx.send((files, m.text(1).to_owned())).unwrap();
            Ok(vec![])
        });
        manager.serve_interface("/org/freedesktop/FileManager1", shows);
        super::ask_manager(&app, "/música/a b#1.flac".as_ref(), Some("tok")).unwrap();
        super::ask_manager(&app, "/c".as_ref(), None).unwrap();
        let said: Vec<_> = rx.try_iter().collect();
        assert_eq!(said[0], (vec!["file:///m%C3%BAsica/a%20b%231.flac".to_owned()], "tok".to_owned()));
        assert_eq!(said[1], (vec!["file:///c".to_owned()], String::new()));
    }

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
