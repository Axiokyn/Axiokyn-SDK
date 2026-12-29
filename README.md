# Axiokyn SDK

The base of the Axiokyn desktop apps, for Linux and Windows: the window, the
settings, the look and everything an app has before it does anything of its
own. It comes from Sonkore's interface.

    tools/new-app.py Notekyn "Notes that are easy to find again"

makes an app that already works, beside this folder. What it has from the
first minute:

- **Its window**: without the system's frame, with its own bar and buttons
  (Windows style, 46 × 32), rounded, resizable from every edge, as it was left
  the last time. A side panel with the pages, a search, a status line.
- **Settings**: General (language, interface scale, close to the panel),
  Appearance (41 skins, accent, density, eight fonts, icons, sliders,
  background, window) and About; the app adds its own pages, whose rows read
  and store by themselves.
- **The pieces**: buttons, switches, fields, sliders, lists of any length,
  tabs, cards, menus, questions, tooltips, messages; 73 icons, line and solid.
- **The desktop**: one instance, the icon in the panel, notifications, the
  desktop's file dialog, files dropped on the window, links.
- **Languages**: English and Spanish, German, French, Italian and Brazilian
  Portuguese for everything the kit says.
- **Its packages**: the AppImage, the desktop entry, the icons and the
  licenses, and one command that checks all of it.

`cargo run` here opens the gallery, with every piece in use.

| Folder | What it has |
|---|---|
| `crates/kit` | The kit: the design (`ui/`), its Rust side (`glue/`) and what needs no window (`src/`) |
| `crates/kit-build` | What an app's build script calls |
| `crates/gui`, `crates/gui-build` | The engine that draws, and the compiler of the `.ui` files |
| `gallery` | The example app |
| `template` | What a new app starts from |
| `tools` | Make an app, check it, package it |

- [How to make an app](docs/start.md)
- [Every piece](docs/components.md)
- [The language of the design, and the engine](docs/gui.md)

It needs Rust 1.91 or later. The SDK is © Axiokyn and is licensed under the
[GNU General Public License v3.0 or later](LICENSE); what it has from others is
in [THIRD-PARTY.md](THIRD-PARTY.md).
