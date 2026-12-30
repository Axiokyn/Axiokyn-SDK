// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures of the disk, read by a few threads that end when there are no
//! more.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gui::image::Pixels;

type Done = Box<dyn FnOnce(Option<Pixels>) + Send>;

struct Queue {
    waiting: Vec<(PathBuf, [u32; 2], Done)>,
    threads: usize,
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue { waiting: Vec::new(), threads: 0 });

/// Larger than any photograph.
const MOST_BYTES: u64 = 1 << 29;

/// The last one asked for is the first one read. `done` is called on one of
/// the threads.
pub fn read(path: PathBuf, most: [u32; 2], done: impl FnOnce(Option<Pixels>) + Send + 'static) {
    let at_once = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4));
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    queue.waiting.push((path, most, Box::new(done)));
    if queue.threads < at_once {
        let made = std::thread::Builder::new().name("pictures".into()).spawn(work);
        queue.threads += made.is_ok() as usize;
    }
}

fn work() {
    loop {
        let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let Some((path, most, done)) = queue.waiting.pop() else {
            queue.threads -= 1;
            return;
        };
        drop(queue);
        done(crate::panic_guard::catch(|| now(&path, most)).ok().flatten());
    }
}

/// The same, here and now.
pub fn now(path: &Path, most: [u32; 2]) -> Option<Pixels> {
    if std::fs::metadata(path).ok()?.len() > MOST_BYTES {
        return None;
    }
    Pixels::read(&std::fs::read(path).ok()?, Some(most))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn many_at_once() {
        let folder = std::env::temp_dir().join(format!("axiokyn-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (tx, rx) = mpsc::channel();
        for i in 1..30u32 {
            let path = folder.join(format!("{i}.png"));
            std::fs::write(&path, axiokyn_base::png::write(i, 10, &vec![255; i as usize * 40])).unwrap();
            let tx = tx.clone();
            read(path, [20, 20], move |p| tx.send((i, p.map(|p| p.width()))).unwrap());
        }
        read(folder.join("none.png"), [20, 20], move |p| tx.send((0, p.map(|p| p.width()))).unwrap());
        let mut all: Vec<_> = rx.iter().collect();
        all.sort();
        assert_eq!(all[0], (0, None));
        assert!(all.len() == 30 && all[1..].iter().all(|(i, w)| *w == Some((*i).min(20))));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
