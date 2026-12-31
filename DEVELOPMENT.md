# Working on the SDK

- `tools/check.sh` before finishing a change: format, icons, texts, warnings,
  tests, pictures of the gallery by the processor and the graphics card, a type
  check for Windows, licenses. Seconds when little has changed.
- `cargo run` opens the gallery. A new piece goes there and in
  `docs/components.md`; without that, nobody finds it.
- To read a design without building anything:
  `cargo run -p axiokyn-kit-build --example check -- path/to/ui/main.ui`.
- The apps name the SDK by its path: a change reaches all of them the next time
  they are built. What a piece already does for one stays; what is new is a
  property that is off until it is said.

## Rules

- What only one app needs stays in that app.
- `crates/kit/src` knows nothing of the design; `crates/kit/glue` is compiled
  inside each app (it needs the windows made from its design), so it is short.
- The window buttons are Windows' style, 46 × 32, in the corner, and do not
  grow with the interface scale.
- No texts put together from pieces, no colours outside `Theme`.
- An icon is added with `tools/icons.py`, a text with `tools/texts.py`: the
  files they write are not edited by hand.
- No crates from outside: there are none, and the check fails with one. What
  the system has is opened while running (`base::library`), so an app starts
  without it; Windows' functions are declared where they are used
  (`raw-dylib`), none newer than Windows 10 1703.
- What is taken from others goes in `THIRD-PARTY.md`.
- An app weighs little, and stays so: look at the size of the release build of
  the gallery before and after something big. `.cargo/config.toml` asks the
  compiler for less repeated code, so a small function that is called for each
  letter or pixel says `#[inline]`.
- The fonts are made by `tools/fonts.py` from the files of their authors: one
  for all the weights, without what the engine does not read.
- What paints does it in the three ways: a new `Paint` or a shape goes in
  `draw.rs` and in `gpu/shaders/paint.glsl` (then `tools/shaders.sh`), and the
  pictures of the check compare them.
- The processor paints on tiles of a few pixels (`gui/tiles.rs`), and a large
  area is noted down and painted by several threads (`gui/noted.rs`). Neither
  may change a pixel: `tiles::tests` compares both with painting one thing over
  the other. What takes long (a letter, an icon) is made by the thread that
  needs it first (`draw::Mask`, `image::Later`), so its work has to be `Send`.
- These are written by a tool from the files of others: `base/unicode/tables.rs`
  (`tools/unicode.py`), `base/font/shape/tables.rs` (`tools/alphabets.py`) and
  `base/wayland/protocol.rs` (`tools/wayland.py`). `--check` says if they
  are up to date.
- Tests that draw run with a limit of memory (`ulimit -v`): one that asked for
  it without end would take the computer with it. `tools/check.sh` does it.

## Notes

- A window without a screen: `tools/shot.sh` for a picture;
  `tools/wl-headless`, a small Wayland desktop, for a real one with its mouse
  and keyboard.
- In the settings file the group "general" is written `[%general]`: the plain
  word is what Qt keeps for keys without a group.
- The fonts of a test come from `crates/kit/fonts`. What needs other alphabets
  uses the system's fonts, and does nothing where there are none.

- The compiler drops an `if` that can never be true; the layout around it has
  to know it is a repeater all the same (`crates/gui-build/src/lower.rs`,
  `arrange`), or it counted what was not there. It came with a panic.
- `kit::run` sets the interface's scale before anything else: it is an
  environment variable, and D-Bus starts threads.
- `target` and `dist` may be links to another disk; `tools/new-app.py` puts a
  new app's beside them when they are.
- Windows' code can be tried in Wine, which is not the same: it tells nothing
  of the folders inside of one that is watched, has no media controls, and the
  notices of a folder are not where Windows puts them.
- `tools/runtime.sh` brings the program an AppImage starts with, and only one
  whose SHA-256 it knows; after looking at a new one of theirs, it is put there.
  The Windows check keeps its system libraries in `target/win-sysroot`.
