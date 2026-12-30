#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# A picture of an app without a screen, with settings of its own:
#   tools/shot.sh APP OUT.png [VARIABLE=value…]
# The variables (without AXIOKYN_SCREENSHOT_, docs/start.md has them all):
#   PAGE=lists  WINDOW=settings  SIZE=1100x720  SCALE=1.5
#   EVENTS="click:933,24;key:down"  LANG=es_ES.UTF-8
#   SET="appearance/skin=Ocean;appearance/density=compact"
# The debug build is used; build it first (cargo build).
set -euo pipefail
sdk="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -ge 2 ] || { sed -n '3,10p' "$0" | cut -c3-; exit 1; }
app="$(cd "$1" && pwd)"
out="$(realpath -m "$2")"
shift 2
. "$sdk/tools/app.sh"
# Settings and folders of its own, always the same place and always empty.
home="${target:?}/shot-home/${bin:?}-$$"
mkdir -p "$home"
trap 'rm -rf "${target:?}/shot-home/${bin:?}-$$"' EXIT
all=(HOME="$home" XDG_CONFIG_HOME="$home/c" XDG_DATA_HOME="$home/d" XDG_CACHE_HOME="$home/k" LC_ALL=en_US.UTF-8
    DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent)
for v in "$@"; do
    case "$v" in
        LANG=*) all+=("LC_ALL=${v#LANG=}") ;;
        SET=*)
            mkdir -p "$home/c/$bin"
            # ("general" is written "%general": the plain word is for no group.)
            tr ';' '\n' <<< "${v#SET=}" | sort | awk '
                { i = index($0, "/"); g = substr($0, 1, i - 1)
                  if (g != last) print "[" (tolower(g) == "general" ? "%" : "") g "]"
                  last = g; print substr($0, i + 1) }' > "$home/c/$bin/$bin.conf" ;;
        *) all+=("AXIOKYN_SCREENSHOT_$v") ;;
    esac
done
mkdir -p "$(dirname "$out")"
# A bug that asks for memory without end stops here, not with the computer.
ulimit -c 0
ulimit -v 4000000
env "${all[@]}" AXIOKYN_SCREENSHOT="$out" timeout 60 "$target/debug/$window"
