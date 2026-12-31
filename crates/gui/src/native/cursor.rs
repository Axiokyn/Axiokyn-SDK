//! The shapes of the mouse, and the files where themes keep them, for the
//! desktops that do not draw it themselves.

use std::path::{Path, PathBuf};

/// Each one with the number Wayland gives it and the names it has in the
/// themes, the older ones after. In the order of the designs; the second one
/// is none, which is never looked for.
pub const NAMES: [(u32, &[&str]); 29] = [
    (1, &["default", "left_ptr"]),
    (1, &["default", "left_ptr"]),
    (3, &["help", "question_arrow", "whats_this"]),
    (4, &["pointer", "hand2", "pointing_hand", "hand1"]),
    (5, &["progress", "left_ptr_watch", "half-busy"]),
    (6, &["wait", "watch"]),
    (8, &["crosshair", "cross", "tcross"]),
    (9, &["text", "xterm", "ibeam"]),
    (11, &["alias", "link", "dnd-link"]),
    (12, &["copy", "dnd-copy"]),
    (13, &["move", "fleur", "dnd-move"]),
    (14, &["no-drop", "dnd-no-drop", "circle"]),
    (15, &["not-allowed", "crossed_circle", "forbidden"]),
    (16, &["grab", "openhand", "hand1"]),
    (17, &["grabbing", "closedhand", "dnd-none", "fleur"]),
    (30, &["col-resize", "split_h", "sb_h_double_arrow"]),
    (31, &["row-resize", "split_v", "sb_v_double_arrow"]),
    (19, &["n-resize", "top_side"]),
    (18, &["e-resize", "right_side"]),
    (22, &["s-resize", "bottom_side"]),
    (25, &["w-resize", "left_side"]),
    (20, &["ne-resize", "top_right_corner"]),
    (21, &["nw-resize", "top_left_corner"]),
    (23, &["se-resize", "bottom_right_corner"]),
    (24, &["sw-resize", "bottom_left_corner"]),
    (26, &["ew-resize", "sb_h_double_arrow", "size_hor"]),
    (27, &["ns-resize", "sb_v_double_arrow", "size_ver"]),
    (28, &["nesw-resize", "fd_double_arrow", "size_bdiag"]),
    (29, &["nwse-resize", "bd_double_arrow", "size_fdiag"]),
];

/// The number of one, by the name it has on the web; 0 if there is none.
pub fn cursor_named(name: &str) -> usize {
    NAMES.iter().position(|(_, names)| names[0] == name).unwrap_or(0)
}

/// One of a theme: its pixels, already multiplied by how opaque they are, and
/// which of them points.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub size: [u32; 2],
    pub point: [u32; 2],
    pub pixels: Vec<u32>,
}

/// The size of the theme's, in units.
pub fn size() -> u32 {
    std::env::var("XCURSOR_SIZE").ok().and_then(|v| v.parse().ok()).filter(|s| (1..=512).contains(s)).unwrap_or(24)
}

/// The one of the user's theme that is closest to so many pixels.
pub fn find(names: &[&str], size: u32) -> Option<Picture> {
    let theme = std::env::var("XCURSOR_THEME").ok().filter(|t| !t.is_empty()).unwrap_or_else(|| "default".into());
    find_in(&folders(), &theme, names, size)
}

fn find_in(folders: &[PathBuf], theme: &str, names: &[&str], size: u32) -> Option<Picture> {
    // Each theme goes on with the ones it is made from.
    let mut themes = vec![theme.to_string()];
    let mut i = 0;
    while i < themes.len() && i < 16 {
        for name in names {
            for f in folders {
                let bytes = std::fs::read(f.join(&themes[i]).join("cursors").join(name));
                if let Some(p) = bytes.ok().and_then(|b| read(&b, size)) {
                    return Some(p);
                }
            }
        }
        let from: Vec<_> = folders.iter().flat_map(|f| parents(&f.join(&themes[i]))).collect();
        for t in from {
            if !themes.contains(&t) {
                themes.push(t);
            }
        }
        i += 1;
    }
    None
}

fn folders() -> Vec<PathBuf> {
    if let Some(p) = std::env::var_os("XCURSOR_PATH") {
        return std::env::split_paths(&p).collect();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let own = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
    let shared = std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut all = vec![own.join("icons"), home.join(".icons")];
    all.extend(std::env::split_paths(&shared).map(|p| p.join("icons")));
    // In a sandbox the ones of the desktop are here.
    all.extend(["/run/host/share/icons", "/usr/share/icons", "/usr/share/pixmaps"].map(PathBuf::from));
    all
}

fn parents(theme: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(theme.join("index.theme")).unwrap_or_default();
    let line = text.lines().find_map(|l| l.trim().strip_prefix("Inherits")?.trim_start().strip_prefix('='));
    let names = line.unwrap_or_default().split([',', ';']).map(str::trim).filter(|t| !t.is_empty());
    // It is a name, not a way out of the folder.
    names.filter(|t| !t.contains('/') && !t.starts_with('.')).map(String::from).collect()
}

/// The first picture of the size that is closest. (The ones that move have
/// more than one: it stays still.)
fn read(b: &[u8], size: u32) -> Option<Picture> {
    const PICTURE: u32 = 0xfffd_0002;
    let word = |at: usize| Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?));
    if b.get(..4)? != b"Xcur" {
        return None;
    }
    let (from, count) = (word(4)? as usize, word(12)?.min(4096) as usize);
    let entries = (0..count).filter_map(|i| {
        let at = from + i * 12;
        (word(at)? == PICTURE).then_some((word(at + 4)?, word(at + 8)? as usize))
    });
    let (_, at) = entries.min_by_key(|(s, _)| s.abs_diff(size))?;
    let [w, h, x, y] = [16, 20, 24, 28].map(|o| word(at.saturating_add(o)));
    let (w, h, x, y) = (w?, h?, x?, y?);
    if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
        return None;
    }
    let bytes = b.get(at + 36..at + 36 + (w * h) as usize * 4)?;
    let pixels = bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Some(Picture { size: [w, h], point: [x.min(w - 1), y.min(h - 1)], pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_is_its_own() {
        for (_, names) in NAMES {
            assert_eq!(NAMES[cursor_named(names[0])].1, names);
        }
        // (Not 1, which is none.)
        assert_eq!((cursor_named("default"), cursor_named("nothing like it")), (0, 0));
    }

    fn file(sizes: &[u32]) -> Vec<u8> {
        let mut b = b"Xcur".to_vec();
        let mut put = |v: &[u32]| b.extend(v.iter().flat_map(|v| v.to_le_bytes()));
        put(&[16, 0x10000, sizes.len() as u32]);
        let mut at = 16 + 12 * sizes.len() as u32;
        for s in sizes {
            put(&[0xfffd_0002, *s, at]);
            at += 36 + s * s * 4;
        }
        for s in sizes {
            put(&[36, 0xfffd_0002, *s, 1, *s, *s, 1, 2, 0]);
            put(&vec![*s; (s * s) as usize]);
        }
        b
    }

    #[test]
    fn the_closest_size_is_taken() {
        let f = file(&[4, 8]);
        assert_eq!(read(&f, 7), Some(Picture { size: [8, 8], point: [1, 2], pixels: vec![8; 64] }));
        assert_eq!(read(&f, 1).unwrap().size, [4, 4]);
        for cut in 0..f.len() {
            let _ = read(&f[..cut], 8);
        }
        assert_eq!(read(b"nothing", 8), None);
    }

    #[test]
    fn a_theme_goes_on_with_its_parents() {
        let root = std::env::temp_dir().join(format!("axiokyn-cursors-{}", std::process::id()));
        std::fs::create_dir_all(root.join("one")).unwrap();
        std::fs::create_dir_all(root.join("two/cursors")).unwrap();
        std::fs::write(root.join("one/index.theme"), "[Icon Theme]\nInherits = none, two\n").unwrap();
        std::fs::write(root.join("two/cursors/left_ptr"), file(&[4])).unwrap();
        let found = find_in(std::slice::from_ref(&root), "one", NAMES[0].1, 4);
        let nothing = find_in(std::slice::from_ref(&root), "one", &["wait"], 4);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(found.is_some() && nothing.is_none());
    }
}
