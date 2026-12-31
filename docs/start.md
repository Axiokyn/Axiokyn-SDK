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
| `choose_files(request, f)` | The desktop's dialog: open, a folder, save; `folder` is where it starts |
| `is_picture()` | This is `tools/shot.sh`'s picture: nothing outside the app should be asked or changed |
| `on_files(hint, f)` | The app opens files: from the command line, the desktop or dropped |
| `drag_files(paths, f)` | [Files dragged out](#files-dragged-out) to a folder or another program |
| `on_action(name, f)` | A quick action of the desktop entry (`--action=name`) |
| `tray(rows, f)`, `tray_tooltip(text)` | The icon in the panel |
| `shortcut(id, text, keys, f)` | [Keys for the whole desktop](#keys-for-the-whole-desktop) |
| `now_playing(what)`, `on_media(f)` | [What plays](#what-plays), and the media keys |
| `starts_with_session()`, `set_autostart(on)` | [Starting with the session](#starting-with-the-session) |
| `attach(&window, key)`, `show_window(&window)` | Another window of the app |
| `show_on_edge(&window, how)` | [A bar on an edge of the screen](#a-bar-on-an-edge-of-the-screen) |
| `open_settings()`, `settings_window()` | Settings |
| `on_quit(f)`, `quit()`, `restart()`, `raise()` | The end, and to the front |

And besides: `kit::paths` (where the app's settings, data and cache go, and
`write_whole`, which never leaves half a file), `kit::open` (a link, a file or
a folder with its program), `kit::read_picture` and `kit::watch` ([files that
change](#pictures-and-folders-of-the-disk)) and `kit::panic_guard::catch` (what
may fail in code of others). The gallery uses nearly all of them: `gallery/app/src/main.rs`.

## Beyond the window

All of it works the same on Linux and Windows, and the gallery has it on its
page "The desktop". Where a desktop does not have something, the app goes on
without it.

### Keys for the whole desktop

```rust
kit.shortcut("new-note", tr("Notes", "New note"), "Ctrl+Alt+N", |kit| new_note(kit));
```

They work with any other program in front. The person changes them with
`ShortcutRow { key: "new-note"; }`, in Settings, and `""` starts without any.
On Wayland it is the desktop who gives them and lets them be changed, and the
row opens its settings; where it has none to give, the row is not there.

### Starting with the session

`autostart: true` in `APP` puts a switch in Settings › General. An app with an
icon in the panel starts there, without its window: with `--background`, which
does the same by hand.

### No line left behind in KDE

`clean_edges: true` in `APP`: KDE (KWin 6.8.4, at scales like 150 %) sometimes
leaves the last row of a window without a shadow on the screen when it is
moved, until something else is painted there. With this, two transparent strips
beside the window prevent it. It does nothing in other desktops.

### Pictures and folders of the disk

```rust
let watch = kit::watch(&folder, true, |kit, changes| look_again(kit, changes))?;
kit::read_picture(&path, [320, 200], |kit, picture| kit.window().global::<App>().set_cover(picture));
```

`watch` tells what is new, changed or gone in a folder (`true`: and in all the
ones inside) or of one file, until what it gives is dropped. What happens
together is told together. `kit::Watch::inside` also asks which of the folders
inside are worth it: one with thousands of them takes a while, and the system
has a limit. `read_picture` reads PNG, JPEG, WebP, GIF (its first
picture) and BMP on another thread, no larger than it is asked for, turned as
the camera says.

### Files dragged out

```rust
kit.pane("songs").on_drag_out(|kit, rows| rows.iter().map(|r| path_of(kit, *r)).collect());
```

makes the rows of a list go to a folder or to another program as files. For
anything else, a `DragOut` over it and, when it is `dragged`,
`kit.drag_files(paths, |kit, taken| …)`. They are copied, never moved.

### What plays

```rust
kit.on_media(|kit, command| match command {
    media::Command::Next => next(kit),
    media::Command::To(place) => go_to(kit, place),
    _ => {}
});
kit.now_playing(Some(media::Playing { title, artist, length, next: true, ..Default::default() }));
```

It is what the desktop shows in its panel and on the lock screen, and where the
media keys come. `now_playing` is said again when something changes (another
song, a pause, a jump), not as time goes by; `None` when there is nothing. In a
Flatpak it needs `--own-name=org.mpris.MediaPlayer2.<binary>`.

### A bar on an edge of the screen

```rust
kit.attach(&bar, "bar");
kit.show_on_edge(&bar, Stuck { edge: Edge::Top, reserves: true, keys: false, ..Stuck::default() })?;
```

for an `EdgeWindow` of the design. `along` is all the edge, `gap` what is left
between them, `reserves` that the other windows leave it its place, and `keys:
false` that it never takes the keyboard. Called again, it moves. On GNOME with
Wayland programs cannot do it, and it is a window like the others.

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
| `general/renderer` | `cpu`, `opengl`, `vulkan`: who paints the windows (from the next start) |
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
| `SIZE`, `SCALE` | 1320x840 (or as near to it as the window can be) and 1 when not said |
| `EVENTS` | One after another: `move:x,y` `click:x,y` `dclick:x,y` `rclick:x,y` `press:x,y` `release:x,y` `drag:x1,y1,x2,y2` `wheel:x,y,dy` `wait:ms` `type:text` and `key:` with `space`, `tab`, `enter`, `escape`, `delete`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `menu` or a letter. `ctrl+` and `shift+` go before any of them: `ctrl+click:x,y`, `key:shift+down` |
| `FILM=folder,step,frames` | Every frame from the events on, a step (ms) apart |
| `PARTIAL=1` | Only what changed is painted, as in a real window: it has to come out the same |
| `CARDS=1` | OpenGL and Vulkan paint it too, and it says if anything is not the same |
| `TIMES=200` | Says how long painting all of it takes, so many times |
| `LANG`, `SET` | The language, and settings: `"group/key=value;…"` |

The tool sets `AXIOKYN_SCREENSHOT` (the file) and `AXIOKYN_SCREENSHOT_…`, which
the program itself reads. These are for a run in a real window, and the first
one and the last for a picture too:

| | |
|---|---|
| `AXIOKYN_RENDERER` | `cpu`, `opengl` or `vulkan`, whatever the settings say |
| `AXIOKYN_SCALE_FACTOR` | The scale, whatever the desktop says |
| `AXIOKYN_FRAME_STATS=1` | How long the frames take, every two seconds; `=each`, each one |
| `AXIOKYN_FRAME_DUMP=folder` | Keeps them |
| `AXIOKYN_FULL_REPAINT=1` | Paints all of each one, and not only what changed |
| `AXIOKYN_EVENTS=1` | Everything the desktop says to the windows |
| `AXIOKYN_GUI_TREE=file` | Of a debug build: the elements, with their places and sizes |

## Before giving it to anyone

    tools/sdk check               # format, texts, warnings, tests, pictures, Windows, licenses
    tools/sdk appimage --fast     # dist/Notekyn-x86_64.AppImage, to try it out
    tools/sdk install-user        # in the menu, with its icon
    tools/sdk appimage            # the one to publish: smaller, some minutes

An app that is only for Linux, or whose window is another program than the one
of its desktop entry, says so to the tools in its `Cargo.toml`:

    [workspace.metadata.axiokyn]
    systems = "linux"
    window = "notekyn-window"

An app that adds a crate of others to `Cargo.toml` runs `tools/sdk licenses
--write` after it, and its packages carry what they say. The version is in
the app's `Cargo.toml` and, with what is new, in the AppStream file.

## Where the SDK has to be

The app names it by its path, `../Axiokyn-SDK`: in its `Cargo.toml` and in
`tools/sdk`. Whoever builds a published app needs the SDK in that place too, so
its README says to clone both. For a version of the app to be always built with
the same SDK, put it inside as a git submodule and change those paths.

A change to the SDK reaches every app the next time it is built. Before
finishing one, `tools/check.sh` here, and a build of the apps it touches.
