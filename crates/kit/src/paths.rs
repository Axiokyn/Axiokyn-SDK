// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an app keeps its files, by its binary's name (`AppInfo::binary`). On
//! Linux: settings in `$XDG_CONFIG_HOME/<app>`, data in
//! `$XDG_DATA_HOME/<app>` and what can be made again in
//! `$XDG_CACHE_HOME/<app>`. On Windows: settings in `%APPDATA%\<app>`, data in
//! `%LOCALAPPDATA%\<app>` and the cache in `%LOCALAPPDATA%\cache\<app>`.

use std::env;
use std::path::PathBuf;

/// The app's folder and settings file name.
fn app_id() -> &'static str {
    crate::app::app().binary
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// An XDG base directory: the variable when it holds an absolute path,
/// else `$HOME/<fallback>`.
#[cfg(not(windows))]
fn xdg(variable: &str, fallback: &str) -> PathBuf {
    match env::var_os(variable).map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => dir,
        _ => home().join(fallback),
    }
}

/// A known folder on Windows: the variable, else the user's profile below.
/// AXIOKYN_* overrides (as XDG_* on Linux) let tests use their own profile.
#[cfg(windows)]
fn known(variable: &str, fallback: &str) -> PathBuf {
    let own = format!("AXIOKYN_{variable}");
    for v in [own.as_str(), variable] {
        if let Some(dir) = env::var_os(v).map(PathBuf::from).filter(|d| d.is_absolute()) {
            return dir;
        }
    }
    env::var_os("USERPROFILE").map_or_else(|| PathBuf::from("C:\\"), PathBuf::from).join(fallback)
}

/// `$XDG_CONFIG_HOME/<app>/<app>.conf`.
#[cfg(not(windows))]
pub fn settings_file() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join(app_id()).join(format!("{}.conf", app_id()))
}

/// `%APPDATA%\<app>\<app>.conf`.
#[cfg(windows)]
pub fn settings_file() -> PathBuf {
    known("APPDATA", "AppData\\Roaming").join(app_id()).join(format!("{}.conf", app_id()))
}

/// `$XDG_DATA_HOME/<app>`: what the app makes and cannot be made again.
#[cfg(not(windows))]
pub fn data_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join(app_id())
}

/// `%LOCALAPPDATA%\<app>`.
#[cfg(windows)]
pub fn data_dir() -> PathBuf {
    known("LOCALAPPDATA", "AppData\\Local").join(app_id())
}

/// A file in the data folder.
pub fn data_file(name: &str) -> PathBuf {
    data_dir().join(name)
}

/// `$XDG_CACHE_HOME/<app>`: what can be made again.
#[cfg(not(windows))]
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join(app_id())
}

/// `%LOCALAPPDATA%\cache\<app>`.
#[cfg(windows)]
pub fn cache_dir() -> PathBuf {
    known("LOCALAPPDATA", "AppData\\Local").join("cache").join(app_id())
}

/// A path as the settings and data files write it: on Windows with '/' and without the "\\?\" prefix canonicalize
/// adds ("C:/Notes/a.txt"); elsewhere as it is.
pub fn stored_path(path: &str) -> String {
    if cfg!(windows) {
        let path = path
            .strip_prefix(r"\\?\UNC\")
            .map(|p| format!(r"\\{p}"))
            .unwrap_or_else(|| path.strip_prefix(r"\\?\").unwrap_or(path).to_owned());
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

/// Writes a file in one step: it is the old one or the new one, never half
/// of it, even if the app or the machine stops meanwhile.
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let temporary = path.with_file_name(name);
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)
}

/// What is left of `path` after `folder`, when it is inside it ("a/b.txt";
/// both in the stored form). A drive's root ends with its '/' already ("/",
/// "D:/"), the other folders do not.
pub fn within<'a>(folder: &str, path: &'a str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    let rest = if folder.ends_with('/') { rest } else { rest.strip_prefix('/')? };
    (!folder.is_empty() && !rest.is_empty()).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::within;

    #[test]
    #[cfg(windows)]
    fn stored_paths_use_slashes() {
        assert_eq!(super::stored_path(r"\\?\C:\Notes\a.txt"), "C:/Notes/a.txt");
        assert_eq!(super::stored_path(r"\\?\UNC\nas\notes"), "//nas/notes");
        assert_eq!(super::stored_path(r"D:\x"), "D:/x");
    }

    #[test]
    #[cfg(not(windows))]
    fn stored_paths_stay_on_unix() {
        assert_eq!(super::stored_path("/home/a/b\\c.txt"), "/home/a/b\\c.txt");
    }

    #[test]
    fn within_a_folder() {
        assert_eq!(within("/m/Work", "/m/Work/a.txt"), Some("a.txt"));
        assert_eq!(within("/m/Work", "/m/Work 2/a.txt"), None);
        assert_eq!(within("/m/Work", "/m/Work"), None);
        assert_eq!(within("/", "/a.txt"), Some("a.txt"));
        assert_eq!(within("D:/", "D:/Work/a.txt"), Some("Work/a.txt"));
        assert_eq!(within("", "/a.txt"), None);
    }
}
