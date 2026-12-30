// SPDX-License-Identifier: GPL-3.0-or-later
//! The gallery: the kit in use. An app is this and its design.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use gallery_ui::kit::gui::Handle;
use gallery_ui::kit::{self, AppInfo, Edge, FileRequest, Item, Kit, Menu, Question, Stuck, tr, tray_menu, trf};
use gallery_ui::{Document, Gallery, GridTile, Icons, PillItem, PlayerBar, TableCell, TableRow, Theme};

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
    autostart: true,
    ..AppInfo::NONE
};

fn main() -> kit::Result {
    kit::run(&APP, |kit| {
        let window = kit.window();
        let gallery = window.global::<Gallery>();
        gallery.on_searched(|text| kit::here(|kit| fill(kit, &text)));
        gallery.on_bar_clicked(|id| kit::here(|kit| bar(kit, &id)));
        gallery.on_example(|what| kit::here(|kit| example(kit, &what)));
        lists(kit);
        more(kit);
        plays(kit);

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
        // A right click picks the row first: the menu is about what is picked.
        for (menu, pane) in [("item", "documents"), ("file", "files")] {
            kit.on_menu(menu, move |kit, _| {
                let one = kit.pane(pane).picked().len() == 1;
                Menu::new()
                    .add(
                        Item::new(tr("Gallery", "Open"), |kit| kit.message(&tr("Gallery", "Opened")))
                            .hint(tr("Gallery", "Enter"))
                            .enabled(one),
                    )
                    .line()
                    .add(Item::new(tr("Gallery", "Delete"), |kit| delete(kit, "")).danger())
            });
        }
        kit.on_files(&tr("Gallery", "Drop them to see their names"), files);
        kit.shortcut("new", tr("Gallery", "New document"), "Ctrl+Alt+Shift+N", |kit| {
            kit.raise();
            bar(kit, "new");
        });
        kit.tray(vec![tray_menu::Entry::item("new", tr("Gallery", "New"))], |kit, id| {
            kit.raise();
            bar(kit, id);
        });
    })
}

fn name(id: &str) -> String {
    trf("Gallery", "Document {0}", &[id])
}

thread_local! {
    /// The numbers of the documents of the page of lists, in their order.
    static DOCUMENTS: RefCell<Vec<u32>> = RefCell::new((1..=500).collect());
    static ALBUMS: RefCell<Vec<u32>> = RefCell::new((1..=60).collect());
}

/// What is done in the lists with a name.
fn lists(kit: &Kit) {
    fill(kit, "");
    let documents = kit.pane("documents");
    documents.names(|kit, row| kit::items(&kit.window().global::<Gallery>().get_items())[row].name.to_string());
    documents.on_open(|kit, _| kit.message(&tr("Gallery", "Opened")));
    documents.on_delete(|kit, _| delete(kit, ""));
    documents.on_pick(status);
    documents.on_move(|kit, rows, to| {
        DOCUMENTS.with(|d| kit::reorder(&mut d.borrow_mut(), rows, to));
        fill(kit, "");
    });
    // A document that is taken out of the window is a text file.
    documents.on_drag_out(|kit, rows| {
        let folder = kit::paths::cache_dir().join("documents");
        let all = kit::items(&kit.window().global::<Gallery>().get_items());
        let write = |row: &usize| {
            let path = folder.join(format!("{}.txt", all[*row].name));
            kit::paths::write_whole(&path, all[*row].detail.as_bytes()).ok().map(|()| path)
        };
        rows.iter().filter_map(write).collect()
    });
    documents.on_drop(|kit, rows, onto| {
        kit.message(&trf("Gallery", "{0} rows let go on {1}", &[&rows.len().to_string(), onto]));
    });

    // The rows of the table are made as they come into sight.
    kit.pane("files").on_sort("name", |kit, by, down| {
        let mut all: Vec<u32> = (0..20_000).collect();
        match by {
            "size" => all.sort_by_key(|n| size(*n)),
            "kind" | "state" => all.sort_by_key(|n| n % 3),
            "changed" => all.sort_by_key(|n| days(*n)),
            _ => {}
        }
        if down {
            all.reverse();
        }
        let window = kit.window();
        let (icons, theme) = (window.global::<Icons>(), window.global::<Theme>());
        let kinds = [
            (tr("Gallery", "Document"), icons.get_file()),
            (tr("Gallery", "Image"), icons.get_image()),
            (tr("Gallery", "Folder"), icons.get_folder()),
        ];
        let states = [
            (tr("Gallery", "Done"), theme.get_good()),
            (tr("Gallery", "Careful"), theme.get_warn()),
            (String::new(), Default::default()),
        ];
        let make = move |row: usize| {
            let n = all[row];
            let (kind, icon) = kinds[n as usize % 3].clone();
            let (state, tone) = states[n as usize % 3].clone();
            TableRow::new([
                TableCell::new(name(&(n + 1).to_string())).icon(icon),
                TableCell::new(kind),
                TableCell::new(state).badge().tone(tone),
                TableCell::new(format!("{} KB", size(n))),
                TableCell::new(trf("Gallery", "{0} days ago", &[&days(n).to_string()])),
                TableCell::new("/home"),
            ])
        };
        window.global::<Gallery>().set_files(kit::rows_made(20_000, make));
    });
    kit.pane("files").on_open(|kit, _| kit.message(&tr("Gallery", "Opened")));

    albums(kit);
    kit.pane("albums")
        .names(|kit, row| kit::items(&kit.window().global::<Gallery>().get_albums())[row].text.to_string());
    kit.pane("albums").on_open(|kit, _| kit.message(&tr("Gallery", "Opened")));
    kit.pane("albums").on_move(|kit, rows, to| {
        ALBUMS.with(|a| kit::reorder(&mut a.borrow_mut(), rows, to));
        albums(kit);
    });
}

/// The page of graphs and panels.
fn more(kit: &Kit) {
    let gallery = kit.window().global::<Gallery>();
    let load = |i: i32| {
        let t = i as f32;
        (38.0 + 22.0 * (t * 0.21).sin() + 14.0 * (t * 0.57).cos() + 9.0 * (t * 1.9).sin()).clamp(0.0, 100.0)
    };
    gallery.set_load(kit::rows((0..=60).map(load).collect()));
    let pill = |text: String, value: &str, count: &str, on| PillItem {
        text: text.into(),
        value: value.into(),
        count: count.into(),
        on,
        ..PillItem::default()
    };
    gallery.set_shown(kit::rows(vec![
        pill(tr("Gallery", "Documents"), "documents", "214", true),
        pill(tr("Gallery", "Images"), "images", "96", false),
        pill(tr("Gallery", "Folders"), "folders", "12", true),
    ]));
    gallery.on_pill(|value, on| {
        kit::here(|kit| {
            let gallery = kit.window().global::<Gallery>();
            let mut all = kit::items(&gallery.get_shown());
            all.iter_mut().filter(|p| p.value == value).for_each(|p| p.on = on);
            gallery.set_shown(kit::rows(all));
        })
    });
}

thread_local! {
    /// The picture of the page of the desktop, and what hears that it is
    /// another one.
    static PICTURE: RefCell<Option<(PathBuf, Option<kit::Watch>)>> = const { RefCell::new(None) };
    static SONG: Cell<(u32, bool)> = const { Cell::new((1, false)) };
}

fn open_picture(kit: &Kit, path: PathBuf) {
    let gallery = kit.window().global::<Gallery>();
    gallery.set_picture_name(path.file_name().unwrap_or_default().to_string_lossy().as_ref().into());
    show_picture(&path);
    let watch = kit::watch(&path, false, |_, _| PICTURE.with(|p| p.borrow().iter().for_each(|(p, _)| show_picture(p))));
    PICTURE.set(Some((path, watch.ok())));
}

fn show_picture(path: &Path) {
    kit::read_picture(path, [320, 200], |kit, picture| kit.window().global::<Gallery>().set_picture(picture));
}

thread_local! {
    static BAR: RefCell<Option<PlayerBar>> = const { RefCell::new(None) };
}

/// The bar of the player, where the page says.
fn bar_on_edge(kit: &Kit) {
    let gallery = kit.window().global::<Gallery>();
    if !gallery.get_edge_shown() {
        return BAR.with(|b| b.borrow().iter().for_each(|b| _ = b.hide()));
    }
    if BAR.with(|b| b.borrow().is_none()) {
        let Ok(bar) = PlayerBar::new() else { return };
        kit.attach(&bar, "bar");
        bar.global::<Gallery>().on_player(|what| kit::here(|kit| player(kit, &what)));
        BAR.set(Some(bar));
        play(kit, |now| now);
    }
    let edge = match gallery.get_edge().as_str() {
        "bottom" => Edge::Bottom,
        "left" => Edge::Left,
        "right" => Edge::Right,
        _ => Edge::Top,
    };
    BAR.with(|b| {
        for bar in b.borrow().iter() {
            bar.global::<Gallery>().set_edge(gallery.get_edge());
            let (along, reserves) = (gallery.get_edge_along(), gallery.get_edge_reserves());
            let shown = kit.show_on_edge(bar, Stuck { edge, along, reserves, keys: false, ..Stuck::default() });
            shown.unwrap_or_else(|e| eprintln!("the bar: {e}"));
        }
    });
}

/// The player that plays nothing: the desktop's panel and the media keys.
fn plays(kit: &Kit) {
    use kit::media::Command;
    kit.on_media(|kit, command| match command {
        Command::Play => play(kit, |(song, _)| (song, true)),
        Command::Pause | Command::Stop => play(kit, |(song, _)| (song, false)),
        Command::Toggle => play(kit, |(song, on)| (song, !on)),
        Command::Next => play(kit, |(song, on)| (song % 9 + 1, on)),
        Command::Previous => play(kit, |(song, on)| ((song + 7) % 9 + 1, on)),
        _ => {}
    });
    kit.window().global::<Gallery>().set_song(song(SONG.get().0).into());
    kit.window().global::<Gallery>().on_player(|what| {
        kit::here(|kit| player(kit, &what));
    });
}

fn player(kit: &Kit, what: &str) {
    match what {
        "next" => play(kit, |(song, on)| (song % 9 + 1, on)),
        "previous" => play(kit, |(song, on)| ((song + 7) % 9 + 1, on)),
        _ => play(kit, |(song, on)| (song, !on)),
    }
}

fn song(n: u32) -> String {
    trf("Gallery", "Song {0}", &[&n.to_string()])
}

fn play(kit: &Kit, change: impl Fn((u32, bool)) -> (u32, bool)) {
    use kit::media::{Playing, State};
    let (n, on) = change(SONG.get());
    SONG.set((n, on));
    let show = |gallery: Gallery| {
        gallery.set_song(song(n).into());
        gallery.set_playing(on);
    };
    show(kit.window().global());
    BAR.with(|b| b.borrow().iter().for_each(|b| show(b.global())));
    kit.now_playing(Some(Playing {
        state: if on { State::Playing } else { State::Paused },
        title: song(n),
        artist: "Axiokyn".into(),
        number: n,
        next: true,
        previous: true,
        ..Playing::default()
    }));
}

fn size(n: u32) -> u32 {
    n * 37 % 900 + 12
}

fn days(n: u32) -> u32 {
    n * 7 % 90 + 2
}

fn albums(kit: &Kit) {
    let icon = kit.window().global::<Icons>().get_image();
    let tile = |n: &u32| {
        let tile = GridTile::new(trf("Gallery", "Album {0}", &[&n.to_string()]), format!("{}", 1970 + n * 7 % 55));
        tile.icon(icon.clone()).badge(if n % 5 == 0 { "24" } else { "" })
    };
    let tiles = ALBUMS.with(|a| a.borrow().iter().map(tile).collect());
    kit.window().global::<Gallery>().set_albums(kit::rows(tiles));
}

/// The rows whose name has what is looked for.
fn fill(kit: &Kit, search: &str) {
    let wanted = search.trim().to_lowercase();
    let row = |n: &u32| Document {
        id: n.to_string().into(),
        name: name(&n.to_string()).into(),
        detail: trf("Gallery", "Changed {0} days ago", &[&days(*n).to_string()]).into(),
        size: format!("{} KB", size(*n)).into(),
    };
    let has = |d: &Document| d.name.to_lowercase().contains(&wanted);
    let rows: Vec<Document> = DOCUMENTS.with(|d| d.borrow().iter().map(row).filter(has).collect());
    kit.window().global::<Gallery>().set_items(kit::rows(rows));
    // They are others.
    kit.pane("documents").pick(&[]);
    status(kit);
}

fn status(kit: &Kit) {
    let gallery = kit.window().global::<Gallery>();
    let (all, picked) = (kit::items(&gallery.get_items()).len().to_string(), kit.pane("documents").picked().len());
    gallery.set_status(match picked {
        0 => trf("Gallery", "{0} documents", &[&all]).into(),
        n => trf("Gallery", "{0} of {1} picked", &[&n.to_string(), &all]).into(),
    });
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
    // On the page of the picture, that is what it is.
    if let ([path], true) = (paths.as_slice(), kit.page() == "desktop") {
        return open_picture(kit, PathBuf::from(path));
    }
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
        "picture" => {
            let request = FileRequest { title: tr("Gallery", "Open a picture"), ..FileRequest::default() };
            kit.choose_files(request, |kit, paths| open_picture(kit, PathBuf::from(&paths[0])));
        }
        "bar" => bar_on_edge(kit),
        "take-picture" => {
            let path = PICTURE.with(|p| p.borrow().iter().map(|(p, _)| p.clone()).collect());
            kit.drag_files(path, |kit, taken| {
                kit.message(&if taken { tr("Gallery", "Somebody took it") } else { tr("Gallery", "Nobody took it") });
            });
        }
        "notify" => kit.notify("Axiokyn Gallery", &tr("Gallery", "The export is done")),
        _ => {
            let request =
                FileRequest { title: tr("Gallery", "Choose some files"), multiple: true, ..FileRequest::default() };
            kit.choose_files(request, files);
        }
    }
}
