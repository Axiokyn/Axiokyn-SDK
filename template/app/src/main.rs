// SPDX-License-Identifier: GPL-3.0-or-later
//! @NAME@: @SUMMARY@

#![cfg_attr(windows, windows_subsystem = "windows")]

use @LIB@_ui::App;
use @LIB@_ui::kit::gui::Handle;
use @LIB@_ui::kit::{self, AppInfo, Item, Menu, Question, tr, trf};

static APP: AppInfo = AppInfo {
    id: "@ID@",
    name: "@NAME@",
    wordmark: ("@MARK1@", "@MARK2@"),
    binary: "@BIN@",
    version: env!("CARGO_PKG_VERSION"),
    summary: "@SUMMARY@",
    website: "https://axiokyn.com",
    license: "GPL-3.0-or-later",
    icons: kit::app_icons!("../../packaging/icons/png"),
    // What each setting is until someone changes it, by its key; the kit's
    // too: ("appearance/skin", "Axiokyn Light").
    defaults: &[],
    ..AppInfo::NONE
};

fn main() -> kit::Result {
    kit::run(&APP, |kit| {
        let app = kit.window().global::<App>();
        app.on_add(|| kit::here(add));

        kit.on_menu("more", |_, _| Menu::new().add(Item::new(tr("Main", "Add…"), add).hint("Ctrl+N")));
    })
}

/// Asks for a name and puts it in the list.
fn add(kit: &kit::Kit) {
    let question = Question {
        title: tr("Main", "What is it called?"),
        accept: tr("Main", "Add"),
        ..Question::default()
    };
    kit.ask_name(question, |kit, name| {
        let app = kit.window().global::<App>();
        let mut names: Vec<_> = kit::items(&app.get_names());
        names.push(name.into());
        app.set_names(kit::rows(names));
        kit.message(&trf("Main", "{0} added", &[name]));
    });
}
