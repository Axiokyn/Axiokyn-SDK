#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes crates/base/src/unicode/tables.rs: what Unicode says of each letter,
from its data files, which are downloaded once into target/ucd. `--check` only
says whether it is up to date; `--test` runs the tests Unicode publishes.

For a new version of Unicode: change VERSION and run it, then `--test`.
"""
import os
import pathlib
import re
import subprocess
import sys
import urllib.request

VERSION = "17.0.0"
ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/base/src/unicode/tables.rs"
DATA = ROOT / "target/ucd" / VERSION
FROM = f"https://www.unicode.org/Public/{VERSION}/ucd/"
ALL = 0x110000
# As in crates/base/src/unicode.rs: the sizes that take least.
BLOCK, GROUP = 8, 64

# The names are the ones of Unicode; their place in the list is their number.
GRAPHEME = "Other CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT".split()
WORD = ("Other CR LF Newline Extend ZWJ Format Regional_Indicator Katakana Hebrew_Letter ALetter Single_Quote "
        "Double_Quote MidNumLet MidLetter MidNum Numeric ExtendNumLet WSegSpace").split()
LINE = ("AL BK CR LF NL SP ZW WJ GL CM ZWJ CL CP EX SY OP QU IS NS B2 BA HH HY BB CB IN NU HL ID EB EM PR PO JL JV JT "
        "H2 H3 RI AK AP AS VF VI").split()
BIDI = "L R AL EN ES ET AN CS NSM BN B S WS ON LRE LRO RLE RLO PDF LRI RLI FSI PDI".split()
CONJUNCT = "None Consonant Extend Linker".split()
GENERAL = "Cc Cf Cn Co Cs Ll Lm Lo Lt Lu Mc Me Mn Nd Nl No Pc Pd Pe Pf Pi Po Ps Sc Sk Sm So Zl Zp Zs".split()
TESTS = "GraphemeBreakTest WordBreakTest LineBreakTest".split()


def text(name):
    """A file of Unicode's, downloaded if it is not there."""
    path = DATA / name.split("/")[-1]
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(FROM + name) as r:
            path.write_bytes(r.read())
    return path.read_text(encoding="utf-8")


def lines(name, missing=False):
    """The ranges of letters of a file, and what it says of them. `missing`:
    also of the ones it does not list, first."""
    all_ = text(name)
    if missing:
        for m in re.finditer(r"^# @missing: (\w+)\.\.(\w+); (.*)$", all_, re.M):
            yield (int(m[1], 16), int(m[2], 16), [f.strip() for f in m[3].split(";")])
    for line in all_.splitlines():
        line = line.split("#")[0].strip()
        if line:
            where, *fields = [f.strip() for f in line.split(";")]
            a, _, b = where.partition("..")
            yield (int(a, 16), int(b or a, 16), fields)


def of(name, fields=0, missing=False, only=None, start=None):
    """What a file says of every letter."""
    out = [start] * ALL
    for a, b, f in lines(name, missing):
        if only is None or f[0] == only:
            out[a:b + 1] = [f[fields]] * (b + 1 - a)
    return out


def main_file():
    """What the main one of its files says of every letter, by the place of the
    field in it, and the ones that have a value of their own."""
    general, combining, parts = ["Cn"] * ALL, [0] * ALL, {}
    first = None
    for line in text("UnicodeData.txt").splitlines():
        f = line.split(";")
        c = int(f[0], 16)
        if f[1].endswith("First>"):
            first = c
        a = first if f[1].endswith("Last>") else c
        general[a:c + 1] = [f[2]] * (c + 1 - a)
        combining[a:c + 1] = [int(f[3])] * (c + 1 - a)
        if f[5] and not f[5].startswith("<"):
            parts[c] = [int(p, 16) for p in f[5].split()]
    return general, combining, parts


def packed(of_letter, type_):
    """The numbers of all the letters in blocks, each one once; which block has
    each few letters is also in groups, each one once."""
    def once(all_, size):
        blocks, which = {}, []
        for a in range(0, len(all_), size):
            which.append(blocks.setdefault(tuple(all_[a:a + size]), len(blocks)))
        return which, [v for b in blocks for v in b]

    starts, blocks = once(of_letter, BLOCK)
    tops, starts = once(starts, GROUP)
    assert max(tops) < 0x100 and max(starts) < 0x10000
    return ("/// Which group of blocks has each many letters.\n" + numbers("TOPS", "u8", tops)
            + "/// The blocks of each group.\n" + numbers("STARTS", "u16", starts)
            + "/// The kinds of the letters of each block.\n" + numbers("BLOCKS", type_, blocks))


def numbers(name, type_, all_, per=16):
    body = "".join("    " + " ".join(f"{v}," for v in all_[i:i + per]) + "\n" for i in range(0, len(all_), per))
    return f"pub static {name}: [{type_}; {len(all_)}] = [\n{body}];\n"


def rows(name, type_, all_):
    body = "".join("    (" + ", ".join(v) + "),\n" for v in all_)
    return f"pub static {name}: [{type_}; {len(all_)}] = [\n{body}];\n"


def names(all_, type_):
    return "".join(f"    pub const {n.upper()}: {type_} = {i};\n" for i, n in enumerate(all_))


def in_order(code):
    return subprocess.run(["rustfmt", "--edition", "2024", "--config-path", str(ROOT)], input=code, text=True,
                          capture_output=True, check=True).stdout


def write(out, new):
    """Writes it, or only says if it is old."""
    if "--check" in sys.argv:
        if not out.exists() or out.read_text(encoding="utf-8") != new:
            sys.exit(f"{out.relative_to(ROOT)} is old: run tools/{pathlib.Path(sys.argv[0]).name}")
        return
    out.parent.mkdir(exist_ok=True)
    out.write_text(new, encoding="utf-8")
    print(f"{out.relative_to(ROOT)}: {len(new) // 1024} KB")


def tables():
    general, combining, parts = main_file()
    # The long names of the values, by the short one, for the files that have either.
    long_, short = {}, {}
    for line in text("PropertyValueAliases.txt").splitlines():
        f = [x.strip() for x in line.split("#")[0].split(";")]
        if len(f) > 2:
            long_[f[0], f[2]] = f[1]
            short[f[0], f[1]] = f[2]
    grapheme = of("auxiliary/GraphemeBreakProperty.txt", start="Other")
    word = of("auxiliary/WordBreakProperty.txt", start="Other")
    line = of("LineBreak.txt", missing=True, start="XX")
    bidi = [long_.get(("bc", v), v) for v in of("extracted/DerivedBidiClass.txt", missing=True)]
    script = [long_.get(("sc", v), v) for v in of("Scripts.txt", missing=True, start="Unknown")]
    wide = [v in ("F", "W", "H") for v in of("EastAsianWidth.txt", missing=True, start="N")]
    emoji = [bool(v) for v in of("emoji/emoji-data.txt", only="Emoji")]
    pictures = [bool(v) for v in of("emoji/emoji-data.txt", only="Emoji_Presentation")]
    pictograph = [bool(v) for v in of("emoji/emoji-data.txt", only="Extended_Pictographic")]
    conjunct = of("DerivedCoreProperties.txt", 1, only="InCB", start="None")
    alone = [bool(v) for v in of("DerivedNormalizationProps.txt", only="Full_Composition_Exclusion")]

    # First the ones that mean something here, then the rest as they come.
    scripts = ["Zyyy", "Zinh", "Zzzz", "Latn", "Hani"]
    scripts += sorted(set(script) - set(scripts))

    def resolved(c):
        """The class of a letter for lines, once rule LB1 is applied."""
        v = line[c]
        if v == "SA":
            return "CM" if general[c] in ("Mn", "Mc") else "AL"
        return {"AI": "AL", "SG": "AL", "XX": "AL", "CJ": "NS"}.get(v, v)

    kinds, of_letter = {}, []
    for c in range(ALL):
        silent = general[c] in ("Cc", "Zl", "Zp") or general[c] == "Cf" and script[c] != "Zinh"
        flags = [wide[c], general[c] == "Pi", general[c] == "Pf", pictograph[c], general[c] == "Cn", emoji[c],
                 pictures[c], silent, general[c] == "Cc"]
        kind = (GRAPHEME.index(grapheme[c]) | WORD.index(word[c]) << 4 | LINE.index(resolved(c)) << 9
                | BIDI.index(bidi[c]) << 15 | CONJUNCT.index(conjunct[c]) << 20 | scripts.index(script[c]) << 22
                | combining[c] << 30 | sum(f << 38 + i for i, f in enumerate(flags)) | GENERAL.index(general[c]) << 47)
        of_letter.append(kinds.setdefault(kind, len(kinds)))
    assert len(kinds) < 0x10000

    pairs = {}
    for name, f in ((n, f) for a, _, f in lines("BidiBrackets.txt") for n in [a]):
        pairs[name] = (int(f[0], 16), f[1] == "o")
    apart = [(c, p[0], p[1] if len(p) > 1 else 0) for c, p in sorted(parts.items())]
    joined = sorted((p[0], p[1], c) for c, p in parts.items() if len(p) == 2 and not alone[c])

    out = f"""// SPDX-License-Identifier: GPL-3.0-or-later AND Unicode-3.0
// Copyright © 1991-2025 Unicode, Inc. Written by tools/unicode.py from the
// data files of Unicode {VERSION}: change that, not this.

pub mod grapheme {{
{names(GRAPHEME, "u8")}}}
pub mod word {{
{names(WORD, "u8")}}}
pub mod line {{
{names(LINE, "u8")}}}
pub mod bidi {{
{names(BIDI, "u8")}}}
pub mod conjunct {{
{names(CONJUNCT, "u8")}}}
pub mod general {{
{names(GENERAL, "u8")}}}

"""
    out += packed(of_letter, "u16")
    out += "/// See `Kind`.\n" + numbers("KINDS", "u64", [f"{k:#x}" for k in kinds], 8)
    out += "/// Their four letters, of ISO 15924.\n" + numbers("SCRIPTS", "[u8; 4]", [f'*b"{s}"' for s in scripts], 8)
    out += "/// A bracket, the one that goes with it, and if it opens.\n"
    out += rows("BRACKETS", "(char, char, bool)", [(f"'\\u{{{c:x}}}'", f"'\\u{{{p:x}}}'", str(o).lower())
                                                   for c, (p, o) in sorted(pairs.items())])
    out += "/// A letter, and the one or two it is made of.\n"
    out += rows("APART", "(u32, u32, u32)", [tuple(f"{v:#x}" for v in r) for r in apart])
    out += "/// Two letters, and the one they make.\n"
    out += rows("JOINED", "(u32, u32, u32)", [tuple(f"{v:#x}" for v in r) for r in joined])
    return in_order(out)


def main():
    if "--test" in sys.argv:
        for name in TESTS:
            text(f"auxiliary/{name}.txt")
        for name in ("BidiCharacterTest.txt", "BidiTest.txt", "NormalizationTest.txt"):
            text(name)
        command = ["cargo", "test", "--release", "-p", "axiokyn-base", "unicode", "--", "--ignored"]
        sys.exit(subprocess.run(command, cwd=ROOT, env=os.environ | {"UCD": str(DATA)}).returncode)
    write(OUT, tables())


if __name__ == "__main__":
    main()
