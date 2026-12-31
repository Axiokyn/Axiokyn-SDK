// SPDX-License-Identifier: GPL-3.0-or-later
//! File and folder dialogs: the desktop's own. On Linux through the XDG
//! desktop portal (org.freedesktop.portal.FileChooser),
//! else zenity or kdialog; on Windows the system's common item dialog. Each
//! runs on a thread of its own; the answer comes back on the interface's
//! thread.

use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::process::Command;

/// What to ask for.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub title: String,
    /// A folder rather than files.
    pub directory: bool,
    pub multiple: bool,
    /// Save under a name (the suggested name).
    pub save_name: Option<String>,
    /// The folder it starts in; empty, the one the desktop prefers.
    pub folder: String,
    /// (name, patterns like "*.m3u") shown as the dialog's filters.
    pub filters: Vec<(String, Vec<String>)>,
    /// The window it goes over, as the system knows it (`Window::known_as`);
    /// `kit.choose_files` puts it.
    pub over: String,
}

type Done = Box<dyn FnOnce(Vec<String>)>;

thread_local! {
    /// The answers awaited, on the interface's thread.
    static PENDING: std::cell::RefCell<(u64, HashMap<u64, Done>)> = Default::default();
}

/// Asks, then calls `done` on the interface's thread (where this is called)
/// with the chosen paths (empty when cancelled).
pub fn ask(request: Request, done: impl FnOnce(Vec<String>) + 'static) {
    let id = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.0 += 1;
        let id = p.0;
        p.1.insert(id, Box::new(done));
        id
    });
    std::thread::spawn(move || {
        let chosen = wait(&request);
        let _ = gui::on_main_thread(move || {
            if let Some(done) = PENDING.with(|p| p.borrow_mut().1.remove(&id)) {
                done(chosen);
            }
        });
    });
}

/// The same, here and now: for a thread that can wait for the person.
pub fn wait(request: &Request) -> Vec<String> {
    shown(request).unwrap_or_default()
}

/// The same; None when there is nothing to show a dialog with, neither the
/// desktop's portal nor one of the programs that do.
pub fn shown(request: &Request) -> Option<Vec<String>> {
    #[cfg(target_os = "linux")]
    let chosen = portal(request).or_else(|| fallback(request));
    #[cfg(windows)]
    let chosen = Some(windows_dialog(request));
    chosen
}

/// The paths the portal answered. A file to save keeps the document
/// portal's path (`/run/user/<uid>/doc/<id>/<name>`): in a Flatpak the real
/// one may be read-only. What is opened goes to the real path (`to_host`), so
/// that what it names beside it is found.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn chosen_paths(uris: &[String], save: bool, to_host: impl Fn(&str) -> String) -> Vec<String> {
    uris.iter()
        .map(|u| match crate::desktop::url::to_local_file(u) {
            Some(path) if save => path.to_string_lossy().into_owned(),
            _ => to_host(u),
        })
        .collect()
}

/// The portal's dialog; None when there is no portal to ask.
#[cfg(target_os = "linux")]
fn portal(request: &Request) -> Option<Vec<String>> {
    use crate::desktop::portal::Portal;
    use axiokyn_base::bus::Value;
    let portal = Portal::new("FileChooser")?;
    // It is started if it was not running.
    let version = portal.version()?;

    let mut options = vec![("modal", true.into())];
    if !request.filters.is_empty() {
        let pattern = |p: &String| Value::Struct(vec![0u32.into(), p.as_str().into()]);
        let filter = |(name, patterns): &(String, Vec<String>)| {
            let patterns = Value::List("(us)".into(), patterns.iter().map(pattern).collect());
            Value::Struct(vec![name.as_str().into(), patterns])
        };
        options.push(("filters", Value::List("(sa(us))".into(), request.filters.iter().map(filter).collect())));
    }
    if !request.folder.is_empty() {
        // (Bytes, with a zero at the end.)
        let bytes = request.folder.bytes().chain([0]).collect();
        options.push(("current_folder", Value::Bytes(bytes)));
    }
    let method = if let Some(name) = &request.save_name {
        options.push(("current_name", name.as_str().into()));
        "SaveFile"
    } else {
        options.push(("multiple", request.multiple.into()));
        // The first two versions have no folders: asking for one would show files.
        if request.directory && version < 3 {
            return None;
        }
        options.push(("directory", request.directory.into()));
        "OpenFile"
    };
    let answer = portal.ask(method, vec![request.over.as_str().into(), request.title.as_str().into()], options)?;
    let uris: Vec<String> = answer
        .get("uris")
        .map(|uris| uris.all().iter().filter_map(Value::text).map(str::to_owned).collect())
        .unwrap_or_default();
    Some(chosen_paths(&uris, request.save_name.is_some(), crate::desktop::portal::local_path))
}

/// zenity, else kdialog; None without either.
#[cfg(target_os = "linux")]
fn fallback(request: &Request) -> Option<Vec<String>> {
    let patterns: Vec<String> = request.filters.iter().map(|(_, p)| p.join(" ")).collect();
    let mut zenity = Command::new("zenity");
    zenity.args(["--file-selection", "--title", &request.title]);
    if request.directory {
        zenity.arg("--directory");
    }
    if request.multiple {
        zenity.args(["--multiple", "--separator", "\n"]);
    }
    // Where it starts, and with what name.
    let start = std::path::Path::new(&request.folder).join(request.save_name.as_deref().unwrap_or_default());
    let start = start.to_string_lossy();
    if !start.is_empty() {
        zenity.args(["--filename", &start]);
    }
    if request.save_name.is_some() {
        zenity.args(["--save", "--confirm-overwrite"]);
    }
    for p in &patterns {
        zenity.arg(format!("--file-filter={p}"));
    }
    let out = zenity.output().ok().filter(|o| o.status.code().is_some_and(|c| c == 0 || c == 1)).or_else(|| {
        let mut kdialog = Command::new("kdialog");
        kdialog.args(["--title", &request.title]);
        let filter = patterns.join(" ");
        let start = if start.is_empty() { "." } else { &start };
        if request.directory {
            kdialog.args(["--getexistingdirectory", start]);
        } else if request.save_name.is_some() {
            kdialog.args(["--getsavefilename", start, &filter]);
        } else {
            if request.multiple {
                kdialog.args(["--multiple", "--separate-output"]);
            }
            kdialog.args(["--getopenfilename", start, &filter]);
        }
        kdialog.output().ok()
    })?;
    let chosen = if out.status.success() { out.stdout } else { Vec::new() };
    Some(String::from_utf8_lossy(&chosen).lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
}

/// The filter of a dialog on Windows: "*.m3u8;*.m3u" (the patterns as one).
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_spec(patterns: &[String]) -> String {
    patterns.join(";")
}

/// The extension a saved file gets when its name has none: the first
/// pattern's ("*.m3u8" -> "m3u8").
#[cfg_attr(not(windows), allow(dead_code))]
fn default_extension(request: &Request) -> Option<String> {
    let first = request.filters.first()?.1.first()?;
    let ext = first.strip_prefix("*.")?;
    (!ext.is_empty() && !ext.contains(['*', '?'])).then(|| ext.to_owned())
}

/// Windows' common item dialog (IFileOpenDialog / IFileSaveDialog), on this
/// thread. Paths with forward slashes ("C:/Notes").
#[cfg(windows)]
fn windows_dialog(request: &Request) -> Vec<String> {
    use axiokyn_base::call;
    use axiokyn_base::win::com::{Answer, Apartment, CoTaskMemFree, Com, Guid, check};
    use axiokyn_base::win::{P, text_at, wide};
    use std::ptr::null_mut;

    const OPEN: [Guid; 2] = [
        Guid::new(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7),
        Guid::new(0xd57c7288_d4ad_4768_be02_9d969532d960), // IFileOpenDialog
    ];
    const SAVE: [Guid; 2] = [
        Guid::new(0xc0b4e2f3_ba21_4773_8dba_335ec946eb8b),
        Guid::new(0x84bccd23_5fde_4cdb_aea4_af64b83d78ab), // IFileSaveDialog
    ];
    const ITEM: Guid = Guid::new(0x43826d1e_e718_42ee_bc55_a1e261c37bfe); // IShellItem
    #[link(name = "shell32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn SHCreateItemFromParsingName(path: *const u16, by: P, face: *const Guid, out: *mut P) -> Answer;
    }
    // What is asked of it.
    const REPLACE: u32 = 2;
    const FOLDERS: u32 = 0x20;
    const REAL_FILES: u32 = 0x40;
    const MANY: u32 = 0x200;

    /// An object that a function of another one writes.
    fn got(f: impl FnOnce(*mut P) -> Answer) -> Result<Com, Answer> {
        let mut out = null_mut();
        let r = f(&mut out);
        // SAFETY: the system wrote it, for whoever asked.
        unsafe { Com::got(r, out) }
    }
    /// SAFETY: an IShellItem.
    unsafe fn path_of(item: &Com) -> Result<String, Answer> {
        const PATH: u32 = 0x8005_8000;
        let mut at = null_mut::<u16>();
        // SAFETY: it writes a text that ends in zero, which is ours.
        unsafe {
            check(call!(item, 5, PATH => u32, &mut at => *mut *mut u16))?;
            let text = text_at(at);
            CoTaskMemFree(at.cast());
            Ok(crate::paths::stored_path(&text.to_string_lossy()))
        }
    }

    let _apartment = Apartment::new();
    let save = request.save_name.is_some();
    let text = |t: &str| wide(t);
    // SAFETY: the functions of IFileDialog, by their number; every text and
    // list lives longer than the call that reads it.
    let chosen = unsafe {
        (|| -> Result<Vec<String>, Answer> {
            let [kind, face] = if save { SAVE } else { OPEN };
            let dialog = Com::create(&kind, &face)?;
            let mut how = 0;
            check(call!(dialog, 10, &mut how => *mut u32))?;
            how |= REAL_FILES;
            how |= if request.directory { FOLDERS } else { 0 };
            how |= if save { REPLACE } else { 0 };
            how |= if request.multiple && !save { MANY } else { 0 };
            check(call!(dialog, 9, how => u32))?;
            if !request.title.is_empty() {
                check(call!(dialog, 17, text(&request.title).as_ptr() => *const u16))?;
            }
            let filters: Vec<_> = request.filters.iter().map(|(n, p)| [text(n), text(&windows_spec(p))]).collect();
            let filters: Vec<_> = filters.iter().map(|f| [f[0].as_ptr(), f[1].as_ptr()]).collect();
            if !filters.is_empty() && !request.directory {
                let (count, all) = (filters.len() as u32, filters.as_ptr());
                check(call!(dialog, 4, count => u32, all => *const [*const u16; 2]))?;
            }
            if let Some(ext) = default_extension(request) {
                check(call!(dialog, 22, text(&ext).as_ptr() => *const u16))?;
            }
            // One that is not there: the dialog starts where it likes.
            let folder = text(&request.folder.replace('/', "\\"));
            let there = |out| SHCreateItemFromParsingName(folder.as_ptr(), null_mut(), &ITEM, out);
            if let (false, Ok(item)) = (request.folder.is_empty(), got(there)) {
                check(call!(dialog, 12, item.raw() => P))?;
            }
            if let Some(name) = &request.save_name {
                check(call!(dialog, 15, text(name).as_ptr() => *const u16))?;
            }
            // Until the person ends: an error is that nothing was chosen.
            let over = request.over.parse().unwrap_or(0usize) as P;
            check(call!(dialog, 3, over => P))?;
            if save || !request.multiple {
                let item = got(|out| call!(dialog, 20, out => *mut P))?;
                return Ok(vec![path_of(&item)?]);
            }
            let items = got(|out| call!(dialog, 27, out => *mut P))?;
            let mut count = 0;
            check(call!(items, 7, &mut count => *mut u32))?;
            (0..count).map(|i| path_of(&got(|out| call!(items, 8, i => u32, out => *mut P))?)).collect()
        })()
    };
    chosen.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_filters_and_extension() {
        let r =
            Request { filters: vec![("Lists".into(), vec!["*.m3u8".into(), "*.m3u".into()])], ..Default::default() };
        assert_eq!(windows_spec(&r.filters[0].1), "*.m3u8;*.m3u");
        assert_eq!(default_extension(&r).as_deref(), Some("m3u8"));
        assert_eq!(default_extension(&Request::default()), None);
    }

    #[test]
    fn a_file_to_save_keeps_the_portals_writable_path() {
        // The portal knows the real file: /home/u/list.m3u8, read-only in the Flatpak.
        let to_host = |u: &str| u.replace("file:///run/user/1000/doc/ab12", "/home/u");
        let uris = vec!["file:///run/user/1000/doc/ab12/my%20list.m3u8".to_string()];
        assert_eq!(chosen_paths(&uris, true, to_host), vec!["/run/user/1000/doc/ab12/my list.m3u8"]);
        assert_eq!(chosen_paths(&uris, false, to_host), vec!["/home/u/my%20list.m3u8"]);
        let plain = vec!["file:///home/u/a.m3u8".to_string()];
        assert_eq!(chosen_paths(&plain, true, to_host), vec!["/home/u/a.m3u8"]);
    }
}
