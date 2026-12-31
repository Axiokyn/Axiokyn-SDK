# Interfaces written in Rust

[← Back](../README.md)

`crates/view` is for an app whose screens are easier to say in Rust than in a
design: the ones made of what the app has at each moment (a history, a file
with its changes, lists of lists) more than of controls that are always there.
Origo is one.

| | A design (`.ui`), with the kit | `crates/view` |
|---|---|---|
| What a screen is | Properties that follow one another | A function that makes it again from what the app has |
| When something changes | Only what depends on it is worked out | The whole window, in one or two thousandths of a second; only the pixels that changed are painted |
| What comes made | The window, the settings, every piece | Every piece, painted the same, and the window's shadow and edges; the settings are the app's |
| The look | The same 41 skins | The same 41 skins |
| Languages, screen readers | Yes | Languages are the app's; readers are only told of its fields |

If in doubt, a design: it does more on its own and takes less of the computer.

## An app

`crates/view/examples/tasks.rs` is a whole one, with a field, a list and a
picture: `cargo run -p axiokyn-view --example tasks`. This is what it has:

```rust
struct Tasks { all: Vec<(SharedString, bool)>, new: Entity<InputState>, _heard: Subscription }

impl Render for Tasks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.all.iter().enumerate().map(|(i, (text, _))| {
            div()
                .id(i)
                .p(px(8.))
                .hover(|s| s.bg(rgb(0x2a2f3a)))
                .on_click(cx.listener(move |me, _: &ClickEvent, _, cx| {
                    me.all[i].1 ^= true;
                    cx.notify();
                }))
                .child(text.clone())
        });
        div().size_full().flex().flex_col().gap(px(12.)).children(rows)
    }
}
```

- What the app has lives in **entities**: `cx.new(|cx| …)` makes one,
  `read(cx)` looks at it and `update(cx, |it, cx| …)` changes it. After a
  change that is seen, `cx.notify()`: the window is made again at the next
  frame, once however many times it is said.
- The one that is shown is a `Render`; a piece used in many places, a
  `RenderOnce`; a function that gives back an element is often enough.
- An entity hears another with `cx.observe` (it said `notify`) or
  `cx.subscribe` (it `emit`ted something). What they give back has to be kept:
  when it is dropped, it stops hearing. `detach` is for ever.
- An app starts with `application(&APP).with_assets(Files).run(|cx| …)`, after
  `startup::begin(&APP)`. The fonts it uses are given with `cx.add_font`: the
  kit's are in `kit::fonts`.

## Elements

`div()` is nearly everything; `svg()` is a picture of one colour, `img()` one
as it is, a text is an element as it is written, and `canvas()` paints on its
own.

- **Places** are those of CSS: `flex`, `flex_col`, `flex_1`, `gap`, `p`,
  `absolute`, `inset_0`, `min_w_0`, `overflow_hidden`… The names say the same
  as Tailwind's. Of a grid there are only columns that are all as wide
  (`grid_cols`).
- **`id`** is needed by what has to be remembered from one frame to the next:
  what is clicked, what scrolls, what has `active`, `tooltip` or an animation.
  Two in the same place cannot have the same one.
- **Over everything else:** `deferred(…)` is painted last, and `anchored()`
  stays inside the window. With `occlude()`, the mouse does not get to what is
  under it.
- **Lists:** `uniform_list` for rows that are all as tall, `list` for the ones
  that are not. Both only make the rows in sight. With more than some hundred
  rows, always one of them.
- **The wheel** moves what scrolls. What moves in another way (a board, a map)
  hears it with `on_scroll_wheel`, which says if it was a step of a wheel or the
  fingers on a touchpad, and takes it with `cx.stop_propagation()`.
- **Fields** (`component::input`) are the engine's: input methods, the
  clipboard, undo, and `masked` for a secret, which is not copied nor told to
  a screen reader.
- **What the app lays out by itself** (a page, a map, a long document that
  zooms) does not have to be made of elements: in a `canvas()`,
  `window.paint_pieces(bounds, zoom, pieces)` paints pieces of the engine
  (`axiokyn_gui::pieces::Piece`) made once and kept. Moving them or making them
  bigger is only another `bounds` or `zoom`: nothing is laid out again, and the
  letters are drawn at the size they are seen (`paint_moving_pieces`, while the
  zoom is on its way, takes less care and less time: its large drawings are the
  ones there were, stretched, and `Image::behind` gives what it takes to paint
  them again on another thread). Its texts are
  `axiokyn_gui::text::letters`, which says where each letter goes, and
  `Written`, which paints them where the app put them.

## The pieces every app has

A button looks the same in all the apps, whatever they are written with. The
look is in `axiokyn_base::style` (here, `axiokyn_view::look`): `Style::of(skin,
accent, density)` says what each thing is painted with, and
`component::controls` has them made: `button`, `icon_button`, `switch`,
`check_box`, `segmented`, `tabs`, `badge`, `tooltip`, `menu`, `card` and the
buttons of the window.

```rust
let s = Style::of(skin("Axiokyn"), None, Density::Comfortable);
Theme::update(cx, |t| t.style = s.clone());   // for the fields, the sliders, the scroll bars

controls::button("save", "Save")
    .kind(Kind::Primary)
    .icon("icons/check.svg")
    .paint(&s)
    .on_click(cx.listener(|me, _, _, cx| me.save(cx)))
```

What is only the app's goes over that: a piece comes back as a `div`, so it can
be given a width, a tooltip or something inside. What has no piece takes its
face from the style (`s.card()`, `s.row(chosen, over)`) with
`controls::faced`. `cargo run -p axiokyn-view --example pieces` shows them all.

An app that paints by hand uses the same `Style`: it needs only
`axiokyn-base`.

## The mouse and the keys

They are heard from the inside to the outside. `cx.stop_propagation()` ends it
there: what is around, and what is under a layer that covers it, does nothing
with it, nor takes the keyboard. A layer that closes when something else is
pressed has to say it, or the same press would do both things.

`Tab` goes over the fields, the sliders and whatever says `tab_stop(true)`, in
the order they are written, but for what is under something with `occlude()`.

## Things that take time

```rust
cx.spawn(async move |me, cx| {
    let notes = cx.background_spawn(async move { read_all(&folder) }).await;
    let _ = me.update(cx, |me, cx| {
        me.notes = notes;
        cx.notify();
    });
})
.detach();
```

`spawn` runs on the window's thread between one frame and another;
`background_spawn`, on others. A task that is dropped is not run any further.
`channel` brings things from a thread of the app's own.

## What moves

`with_animation(id, Animation::new(…), |element, how_far| …)`, and
`with_spring` for what goes after something. While anything moves the window is made again at every
frame, so:

- What repeats and only decorates says `while_active()`: it stays where it is
  while another program is in use, and the app asks nothing of the computer.
- `cx.set_reduce_motion(true)` takes everything to its end at once.

## Trying it

`stage::Stage` is the app without a screen, where time only passes when it is
told to: it clicks, writes, drops files, says which texts are seen (not the ones
under something) and where,
and gives the picture. The end of the example uses it; `crates/view/tests/screen.rs` has more.

```rust
let s = Stage::new(Files)?;
let window = s.update(start)?;
s.resize([420., 520.], 1.);
s.draw();
s.click([100., 30.], MouseButton::Left);
s.type_text("Water the plants");
s.press_keys("enter");
```

## Coming from gpui

The names are gpui's where they mean the same, and most screens only change
where they are taken from. What is not the same:

- `application(&APP)` and `WindowOptions` are smaller, and `open_window` gives
  back a `WindowId`.
- There are no key maps: `on_key_down` says which key it was. The only actions
  are what a field is about to do with the arrows and Escape
  (`capture_action`).
- `on_click` is the left button's.
- Icons are painted by the engine, not by the card, so there is nothing to
  warm up nor any limit of pictures.
