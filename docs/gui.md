# The interface engine

An app's interface is designed in `.ui` files, compiled by `crates/gui-build`
and drawn by `crates/gui`, which stands on `crates/base`. It began as Sonkore's
engine. All of it is own code: on Linux nothing else is built into an app; on
Windows, only what is said [below](#what-comes-from-outside).

## How it works

1. **While building**, `crates/gui-build` reads the design and writes `ui.bin`,
   a list of 32-bit words with the elements, their properties and their code,
   plus the pictures and fonts, and `ui.rs`, what the app sees of it.
2. **While running**, `crates/gui` reads that file. `defs.rs` says what each
   word means and is shared by both.

### The compiler

It takes less than a second and has no dependencies. A mistake in the design
stops the build with its file, line and column.

| Step | What it does |
|---|---|
| `lex`, `parse` | The files, as elements and expressions |
| `design`, `expand` | Imports, and every component unfolded into the elements it is made of |
| `resolve` (`types`, `ir`, `po`) | What each name is, the type of each expression, the translated texts |
| `lower` | Sizes and places, layouts, `visible`, `clip`, `opacity`… as plain properties |
| `simplify` | Takes away what never changes, what only repeats something else and what nobody uses |
| `encode`, `api` | Writes `ui.bin` and `ui.rs` |

### The engine

| Part | What it does |
|---|---|
| `graph`, `eval`, `anim`, `timer` | Properties that know what they depend on, the design's code, animations and timers |
| `tree`, `model`, `layout`, `items` | Windows, popups and rows; where each element goes |
| `paint`, `draw`, `text`, `path`, `image` | What changed since the last frame, and its pixels |
| `gpu` | The same pixels made by the graphics card, with OpenGL or Vulkan |
| `pointer`, `scroll` | Mouse, wheel and touch: who hears them, and what moves |
| `input`, `field` | Keyboard and focus, texts that are written |
| `reader` | What a screen reader is told of a window |
| `author`, `pieces` | A window whose content is said by code and not by a design: [`crates/view`](view.md) |
| `native` | The windows of each desktop, the mouse, the keyboard, the clipboard and what is dragged: `wayland`, `x11`, `windows` |
| `host` | The app's windows on them, and screen readers: `atspi` on Linux, `uia` on Windows |
| `platform` | The same windows without a screen, for the pictures of the tests |

Each frame: `graph::advance` (time), the timers, the change handlers, and
`Window::prepare`, which gives the areas that changed; `Window::paint` paints
only those.

### What it stands on

`crates/base` has no window and no design in it, and an app can use it too, as
`kit::base`:

| Part | What it does |
|---|---|
| `unicode` | Where a letter, a word and a line end, which way each one is read, its alphabet; Unicode 17 |
| `font`, `fonts` | OpenType files: letters into glyphs, their places and their drawings, in colours too; and the fonts of the system |
| `canvas`, `gradient` | A picture to draw on: shapes, lines, gradients, other pictures, and masks to cut them |
| `path`, `raster`, `svg` | Shapes, their pixels, and drawings in SVG files, as the icons of a desktop are: with style sheets, gradients, clips, masks, blurs and shadows, packed too (`.svgz`); not their texts. `read_drawn` leaves out the pictures inside, for a file that comes from others |
| `picture`, `png`, `deflate` | Pictures: PNG, JPEG, WebP, GIF, BMP and ICO are read (`read_small`: made small meanwhile, without holding the large one), and PNG written, with its texts |
| `bus` | D-Bus: notifications, the panel's icon, portals, one instance (Linux) |
| `wayland` | The desktop on Wayland, spoken to directly: for a program without a window of the engine too (Linux) |
| `sys`, `maths` | What is asked of the system that Rust has not (Linux); two functions that would tie a program to a new glibc |
| `win` | What Windows is asked: COM, the registry, a window nobody sees (Windows) |
| `library`, `map`, `url` | The system's libraries, files read where they are, `file://` addresses |

### An app that draws on its own

For one that paints every pixel of its windows, `canvas` is enough, without the
engine: `axiokyn-base = { path = "../Axiokyn-SDK/crates/base" }`.

```rust
use axiokyn_base::{canvas::*, svg::Drawing};

let mut page = Pixmap::new(320, 200)?;
let mut paint = Paint::default();
paint.set_color(Color::from_rgba8(40, 120, 255, 255));
let mut path = PathBuilder::new();
path.move_to(20.0, 20.0);
path.line_to(120.0, 20.0);
path.line_to(70.0, 90.0);
path.close();
page.fill_path(&path.finish()?, &paint, FillRule::Winding, Transform::identity(), None);

let icon = Pixmap::from_vec(Drawing::read(&file)?.paint_inside([48, 48]), 48, 48)?;
page.draw_pixmap(140, 20, icon.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
```

- **Coming from tiny-skia** is to change where the names are taken from. Its
  colours are the same; at the borders each pixel has exactly the part of it
  that is covered.
- **Letters:** `fonts::named("sans-serif", 400)` says the file, `font::Font`
  reads it, and `Font::draw` gives each glyph as how much it covers of each
  pixel. Kept by glyph and size, a text is only to put them one beside the
  other: `width_at`, and `kerning` for the pairs that go closer.
- **What moves a lot** is quicker as a mask made once (`Mask::of_path`) than as a
  path filled every time.

### An app with an interface engine of its own

One that has another engine, as Nexcore has gpui, can stand on the windows and
the drawing of this one: `gui::native` gives the windows (`Loop`, `Window`,
`Event`), with what holds each (`Window::held`), the screen for itself
(`set_full`) and a desktop blurred behind it (`set_blur`); `gui::draw` has the
sheet to paint on, and `gui::gpu::Painting::paint_with` the same on the graphics
card; `field::Clipboard::data` and `set_data` are for what is copied that is not
a text, and `host::atspi` tells a screen reader of it.

### Who paints

The processor, unless something else is said: it takes the least memory, and
as only what changed is painted it is quick. With the graphics card
(`general/renderer`, a row of Settings › General) the pixels are the same but
for what each card rounds: at most 3 of 255. It helps where all of a very
large window changes many times a second. OpenGL ES 3 or OpenGL 3.3, or Vulkan
1.0; their libraries are opened when a window asks, and if the card cannot, the
processor paints and the console says why.

### What comes from outside

No crates, on either system. What each one has is used as it is:

- **Linux:** the system's own libraries, opened while running: Wayland's or
  X11's, xkbcommon (what the keys write), fontconfig (which fonts there are)
  and, only when they paint, EGL or Vulkan.
- **Windows** (10 version 1703, or later): its own functions, named where they
  are used. The texts, the pictures and the painting are the same as on Linux.

## What a design can have

```
export component Greeting is Box {
    given <string> name;          // from outside
    shown <bool> hot: area.under-mouse;   // to the outside
    own <int> times;              // nobody else sees it; `shared`: both ways
    roundness: 8px;
    background: root.hot ? #333 : #222;
    animate background { duration: 120ms; }
    area := Touch { clicked => { root.times += 1; } }
    Text { text: @say("Greeting" => "Hello {}", root.name); color: white; }
}
```

- **Elements:** `Box`, `Text`, `Image`, `Path` (with `PathStart`, `PathLine`
  and `PathArc`), `Touch` (mouse and fingers), `Keys` (keyboard), `Input` (a
  text that is written), `Mover` (its content moves), `Window`, `Popup`,
  `Timer`, `Down` and `Across` (one thing after another). Anything else
  (buttons, lists, scroll bars) is a component of the design. `types.rs` has
  every property of each one.
- **Lines in pieces:** a `Path` with `stroke-dash` and `stroke-gap`, how long
  each piece is and how far it is from the next one.
- **What is chosen** in an `Input` is its `chosen-text`: for an app that has a
  menu or a key of its own for it.
- **A secret:** an `Input` with `secret: true` shows a dot for each letter. It
  is not copied, nor told to a screen reader, and nothing says where its words
  end.
- **`LongList`:** a component with this name that is a `Mover`. Of a `for`
  right inside it only the rows in sight exist, one under another, so a list
  can have any length.
- **Components** with properties, callbacks, functions, `@inside`, `for`,
  `if`, `animate`, `changed`, `init` and properties that are one (`<->`);
  **globals** and **structures**, which the app sees when they are exported.
  `@inside` is where the children given to the component go; a component can
  hand them on to another one it is made of. It cannot be in a `for`, an `if`
  or a popup: what goes there would exist many times, or not always.
- **Imports:** `import { Card } from "file.ui";`, or from a library the build
  script names: `"@kit"` is its `kit.ui`, `"@kit/theme.ui"` one of its files.
  A picture can be a library's too: `@picture("@app/icon.svg")`.
- **Texts** are translated with `@say("Context" => "Text {}", value)`, from the
  `.po` files of `i18n`. Pictures are `@picture("file")`, and gradients
  `@linear(angle, color place, …)` and `@radial(circle radius at x y, …)`.
- **Animations** have a `duration` and a `curve`: `even`, or `slowing` towards
  the end.
- **Not there**, and an error: grids, plurals in `@say`, a text, a field or a
  window without its colors, a size in percent of what a layout places, and
  `turn` in anything but an `Image`.

### Sizes and places nobody says

- A text and a picture are as big as they need; anything else, as what is
  around it. Without a place, it goes in the middle.
- Everything asks for some room: the least, the wanted and the most it can
  have, and how it shares what is left (`grow-across`, `grow-down`). An element
  asks for what it says, or else for enough for what is inside.
- `Down` and `Across` give each thing what it wants. What is left over, or
  what is missing, goes first to those that grow, by their weight, and then to
  the others alike, always within the least and the most of each one. With an
  `align` other than `stretch`, what is left over stays empty.
- `opacity`, `visible` and `clip` count for an element and all that is inside.

### Texts

The name of a family can also ask for something its font can do, by its
OpenType name: `font-family: "Inter:tnum"` has all the figures as wide, and
`"Inter:tnum,zero"` would ask for two things; with a minus, `"Inter:-calt"`, it
does not do what it would by itself. A font without them is used as it is. The fonts of the kit keep `tnum` and what every text uses.

A letter the font does not have is taken from one of the system, emoji in
their colours. Any alphabet can be written: what is read from the right, what
is joined, what goes over or under. It comes out as with HarfBuzz, which nearly
every other program uses. What is left out:

- Thai, Lao, Khmer and Burmese have no spaces between words, and finding them
  takes a dictionary: lines are cut between syllables.
- Texts from top to bottom, and the rules of a language when they are not the
  ones of its alphabet.
- Fonts that only have Apple's tables or the old codes for Thai, Burmese as
  Zawgyi writes it, the Arabic of fonts without rules for it, and the Syriac
  mark that is stretched over a word.
- Letters are not fitted to the pixels (no hinting); they are placed by
  quarters of one.

### Screen readers

Texts and fields are told as they are. What something else is, the design
says; the pieces of the kit do it already.

```
Box {
    reader-role: button;                 // what it is
    reader-name: @say("Notes" => "New"); // if its texts do not say it
    reader-enabled: root.enabled;
    reader-press => { root.add(); }      // what pressing it does
}
```

| | |
|---|---|
| `reader-role` | `none` (nor what is inside), `button`, `checkbox`, `switch`, `radio`, `choice`, `tab`, `tabs`, `list`, `row`, `table`, `image`, `slider`, `progress`, `link`, `menu`, `menu-item`, `heading`, `text`, `group`, `dialog`, `alert`, `tip` |
| `reader-name`, `reader-about`, `reader-value` | What it is called, what more there is to say, and what it has now |
| `reader-checked`, `reader-selected`, `reader-open`, `reader-enabled` | How it is |
| `reader-now`, `reader-least`, `reader-most`, `reader-step` | The amount of a `slider` or a `progress` |
| `reader-current` | Of a list or a menu with the keyboard, the one it is at |
| `reader-press`, `reader-move-to(v)` | What a reader can do with it |

A control without a name is called as the `group` around it. Nothing is worked
out until there is a reader.

## How it is checked

The crates have tests (`crates/gui-build/tests/designs.rs` compiles small
designs and runs them without a screen; the tables of Unicode are tried with
the ones it publishes, `tools/unicode.py --test`), and `tools/check.sh` draws
every page of the gallery, by the processor, OpenGL and Vulkan. `cargo run -p axiokyn-kit-build --example check` reads a design
in less than a second and says what is wrong with it; for a design that does
not use the kit, `cargo run -p axiokyn-gui-build --example design -- FILE.ui`.

## Worth knowing

- Assigning a property in code cuts its binding: `checked: App.wrap` stops
  following `App.wrap` at the first `checked = …`. Join them (`<->`), or give
  back the change through a callback.
- A property without a value has its type's: `false`, 0, `""`, transparent,
  and the first one of an enumeration (a key's answer is `reject`).
- Each window has globals of its own: what is set in one is not seen in
  another. The kit fills its own in every window; an app that shows the same
  in two has to set it in both.
- A letter being composed (accents, input methods) does not widen its field
  until it is written.
- Redoing leaves the caret after what was redone.
- A screen reader is not told of a picture without a `reader-role: image` and
  a name.
- If the element with the keyboard goes away or is hidden, nobody has it, and
  the shortcuts of the window stop: give it to another one before that.
- The icons of a theme can take their colours from the desktop:
  `gui::Image::from_styled_svg(file, ".ColorScheme-Text{color:#fff}")`.
- The menu of the desktop for a window (move, close, always on top) is
  `kit::window_drag::show_menu`.
- A partial repaint paints exactly what a whole one would.
