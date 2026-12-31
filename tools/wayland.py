#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes crates/base/src/wayland/protocol.rs, the parts of Wayland's
protocols that are used, from the XML files wayland and wayland-protocols
install in /usr/share, and the ones of tools/protocols, that nobody installs. `--check` only says whether it is up to date.

For something else of a protocol: add its interface below and run this.
"""
import pathlib
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/base/src/wayland/protocol.rs"
SHARE = pathlib.Path("/usr/share")
MORE = SHARE / "wayland-protocols"

# The files, and what is taken from each with the last version it is used in.
FILES = [
    (SHARE / "wayland/wayland.xml", {
        "wl_registry": 1, "wl_callback": 1, "wl_compositor": 6, "wl_surface": 6, "wl_region": 1,
        "wl_subcompositor": 1, "wl_subsurface": 1,
        "wl_shm": 1, "wl_shm_pool": 1, "wl_buffer": 1, "wl_output": 4,
        "wl_seat": 8, "wl_pointer": 8, "wl_keyboard": 8, "wl_touch": 8,
        "wl_data_device_manager": 3, "wl_data_device": 3, "wl_data_source": 3, "wl_data_offer": 3,
    }),
    (MORE / "stable/xdg-shell/xdg-shell.xml", {"xdg_wm_base": 6, "xdg_surface": 6, "xdg_toplevel": 6}),
    (MORE / "stable/viewporter/viewporter.xml", {"wp_viewporter": 1, "wp_viewport": 1}),
    (MORE / "staging/fractional-scale/fractional-scale-v1.xml",
     {"wp_fractional_scale_manager_v1": 1, "wp_fractional_scale_v1": 1}),
    (MORE / "staging/cursor-shape/cursor-shape-v1.xml",
     {"wp_cursor_shape_manager_v1": 1, "wp_cursor_shape_device_v1": 1}),
    (MORE / "staging/color-management/color-management-v1.xml", {"wp_color_manager_v1": 2}),
    (MORE / "staging/ext-background-effect/ext-background-effect-v1.xml",
     {"ext_background_effect_manager_v1": 1, "ext_background_effect_surface_v1": 1}),
    (MORE / "staging/xdg-activation/xdg-activation-v1.xml", {"xdg_activation_v1": 1, "xdg_activation_token_v1": 1}),
    (MORE / "unstable/xdg-decoration/xdg-decoration-unstable-v1.xml",
     {"zxdg_decoration_manager_v1": 1, "zxdg_toplevel_decoration_v1": 1}),
    (MORE / "unstable/text-input/text-input-unstable-v3.xml", {"zwp_text_input_manager_v3": 1, "zwp_text_input_v3": 1}),
    (MORE / "unstable/primary-selection/primary-selection-unstable-v1.xml", {
        "zwp_primary_selection_device_manager_v1": 1, "zwp_primary_selection_device_v1": 1,
        "zwp_primary_selection_source_v1": 1, "zwp_primary_selection_offer_v1": 1,
    }),
    (MORE / "unstable/xdg-foreign/xdg-foreign-unstable-v2.xml", {"zxdg_exporter_v2": 1, "zxdg_exported_v2": 1}),
    (ROOT / "tools/protocols/wlr-layer-shell-unstable-v1.xml", {"zwlr_layer_shell_v1": 4, "zwlr_layer_surface_v1": 4}),
]
TAKEN = {name for _, names in FILES for name in names}
KEYWORDS = {"move": "drag", "type": "kind"}

HEAD = """// Made by tools/wayland.py from the files of the protocols. Not to be edited
// by hand.
//
{notice}
//! What is said to a Wayland desktop and what it says, as its protocols have it.
#![allow(dead_code, clippy::too_many_arguments)]

use super::client::{{Arguments, Interface, Message, NONE, Object, Said, c_text, fixed, no, number, object, positive, says, text}};
use std::os::fd::{{AsRawFd, BorrowedFd, OwnedFd}};
use std::ptr::null;
"""


def camel(name):
    return "".join(p.capitalize() for p in name.split("_"))


def field(name):
    return KEYWORDS.get(name, name)


def signature(m):
    since = int(m.get("since", "1"))
    s = str(since) if since > 1 else ""
    for a in m.findall("arg"):
        if a.get("allow-null") == "true":
            s += "?"
        if a.get("type") == "new_id" and not a.get("interface"):
            s += "su"
        s += {"int": "i", "uint": "u", "fixed": "f", "string": "s", "object": "o", "new_id": "n", "array": "a",
              "fd": "h"}[a.get("type")]
    return s


def types(m):
    out = []
    for a in m.findall("arg"):
        of = a.get("interface")
        if a.get("type") == "new_id" and not of:
            out += ["null()", "null()"]
        known = a.get("type") in ("object", "new_id") and of in TAKEN
        out.append(f"&raw const {of.upper()}" if known else "null()")
    return out


def table(i, what):
    messages, extra = i.findall(what), []
    lines = []
    for n, m in enumerate(messages):
        t = types(m)
        if all(x == "null()" for x in t):
            assert len(t) <= 8
            where = "NONE.0.as_ptr()"
        else:
            where = f"const {{ &[{', '.join(t)}] as &[*const Interface] }}.as_ptr()"
        lines.append(f'Message {{ name: c"{m.get("name")}".as_ptr(), signature: c"{signature(m)}".as_ptr(), '
                     f"types: {where} }}")
    return lines


def request(i, n, m):
    """The function that says it, and what says it returns."""
    params, args, made, generic = [], [], None, False
    for a in m.findall("arg"):
        name, kind = field(a.get("name")), a.get("type")
        name = "what" if name == "text" else name
        maybe = a.get("allow-null") == "true"
        if kind == "new_id":
            if a.get("interface"):
                made = camel(a.get("interface"))
                args.append("no()")
            else:
                generic = True
            continue
        ty, value = {
            "int": ("i32", f"number({name})"),
            "uint": ("u32", f"positive({name})"),
            "fixed": ("f64", f"fixed({name})"),
            "string": ("&CStr", f"text({name})"),
            "object": (camel(a.get("interface") or "Object"), f"object({name})"),
            "array": ("&mut [u8]", f"array({name})"),
            "fd": ("BorrowedFd", f"number({name}.as_raw_fd())"),
        }[kind]
        if kind == "string":
            ty, value = "&str", f"text(&{name}_)"
            if maybe:
                ty, value = "Option<&str>", f"{name}_.as_deref().map_or(no(), text)"
        elif kind == "object" and maybe:
            ty, value = f"Option<{ty}>", f"{name}.map_or(no(), object)"
        params.append((name, ty, kind == "string", maybe))
        args.append(value)
    sig = "".join(f", {p}: {t}" for p, t, _, _ in params)
    body = []
    for p, _, string, maybe in params:
        if string:
            made_of = f"{p}.map(c_text)" if maybe else f"c_text({p})"
            body.append(f"let {p}_ = {made_of};")
    name = field(m.get("name"))
    if generic:
        # Only wl_registry.bind.
        return (f"pub fn {name}<T: Said>(self, name: u32, version: u32) -> T {{\n"
                f"let of = T::INTERFACE;\n"
                f"// SAFETY: its name is a text of the program.\n"
                f"let called = unsafe {{ std::ffi::CStr::from_ptr(of.name) }};\n"
                f"T::from(self.0.make({n}, &mut [positive(name), text(called), positive(version), no()], of, version))\n}}")
    given = f"&mut [{', '.join(args)}]"
    if made:
        body.append(f"{made}(self.0.make({n}, {given}, &{next(a.get('interface') for a in m.findall('arg') if a.get('type') == 'new_id').upper()}, self.0.version()))")
    elif m.get("type") == "destructor":
        since = int(m.get("since", "1"))
        old = f"if self.0.version() >= {since} " if since > 1 else ""
        body.append(f"{old}{{ self.0.say({n}, {given}); }}\nself.0.end();" if old else f"self.0.say({n}, {given});\nself.0.end();")
    else:
        body.append(f"self.0.say({n}, {given});")
    back = f" -> {made}" if made else ""
    return f"pub fn {name}(self{sig}){back} {{\n" + "\n".join(body) + "\n}"


def event(m):
    """Its variant, and how it is read."""
    fields, reads = [], []
    for k, a in enumerate(m.findall("arg")):
        name, kind, of = field(a.get("name")), a.get("type"), a.get("interface")
        ty, read = {
            "int": ("i32", f"a.number({k})"),
            "uint": ("u32", f"a.positive({k})"),
            "fixed": ("f64", f"a.fixed({k})"),
            "string": ("String", f"a.text({k})"),
            "array": ("Vec<u8>", f"a.array({k})"),
            "fd": ("OwnedFd", f"a.file({k})"),
            "object": None,
            "new_id": None,
        }[kind] or ((f"Option<{camel(of)}>", f"a.object({k}).map({camel(of)})") if of in TAKEN else ("Option<Object>", f"a.object({k})"))
        fields.append(f"{name}: {ty}")
        reads.append(f"{name}: {read}")
    v = camel(m.get("name"))
    if fields:
        return f"{v} {{ {', '.join(fields)} }}", f"{v} {{ {', '.join(reads)} }}"
    return v, v


def interface(i, last):
    name = i.get("name")
    up, ty = name.upper(), camel(name)
    assert int(i.get("version")) >= last, f"{name}: the files are older than version {last}"
    out = [f"// ---- {name}"]
    for what in ("request", "event"):
        rows = table(i, what)
        if rows:
            out.append(f"static {up}_{what.upper()}S: [Message; {len(rows)}] = [{', '.join(rows)}];")
    ptr = lambda w: f"&raw const {up}_{w}S as *const Message" if i.findall(w.lower()) else "null()"
    out.append(f"pub static {up}: Interface = Interface {{ name: c\"{name}\".as_ptr(), version: {i.get('version')}, "
               f"method_count: {len(i.findall('request'))}, methods: {ptr('REQUEST')}, "
               f"event_count: {len(i.findall('event'))}, events: {ptr('EVENT')} }};")
    heard = f", {ty}Event" if i.findall("event") else ""
    out.append(f"says!({ty}, {up}, {last}{heard});")
    body = []
    for e in i.findall("enum"):
        if e.get("name") in ("error", "format", "subpixel"):
            continue
        for x in e.findall("entry"):
            k = re.sub(r"\W", "_", f"{e.get('name')}_{x.get('name')}").upper()
            body.append(f"pub const {k}: u32 = {x.get('value')};")
    def used(m):
        """What needs something that is not here, or is newer, is left out."""
        return int(m.get("since", "1")) <= last and all(
            a.get("interface") in TAKEN or not a.get("interface") for a in m.findall("arg"))

    body += [request(i, n, m) for n, m in enumerate(i.findall("request")) if used(m)]
    if not any(m.get("type") == "destructor" for m in i.findall("request")):
        body.append("/// Lets go of it: the desktop is not told.\npub fn forget(self) { self.0.end(); }")
    events = i.findall("event")
    if body:
        out.append(f"impl {ty} {{\n" + "\n".join(body) + "\n}")
    if events:
        pairs = [event(m) for m in events if int(m.get("since", "1")) <= last]
        out.append(f"#[derive(Debug)]\npub enum {ty}Event {{ {', '.join(p[0] for p in pairs)} }}")
        arms = " ".join(f"{n} => Self::{p[1]}," for n, p in enumerate(pairs))
        a = "a" if any("a." in p[1] for p in pairs) else "_"
        out.append(f"impl {ty}Event {{\nfn read(n: u32, {a}: &Arguments) -> Option<Self> {{\n"
                   f"Some(match n {{ {arms} _ => return None }})\n}}\n}}")
    return "\n".join(out)


def notices(roots):
    """Each notice once, with the files it is of."""
    seen = {}
    for path, root in roots:
        c = root.find("copyright")
        text = re.sub(r"[ \t]+", " ", c.text).strip()
        holders = [x.strip() for x in text.splitlines() if x.strip().startswith("Copyright")]
        seen[path.name] = holders
    lines = ["Parts of these files, whose authors give them under the MIT licence (the", "whole of it is in THIRD-PARTY.md):", ""]
    for name, holders in seen.items():
        lines.append(f"{name}: " + "; ".join(holders))
    return "\n".join(("// " + x).rstrip() for x in lines)


def main():
    roots = [(p, ET.parse(p).getroot()) for p, _ in FILES]
    out = [HEAD.format(notice=notices(roots))]
    for (_, names), (_, root) in zip(FILES, roots):
        for i in root.findall("interface"):
            if i.get("name") in names:
                out.append(interface(i, names[i.get("name")]))
    text = "\n".join(out) + "\n"
    made = subprocess.run(["rustfmt", "--edition", "2024", "--config-path", str(ROOT)], input=text, text=True,
                          capture_output=True)
    if made.returncode:
        sys.exit(made.stderr[:3000])
    if "--check" in sys.argv:
        if OUT.read_text() != made.stdout:
            sys.exit(f"{OUT.relative_to(ROOT)} is not up to date: run tools/wayland.py")
        return
    OUT.write_text(made.stdout)
    print(f"{OUT.relative_to(ROOT)}: {len(TAKEN)} interfaces, {made.stdout.count(chr(10))} lines")


main()
