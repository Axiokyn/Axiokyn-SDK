// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes an AppImage of a folder, without anything from outside: the program
//! that opens it (the "runtime", a file or another AppImage it is taken from)
//! and then an image of the folder, packed as small as it can be.
//!   mkappimage <AppDir> <runtime or AppImage> <output.AppImage>

mod squash;
mod zstd;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// The runtime: a whole file, or how an AppImage starts.
fn runtime(path: &str) -> Vec<u8> {
    let mut data = fs::read(path).expect("runtime");
    assert_eq!(data.get(..4), Some(&b"\x7fELF"[..]), "not an ELF file");
    let list = u64::from_le_bytes(data[0x28..0x30].try_into().unwrap()) as usize;
    let half = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]) as usize;
    data.truncate(list + half(0x3a) * half(0x3c));
    data
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, start, out] = &args[..] else {
        eprintln!("mkappimage <AppDir> <runtime or AppImage> <output.AppImage>");
        std::process::exit(2);
    };
    // The same folder can give the same file: https://reproducible-builds.org
    let said = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|v| v.parse().ok());
    let now = || std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as u32);
    let image = squash::image(Path::new(folder), said.unwrap_or_else(now)).expect(folder);
    let all = [runtime(start), image].concat();
    fs::write(out, &all).expect(out);
    fs::set_permissions(out, fs::Permissions::from_mode(0o755)).expect(out);
    println!("{out}: {} bytes", all.len());
}
