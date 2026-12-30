# SPDX-License-Identifier: GPL-3.0-or-later
# For the scripts that work on an app (sourced, with $app its folder): who it
# is, from its desktop entry, packaging/<id>.desktop.
desktop="$(ls "$app"/packaging/*.desktop 2>/dev/null | head -1)"
[ -f "$desktop" ] || { echo "$app has no packaging/<id>.desktop" >&2; exit 1; }
id="$(basename "$desktop" .desktop)"                               # com.axiokyn.Name
name="$(sed -n 's/^Name=//p' "$desktop" | head -1)"                # Name
bin="$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' "$desktop" | head -1)"    # its program
if [ -z "$id" ] || [ -z "$name" ] || [ -z "$bin" ]; then
    echo "$desktop has to say Name= and Exec=" >&2
    exit 1
fi
# Where cargo builds it: the workspace's folder, above or in $app.
workspace="$(dirname "$(cd "$app" && cargo locate-project --workspace --message-format plain)")"
target="${CARGO_TARGET_DIR:-$workspace/target}"
# What an app says of itself in its Cargo.toml, all of it optional:
#   [workspace.metadata.axiokyn]
#   window = "snip-settings"     the program with the window, if it is another
#   systems = "linux"            it is only for Linux
said() { sed -n "/^\\[workspace.metadata.axiokyn\\]/,/^\\[/s/^$1 = \"\\(.*\\)\"\$/\\1/p" "$workspace/Cargo.toml"; }
window="$(said window)"
window="${window:-$bin}"
