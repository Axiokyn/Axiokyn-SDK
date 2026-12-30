#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Says where the program an AppImage starts with is (an AppImage type 2
# "runtime"). The first time it brings it, and only one of those that were
# looked at: any other file is refused.
#   tools/runtime.sh
set -euo pipefail
file="$(cd "$(dirname "$0")/.." && pwd)/target/appimage-runtime"
from=https://github.com/AppImage/type2-runtime/releases/download
# The last one of theirs (commit fedfad5), while it is; then the one with a date.
known="continuous 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
20251108 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
is() { echo "$1  $2" | sha256sum -c --status - 2>/dev/null; }
while read -r release sum; do
    if [ -f "$file" ] && is "$sum" "$file"; then
        echo "$file"
        exit 0
    fi
done <<< "$known"
mkdir -p "$(dirname "$file")"
while read -r release sum; do
    if curl -fsSL --proto '=https' -A curl -o "$file.part" "$from/$release/runtime-x86_64" && is "$sum" "$file.part"; then
        mv "$file.part" "$file"
        echo "$file"
        exit 0
    fi
done <<< "$known"
rm -f "$file.part"
echo "no AppImage runtime: what $from has is not what was looked at" >&2
exit 1
