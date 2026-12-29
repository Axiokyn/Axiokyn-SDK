// SPDX-License-Identifier: GPL-3.0-or-later
//! Panics from reading untrusted files are caught where the file is read
//! (a damaged file is an error, not a crash); any other panic is a bug and
//! ends the app.
//!
//! `catch` marks the thread while it runs; the panic hook ([`install`]) asks
//! `catching()` and aborts when the panic happened outside one. Without the
//! hook (tests), panics unwind as usual.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Runs `f`, which reads data from a file; a panic in it comes back as Err.
pub fn catch<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    DEPTH.with(|d| d.set(d.get() + 1));
    let r = catch_unwind(AssertUnwindSafe(f));
    DEPTH.with(|d| d.set(d.get() - 1));
    r
}

/// This thread is inside `catch`: a panic now is caught there.
pub fn catching() -> bool {
    DEPTH.with(|d| d.get() > 0)
}

/// The panic's message, for an error text.
pub fn message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_owned())
}

/// The app's panic hook, set first thing: one inside [`catch`] is only told;
/// any other ends the app rather than leaving it running with a dead thread.
pub fn install() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if catching() {
            eprintln!("{}: damaged file: {info}", crate::app::app().binary);
        } else {
            default_hook(info);
            std::process::abort();
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_the_thread_while_it_runs() {
        assert!(!catching());
        assert!(catch(catching).unwrap());
        assert!(!catching());
        let r = catch(|| -> u32 { panic!("damaged") });
        assert_eq!(message(r.unwrap_err().as_ref()), "damaged");
        assert!(!catching(), "back to 0 after a panic");
    }
}
