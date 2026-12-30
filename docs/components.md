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
| Fonts | `font-family` is already every text's; `tnum-family` is the same with all its figures as wide, for times and columns (DM Sans has none like that) |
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
| `nav` | The pages, `[{ id, text, icon, badge, section, takes }]`: `badge` is a count at the right, `section` a band with a title over it, `takes` the list whose rows can be let go on it |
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

**`EdgeWindow`**: a bar or a panel on an edge of the screen, over the other
windows and on every desktop. It says how large it is with `wanted-width` and
`wanted-height`, and Rust where: [start.md](start.md#a-bar-on-an-edge-of-the-screen).

For a window of another shape: `FramedWindow` (the frame alone: corners,
outline, edges, menus, tooltips; `corner` is how round it is, and `resizes:
false` leaves it as large as it is) with `TopBar`, `TitleBar`, `StatusBar`,
`Sidebar`, `Brand`, `DragArea`, `WindowButtons`. The icon of a `TitleBar` takes
the colour of its title, or its `tint` (`transparent`: the picture's own
colours); with `settings: true` it has the gear of the settings.

A window may end where what is in it does: its `min-height` and `max-height`
are then the bar and the `content-height` of a `ScrollArea`, and it grows and
shrinks with them.

## Pages

| Piece | For | |
|---|---|---|
| `ScrollPage` | A page of cards, one under another | |
| `Card` | A group with its title | `title`, `icon` (`has-icon: false` without one), `subtitle` |
| `Row` | A name on the left and its control on the right; goes in a `Card` | `title`, `description`, `details` (behind an "i"), `dimmed` |
| `Line` | Controls side by side, at their own sizes | `spacing` 8 px |
| `Divider` | A line across; down when its `width` is said | |
| `ListPane`, `ListRow` | A list of any length: only the rows in sight exist | [Lists](#lists-tables-and-tiles) |
| `TablePane` | The same, in columns | [Tables](#a-table) |
| `GridPane` | Pictures side by side | [Tiles](#tiles) |
| `Fold` | A title that shows what is under it, or not | `title`, `note` (at its right), `open <->`, `toggled(open)` |
| `Facts` | Names and what each one is | `facts` `[{ name, value }]`, `names` (how wide they are) |
| `SidePanel` | A panel at a side of the page: what is known of the thing picked | `title`, `closes`, `closed()` |
| `EmptyState` | Nothing here yet: what to do, and its buttons | `icon`, `title`, `text` |
| `ScrollArea` | Anything that scrolls, with its bar | `margin`, `spacing`, `most` (its widest), `offset <->`, `content-height` (of all that is in it) |
| `TabStrip` | Tabs | `tabs` `[{ id, text, icon }]`, `current`, `picked(id)` |
| `SectionBand` | A title in a side panel, with small buttons at its right | `title` |
| `NavButton` | An entry like those of the side panel | `text`, `icon`, `badge`, `current`, `clicked()`, `right-clicked(x, y)` |
| `Splitter` | The edge between two panels, to drag it | `size <->`, `least`, `most`, `normal`, `changed-size()` |

## Lists, tables and tiles

A `ListPane` with a **`name`** has it all done: its rows are picked with the
mouse and the keyboard, many of them with Ctrl and Shift; the arrows, Home,
End, Page Up and Page Down go through it; typing goes to the row that starts
that way; and rows are carried to another place of it or over something else.
Each row says whose it is and which one:

```
ListPane {
    name: "notes";
    count: App.notes.length;
    row-height: Theme.tall-row-height;
    menu: "note";
    movable: true;
    for note[i] in App.notes: ListRow {
        pane: "notes";
        index: i;
        text: note.title;
        detail: note.changed;
        has-icon: true;
        icon: Icons.file;
    }
}
```

The app hears of it in Rust, by that name, whether the page is open or not:

```rust
let notes = kit.pane("notes");
notes.on_open(|kit, row| open(kit, row));             // a double click, Enter
notes.on_delete(|kit, rows| remove(kit, &rows));      // the Delete key
notes.on_move(|kit, rows, to| {                       // rows carried in it
    kit::reorder(&mut all.borrow_mut(), rows, to);
    fill(kit);
});
notes.on_drop(|kit, rows, onto| file(kit, rows, onto)); // …to a DropTarget
notes.names(|kit, row| title(kit, row));              // for typing, and to carry it
notes.on_pick(|kit| show(kit, &kit.pane("notes").picked()));
```

`picked()`, `current()`, `pick(&rows)` and `reveal(row)` ask and tell. When the
list is filled with other things, `pick(&[])`: only the app knows that they are
others. A right click picks its row first, so a menu is about `picked()`.

| `ListPane` | |
|---|---|
| `name`, `count` | What it is called, and how many rows it has |
| `row-height` | All of them have the same: `Theme.row-height`, or `tall-row-height` with a `detail` |
| `many` | More than one can be picked (it is so) |
| `movable` | Its rows can be carried to another place of it: not while it is sorted or filtered |
| `menu`, `ground-menu` | What a right click on a row opens, and under the last one |
| `focus-on-create`, `take-keys()` | The keyboard is there at once, or now |
| `offset <->` | How far down it is |

| `ListRow` | |
|---|---|
| `pane`, `index` | The list with a name it is in, and which one it is |
| `text`, `detail`, `note` | What it says, under it, and at its right |
| `icon` with `has-icon` | At its left. What is put inside the row goes at its right |
| `selected`, `clicked()`, `opened()`, `menu`, `about` | Of one in a list without a name, which does it all by itself |

- **`PaneRow`** is what is under a row (picked, under the pointer, where the
  keyboard is): a row of the app's own is a `component Mine is PaneRow`.
- **`DragOut`** is a `Touch` over something that can be taken with the mouse to
  a folder or to another program: when it is `dragged`, Rust says which files
  ([start.md](start.md#files-dragged-out)). The rows of a list do it with
  `on_drag_out`.
- **`DropTarget`** takes what is carried: `from` (the list's name), `id` (what
  `on_drop` is told) and `lit`. An entry of the side panel is one with `takes`.

### A table

```
TablePane {
    name: "files";
    columns: [
        { id: "name", title: @say("App" => "Name"), width: 240px, least: 120px, fills: true },
        { id: "size", title: @say("App" => "Size"), width: 90px, right: true, figures: true, dim: true },
    ];
    rows: App.files;
}
```

It is a list with a name, with its columns: a click on a title sorts it, its
edge makes the column wider (a double click, as it was), it can be carried to
another place, and a right click says which ones show. The settings keep all of
it under the table's name. Of a column, `least` is how narrow it can get,
`fills` takes the room that is left, `hidden` shows it only when it is asked
for, and `unsorted` has no order.

```rust
// Called now, with the order it was left with, and at each click.
kit.pane("files").on_sort("name", |kit, column, down| {
    let files = sorted(column, down);
    let count = files.len();
    // The rows are made as they come into sight.
    kit.window().global::<App>().set_files(kit::rows_made(count, move |i| {
        TableRow::new([TableCell::new(&files[i].name), TableCell::new(&files[i].size)])
    }));
});
```

With `""` for the first order, a third click on a title goes back to none. A
cell has `detail`, `icon`, `badge` and `tone`; a row, `dimmed`. The rest
(`many`, `movable`, `menu`, `row-height`…) is a list's.

### Tiles

`GridPane { name: "albums"; tiles: App.albums; }`: as many side by side as fit
(`least` is how narrow one can be). A tile is a `GridTile::new(text, detail)`
with a `picture` or an `icon`, and a `badge`. The rest is a list's.

## Graphs

| Piece | For | |
|---|---|---|
| `Graph` | How something goes: its scale, and what the pointer is over | `values`, `from`, `to`, `scale` (what is written beside it, from the top), `times` (under it), `lines`, `suffix`, `decimals`, `times-by`, `names` (of each value) |
| `Sparkline` | The line alone, small | `values`, `from`, `to`, `tone` |

One line for each graph: two things go in two graphs, one over the other. The
app sets the list again each time it changes. With more values than pixels, the
highest and the lowest of each pixel are the ones seen.

## Controls

All of them have `enabled` where it makes sense, answer to the keyboard and tell
a screen reader what they are and how they are.

| Piece | For | |
|---|---|---|
| `Button` | Does something | `text`, `icon` with `has-icon`, `primary` (one per page), `danger`, `menu`, `clicked()` |
| `IconButton` | The same, in an icon | `icon`, `icon-size`, `tooltip` (always say it), `active`, `tint`, `menu`, `clicked()`, `right-clicked()` |
| `Link` | Opens an address or does something | `text`, `address`, `clicked()` |
| `Switch` | What applies at once | `checked <->`, `toggled(on)` |
| `CheckBox` | What is chosen with others, or applies later | `text`, `checked <->`, `toggled(on)` |
| `Segmented` | One of two to four | `options` `[{ text, value }]`, `current`, `picked(value)` |
| `ComboBox` | One of many. Open, the arrows go through it and Enter picks | `options`, `current`, `preferred` (its width), `activated(value)` |
| `Slider` | An amount seen more than read | `value`, `from`, `to`, `step`, `moved(v)`, `released(v)` |
| `Fader` | The same, upright: from its bottom, or both ways from its `origin` | those of `Slider`, `origin` |
| `Stepper` | A small number, one at a time | `value`, `from`, `to`, `step`, `decimals`, `suffix`, `edited(v)` |
| `Pills` | What is shown and what is not | `items` `[{ text, value, icon, has-icon, count, on }]`, `toggled(value, on)` |
| `Swatches` | One colour of a few | `colours` `[{ tone, value, text }]`, `current`, `picked(value)` |
| `Rating` | Zero to five stars | `value`, `picked(n)` |
| `NumberField` | A number | `value`, `from`, `to`, `decimals`, `suffix`, `edited(v)` |
| `TextField` | A line of text | `text <->`, `placeholder`, `name` (for a screen reader: the placeholder until it is said), `valid`, `focus-on-create`, `edited(text)`, `accepted(text)`, `cancelled()`, `take-keys()` |
| `TextArea` | A text of many lines: it wraps, and scrolls when it does not fit | `text <->`, `placeholder`, `name`, `lines` (how many it shows, 4), `read-only`, `valid`, `font`, `focus-on-create`, `edited(text)`, `accepted(text)` (Ctrl+Enter), `cancelled()`, `take-keys()` |
| `KeysField` | A shortcut: it is clicked and the keys are pressed. Backspace leaves it without any | `keys`, `name`, `outside` (the desktop asks for them), `choosing` (the next keys are for it), `picked(keys)`, `choose-outside()`, `take-keys()` (as if it was clicked) |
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
| `ShortcutRow` | A shortcut for the whole desktop (`kit.shortcut`): its name, its keys and what is wrong with them | `key` (its id) |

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
- `reader-role` and what goes with it, for a screen reader
  ([gui.md](gui.md#screen-readers)).
- If another app could use it, it goes in the kit (`crates/kit/ui`, exported in
  `kit.ui`), in the gallery and in this page.
