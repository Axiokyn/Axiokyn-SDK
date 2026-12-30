// SPDX-License-Identifier: GPL-3.0-or-later
//! What every Axiokyn desktop app has under its window: who it is
//! ([`app`]), its settings, its languages, its fonts and colours, and its
//! part of the desktop (tray, one instance, file dialogs, links).
//!
//! This crate knows nothing of an app's design. What joins both, `kit::run`,
//! is `glue/`, compiled inside each app's interface crate (crates/kit-build).

#![deny(rustdoc::broken_intra_doc_links)]

extern crate axiokyn_gui as gui;

pub mod app;
pub mod columns;
pub mod curve;
pub mod desktop;
pub mod dropped;
pub mod file_dialog;
pub mod fonts;
pub mod geometry;
mod hinted_advances;
pub mod i18n;
pub mod keys;
pub mod look;
pub mod metrics;
pub mod paint;
pub mod panic_guard;
pub mod paths;
pub mod picks;
pub mod pictures;
pub mod screenshot;
pub mod settings;
pub mod startup;
pub mod watch;
pub mod window_drag;

pub use app::AppInfo;
pub use axiokyn_base as base;
pub use settings::Settings;
