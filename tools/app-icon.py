#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes an app's PNG icons (and its Windows icon) from its packaging/icons/icon.svg.

    tools/app-icon.py path/to/the/app

icon.svg is square. When it has a small twin, icon-small.svg (thicker strokes,
less detail), the sizes up to 48 px are drawn from that one. Every size is
drawn from the vector, never scaled down from a larger picture. It needs
librsvg's `rsvg-convert`; the .ico is written here.
"""
import pathlib
import shutil
import struct
import subprocess
import sys

SIZES = [16, 22, 24, 32, 48, 64, 128, 256, 512]
ICO = [16, 24, 32, 48, 64, 128, 256]


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    if not shutil.which("rsvg-convert"):
        sys.exit("rsvg-convert is missing (librsvg2-tools in Fedora, librsvg2-bin in Debian)")
    icons = pathlib.Path(sys.argv[1]) / "packaging/icons"
    small = icons / "icon-small.svg"
    (icons / "png").mkdir(exist_ok=True)
    for size in SIZES:
        source = small if size <= 48 and small.is_file() else icons / "icon.svg"
        out = icons / f"png/{size}.png"
        subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), "-o", str(out), str(source)], check=True)
    # An .ico may hold PNG files as they are (since Windows Vista).
    pngs = [(s, (icons / f"png/{s}.png").read_bytes()) for s in ICO]
    at = 6 + 16 * len(pngs)
    head = struct.pack("<HHH", 0, 1, len(pngs))
    for size, png in pngs:
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), at)
        at += len(png)
    (icons / "icon.ico").write_bytes(head + b"".join(png for _, png in pngs))
    print(f"{icons}: {len(SIZES)} sizes and icon.ico")


if __name__ == "__main__":
    main()
