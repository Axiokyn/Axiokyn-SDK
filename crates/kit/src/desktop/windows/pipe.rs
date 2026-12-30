// SPDX-License-Identifier: GPL-3.0-or-later
//! What D-Bus is for one instance only (instance.rs), on Windows: a named
//! pipe. The first one has it; a later one writes in it what it was asked
//! for, a line each, and ends.

use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axiokyn_base::win::{Handle, P, error, wide};

use crate::desktop::instance::{Asked, Request};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        how: u32,
        kind: u32,
        most: u32,
        out: u32,
        inside: u32,
        ms: u32,
        safety: P,
    ) -> P;
    fn ConnectNamedPipe(pipe: P, later: P) -> i32;
    fn WaitNamedPipeW(name: *const u16, ms: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, safety: P, how: u32, flags: u32, like: P) -> P;
    fn ReadFile(file: P, to: *mut u8, size: u32, read: *mut u32, later: P) -> i32;
    fn WriteFile(file: P, from: *const u8, size: u32, written: *mut u32, later: P) -> i32;
    fn FlushFileBuffers(file: P) -> i32;
    fn CreateMutexW(safety: P, own: i32, name: *const u16) -> P;
    fn GetLastError() -> u32;
    fn GetNamedPipeServerProcessId(pipe: P, id: *mut u32) -> i32;
    fn ProcessIdToSessionId(process: u32, session: *mut u32) -> i32;
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn AllowSetForegroundWindow(process: u32) -> i32;
}

fn session(process: u32) -> Option<u32> {
    let mut s = 0;
    // SAFETY: it writes a number.
    (unsafe { ProcessIdToSessionId(process, &mut s) } != 0).then_some(s)
}

/// One for each app, person and session: all of them see each other's names.
fn name(id: &str) -> Vec<u16> {
    let who = std::env::var("USERNAME").unwrap_or_default().replace('\\', "_");
    wide(format!(r"\\.\pipe\{id}-{}-{who}", session(std::process::id()).unwrap_or(0)))
}

/// What is asked for, a line each; none has a line break.
fn write(asked: &Request) -> String {
    match asked {
        Request::Activate => "activate\n".into(),
        Request::Open(files) => files.iter().map(|f| format!("open {f}\n")).collect(),
        Request::Action(name) => format!("action {name}\n"),
    }
}
fn read(text: &str) -> Option<Request> {
    // The last one is whole, or it did not all come.
    let lines: Vec<&str> = text.strip_suffix('\n')?.split('\n').collect();
    if let Some(name) = lines[0].strip_prefix("action ") {
        return Some(Request::Action(name.into()));
    }
    let files: Vec<String> = lines.iter().filter_map(|l| l.strip_prefix("open ")).map(str::to_owned).collect();
    match files.is_empty() {
        true => (lines == ["activate"]).then_some(Request::Activate),
        false => Some(Request::Open(files)),
    }
}

/// Whoever makes it is the first one in this session.
fn first(id: &str) -> Option<Handle> {
    const THERE_WAS_ONE: u32 = 183;
    // SAFETY: the name ends in zero.
    unsafe {
        let it = Handle::new(CreateMutexW(null_mut(), 0, wide(format!(r"Local\{id}")).as_ptr()));
        it.filter(|_| GetLastError() != THERE_WAS_ONE)
    }
}

/// The pipe, held while it lives.
pub struct Server {
    _first: Handle,
    name: Vec<u16>,
    over: Arc<AtomicBool>,
}

/// One end of it. The first fails if another program has the name.
fn open(name: &[u16], first: bool) -> Option<Handle> {
    const IN: u32 = 1;
    const FIRST: u32 = 0x8_0000;
    const NOT_FROM_OTHER_MACHINES: u32 = 8;
    const MANY: u32 = 255;
    const ROOM: u32 = 1 << 16;
    let how = IN | if first { FIRST } else { 0 };
    // SAFETY: the name ends in zero. With nothing said, only this person
    // (and who administers the machine) can write in it.
    Handle::new(unsafe { CreateNamedPipeW(name.as_ptr(), how, NOT_FROM_OTHER_MACHINES, MANY, 0, ROOM, 0, null_mut()) })
}

/// All that the other end writes until it closes, up to a megabyte.
fn receive(pipe: &Handle) -> Vec<u8> {
    let mut all = Vec::new();
    let mut part = [0u8; 4096];
    while all.len() < 1 << 20 {
        let mut n = 0;
        // SAFETY: no more than there is room for.
        if unsafe { ReadFile(pipe.0, part.as_mut_ptr(), part.len() as u32, &mut n, null_mut()) } == 0 || n == 0 {
            break;
        }
        all.extend_from_slice(&part[..n as usize]);
    }
    all
}

impl Server {
    /// Nothing if there is one already. `came` is called on its thread.
    pub fn new(id: &str, came: impl Fn(Asked) + Send + 'static) -> Option<Server> {
        const ALREADY: u32 = 535;
        let _first = first(id)?;
        let name = name(id);
        let mut pipe = open(&name, true)?;
        let over = Arc::new(AtomicBool::new(false));
        let (its, stop) = (name.clone(), over.clone());
        let serve = move || {
            loop {
                // SAFETY: the pipe is open.
                let there = unsafe { ConnectNamedPipe(pipe.0, null_mut()) != 0 || GetLastError() == ALREADY };
                if stop.load(Ordering::Acquire) {
                    return;
                }
                // The next one before this one closes: the name is never free
                // for somebody else.
                let Some(next) = open(&its, false) else { return };
                let all = if there { receive(&pipe) } else { Vec::new() };
                pipe = next;
                if let Some(request) = std::str::from_utf8(&all).ok().and_then(read) {
                    came(Asked { request, token: None });
                }
            }
        };
        std::thread::Builder::new().name("instance".into()).spawn(serve).ok()?;
        Some(Server { _first, name, over })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        // It waits for somebody: this.
        drop(reach(&self.name));
    }
}

/// The end to write in.
fn reach(name: &[u16]) -> Result<Handle, String> {
    const WRITE: u32 = 0x4000_0000;
    const THERE: u32 = 3;
    /// Whoever has it may know who this is, and not do things as this.
    const ONLY_WHO: u32 = 0x10_0000 | 0x1_0000;
    const BUSY: u32 = 231;
    for _ in 0..3 {
        // SAFETY: the name ends in zero.
        let pipe = unsafe { CreateFileW(name.as_ptr(), WRITE, 0, null_mut(), THERE, ONLY_WHO, null_mut()) };
        if let Some(pipe) = Handle::new(pipe) {
            return Ok(pipe);
        }
        // SAFETY: as above.
        unsafe {
            if GetLastError() != BUSY {
                break;
            }
            // Another one is writing.
            WaitNamedPipeW(name.as_ptr(), 2000);
        }
    }
    Err(error())
}

/// Hands it to the one that is open; it is back once that one read it.
pub fn forward(id: &str, asked: &Request) -> Result<(), String> {
    let pipe = reach(&name(id))?;
    let mut process = 0;
    // SAFETY: it writes a number.
    let known = unsafe { GetNamedPipeServerProcessId(pipe.0, &mut process) } != 0;
    if !known || session(process) != session(std::process::id()) {
        return Err("it is of another session".into());
    }
    let text = write(asked);
    let mut rest = text.as_bytes();
    // SAFETY: the pipe is open, and no more is read than there is. That
    // program shows its window: this one, which the person just started, is
    // who may let it.
    unsafe {
        AllowSetForegroundWindow(process);
        while !rest.is_empty() {
            let mut n = 0;
            if WriteFile(pipe.0, rest.as_ptr(), rest.len() as u32, &mut n, null_mut()) == 0 || n == 0 {
                return Err(error());
            }
            rest = &rest[n as usize..];
        }
        if FlushFileBuffers(pipe.0) == 0 { Err(error()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn one_after_another() {
        let id = format!("com.axiokyn.Test{}", std::process::id());
        let all = [
            Request::Activate,
            Request::Open(vec!["C:/a b/ñ.txt".into(), "C:/activate".into()]),
            Request::Action("new list".into()),
        ];
        assert!(forward(&id, &all[0]).is_err(), "nobody there");
        let (tx, rx) = mpsc::channel();
        let server = Server::new(&id, move |a| tx.send(a.request).unwrap()).unwrap();
        assert!(Server::new(&id, |_| ()).is_none(), "one only");
        for request in &all {
            forward(&id, request).unwrap();
            assert_eq!(rx.recv().as_ref(), Ok(request));
        }
        drop(server);
        // It ended, and the name is free (in a moment).
        assert!(rx.recv().is_err());
        let again = || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            Server::new(&id, |_| ())
        };
        assert!((0..50).find_map(|_| again()).is_some());
    }

    #[test]
    fn half_of_it_is_nothing() {
        assert_eq!(read("open C:/a\nopen C:/b"), None);
        assert_eq!(read(""), None);
        assert_eq!(read("dance\n"), None);
        assert_eq!(read(&write(&Request::Open(vec!["C:/a".into()]))), Some(Request::Open(vec!["C:/a".into()])));
    }
}
