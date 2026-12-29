#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes crates/kit/ui/icons.ui and the gallery's page of icons from the SVG
files in crates/kit/icons (line) and crates/kit/icons/solid.

To add an icon: draw it on a 24 x 24 view box in one colour (the design tints
it), save it as crates/kit/icons/<name>.svg, its solid twin, if it has one, as
crates/kit/icons/solid/<name>.svg, and run this. `--check` only says whether
the files are up to date.
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICONS = ROOT / "crates/kit/icons"

KIT = """// SPDX-License-Identifier: GPL-3.0-or-later
// Made by tools/icons.py from icons/ (line) and icons/solid/: the icon set,
// tinted with `recolor`. Not to be edited by hand.

import {{ Theme }} from "theme.ui";

export global Icons {{
{icons}
    // The app's own icon (packaging/icons/icon.svg).
    shown <image> logo: @picture("@app/icon.svg");
}}
"""

PAGE = """// Made by tools/icons.py. Not to be edited by hand.

import {{ ScrollArea, UiText, Theme, Icons }} from "@kit";

struct Named {{
    name: string,
    icon: image,
}}

export component IconsPage is ScrollArea {{
    margin: Theme.page-margin;
    own <[Named]> all: [
{icons}
    ];
    grid := Box {{
        own <int> columns: max(1, floor(self.width / 112px));
        own <length> cell: self.width / self.columns;
        height: ceil(root.all.length / self.columns) * 84px;
        for x[i] in root.all: Box {{
            x: round(mod(i, grid.columns) * grid.cell / 1px) * 1px;
            y: floor(i / grid.columns) * 84px;
            width: grid.cell;
            height: 84px;
            Image {{
                x: floor((parent.width - 24px) / 2px) * 1px;
                y: 18px;
                width: 24px;
                height: 24px;
                source: x.icon;
                recolor: Theme.text;
            }}
            UiText {{
                x: 4px;
                y: 54px;
                width: parent.width - 8px;
                text: x.name;
                font-size: 11px;
                color: Theme.text-dim;
                align-across: center;
                overflow: cut-short;
            }}
        }}
    }}
}}
"""


def main() -> int:
    names = sorted(p.stem for p in ICONS.glob("*.svg"))
    solid = {p.stem for p in (ICONS / "solid").glob("*.svg")}
    if lost := solid - set(names):
        sys.exit(f"solid icons without a line one: {', '.join(sorted(lost))}")
    kit = []
    for n in names:
        line = f'@picture("../icons/{n}.svg")'
        if n in solid:
            line = f'Theme.solid-icons ? @picture("../icons/solid/{n}.svg") : {line}'
        kit.append(f"    shown <image> {n}: {line};")
    page = [f'        {{ name: "{n}", icon: Icons.{n} }},' for n in names]
    files = {
        ROOT / "crates/kit/ui/icons.ui": KIT.format(icons="\n".join(kit)),
        ROOT / "gallery/ui/ui/icons.ui": PAGE.format(icons="\n".join(page)),
    }
    old = [f for f, text in files.items() if not f.is_file() or f.read_text() != text]
    if "--check" in sys.argv:
        for f in old:
            print(f"{f.relative_to(ROOT)} is not up to date: tools/icons.py")
        return bool(old)
    for f in old:
        f.write_text(files[f])
        print(f"written {f.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
