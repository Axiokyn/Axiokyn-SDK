#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds an app's AppImage, dist/<Name>-x86_64.AppImage in its folder:
#   tools/appimage.sh APP [--fast]
# --fast: the "fast" profile (optimized, no fat LTO): seconds after a change
# instead of minutes, for AppImages to try out; publish without it.
# The runtime it starts with is an AppImage type 2 one, in the SDK's
# target/appimage-runtime-x86_64 or in $APPIMAGE_RUNTIME (get one from
# https://github.com/AppImage/type2-runtime/releases). tools/mkappimage does
# the rest: no appimagetool is needed.
# The program is built against this system's glibc: it runs on distributions
# with the same one or newer.
set -euo pipefail
sdk="$(cd "$(dirname "$0")/.." && pwd)"
[ -d "${1:-}" ] || { sed -n '3,5p' "$0" | cut -c3-; exit 1; }
app="$(cd "$1" && pwd)"
profile=release
[ "${2:-}" = --fast ] && profile=fast
. "$sdk/tools/app.sh"
runtime="${APPIMAGE_RUNTIME:-$sdk/target/appimage-runtime-x86_64}"
[ -f "$runtime" ] || { echo "no AppImage runtime at $runtime (see the comment at the top)" >&2; exit 1; }

(cd "$app" && cargo build --profile "$profile" --bin "$bin") &
building=$!
CARGO_TARGET_DIR="$sdk/target" cargo build --release -q --manifest-path "$sdk/tools/mkappimage/Cargo.toml"
wait "$building"

work="${target:?}/appimage/${bin:?}"
rm -rf "${target:?}/appimage/${bin:?}"
dir="$work/AppDir"
mkdir -p "$dir"
"$sdk/tools/install-files.sh" "$app" "$target/$profile/$bin" "$dir/usr"
install -Dm644 "$desktop" "$dir/$id.desktop"
install -Dm644 "$app/packaging/icons/icon.svg" "$dir/$id.svg"
install -Dm644 "$app/packaging/icons/png/256.png" "$dir/.DirIcon"
cat > "$dir/AppRun" <<RUN
#!/bin/sh
here="\$(dirname "\$(readlink -f "\$0")")"
exec "\$here/usr/bin/$bin" "\$@"
RUN
chmod 755 "$dir/AppRun"

mkdir -p "$app/dist"
out="$app/dist/${name// /-}-x86_64.AppImage"
# Written aside and renamed over: an AppImage still running (being tried)
# cannot be written to ("Text file busy"), but it can be replaced.
"$sdk/target/release/mkappimage" "$dir" "$runtime" "$out.part"
# What comes out of it has to be what was put in.
(cd "$work" && "$out.part" --appimage-extract > /dev/null && diff -r --no-dereference AppDir squashfs-root)
rm -rf "${work:?}/squashfs-root"
mv -f "$out.part" "$out"
(cd "$app/dist" && sha256sum "$(basename "$out")" > "$(basename "$out").sha256")
echo "$out"
