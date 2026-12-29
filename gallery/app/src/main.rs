// SPDX-License-Identifier: GPL-3.0-or-later
//! The gallery: the kit in use. An app is this and its design.

#![cfg_attr(windows, windows_subsystem = "windows")]

use gallery_ui::kit::gui::Handle;
use gallery_ui::kit::{self, AppInfo, FileRequest, Item, Kit, Menu, Question, tr, tray_menu, trf};
use gallery_ui::{Document, Gallery, Icons};

static APP: AppInfo = AppInfo {
    id: "com.axiokyn.Gallery",
    name: "Axiokyn Gallery",
    wordmark: ("Gall", "ery"),
    binary: "axiokyn-gallery",
    version: env!("CARGO_PKG_VERSION"),
    summary: "Every piece of the Axiokyn SDK in one window.",
    website: "https://axiokyn.com",
    license: "GPL-3.0-or-later",
    icons: kit::app_icons!("../../packaging/icons/png"),
    defaults: &[
        ("example/switch", "true"),
        ("example/side", "left"),
        ("example/quality", "medium"),
        ("example/amount", "60"),
        ("example/copies", "2"),
    ],
    ..AppInfo::NONE
};

fn main() -> kit::Result {
    kit::run(&APP, |kit| {
        let window = kit.window();
        let gallery = window.global::<Gallery>();
        gallery.on_searched(|text| kit::here(|kit| fill(kit, &text)));
        gallery.on_bar_clicked(|id| kit::here(|kit| bar(kit, &id)));
        gallery.on_opened(|id| kit::here(|kit| kit.message(&trf("Gallery", "{0} opened", &[&name(&id)]))));
        gallery.on_example(|what| kit::here(|kit| example(kit, &what)));
        fill(kit, "");

        kit.on_menu("more", |kit, _| {
            let icons = kit.window().global::<Icons>();
            let sizes = Menu::new().add(Item::check(tr("Gallery", "Small"), false, |_| {})).add(Item::check(
                tr("Gallery", "Large"),
                true,
                |_| {},
            ));
            Menu::new()
                .add(Item::new(tr("Gallery", "New"), |kit| bar(kit, "new")).icon(icons.get_plus()).hint("Ctrl+N"))
                .add(
                    Item::new(tr("Gallery", "Copy"), |kit| kit.message(&tr("Gallery", "Copied")))
                        .icon(icons.get_copy())
                        .hint("Ctrl+C"),
                )
                .add(Item::new(tr("Gallery", "Paste"), |_| {}).enabled(false))
                .line()
                .add(Item::menu(tr("Gallery", "Size"), sizes))
                .add(Item::check(
                    tr("Gallery", "Show the notices"),
                    kit.window().global::<Gallery>().get_notices(),
                    |kit| {
                        let gallery = kit.window().global::<Gallery>();
                        gallery.set_notices(!gallery.get_notices());
                    },
                ))
                .line()
                .add(Item::new(tr("Gallery", "Delete"), |kit| delete(kit, "")).icon(icons.get_trash()).danger())
        });
        kit.on_menu("item", |_, id| {
            let (open, gone) = (name(id), name(id));
            Menu::new()
                .add(Item::new(tr("Gallery", "Open"), move |kit| kit.message(&trf("Gallery", "{0} opened", &[&open]))))
                .line()
                .add(Item::new(tr("Gallery", "Delete"), move |kit| delete(kit, &gone)).danger())
        });
        kit.on_files(&tr("Gallery", "Drop them to see their names"), files);
        kit.tray(vec![tray_menu::Entry::item("new", tr("Gallery", "New"))], |kit, id| {
            kit.raise();
            bar(kit, id);
        });
    })
}

fn name(id: &str) -> String {
    trf("Gallery", "Document {0}", &[id])
}

/// The rows whose name has what is looked for.
fn fill(kit: &Kit, search: &str) {
    let wanted = search.trim().to_lowercase();
    let all = (1..=500).map(|n| Document {
        id: n.to_string().into(),
        name: name(&n.to_string()).into(),
        detail: trf("Gallery", "Changed {0} days ago", &[&(n * 7 % 90 + 2).to_string()]).into(),
        size: format!("{} KB", n * 37 % 900 + 12).into(),
    });
    let rows: Vec<Document> = all.filter(|r| r.name.to_lowercase().contains(&wanted)).collect();
    let gallery = kit.window().global::<Gallery>();
    gallery.set_status(trf("Gallery", "{0} documents", &[&rows.len().to_string()]).into());
    gallery.set_items(kit::rows(rows));
}

fn bar(kit: &Kit, id: &str) {
    match id {
        "new" => example(kit, "name"),
        _ => kit.message(&tr("Gallery", "Nothing to undo")),
    }
}

fn delete(kit: &Kit, name: &str) {
    let title = if name.is_empty() { tr("Gallery", "Delete it?") } else { trf("Gallery", "Delete {0}?", &[name]) };
    let question = Question {
        title,
        text: tr("Gallery", "This cannot be undone. (Here it does nothing.)"),
        accept: tr("Gallery", "Delete"),
        danger: true,
        ..Question::default()
    };
    kit.confirm(question, |kit| kit.message(&tr("Gallery", "Deleted")));
}

fn files(kit: &Kit, paths: Vec<String>) {
    kit.alert(&tr("Gallery", "The files"), &paths.join("\n"));
}

fn example(kit: &Kit, what: &str) {
    match what {
        "name" => {
            let question = Question {
                title: tr("Gallery", "New document"),
                placeholder: tr("Gallery", "Title"),
                accept: tr("Gallery", "Create"),
                ..Question::default()
            };
            kit.ask_name(question, |kit, name| kit.message(&trf("Gallery", "{0} made", &[name])));
        }
        "confirm" => delete(kit, ""),
        "alert" => kit.alert(&tr("Gallery", "The disk is full"), &tr("Gallery", "Free some space and try again.")),
        "message" => kit.message(&tr("Gallery", "Saved")),
        "notify" => kit.notify("Axiokyn Gallery", &tr("Gallery", "The export is done")),
        _ => {
            let request =
                FileRequest { title: tr("Gallery", "Choose some files"), multiple: true, ..FileRequest::default() };
            kit.choose_files(request, files);
        }
    }
}
