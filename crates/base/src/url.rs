//! `file://` URLs to and from local paths. On Windows in the stored form
//! there too: `file:///C:/Notes/a.txt`, and a
//! share `\\nas\notes` is `file://nas/music`.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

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

/// A path's bytes as these functions read them: as they are on Unix; on
/// Windows its UTF-8 with '/' ([`stored_path`]).
fn path_bytes(path: &Path) -> Cow<'_, [u8]> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Cow::Borrowed(path.as_os_str().as_bytes())
    }
    #[cfg(not(unix))]
    {
        Cow::Owned(stored_path(&path.to_string_lossy()).into_bytes())
    }
}

/// The inverse of [`path_bytes`] (on Windows, bytes that are not UTF-8
/// become U+FFFD).
fn path_from(bytes: Vec<u8>) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Where the root of a path ends ('/'-separated, as [`path_bytes`] gives
/// it): "/" on Unix; on Windows also "C:/", "C:" and "//".
fn root_len(bytes: &[u8]) -> usize {
    if cfg!(windows) {
        if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
            return if bytes.get(2) == Some(&b'/') { 3 } else { 2 };
        }
        if bytes.starts_with(b"//") {
            return 2;
        }
    }
    usize::from(bytes.first() == Some(&b'/'))
}

/// The `file://` URL of a local path, percent-encoded (RFC 3986): what the
/// file manager and the portals expect.
pub fn file_url(path: &Path) -> String {
    let bytes = path_bytes(path);
    let mut url = String::with_capacity(8 + bytes.len());
    url.push_str("file://");
    let mut bytes: &[u8] = &bytes;
    if cfg!(windows) {
        if let Some(share) = bytes.strip_prefix(b"//") {
            bytes = share; // the server is the URL's host
        } else if !bytes.starts_with(b"/") {
            url.push('/'); // "C:/a" -> "file:///C:/a"
        }
    }
    for &b in bytes {
        let keep = b.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&b);
        if keep {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// True for a `file:` URL (the scheme compared without case).
pub fn is_local_file(url: &str) -> bool {
    url.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}

/// The local path of a `file:` URL (`file:///a%20b`, `file://localhost/a`,
/// `file:/a`); None for any other URL or a file on another host.
pub fn to_local_file(url: &str) -> Option<PathBuf> {
    if !is_local_file(url) {
        return None;
    }
    let rest = &url[5..];
    // Query and fragment are not part of the path.
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let mut share = None;
    let path = if let Some(after) = rest.strip_prefix("//") {
        let slash = after.find('/').unwrap_or(after.len());
        let host = &after[..slash];
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            if !cfg!(windows) {
                return None;
            }
            share = Some(host); // Windows reaches it as \\host\…
        }
        &after[slash..]
    } else {
        rest
    };
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = percent_decode(path.as_bytes());
    if cfg!(windows) {
        if let Some(host) = share {
            bytes.splice(0..0, format!("//{host}").into_bytes());
        } else if bytes.len() >= 3 && bytes[2] == b':' && bytes[1].is_ascii_alphabetic() {
            bytes.remove(0); // "/C:/a" -> "C:/a"
        }
    }
    Some(path_from(bytes))
}

/// The local paths of a `text/uri-list` (RFC 2483: one URL a line, comments
/// after '#'); what is not a local file is left out.
pub fn local_files(list: &str) -> Vec<PathBuf> {
    list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(to_local_file).collect()
}

/// The `text/uri-list` of some files.
pub fn file_list(files: &[PathBuf]) -> String {
    files.iter().map(|f| file_url(f) + "\r\n").collect()
}

fn percent_decode(input: &[u8]) -> Vec<u8> {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%'
            && i + 2 < input.len()
            && let (Some(h), Some(l)) = (hex(input[i + 1]), hex(input[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
            continue;
        }
        out.push(input[i]);
        i += 1;
    }
    out
}

/// A clean path: no `.`, `..` resolved against the
/// path itself, no doubled or trailing `/`.
pub fn clean_path(path: &Path) -> PathBuf {
    let bytes = path_bytes(path);
    let (root, bytes) = bytes.split_at(root_len(&bytes));
    let absolute = !root.is_empty();
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in bytes.split(|&b| b == b'/') {
        match part {
            b"" | b"." => {}
            b".." => {
                if parts.last().is_some_and(|p| *p != b"..") {
                    parts.pop();
                } else if !absolute {
                    parts.push(part);
                }
            }
            _ => parts.push(part),
        }
    }
    let mut out = Vec::with_capacity(root.len() + bytes.len());
    out.extend_from_slice(root);
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(part);
    }
    if out.is_empty() {
        out.push(b'.');
    }
    path_from(out)
}

/// The absolute form of `path` (against the working directory), cleaned.
pub fn absolute(path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    clean_path(&joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn stored_paths_use_slashes() {
        assert_eq!(stored_path(r"\\?\C:\Notes\a.txt"), "C:/Notes/a.txt");
        assert_eq!(stored_path(r"\\?\UNC\nas\notes"), "//nas/notes");
        assert_eq!(stored_path(r"D:\x"), "D:/x");
    }

    #[test]
    #[cfg(not(windows))]
    fn stored_paths_stay_on_unix() {
        assert_eq!(stored_path("/home/a/b\\c.txt"), "/home/a/b\\c.txt");
    }

    #[test]
    #[cfg(unix)]
    fn lists_of_files() {
        let list = "# from the file manager\r\nfile:///home/u/A%C3%B1o/a%20b.txt\r\nhttps://example.com/x.png\r\n\r\nfile:///tmp/Papers\r\n";
        assert_eq!(local_files(list), [PathBuf::from("/home/u/Año/a b.txt"), PathBuf::from("/tmp/Papers")]);
    }

    #[test]
    #[cfg(unix)]
    fn file_url_encodes_what_a_url_cannot_hold() {
        assert_eq!(file_url(Path::new("/notes/a b/ñ#1.txt")), "file:///notes/a%20b/%C3%B1%231.txt");
        assert_eq!(file_url(Path::new("/x/sheet.cue")), "file:///x/sheet.cue");
    }

    #[test]
    #[cfg(unix)]
    fn local_file_round_trips() {
        let p = Path::new("/notes/Été 100%/a+b (1).txt");
        assert_eq!(to_local_file(&file_url(p)).as_deref(), Some(p));
        assert_eq!(to_local_file("file://localhost/a/b").as_deref(), Some(Path::new("/a/b")));
        assert_eq!(to_local_file("FILE:/a%2").as_deref(), Some(Path::new("/a%2")));
        assert_eq!(to_local_file("file://server/a"), None);
        assert_eq!(to_local_file("https://example.org/a"), None);
        assert!(!is_local_file("http://x"));
    }

    #[test]
    #[cfg(windows)]
    fn windows_urls_as_stored() {
        assert_eq!(file_url(Path::new(r"C:\Notes\a b.txt")), "file:///C:/Notes/a%20b.txt");
        assert_eq!(file_url(Path::new(r"\\nas\notes\a.txt")), "file://nas/notes/a.txt");
        assert_eq!(to_local_file("file:///C:/Notes/a%20b.txt").as_deref(), Some(Path::new("C:/Notes/a b.txt")));
        assert_eq!(to_local_file("file://nas/notes/a.txt").as_deref(), Some(Path::new("//nas/notes/a.txt")));
        assert_eq!(clean_path(Path::new(r"C:\a\..\b\.\c\")), Path::new("C:/b/c"));
        assert_eq!(clean_path(Path::new("C:/..")), Path::new("C:/"));
    }

    #[test]
    #[cfg(unix)]
    fn clean_path_like_qdir() {
        assert_eq!(clean_path(Path::new("/a//b/./c/../d/")), Path::new("/a/b/d"));
        assert_eq!(clean_path(Path::new("/../a")), Path::new("/a"));
        assert_eq!(clean_path(Path::new("a/../../b")), Path::new("../b"));
        assert_eq!(clean_path(Path::new("/")), Path::new("/"));
    }
}
