# Working on the SDK

- `tools/check.sh` before finishing a change: format, icons, texts, warnings,
  tests, pictures of the gallery, a type check for Windows, licenses. Seconds
  when little has changed.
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
- What is taken from others goes in `THIRD-PARTY.md`.
- Tests that draw run with a limit of memory (`ulimit -v`): one that asked for
  it without end would take the computer with it. `tools/check.sh` does it.

## Notes

- The compiler drops an `if` that can never be true; the layout around it has
  to know it is a repeater all the same (`crates/gui-build/src/lower.rs`,
  `arrange`), or it counted what was not there. It came with a panic.
- `kit::run` sets the interface's scale before anything else: it is an
  environment variable, and D-Bus starts threads.
- `target` and `dist` may be links to another disk; `tools/new-app.py` puts a
  new app's beside them when they are.
- The AppImages need a type 2 runtime in `target/appimage-runtime-x86_64`, and
  the Windows check its system libraries in `target/win-sysroot`: both say how
  to get them when they are missing.
