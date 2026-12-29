#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Installs an app's files under a prefix, the way packages lay them out:
#   tools/install-files.sh APP BINARY PREFIX
# The program, the desktop entry, the AppStream metainfo, the icons and the
# licenses. The AppImage uses it (PREFIX = AppDir/usr); a Flatpak can too
# (PREFIX = /app).
set -euo pipefail
sdk="$(cd "$(dirname "$0")/.." && pwd)"
app="$(cd "$1" && pwd)"
binary="$2"
prefix="$3"
. "$sdk/tools/app.sh"

install -Dm755 "$binary" "$prefix/bin/$bin"
install -Dm644 "$desktop" "$prefix/share/applications/$id.desktop"
if [ -f "$app/packaging/$id.metainfo.xml" ]; then
    install -Dm644 "$app/packaging/$id.metainfo.xml" "$prefix/share/metainfo/$id.metainfo.xml"
fi
install -Dm644 "$app/packaging/icons/icon.svg" "$prefix/share/icons/hicolor/scalable/apps/$id.svg"
for png in "$app"/packaging/icons/png/*.png; do
    size="$(basename "$png" .png)"
    install -Dm644 "$png" "$prefix/share/icons/hicolor/${size}x${size}/apps/$id.png"
done
docs="$prefix/share/doc/$bin"
# What the app does not have of its own is the SDK's.
for f in LICENSE THIRD-PARTY.md; do
    from="$app/$f"
    [ -f "$from" ] || from="$sdk/$f"
    install -Dm644 "$from" "$docs/$f"
done
crates="$app/licenses"
[ -d "$crates" ] || crates="$sdk/licenses"
for f in "$crates"/*; do install -Dm644 "$f" "$docs/licenses/$(basename "$f")"; done
for font in "$sdk"/crates/kit/fonts/*/; do
    if [ -f "$font/OFL.txt" ]; then install -Dm644 "$font/OFL.txt" "$docs/fonts/$(basename "$font")/OFL.txt"; fi
done
