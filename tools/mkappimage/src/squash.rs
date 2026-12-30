//! Writes a folder as a SquashFS 4.0 image, packed with Zstandard.

use crate::zstd;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Bigger ones take less, and longer to open: this is between both.
const BLOCK: usize = 1 << 18;
/// What the tables are cut in.
const PIECE: usize = 8192;
/// The number says that it is not packed.
const PLAIN: u32 = 1 << 24;

/// Something of the folder, with all that is in it.
struct Node {
    name: Vec<u8>,
    mode: u16,
    number: u32,
    what: What,
    /// Where its entry starts: which piece of the table, and where in it.
    at: (u32, u16),
}

enum What {
    Folder(Vec<Node>),
    File(PathBuf),
    Link(Vec<u8>),
}

impl Node {
    fn read(path: &Path, next: &mut u32) -> std::io::Result<Self> {
        let about = fs::symlink_metadata(path)?;
        let name = path.file_name().unwrap_or_default().as_bytes().to_vec();
        let what = if about.is_symlink() {
            What::Link(fs::read_link(path)?.as_os_str().as_bytes().to_vec())
        } else if about.is_dir() {
            let mut all: Vec<PathBuf> = fs::read_dir(path)?.map(|e| Ok(e?.path())).collect::<std::io::Result<_>>()?;
            all.sort_by(|a, b| a.as_os_str().as_bytes().cmp(b.as_os_str().as_bytes()));
            What::Folder(all.iter().map(|p| Self::read(p, next)).collect::<Result<_, _>>()?)
        } else {
            What::File(path.into())
        };
        *next += 1;
        let mode = (about.permissions().mode() & 0o7777) as u16;
        Ok(Self { name, mode, number: *next, what, at: (0, 0) })
    }

    fn kind(&self) -> u16 {
        match self.what {
            What::Folder(_) => 1,
            What::File(_) => 2,
            What::Link(_) => 3,
        }
    }
}

/// Packed, if that is less.
fn less(data: &[u8]) -> (Vec<u8>, bool) {
    let packed = zstd::pack(data);
    if packed.len() < data.len() { (packed, true) } else { (data.to_vec(), false) }
}

/// Bytes that are packed in pieces of `PIECE`.
#[derive(Default)]
struct Table {
    out: Vec<u8>,
    now: Vec<u8>,
    starts: Vec<u64>,
}

impl Table {
    fn at(&self) -> (u32, u16) {
        (self.out.len() as u32, self.now.len() as u16)
    }

    fn put(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let n = data.len().min(PIECE - self.now.len());
            self.now.extend(&data[..n]);
            data = &data[n..];
            if self.now.len() == PIECE {
                self.cut();
            }
        }
    }

    fn cut(&mut self) {
        if self.now.is_empty() {
            return;
        }
        self.starts.push(self.out.len() as u64);
        let (piece, packed) = less(&std::mem::take(&mut self.now));
        self.out.extend((piece.len() as u16 | (!packed as u16) << 15).to_le_bytes());
        self.out.extend(piece);
    }

    /// Adds it to the image, and says where it starts.
    fn end(mut self, image: &mut Vec<u8>) -> u64 {
        self.cut();
        let at = image.len() as u64;
        image.extend(self.out);
        at
    }

    /// The same for the ones that are found by a list of their pieces.
    fn end_listed(mut self, image: &mut Vec<u8>) -> u64 {
        self.cut();
        let starts = std::mem::take(&mut self.starts);
        let from = self.end(image);
        let at = image.len() as u64;
        starts.iter().for_each(|s| image.extend((from + s).to_le_bytes()));
        at
    }
}

/// Of a file: where its blocks start, how long each one is, where its end is
/// among the ones of all, and how long it is.
type Placed = (u64, Vec<u32>, (u32, u32), usize);

struct Image {
    out: Vec<u8>,
    time: u32,
    entries: Table,
    folders: Table,
    files: std::vec::IntoIter<Placed>,
}

impl Image {
    fn entry(&mut self, n: &mut Node, parent: u32) {
        let kind = n.kind();
        let mut body = Vec::new();
        let mut add = |all: &[u32]| all.iter().for_each(|v| body.extend(v.to_le_bytes()));
        match &mut n.what {
            What::Folder(all) => {
                all.iter_mut().for_each(|c| self.entry(c, n.number));
                let folders = all.iter().filter(|c| c.kind() == 1).count() as u32;
                let (at, long) = self.list(all);
                add(&[at.0, 2 + folders, (long as u32 + 3) | (at.1 as u32) << 16, parent]);
            }
            What::File(_) => {
                let (start, blocks, end, long) = self.files.next().unwrap();
                add(&[start as u32, end.0, end.1, long as u32]);
                add(&blocks);
            }
            What::Link(to) => {
                add(&[1, to.len() as u32]);
                body.extend(&*to);
            }
        }
        n.at = self.entries.at();
        let head = [kind, n.mode, 0, 0].map(u16::to_le_bytes).concat();
        let head = [&head[..], &self.time.to_le_bytes(), &n.number.to_le_bytes(), &body].concat();
        self.entries.put(&head);
    }

    /// The names of a folder, in runs whose entries are in the same piece.
    fn list(&mut self, all: &[Node]) -> ((u32, u16), usize) {
        let (at, mut long) = (self.folders.at(), 0);
        let same = |a: &Node, b: &Node| a.at.0 == b.at.0;
        for run in all.chunk_by(same).flat_map(|r| r.chunks(256)) {
            let first = run[0].number;
            let mut out = [run.len() as u32 - 1, run[0].at.0, first].map(u32::to_le_bytes).concat();
            for n in run {
                let by = n.number.wrapping_sub(first) as u16;
                out.extend([n.at.1, by, n.kind(), n.name.len() as u16 - 1].map(u16::to_le_bytes).concat());
                out.extend(&n.name);
            }
            long += out.len();
            self.folders.put(&out);
        }
        (at, long)
    }
}

fn files<'a>(n: &'a Node, out: &mut Vec<&'a Path>) {
    match &n.what {
        What::Folder(all) => all.iter().for_each(|c| files(c, out)),
        What::File(path) => out.push(path),
        What::Link(_) => {}
    }
}

pub fn image(folder: &Path, time: u32) -> std::io::Result<Vec<u8>> {
    let mut many = 0;
    let mut root = Node::read(folder, &mut many)?;
    let mut all = Vec::new();
    files(&root, &mut all);
    let data = all.iter().map(fs::read).collect::<Result<Vec<_>, _>>()?;

    // The whole blocks of each file, and then their ends, together. What is
    // twice is only once.
    let mut ends: Vec<u8> = Vec::new();
    let mut places = Vec::new();
    for (i, d) in data.iter().enumerate() {
        let (whole, end) = d.split_at(d.len() / BLOCK * BLOCK);
        let before = data[..i].iter().position(|o| o == d);
        let place = match before {
            Some(j) => places[j],
            None if end.is_empty() => (u32::MAX, 0),
            None => {
                if ends.len() % BLOCK + end.len() > BLOCK {
                    ends.resize(ends.len().next_multiple_of(BLOCK), 0);
                }
                ends.extend(end);
                (((ends.len() - end.len()) / BLOCK) as u32, ((ends.len() - end.len()) % BLOCK) as u32)
            }
        };
        places.push(if whole.len() == d.len() { (u32::MAX, 0) } else { place });
    }
    let wholes = data.iter().map(|d| &d[..d.len() / BLOCK * BLOCK]);
    let pieces: Vec<&[u8]> = wholes.flat_map(|d| d.chunks(BLOCK)).chain(ends.chunks(BLOCK)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let packed: Vec<std::sync::OnceLock<(Vec<u8>, bool)>> = pieces.iter().map(|_| Default::default()).collect();
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            s.spawn(|| {
                while let Some(i) =
                    Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|i| *i < pieces.len())
                {
                    packed[i].get_or_init(|| less(pieces[i]));
                }
            });
        }
    });

    let mut out = vec![0; 96];
    let mut packed = packed.into_iter().map(|p| p.into_inner().unwrap());
    let mut put = |out: &mut Vec<u8>| {
        let (piece, is) = packed.next().unwrap();
        out.extend(&piece);
        piece.len() as u32 | if is { 0 } else { PLAIN }
    };
    let mut files = Vec::new();
    for (d, place) in data.iter().zip(places) {
        let start = out.len() as u64;
        let sizes = (0..d.len() / BLOCK).map(|_| put(&mut out)).collect();
        files.push((start, sizes, place, d.len()));
    }
    let mut fragments = Table::default();
    let groups = ends.len().div_ceil(BLOCK) as u32;
    for _ in 0..groups {
        let start = out.len() as u64;
        let size = put(&mut out);
        fragments.put(&[&start.to_le_bytes()[..], &size.to_le_bytes(), &[0; 4]].concat());
    }
    let mut image = Image { out, time, entries: Table::default(), folders: Table::default(), files: files.into_iter() };
    root.mode = 0o755;
    image.entry(&mut root, many + 1);
    let Image { mut out, entries, folders, .. } = image;
    let entries = entries.end(&mut out);
    let folders = folders.end(&mut out);
    let fragments = fragments.end_listed(&mut out);
    let mut owners = Table::default();
    owners.put(&0u32.to_le_bytes());
    let owners = owners.end_listed(&mut out);

    let shorts = |all: &[u16]| all.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let longs = |all: &[u64]| all.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let head = [
        [0x7371_7368, many, time, BLOCK as u32, groups].map(u32::to_le_bytes).concat(),
        // Zstandard; nothing besides the files; owned by one; version 4.0.
        shorts(&[6, BLOCK.ilog2() as u16, 0x200, 1, 4, 0]),
        longs(&[(root.at.0 as u64) << 16 | root.at.1 as u64, out.len() as u64, owners, u64::MAX]),
        longs(&[entries, folders, fragments, u64::MAX]),
    ];
    out[..96].copy_from_slice(&head.concat());
    // Whole pages, for who puts it in one of its own.
    out.resize(out.len().next_multiple_of(4096), 0);
    Ok(out)
}
