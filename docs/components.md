# Every piece

[← Back](../README.md)

`import { Button, Theme, Icons } from "@kit";`. `cargo run` in the SDK's folder
opens the gallery, where they are all in use; its source is in `gallery/ui/ui`.

In the tables, a property is what the app says; `<->` marks those both sides
change (`text <-> App.title`), and `name(…)` a callback, what the piece tells
the app (`clicked => { … }`, `moved(v) => { … }`). Whatever holds a value of
the app without `<->` leaves it to the app: a `Slider` says `moved(v)`, and it
is `value` that has to change.

## Style

**`Theme`** has every colour and size, and each skin, density and font changes
them. Nothing of an app's own says a colour or a height of a row by itself.

| | |
|---|---|
| Grounds | `bg`, `frame` (the side panel and the bars), `pane` (behind the pages), `surface` (cards, menus), `surface-hi` (buttons, fields), `hover` |
| Lines | `border` |
| Texts | `text`, `text-dim`, `text-faint` (only for what is not needed to use the app) |
| Tones | `accent`, `on-accent` (what is written over it), `accent-soft`, `good`, `warn`, `bad` |
| Corners | `radius` (cards, 8 px), `radius-small` (controls) |
| Letters | `font-small` 11, `font-note` 12, `font-body` 13, `font-title` 15, `font-heading` 17 |
| Fonts | `font-family` is already every text's; `tnum-family` has all its figures as wide, for times and columns |
| Heights | `control-height`, `row-height`, `tall-row-height`, `menu-row-height`, `field-height`, `page-margin`: they follow the density |
| Time | `quick`, for `animate`: nothing when the animations are off |

**`Icons`** has the icon set, tinted with `recolor` (the pieces do it by
themselves): `Icons.trash`, `Icons.settings`… and `Icons.logo`, the app's. The
gallery has them all with their names. To add one, see `tools/icons.py`.

**`TextMetrics`** says how wide a text is: `width(text, size, weight)`, and
`tnum-width` for figures in `tnum-family`.

### Texts

| Piece | For |
|---|---|
| `Label` | What is read. It wraps |
| `Heading` | The title of a page or a dialog |
| `Note` | What explains something else: smaller, dimmer |
| `SectionLabel` | A group's name, small and bold; write it `in-capitals()` |
| `UiText` | Any other text, in one line, on whole pixels |

They are `Text`: `text`, `color`, `font-size`, `font-weight`, `align-across`,
`align-down`, `overflow: cut-short`.

## The window

**`AppWindow`**: the app's window. What is put in it is the page.

| | |
|---|---|
| `nav` | The pages, `[{ id, text, icon, badge, section }]`: `badge` is a count at the right, `section` a band with a title over it |
| `nav-menu` | A menu for a right click on one of them, about its id |
| `heading`, `subheading` | The title over the page (the page's name until it is said) |
| `searchable`, `search-placeholder`, `search-text <->`, `searched(text)` | The search in the top bar, and Ctrl+F |
| `bar-buttons`, `bar-clicked(id)` | Buttons in the top bar, `[{ id, icon, tooltip, active, menu }]`: with a `menu`, they open it |
| `status`, `status-note` | The line at the bottom, and something at its right |
| `typed(key)` | The app's shortcuts: `accept` or `reject` |

`Shell.page` is the page shown; set it to go to another.

**`ToolWindow`**: another window, with a title bar (`title`, `bar-icon`) and
what is put in it. Escape closes it. In Rust, `kit.attach(&window, "name")`
once and `kit.show_window(&window)` each time. It has to be exported from
`main.ui`.

**`KitSettings`**: the settings window (`tabs`, `tab <->`); see
[start.md](start.md#settings).

For a window of another shape: `FramedWindow` (the frame alone: corners,
outline, edges, menus, tooltips) with `TopBar`, `TitleBar`, `StatusBar`,
`Sidebar`, `Brand`, `DragArea`, `WindowButtons`.

## Pages

| Piece | For | |
|---|---|---|
| `ScrollPage` | A page of cards, one under another | |
| `Card` | A group with its title | `title`, `icon` (`has-icon: false` without one), `subtitle` |
| `Row` | A name on the left and its control on the right; goes in a `Card` | `title`, `description`, `details` (behind an "i"), `dimmed` |
| `Line` | Controls side by side, at their own sizes | `spacing` 8 px |
| `Divider` | A line across; down when its `width` is said | |
| `ListPane` | A list of any length: only the rows in sight exist | `offset <->` |
| `ListRow` | A row of it | `text`, `detail` (under it), `note` (at the right), `icon` with `has-icon`, `selected`, `menu` and `about`, `clicked()`, `opened()` (a double click) |
| `EmptyState` | Nothing here yet: what to do, and its buttons | `icon`, `title`, `text` |
| `ScrollArea` | Anything that scrolls, with its bar | `margin`, `spacing`, `most` (its widest), `offset <->` |
| `TabStrip` | Tabs | `tabs` `[{ id, text, icon }]`, `current`, `picked(id)` |
| `SectionBand` | A title in a side panel, with small buttons at its right | `title` |
| `NavButton` | An entry like those of the side panel | `text`, `icon`, `badge`, `current`, `clicked()`, `right-clicked(x, y)` |
| `Splitter` | The edge between two panels, to drag it | `size <->`, `least`, `most`, `normal`, `changed-size()` |

```
ListPane {
    for note in App.notes: ListRow {
        text: note.title;
        detail: note.changed;
        has-icon: true;
        icon: Icons.file;
        selected: App.chosen == note.id;
        menu: "note";
        about: note.id;
        clicked => { App.chosen = note.id; }
        opened => { App.open(note.id); }
    }
}
```

## Controls

All of them have `enabled` where it makes sense and answer to the keyboard. A
screen reader is told of the texts and the fields; not yet of what is pressed
or switched.

| Piece | For | |
|---|---|---|
| `Button` | Does something | `text`, `icon` with `has-icon`, `primary` (one per page), `danger`, `menu`, `clicked()` |
| `IconButton` | The same, in an icon | `icon`, `icon-size`, `tooltip` (always say it), `active`, `tint`, `menu`, `clicked()`, `right-clicked()` |
| `Link` | Opens an address or does something | `text`, `address`, `clicked()` |
| `Switch` | What applies at once | `checked <->`, `toggled(on)` |
| `CheckBox` | What is chosen with others, or applies later | `text`, `checked <->`, `toggled(on)` |
| `Segmented` | One of two to four | `options` `[{ text, value }]`, `current`, `picked(value)` |
| `ComboBox` | One of many | `options`, `current`, `preferred` (its width), `activated(value)` |
| `Slider` | An amount seen more than read | `value`, `from`, `to`, `step`, `moved(v)`, `released(v)` |
| `NumberField` | A number | `value`, `from`, `to`, `decimals`, `suffix`, `edited(v)` |
| `TextField` | A line of text | `text <->`, `placeholder`, `valid`, `focus-on-create`, `edited(text)`, `accepted(text)`, `cancelled()`, `take-keys()` |
| `SearchField` | A search | `text <->`, `placeholder`, `edited(text)`, `escaped()` |
| `ProgressBar` | How much is done | `value`, 0 to 1; below 0, nobody knows |
| `Spinner` | Something is being done | `size`, `tint`, `running` |
| `Badge` | A word that marks something | `text`, `tone`, `filled` |
| `InfoTip` | An "i" with a long explanation | `text` |
| `Tip` | A tooltip for a piece of the app's own; goes inside it | `text`, `hot` (its `Touch`'s `under-mouse`) |
| `KeyRing` | The keyboard for a control of the app's own | `pressed()`, `steps`, `stepped(by)` |

A Button's text says what will happen: "Delete", not "Accept". One that opens
something else first ends in "…".

## Settings that keep themselves

They are a `Row` (`title`, `description`, `details`) with a `key`, and read and
store that setting. Nothing else has to be written for them.

| Piece | | |
|---|---|---|
| `SwitchRow` | On or off | `key`, `enabled` |
| `ChoiceRow` | One of a few | `key`, `options` |
| `ComboRow` | One of many | `key`, `options`, `preferred`, `enabled` |
| `SliderRow` | An amount | `key`, `from`, `to`, `step`, `suffix` |
| `NumberRow` | A number | `key`, `from`, `to`, `decimals`, `suffix` |
| `TextRow` | A text | `key`, `placeholder`, `preferred` |

Elsewhere in the design, `Prefs.flag("group/name")`, `Prefs.text(…)`,
`Prefs.number(…)`, and `Prefs.set-flag(…)` and the others to change them.

## Over the window

| Piece | |
|---|---|
| `ContextArea` | Inside anything: a right click opens the menu `menu`, told `about` |
| `Sheet` | What an app asks that `ask_name`, `confirm` and `alert` do not: `title`, `widest`, `closed()` |

```
if App.adding: Sheet {
    title: @say("Notes" => "New notebook");
    closed => { App.adding = false; }
    TextField { text <-> App.title; focus-on-create: true; }
    Line {
        align: end;
        Button { text: @say("Notes" => "Cancel"); clicked => { App.adding = false; } }
        Button { text: @say("Notes" => "Create"); primary: true; clicked => { App.create(); } }
    }
}
```

Menus, questions, messages and tooltips are drawn by the window: from Rust,
[start.md](start.md#menus-and-questions). From the design,
`Menus.under("id", about, x, y, width, height)` and
`Menus.at-pointer("id", about, x, y)` open a menu, with places of the window.

## A piece of the app's own

It goes together from these and from the language's elements
([gui.md](gui.md)). What keeps it like the rest:

- Its colours and sizes from `Theme`, its texts from the ones above.
- Whole pixels: what is centred, `round(…)`; an odd height in an even one is
  half a pixel off, and blurred.
- What is under the pointer changes (`Theme.hover`), and what is pressed too;
  with `animate background { duration: Theme.quick; }`.
- `KeyRing` over it when it is pressed or moved, for the keyboard.
- If another app could use it, it goes in the kit (`crates/kit/ui`, exported in
  `kit.ui`), in the gallery and in this page.
