#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puts an app in the user's menu, with its icon, so that the desktop shows the
# right one in the panel and tells its windows apart:
#   tools/install-user.sh APP [PROGRAM]
# PROGRAM is its AppImage or the program built (default: the AppImage in the
# app's dist, else the release build).
set -euo pipefail
sdk="$(cd "$(dirname "$0")/.." && pwd)"
[ -d "${1:-}" ] || { sed -n '3,7p' "$0" | cut -c3-; exit 1; }
app="$(cd "$1" && pwd)"
. "$sdk/tools/app.sh"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
icons="$data/icons/hicolor"
program="${2:-$app/dist/${name// /-}-x86_64.AppImage}"
[ -n "${2:-}" ] || [ -x "$program" ] || program="$target/release/$bin"
program="$(realpath "$program")"
[ -x "$program" ] || { echo "not there, or not a program: $program" >&2; exit 1; }
install -Dm644 "$app/packaging/icons/icon.svg" "$icons/scalable/apps/$id.svg"
for png in "$app"/packaging/icons/png/*.png; do
    size="$(basename "$png" .png)"
    install -Dm644 "$png" "$icons/${size}x${size}/apps/$id.png"
done
# The path is quoted: it may have spaces.
mkdir -p "$data/applications"
sed -e "s|^Exec=$bin|Exec=\"$program\"|" -e "s|^TryExec=.*|TryExec=$program|" "$desktop" \
    > "$data/applications/$id.desktop"
echo "Installed: $data/applications/$id.desktop -> $program"
command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$icons" || true
