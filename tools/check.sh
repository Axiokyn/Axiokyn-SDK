#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Everything that can catch a bug before people do, in one go:
#   tools/check.sh [APP]
# APP is an app's folder; without it, the SDK itself with its gallery: the
# format, a build without warnings, clippy, the tests, a type check for
# Windows, the licenses, the translations, and pictures of its windows without
# a screen (they are in the app's target/pictures).
# Exit status 0 only when every step passed; a summary at the end.
set -uo pipefail
sdk="$(cd "$(dirname "$0")/.." && pwd)"
own=1
app="$sdk/gallery"
folder="$sdk"
if [ -d "${1:-}" ]; then
    own=0
    app="$(cd "$1" && pwd)"
    folder="$app"
fi
. "$sdk/tools/app.sh"
cd "$folder"
results=()
step() { # name command...
    local name="$1" start=$SECONDS
    shift
    echo "== $name"
    if "$@"; then
        results+=("OK     $name ($((SECONDS - start)) s)")
    else
        results+=("FAILED $name ($((SECONDS - start)) s)")
    fi
}

# Warnings, also the ones of the design's compiler: cargo replays them on
# every build, so a warning stays until it is fixed. (--message-format goes
# right after the subcommand: after "--" it would reach rustc.)
no_warnings() { # cargo subcommand, arguments...
    local out sub="$1"
    shift
    out=$(cargo "$sub" --message-format=short "$@" 2>&1)
    local status=$?
    out=$(grep -E '^[^ ]+: (warning|error)|^(warning|error)' <<< "$out" | sort -u)
    [ -n "$out" ] && echo "$out"
    [ $status = 0 ] && [ -z "$out" ]
}
# The tests that draw have a limit of memory: one that asked for it without
# end would take the computer with it.
tests() {
    cargo test --quiet --workspace --no-run 2>&1 | grep -E '^error' && return 1
    (ulimit -v 6000000; ulimit -c 0; timeout 300 cargo test --quiet --workspace)
}
# The settings and each page, drawn without a panic and with something in them,
# and the same by the processor, OpenGL and Vulkan (where there is a driver).
pictures() {
    local out="$target/pictures/$bin" bad=0 n=0 p f all_shots=()
    mkdir -p "$out"
    : > "$out/cards.txt"
    local pages
    pages=$(sed -n 's/^ *{ id: "\([^"]*\)", text: .*icon: .*/\1/p' "$app/ui/ui/main.ui" |
        while read -r p; do grep -q "Shell.page == \"$p\"" "$app/ui/ui/main.ui" && echo "$p"; done)
    local all=("settings-general WINDOW=settings" "settings-appearance WINDOW=settings PAGE=appearance"
        "settings-about WINDOW=settings PAGE=about" "light SET=appearance/skin=Axiokyn\ Light")
    for p in $pages; do all+=("page-$p PAGE=$p"); done
    for f in "${all[@]}"; do
        eval "set -- $f"
        f="$out/$1.png"
        shift
        "$sdk/tools/shot.sh" "$app" "$f" CARDS=1 "$@" >/dev/null 2>"$f.txt" &
        n=$((n + 1))
        all_shots+=($!)
        [ $((n % 4)) = 0 ] && wait "${all_shots[@]}"
    done
    wait "${all_shots[@]}"
    for f in "${all[@]}"; do
        f="$out/${f%% *}.png"
        # A window with nothing drawn is some 3 KB.
        grep -hE '^(OpenGl|Vulkan): ' "$f.txt" >> "$out/cards.txt"
        sed -i -E '/^(OpenGl|Vulkan): (not compared|.*by [0-3] of 255)/d' "$f.txt"
        if [ -s "$f.txt" ] || [ ! -s "$f" ] || [ "$(stat -c %s "$f")" -lt 5000 ] || [ "$f" -ot "$target/debug/$window" ]; then
            echo "$f"
            cat "$f.txt"
            bad=1
        else
            rm -f "${f:?}.txt"
        fi
    done
    echo "$n pictures in $out"
    sed -E 's/^(\w+): .*\((.*)\)$/the same with \1: \2/' "$out/cards.txt" | sort | uniq -c
    return $bad
}

# What was written from the files of others, where these are: the ones of
# Unicode after tools/unicode.py has downloaded them, Wayland's in the system.
tables() {
    local bad=0
    if [ -d "$sdk/target/ucd" ]; then
        "$sdk/tools/unicode.py" --check || bad=1
        "$sdk/tools/alphabets.py" --check || bad=1
    fi
    if [ -d /usr/share/wayland-protocols ]; then "$sdk/tools/wayland.py" --check || bad=1; fi
    return $bad
}
# Nothing comes from outside, on any system.
own_code() {
    local out
    out=$(cargo tree --offline --workspace -e normal,build,dev --target all --prefix none -f '{p}') || return 1
    ! grep -vE "^$|\($sdk/" <<< "$out" | sort -u | grep .
}

# What makes the AppImages is apart, so that no app builds it.
packer() {
    local at="$sdk/tools/mkappimage/Cargo.toml"
    cargo fmt --manifest-path "$at" --check && CARGO_TARGET_DIR="$target" no_warnings clippy --manifest-path "$at" &&
        [ "$(grep -c '^\[\[package' "$sdk/tools/mkappimage/Cargo.lock")" = 1 ]
}

# Windows has a target folder of its own: it goes on beside the rest.
windows() {
    wait "$windows"
    local status=$?
    cat "$target/windows.txt"
    return $status
}
only_linux="$([ "$(said systems)" = linux ] && echo 1 || true)"
if [ -z "$only_linux" ]; then
    "$sdk/tools/check-windows.sh" "$folder" --quiet >"$target/windows.txt" 2>&1 &
    windows=$!
fi

step "format (cargo fmt)" cargo fmt --all --check
[ $own = 1 ] && step "the packer" packer
[ $own = 1 ] && step "icons" "$sdk/tools/icons.py" --check
[ $own = 1 ] && step "the kit's translations" "$sdk/tools/texts.py" --check
step "translations" "$sdk/tools/texts.py" "$app" --check
step "build" no_warnings build
step "clippy" no_warnings clippy --keep-going --workspace --all-targets
step "tests" tests
[ $own = 1 ] && step "nothing from outside" own_code
[ $own = 1 ] && step "tables" tables
[ $own = 1 ] && command -v glslc >/dev/null && step "shaders" "$sdk/tools/shaders.sh" --check
step "pictures" pictures
[ -z "$only_linux" ] && step "Windows (cargo check)" windows
# (After the Windows check: it needs that system's crates too, if an app has any.)
step "licenses of the crates" "$sdk/tools/licenses.py" "$folder" --check
# Licenses compatible with the GPL, security advisories, crate sources
# (deny.toml), when cargo-deny is installed (cargo install cargo-deny --locked).
deny="$(command -v cargo-deny || echo "$HOME/.cargo/bin/cargo-deny")"
# Each system on its own: with both at once it counts what a crate only used on
# Windows would need on Linux.
allowed() {
    local t bad=0
    for t in x86_64-unknown-linux-gnu ${only_linux:-x86_64-pc-windows-msvc}; do
        [ "$t" = 1 ] && continue
        "$deny" --config "$sdk/deny.toml" --log-level error --target "$t" check || bad=1
    done
    return $bad
}
[ -x "$deny" ] && step "dependencies (cargo-deny)" allowed

echo
printf '%s\n' "${results[@]}"
! printf '%s\n' "${results[@]}" | grep -q '^FAILED'
