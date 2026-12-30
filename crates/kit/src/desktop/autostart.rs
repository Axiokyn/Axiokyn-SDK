// SPDX-License-Identifier: GPL-3.0-or-later
//! Starting with the session: a desktop file in `~/.config/autostart` on
//! Linux, a value of the registry on Windows. The desktop's own settings show
//! it too, and may turn it off there.

use std::io;
use std::path::PathBuf;

use crate::app::{AppInfo, app};

/// What the run the session starts is told: with an icon in the panel, it
/// stays there.
pub const QUIET: &str = "--background";

/// The program as it is started; an AppImage, itself and not what is in it.
pub fn program() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())
}

/// Whether the session starts it.
pub fn is_on() -> bool {
    system::is_on(app())
}

pub fn set(on: bool) -> io::Result<()> {
    match (on, program()) {
        (true, None) => Err(io::ErrorKind::NotFound.into()),
        (true, Some(program)) => system::add(app(), &program),
        (false, _) => system::remove(app()),
    }
}

/// The program may have been moved since then: the session has to find it.
pub fn follow() {
    if let (true, Some(program)) = (is_on(), program())
        && let Err(e) = system::add(app(), &program)
    {
        eprintln!("{}: starting with the session: {e}", app().binary);
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{AppInfo, QUIET, io};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn file(info: &AppInfo) -> PathBuf {
        crate::paths::config_home().join("autostart").join(format!("{}.desktop", info.id))
    }

    /// As the desktop files want it: in quotes, and what means something
    /// inside them with a bar before; that bar, once more.
    pub(super) fn quoted(program: &Path) -> String {
        let mut out = String::from("\"");
        for c in program.to_string_lossy().chars() {
            match c {
                '"' | '`' | '$' => out.extend(["\\\\", c.encode_utf8(&mut [0; 4])]),
                '\\' => out.push_str("\\\\\\\\"),
                '%' => out.push_str("%%"),
                _ => out.push(c),
            }
        }
        out + "\""
    }

    pub(super) fn entry(info: &AppInfo, program: &Path) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={} {QUIET}\nIcon={}\nX-GNOME-Autostart-enabled=true\n",
            info.name,
            quoted(program),
            info.id
        )
    }

    /// Whether a desktop file is one that is started.
    pub(super) fn starts(text: &str) -> bool {
        let is = |line: &str| text.lines().any(|l| l.replace(' ', "").eq_ignore_ascii_case(line));
        !is("Hidden=true") && !is("X-GNOME-Autostart-enabled=false")
    }

    pub fn is_on(info: &AppInfo) -> bool {
        fs::read_to_string(file(info)).is_ok_and(|t| starts(&t))
    }
    pub fn add(info: &AppInfo, program: &Path) -> io::Result<()> {
        let (file, text) = (file(info), entry(info, program));
        if fs::read_to_string(&file).is_ok_and(|t| t == text) {
            return Ok(());
        }
        crate::paths::write_whole(&file, text.as_bytes())
    }
    pub fn remove(info: &AppInfo) -> io::Result<()> {
        match fs::remove_file(file(info)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }
}

#[cfg(windows)]
mod system {
    use super::{AppInfo, QUIET, io};
    use axiokyn_base::win::registry;
    use std::path::Path;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where the Task Manager notes the ones it turned off.
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    pub fn is_on(info: &AppInfo) -> bool {
        // Its first byte is odd when it is off.
        let off = registry::bytes(APPROVED, info.name).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
        !off && registry::text(RUN, info.name).is_some()
    }
    pub fn add(info: &AppInfo, program: &Path) -> io::Result<()> {
        registry::set_text(RUN, info.name, &format!("\"{}\" {QUIET}", program.display()))?;
        registry::remove(APPROVED, info.name)
    }
    pub fn remove(info: &AppInfo) -> io::Result<()> {
        registry::remove(RUN, info.name)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_the_session() {
        assert_eq!(system::quoted("/a b/$x`.AppImage".as_ref()), r#""/a b/\\$x\\`.AppImage""#);
        assert_eq!(system::quoted(r"/50%\a".as_ref()), r#""/50%%\\\\a""#);
        let text = system::entry(&AppInfo { name: "Notes", id: "com.x.Notes", ..AppInfo::NONE }, "/n".as_ref());
        assert!(text.contains("\nExec=\"/n\" --background\n") && system::starts(&text));
        assert!(!system::starts(&(text.clone() + "Hidden = true\n")));
        assert!(!system::starts(&text.replace("enabled=true", "enabled=false")));
    }
}
