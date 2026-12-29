#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes a new app that works from the first minute: its window, its settings,
its place in the panel, its AppImage.

    tools/new-app.py Notekyn "Notes that are easy to find again" \\
        --es "Notas fáciles de volver a encontrar"

It goes beside the SDK (../Notekyn); --folder says another place. The name in
the top bar has two tones, split before "kyn" or "kore": --mark Note,kyn says
another way.
"""
import argparse
import datetime
import os
import pathlib
import re
import shutil
import subprocess
import sys
from xml.sax.saxutils import escape

import texts

SDK = pathlib.Path(__file__).resolve().parent.parent
TEMPLATE = SDK / "template"


def mark(name, given):
    if given:
        first, _, second = given.partition(",")
        return first.strip(), second.strip()
    m = re.fullmatch(r"(.+?)(kyn|kore)", name)
    return m.groups() if m else (name, "")


def literal(text):
    """As it goes inside a string of Rust or of TOML."""
    return text.replace("\\", "\\\\").replace('"', '\\"')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("name", help="the app's name")
    p.add_argument("summary", nargs="?", default="", help="what it is for, in English")
    p.add_argument("--es", default="", help="the same in Spanish")
    p.add_argument("--folder", type=pathlib.Path)
    p.add_argument("--id", help="com.axiokyn.Name")
    p.add_argument("--mark", metavar="FIRST,SECOND")
    a = p.parse_args()

    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9 -]*", a.name):
        sys.exit("the name: letters, digits, spaces and hyphens, a letter first")
    one = re.sub(r"[ -]", "", a.name)
    app_id = a.id or f"com.axiokyn.{one}"
    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+", app_id):
        sys.exit(f"not an app id: {app_id}")
    app = (a.folder or SDK.parent / a.name.replace(" ", "-")).resolve()
    if app.exists() and any(app.iterdir()):
        sys.exit(f"{app} is there already, and not empty")
    summary = a.summary.strip().rstrip(".") or f"{a.name}, an Axiokyn app"
    summary_es = a.es.strip().rstrip(".") or (summary if not a.summary else "")
    first, second = mark(a.name, a.mark)
    binary = re.sub(r"[ -]+", "-", a.name).lower()
    words = {
        "NAME": a.name,
        "FILE": a.name.replace(" ", "-"),
        "BIN": binary,
        "LIB": binary.replace("-", "_"),
        "ID": app_id,
        "SUMMARY": summary,
        "SUMMARY_ES": summary_es or summary,
        "SUMMARY_XML": escape(summary),
        "MARK1": first,
        "MARK2": second,
        "SDK": os.path.relpath(SDK, app),
        "TODAY": datetime.date.today().isoformat(),
    }

    def filled(text, code=False):
        value = (lambda w: literal(words[w])) if code else words.get
        return re.sub(r"@([A-Z0-9_]+)@", lambda m: value(m[1]) if m[1] in words else m[0], text)

    for f in sorted(TEMPLATE.rglob("*")):
        if f.is_dir():
            continue
        # Cargo looks for Cargo.toml files, and git for .gitignore ones: here
        # they have another name.
        name = filled(str(f.relative_to(TEMPLATE)))
        name = ".gitignore" if name == "gitignore.in" else name.removesuffix(".in")
        out = app / name
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(filled(f.read_text(), out.suffix in (".rs", ".toml")))
        shutil.copymode(f, out)
    for f in ("LICENSE", "rustfmt.toml", "Cargo.lock", ".cargo/config.toml"):
        (app / f).parent.mkdir(exist_ok=True)
        shutil.copyfile(SDK / f, app / f)
    po = app / "i18n/es.po"
    spanish = {t: s or (summary_es if t[0] == "App" else "") for t, s in texts.read(po).items()}
    po.write_text(texts.written(spanish))

    # What is built goes where the SDK's does, when that is not in its folder.
    for f in ("target", "dist"):
        if (SDK / f).is_symlink():
            away = (SDK / f).resolve().parent.parent / app.name / f
            away.mkdir(parents=True, exist_ok=True)
            (app / f).symlink_to(away)

    subprocess.run([SDK / "tools/app-icon.py", app], check=True)
    # Cargo.lock: the SDK's, with this app's crates in place of the gallery's.
    ok = subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline"], cwd=app, stdout=subprocess.DEVNULL)
    if ok.returncode == 0:
        subprocess.run([SDK / "tools/licenses.py", app, "--write"], check=False)
    subprocess.run(["cargo", "fmt", "--all"], cwd=app, check=False)
    if shutil.which("git") and not (app / ".git").exists():
        subprocess.run(["git", "init", "-q", "-b", "main"], cwd=app, check=False)
    print(f"{app}\n  cargo run              to see it\n  tools/sdk check        to check it\n"
          "  tools/sdk appimage --fast   to try it out as people will have it")


if __name__ == "__main__":
    main()
