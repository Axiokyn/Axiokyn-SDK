#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Brings an app's translations (i18n/<language>.po) up to date with its code.

    tools/texts.py [APP]              adds the new texts, untranslated, takes
                                      away those no longer used and says which
                                      ones are missing
    tools/texts.py [APP] --add fr     the same, with one language more
    tools/texts.py [APP] --check      changes nothing; exit 1 if something is
                                      out of date or untranslated

APP is the app's folder. Without it, it is the kit's own texts (crates/kit),
which every app gets in the languages it has.

A text to translate is written whole where it is used, never put together:
@say("Context" => "Text {0}", value) in the design, tr("Context", "Text") and
trf("Context", "Text {0}", &[…]) in Rust, `summary:` in AppInfo (context App)
and the `hint:` of the kit's skins (context Skins). The context says where it
is seen: the same word may be translated in two ways.
"""
import argparse
import os
import pathlib
import re
import sys

SDK = pathlib.Path(__file__).resolve().parent.parent
KIT = SDK / "crates/kit"
HEADER = 'msgid ""\nmsgstr ""\n"Content-Type: text/plain; charset=UTF-8\\n"\n\n'
SKIP = {"target", "dist", "vendor", "node_modules"}
STRING = r'"((?:[^"\\]|\\.)*)"'
DESIGN = [re.compile(r'@say\(\s*"([^"]+)"\s*=>\s*' + STRING)]
RUST = re.compile(r'\btrf?\(\s*"([^"]+)",\s*' + STRING)
SUMMARY = re.compile(r'\bsummary:\s*' + STRING)
HINT = re.compile(r'\bhint:\s*' + STRING)


def unescape(text):
    """The text that a literal of the design or of Rust stands for."""
    text = re.sub(r"\\\n\s*", "", text)
    return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t"}.get(m[1], m[1]), text, flags=re.S)


def doubled(text):
    """Rust writes a literal brace once, the design and the .po files twice."""
    return re.sub(r"\{(?!\d+\})|(?<!\{\d)\}", lambda m: m[0] * 2, text)


def files(folder, suffix):
    for path, folders, names in os.walk(folder):
        folders[:] = sorted(d for d in folders if d not in SKIP and not d.startswith("."))
        yield from (pathlib.Path(path) / n for n in sorted(names) if n.endswith(suffix))


def used(folder):
    """(context, text) of every text of the code, in the order they are found."""
    found = {}
    for f in files(folder, ".ui"):
        text = f.read_text(encoding="utf-8")
        for pattern in DESIGN:
            found.update({(m[1], unescape(m[2])): f for m in pattern.finditer(text)})
        if f == KIT / "ui/skins.ui":
            found.update({("Skins", unescape(m[1])): f for m in HINT.finditer(text)})
    for f in files(folder, ".rs"):
        # The comments and the tests have examples.
        text = f.read_text(encoding="utf-8").split("#[cfg(test)]\nmod tests")[0]
        text = re.sub(r"^\s*//.*$", "", text, flags=re.M)
        found.update({(m[1], doubled(unescape(m[2]))): f for m in RUST.finditer(text)})
        if folder != KIT:
            found.update({("App", doubled(unescape(m[1]))): f for m in SUMMARY.finditer(text) if m[1]})
    return list(found)


def read(path):
    """{(context, text): translation} in the file's order."""
    entries = {}
    if not path.is_file():
        return entries
    for block in path.read_text(encoding="utf-8").split("\n\n"):
        fields, key = {}, None
        for line in block.strip().splitlines():
            if line.startswith("#"):
                continue
            m = re.match(r'(?:(msgctxt|msgid|msgstr)\s+)?"(.*)"$', line)
            if not m:
                sys.exit(f"{path}: not understood: {line}")
            key = m[1] or key
            fields[key] = fields.get(key, "") + unescape(m[2])
        if fields.get("msgid"):
            entries[fields.get("msgctxt", ""), fields["msgid"]] = fields.get("msgstr", "")
    return entries


def quote(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def written(entries):
    return HEADER + "\n".join(
        f"msgctxt {quote(c)}\nmsgid {quote(t)}\nmsgstr {quote(s)}\n" for (c, t), s in entries.items())


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("app", nargs="?", type=pathlib.Path)
    p.add_argument("--add", metavar="LANGUAGE", action="append", default=[])
    p.add_argument("--check", action="store_true")
    a = p.parse_args()
    folder = a.app.resolve() if a.app else KIT
    texts = used(folder)
    holder = re.compile(r"\{\d+\}")
    problems = 0
    (folder / "i18n").mkdir(exist_ok=True)
    paths = set((folder / "i18n").glob("*.po")) | {folder / f"i18n/{l}.po" for l in a.add}
    for path in sorted(paths):
        old = read(path)
        new = {t: old.get(t, "") for t in texts}
        missing = [t for t, s in new.items() if not s]
        for context, text in missing:
            print(f"{path.stem}: untranslated: {context}: {text!r}")
        wrong = [t for t, s in new.items() if s and sorted(holder.findall(t[1])) != sorted(holder.findall(s))]
        for context, text in wrong:
            print(f"{path.stem}: other placeholders: {context}: {text!r}")
        problems += len(missing) + len(wrong)
        text = written(new)
        if not path.is_file() or path.read_text(encoding="utf-8") != text:
            if a.check:
                print(f"{path.stem}: not up to date")
                problems += 1
            else:
                path.write_text(text, encoding="utf-8")
    print(f"{len(texts)} texts, {len(paths)} languages, {problems} problems")
    return problems > 0


if __name__ == "__main__":
    sys.exit(main())
