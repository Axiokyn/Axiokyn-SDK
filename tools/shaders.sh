#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Compiles the program that paints with Vulkan, after changing it
# (crates/gui/src/gpu/shaders/paint.glsl). OpenGL takes it as it is. It needs
# glslc (shaderc). With --check, only says whether what is there is up to date.
set -euo pipefail
cd "$(dirname "$0")/../crates/gui/src/gpu/shaders"
out=.
if [ "${1:-}" = --check ]; then
    out="$(mktemp -d)"
    trap 'rm -rf "${out:?}"' EXIT
fi
for stage in vert:VERTEX frag:FRAGMENT; do
    glslc -O -std=450core --target-env=vulkan1.0 -fshader-stage="${stage%%:*}" -D"${stage##*:}" -x glsl paint.glsl \
        -o "$out/paint.${stage%%:*}.spv"
    if [ "$out" != . ]; then
        cmp -s "$out/paint.${stage%%:*}.spv" "paint.${stage%%:*}.spv" || { echo "paint.${stage%%:*}.spv is old: run tools/shaders.sh"; exit 1; }
    fi
done
