#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Type-checks the workspace for Windows (x86_64-pc-windows-msvc) from Linux.
# Nothing is linked: it catches what does not compile there, nothing more.
#   tools/check-windows.sh [APP] [cargo check args…]
# APP is an app's folder; without it, the SDK itself.
# The Windows standard library is downloaded once from static.rust-lang.org
# into the SDK's target/win-sysroot (the Flatpak's Rust has no rustup to add targets).
set -euo pipefail
sdk="$(cd "$(dirname "$0")/.." && pwd)"
root="$sdk"
if [ -d "${1:-}" ]; then
    root="$(cd "$1" && pwd)"
    shift
fi
cd "$root"
triple=x86_64-pc-windows-msvc
ver=$(rustc -V | awk '{print $2}')
sysroot="$sdk/target/win-sysroot"      # one for every app
if [ ! -d "$sysroot/lib/rustlib/$triple" ] || [ "$(cat "$sysroot/version" 2>/dev/null)" != "$ver" ]; then
    rm -rf "$sysroot" && mkdir -p "$sysroot/lib/rustlib"
    tmp=$(mktemp -d)
    curl -sSfL "https://static.rust-lang.org/dist/rust-std-$ver-$triple.tar.xz" | tar xJ -C "$tmp"
    mv "$tmp"/rust-std-*/rust-std-$triple/lib/rustlib/$triple "$sysroot/lib/rustlib/"
    rm -rf "$tmp"
    host=$(rustc -vV | sed -n 's/^host: //p')
    ln -sfn "$(rustc --print sysroot)/lib/rustlib/$host" "$sysroot/lib/rustlib/$host"
    echo "$ver" > "$sysroot/version"
fi
# Only the target's crates take the sysroot; build scripts and proc macros
# are built for Linux with the toolchain's own.
RUSTFLAGS="--sysroot $sysroot" CARGO_TARGET_DIR="$root/target/win" \
    exec cargo check --target $triple --workspace --all-targets "$@"
