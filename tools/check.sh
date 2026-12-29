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
    # Those of vendor/ are not ours.
    out=$(grep -E '^[^ ]+: (warning|error)|^(warning|error)' <<< "$out" | grep -vE '(^|/)vendor/|`(parley|softbuffer|zbus)`' | sort -u)
    [ -n "$out" ] && echo "$out"
    [ $status = 0 ] && [ -z "$out" ]
}
# The tests that draw have a limit of memory: one that asked for it without
# end would take the computer with it.
tests() {
    cargo test --quiet --workspace --no-run 2>&1 | grep -E '^error' && return 1
    (ulimit -v 6000000; ulimit -c 0; timeout 300 cargo test --quiet --workspace)
}
# The settings and each page, drawn without a panic and with something in them.
pictures() {
    local out="$target/pictures/$bin" bad=0 n=0 p f
    mkdir -p "$out"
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
        "$sdk/tools/shot.sh" "$app" "$f" "$@" >/dev/null 2>"$f.txt" &
        n=$((n + 1))
        [ $((n % 4)) = 0 ] && wait
    done
    wait
    for f in "${all[@]}"; do
        f="$out/${f%% *}.png"
        # A window with nothing drawn is some 3 KB.
        if [ -s "$f.txt" ] || [ ! -s "$f" ] || [ "$(stat -c %s "$f")" -lt 5000 ] || [ "$f" -ot "$target/debug/$bin" ]; then
            echo "$f"
            cat "$f.txt"
            bad=1
        else
            rm -f "${f:?}.txt"
        fi
    done
    echo "$n pictures in $out"
    return $bad
}

step "format (cargo fmt)" cargo fmt --all --check
[ $own = 1 ] && step "icons" "$sdk/tools/icons.py" --check
[ $own = 1 ] && step "the kit's translations" "$sdk/tools/texts.py" --check
step "translations" "$sdk/tools/texts.py" "$app" --check
step "build" no_warnings build
step "clippy" no_warnings clippy --keep-going --workspace --all-targets
step "tests" tests
step "pictures" pictures
step "Windows (cargo check)" "$sdk/tools/check-windows.sh" "$folder" --quiet
# (After the Windows check: it needs that system's crates too.)
step "licenses of the crates" "$sdk/tools/licenses.py" "$folder" --check
# Licenses compatible with the GPL, security advisories, crate sources
# (deny.toml), when cargo-deny is installed (cargo install cargo-deny --locked).
deny="$(command -v cargo-deny || echo "$HOME/.cargo/bin/cargo-deny")"
[ -x "$deny" ] && step "dependencies (cargo-deny)" "$deny" --config "$sdk/deny.toml" --log-level error check

echo
printf '%s\n' "${results[@]}"
! printf '%s\n' "${results[@]}" | grep -q '^FAILED'
