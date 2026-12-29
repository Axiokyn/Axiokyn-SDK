# How to make an app

[← Back](../README.md)

    tools/new-app.py Notekyn "Notes that are easy to find again" \
        --es "Notas fáciles de volver a encontrar"
    cd ../Notekyn
    cargo run

The first build takes some two minutes; after a change to the design or the
code, seconds. `--folder` puts it elsewhere, `--id` gives it another id than
`com.axiokyn.Notekyn`, and `--mark Note,kyn` splits its name in two tones.

## What is where

| | |
|---|---|
| `app/src/main.rs` | Who the app is (`APP`) and what it does |
| `ui/ui/main.ui` | Its window, `MainWindow` |
| `ui/ui/state.ui` | What the window and Rust tell one another |
| `i18n/es.po` | Its texts in Spanish; one file for each language |
| `packaging/` | The desktop entry, the AppStream file, the icon |
| `tools/sdk` | Runs a tool of the SDK on this app |

The app depends on its `-ui` crate alone. There, `kit` is the SDK and
`kit::gui` the engine.

## The window

`AppWindow` is the whole frame. The app says its pages and what each one has:

```
import { AppWindow, Shell, Icons, ScrollPage, Card } from "@kit";
import { App } from "state.ui";

export { App }

export component MainWindow is AppWindow {
    nav: [
        { id: "home", text: @say("Main" => "Home"), icon: Icons.home },
        { id: "notes", text: @say("Main" => "Notes"), icon: Icons.file, badge: App.notes.length },
    ];
    if Shell.page == "home": ScrollPage {
        Card { title: @say("Main" => "Today"); icon: Icons.calendar; }
    }
    if Shell.page == "notes": NotesPage { }
}
```

Without `nav` there is no side panel and the page takes the whole window (the
gear goes to the top bar). All its properties, and all the pieces to put in
it, are in [components.md](components.md); the language, in [gui.md](gui.md).

Every window answers to Ctrl+, (Settings) and Ctrl+Q (quit), and the app's to
Ctrl+F when it is `searchable`. The app's own shortcuts go in `typed`:

```
typed(e) => {
    if (e.modifiers.control && (e.text == "n" || e.text == "N")) {
        App.add();
        return accept;
    }
    reject
}
```

## The design and Rust

A global in `state.ui` is what they share. `given` is what Rust fills,
`shared` what both change, and the callbacks what the window asks for:

```
export struct Note { id: string, title: string }

export global App {
    given <[Note]> notes;
    shared <string> chosen;
    callback open(string);
}
```

```rust
fn main() -> kit::Result {
    kit::run(&APP, |kit| {
        let app = kit.window().global::<App>();
        app.set_notes(kit::rows(load()));
        app.on_open(|id| kit::here(|kit| open(kit, &id)));
    })
}
```

`kit::run` makes the window and calls this once, before showing it. `Kit` is
the app while it runs, and three functions reach it from elsewhere:

| | |
|---|---|
| `kit::here(\|kit\| …)` | In a callback of the design |
| `kit::later(\|kit\| …)` | From any other thread, when it is done |
| `kit::rows(vec)`, `kit::items(&rows)` | A list for the design, and back |

Nothing that takes time goes on the window's thread: a disk, a network or a
long sum goes on one of its own and comes back with `kit::later`.

```rust
std::thread::spawn(move || {
    let notes = read_all(&folder);
    kit::later(move |kit| kit.window().global::<App>().set_notes(kit::rows(notes)));
});
```

## What `Kit` does

| | |
|---|---|
| `window()`, `page()`, `set_page(id)`, `on_page(f)` | The window, and the page shown |
| `flag`, `text`, `int`, `number`, `list` (`key`) and `set_…` | The settings |
| `on_setting(f)` | Each time one changes, wherever it was changed |
| `on_menu(id, f)`, `show_menu(menu, place)` | Menus |
| `ask_name`, `confirm`, `alert` | Questions over the window |
| `message(text)`, `notify(title, text)` | A line in the window; a notification of the desktop |
| `choose_files(request, f)` | The desktop's dialog: open, a folder, save |
| `on_files(hint, f)` | The app opens files: from the command line, the desktop or dropped |
| `on_action(name, f)` | A quick action of the desktop entry (`--action=name`) |
| `tray(rows, f)`, `tray_tooltip(text)` | The icon in the panel |
| `attach(&window, key)`, `show_window(&window)` | Another window of the app |
| `open_settings()`, `settings_window()` | Settings |
| `on_quit(f)`, `quit()`, `restart()`, `raise()` | The end, and to the front |

And besides: `kit::paths` (where the app's settings, data and cache go, and
`write_whole`, which never leaves half a file), `kit::open` (a link, a file or
a folder with its program) and `kit::panic_guard::catch` (what may fail in code
of others). The gallery uses nearly all of them: `gallery/app/src/main.rs`.

## Settings

A setting is a key, `group/name`. What it is until someone changes it is in
`APP`:

```rust
defaults: &[("notes/sort", "date"), ("notes/backup", "true"), ("appearance/skin", "Ocean")],
```

A row of the settings window needs nothing more than the key. The app's page
goes between the kit's by exporting a `SettingsWindow` from `main.ui`:

```
import { KitSettings, SettingsTabs, Card, SwitchRow, Icons } from "@kit";

export component SettingsWindow is KitSettings {
    tabs: [
        SettingsTabs.general,
        SettingsTabs.appearance,
        { id: "notes", text: @say("Settings" => "Notes"), icon: Icons.file },
        SettingsTabs.about,
    ];
    if self.tab == "notes": Card {
        title: @say("Settings" => "Copies");
        icon: Icons.save;
        SwitchRow { title: @say("Settings" => "Keep a copy each day"); key: "notes/backup"; }
    }
}
```

In Rust, `kit.flag("notes/backup")`; in the design, `Prefs.flag("notes/backup")`.
They are kept in `~/.config/<app>/<app>.conf`. The kit's own:

| Key | Values |
|---|---|
| `general/language` | `""` (the system's), `en`, `es`… |
| `general/closeToTray` | `false`, `true` |
| `appearance/skin` | A name of `crates/kit/ui/skins.ui`: `Axiokyn`, `Axiokyn Light`, `Sonkore`… |
| `appearance/accent` | `""` (the skin's), `#rrggbb` |
| `appearance/density` | `comfortable`, `compact`, `spacious`, `auto` |
| `appearance/font` | `inter`, `manrope`, `plus-jakarta-sans`, `figtree`, `outfit`, `dm-sans`, `nunito-sans`, `rubik`, `system` |
| `appearance/scale` | 0.5 to 3 (from the next start) |
| `appearance/iconStyle` | `solid`, `line`, `tile` |
| `appearance/sliderStyle` | `line`, `pill`, `thick`, `classic`, `glow`, `led`, `ring` |
| `appearance/backdrop` | `plain`, `aurora`, `gradient`, `glow` |
| `appearance/windowButtons` | `windows`, `mac`, `gnome`, `breeze`, `cinnamon`, `minimal` |
| `appearance/windowRadius` | 0 to 24 |
| `appearance/windowOutline` | `line`, `off`, `bold`, `highlight`, `accent`, `glow` |
| `appearance/animations` | `true`, `false` |

## Menus and questions

A menu has a name in the design (`menu: "note"` in a `ListRow`, a `Button`, an
`IconButton`, a `BarButton` or a `ContextArea`) and is made in Rust each time
it opens, told what it is about:

```rust
kit.on_menu("note", |kit, id| {
    let id = id.to_owned();
    let icons = kit.window().global::<Icons>();
    Menu::new()
        .add(Item::new(tr("Notes", "Rename…"), |kit| rename(kit)).hint("F2"))
        .line()
        .add(Item::new(tr("Notes", "Delete"), move |kit| delete(kit, &id)).icon(icons.get_trash()).danger())
});

let question = Question {
    title: tr("Notes", "Delete this note?"),
    accept: tr("Notes", "Delete"),
    danger: true,
    ..Question::default()
};
kit.confirm(question, |kit| kit.message(&tr("Notes", "Deleted")));
```

## Texts and languages

A text is written in English, whole, where it is used: `@say("Notes" => "{0}
notes", n)` in the design, `tr("Notes", "Deleted")` and `trf("Notes", "{0}
deleted", &[name])` in Rust. The first part says where it is seen. Then:

    tools/sdk texts              # adds the new ones to i18n/*.po, says which are missing
    tools/sdk texts --add fr     # one more language

The app offers the languages it has a file for; what the kit says is
translated already.

## The icon

`packaging/icons/icon.svg` is the app's: in the bar, in About, in the panel and
in the packages. After changing it, `tools/sdk app-icon`. An
`icon-small.svg` beside it, with thicker strokes, is used up to 48 px.

## Seeing it without a screen

    tools/sdk shot /tmp/notes.png PAGE=notes SIZE=1100x720 LANG=es_ES.UTF-8 \
        SET="appearance/skin=Ocean" EVENTS="rclick:500,200;wait:300;key:down"

draws the window to a file, always the same way, with settings of its own:

| | |
|---|---|
| `PAGE`, `WINDOW=settings` | The page (or the tab of Settings) |
| `SIZE`, `SCALE` | 1320x840 and 1 when not said |
| `EVENTS` | One after another: `move:x,y` `click:x,y` `rclick:x,y` `press:x,y` `drag:x1,y1,x2,y2` `wheel:x,y,dy` `wait:ms` `key:` and `space`, `tab`, `enter`, `escape`, `delete`, `up`, `down`, `left`, `right`, a letter or `ctrl+` and one |
| `FILM=folder,step,frames` | Every frame from the events on, a step (ms) apart |
| `PARTIAL=1` | Only what changed is painted, as in a real window: it has to come out the same |
| `LANG`, `SET` | The language, and settings: `"group/key=value;…"` |

The tool sets `AXIOKYN_SCREENSHOT` (the file) and `AXIOKYN_SCREENSHOT_…`, which
the program itself reads. For a run in a real window, `AXIOKYN_SCALE_FACTOR`
gives it a scale, `AXIOKYN_FRAME_STATS=1` says how long the frames take,
`AXIOKYN_FRAME_DUMP=folder` keeps them, and in a debug build
`AXIOKYN_GUI_TREE=file` writes the elements with their places and sizes.

## Before giving it to anyone

    tools/sdk check               # format, texts, warnings, tests, pictures, Windows, licenses
    tools/sdk appimage --fast     # dist/Notekyn-x86_64.AppImage, to try it out
    tools/sdk install-user        # in the menu, with its icon
    tools/sdk appimage            # the one to publish: smaller, some minutes

After a change to `Cargo.lock`, `tools/sdk licenses --write`. The version is in
the app's `Cargo.toml` and, with what is new, in the AppStream file.

## Where the SDK has to be

The app names it by its path, `../Axiokyn-SDK`: in its `Cargo.toml` and in
`tools/sdk`. Whoever builds a published app needs the SDK in that place too, so
its README says to clone both. For a version of the app to be always built with
the same SDK, put it inside as a git submodule and change those paths.

A change to the SDK reaches every app the next time it is built. Before
finishing one, `tools/check.sh` here, and a build of the apps it touches.
