# Working on @NAME@

`@SDK@/docs/start.md` says how an app is made; `docs/components.md` there has
every piece, and `cargo run` in the SDK's folder shows them all.

- `ui/ui/`: the design. `main.ui` is the window, `state.ui` what it and Rust
  tell one another.
- `app/src/main.rs`: who the app is (`APP`) and what it does.
- `i18n/`: a `.po` for each language besides English. After changing a text,
  `tools/sdk texts`.
- `packaging/`: the desktop entry, the AppStream file and the icon. After
  changing `icons/icon.svg`, `tools/sdk app-icon`.
- `tools/sdk check` before giving it to anyone; `tools/sdk appimage --fast`
  makes the AppImage to try out.

What another app could use too (a control, something of the desktop) goes in
the SDK, not here.

## Notes

