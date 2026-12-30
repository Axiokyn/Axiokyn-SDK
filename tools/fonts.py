#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes the fonts of crates/kit/fonts from the ones their authors give, a file
for each weight: one with all the weights and only what the engine reads.

    tools/fonts.py OUT.ttf 400.ttf 500.ttf 600.ttf 700.ttf

What the text engine does not use is left out: the notes for screens with big
pixels, the names of the glyphs, and the other shapes nobody can ask for. The
letters are all there. At each weight the text is as wide as in its own file,
and no point of a letter is farther than a thousandth of its size from where
it was. Needs fontTools; only to make them again, not to build an app.
"""

import sys

from fontTools import subset
from fontTools.designspaceLib import AxisDescriptor, DesignSpaceDocument, RuleDescriptor, SourceDescriptor
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables.TupleVariation import TupleVariation
from fontTools.varLib import build, models
from fontTools.varLib.iup import iup_delta_optimize

# The ones crates/base/src/font/shape/plan.rs asks for in any alphabet, and the
# ones a design may ask for with the name of a family ("Inter:tnum").
FEATURES = """ltra ltrm frac numr dnom abvm blwm ccmp locl mark mkmk rlig calt clig curs dist kern liga rclt
tnum""".split()
NAMES = [0, 1, 2, 5, 13, 14, 16, 256]


def heavier(font):
    """The letters that have another drawing in this file, because it is heavy."""
    t = font["GSUB"].table
    at = {i for r in t.FeatureList.FeatureRecord if r.FeatureTag == "rvrn" for i in r.Feature.LookupListIndex}
    return {a: b for i in at for s in t.LookupList.Lookup[i].SubTable for a, b in s.mapping.items()}


def smaller(font):
    """Without what nobody reads or can ask for."""
    font.heavier = heavier(font)
    o = subset.Options()
    o.layout_features, o.hinting, o.glyph_names, o.name_IDs = FEATURES, False, True, NAMES
    o.notdef_outline, o.drop_tables = True, o.drop_tables + ["STAT", "gasp", "prep", "DSIG"]
    s = subset.Subsetter(o)
    s.populate(unicodes=font.getBestCmap().keys(), glyphs=font.heavier.values())
    s.subset(font)
    return font


def points(font, name):
    return font["glyf"]._getCoordinatesAndControls(name, font["hmtx"].metrics)


def by_weight(fonts, places, near):
    """How the shapes change: only as much as needed for each point to be `near`."""
    table = newTable("gvar")
    table.version, table.reserved, table.variations = 1, 0, {}
    off = 0
    for name in fonts[0].getGlyphOrder():
        all_ = [points(f, name) for f in fonts]
        same = lambda c: (c.numberOfContours, c.endPts, c.flags, c.components)
        assert all(same(c[1]) == same(all_[0][1]) for c in all_), f"{name} is not made of the same points"
        first, last = all_[0][0], all_[-1][0]
        chosen = [0, len(fonts) - 1]
        for i in range(1, len(fonts) - 1):
            x = places[i]
            far = max((max(abs(a[k] + (b[k] - a[k]) * x - m[k]) for k in (0, 1))
                       for a, b, m in zip(first, last, all_[i][0])), default=0)
            if far > near:
                chosen.insert(-1, i)
            else:
                off = max(off, far)
        model = models.VariationModel([{"wght": places[i]} for i in chosen], ["wght"])
        deltas = model.getDeltas([all_[i][0] for i in chosen], round=round)
        ends = all_[0][1].endPts
        out = []
        for delta, support in zip(deltas[1:], model.supports[1:]):
            points_ = [tuple(int(v) for v in p) for p in delta]
            if any(p != (0, 0) for p in points_):
                best = TupleVariation(support, iup_delta_optimize(points_, first, ends, tolerance=0.5))
                out.append(best)
        if out:
            table.variations[name] = out
    fonts[0]["gvar"] = table
    return table, off


def joined(fonts):
    fonts = sorted(fonts, key=lambda f: f["OS/2"].usWeightClass)
    weights = [f["OS/2"].usWeightClass for f in fonts]
    # Some have another drawing of a letter for the heavy ones: they are in all
    # the files, so that they have the same ones, and a rule says when.
    heavy = {a: b for f in fonts for a, b in f.heavier.items()}
    for name, other in heavy.items():
        has = next(f for f in fonts if name in f.heavier)
        for f in fonts:
            if other not in f.getGlyphOrder():
                f.setGlyphOrder([*f.getGlyphOrder(), other])
                f["glyf"].glyphs[other] = has["glyf"][other]
                f["hmtx"].metrics[other] = f["hmtx"].metrics[name]
    order = fonts[-1].getGlyphOrder()
    for f in fonts:
        assert set(order) == set(f.getGlyphOrder())
        f.setGlyphOrder(order)
        f["glyf"].glyphOrder = order

    d = DesignSpaceDocument()
    a = AxisDescriptor()
    a.tag, a.name, a.minimum, a.default, a.maximum = "wght", "Weight", weights[0], weights[0], weights[-1]
    d.addAxis(a)
    for f, w in zip(fonts, weights):
        s = SourceDescriptor()
        s.font, s.location, s.familyName, s.styleName = f, {"Weight": w}, "", str(w)
        d.addSource(s)
    for name, other in heavy.items():
        since = [name in f.heavier for f in fonts].index(True)
        r = RuleDescriptor()
        r.name, r.subs = name, [(name, other)]
        from_ = (weights[since - 1] + weights[since]) / 2
        r.conditionSets = [[{"name": "Weight", "minimum": from_, "maximum": weights[-1]}]]
        d.addRule(r)
    places = [(w - weights[0]) / (weights[-1] - weights[0]) for w in weights]
    near = fonts[0]["head"].unitsPerEm / 1000
    table, off = by_weight(fonts, places, near)
    del fonts[0]["gvar"]
    font, _, _ = build(d, exclude=["gvar", "STAT", "avar"])
    font["gvar"] = table
    print(f"  {len(order)} glyphs, {len(font.getBestCmap())} letters; at most {off:.2f} of {near:.2f} units away")
    return font


def main(out, *files):
    fonts = [smaller(TTFont(f)) for f in files]
    font = joined(fonts) if len(fonts) > 1 else fonts[0]
    for tag in ("STAT", "prep", "gasp"):
        if tag in font:
            del font[tag]
    font["post"].formatType = 3.0
    name = font["name"]
    whole = name.getDebugName(16) or name.getDebugName(1)
    name.names = [n for n in name.names if n.nameID in NAMES and n.platformID == 3 and n.nameID != 16]
    name.setName(whole, 1, 3, 1, 0x409)
    font.save(out)


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
