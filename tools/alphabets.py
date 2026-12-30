#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes crates/base/src/font/shape/tables.rs: what each letter does in the
alphabets that are not a letter beside another, and what their syllables are
like. The letters come from the data files of Unicode (see tools/unicode.py);
what these do not say, and the syllables, from the ones that made HarfBuzz and
from what Microsoft says of each alphabet. `--check` only says if it is up to
date.
"""
import re

from unicode import ALL, ROOT, VERSION, in_order, lines, main_file, names, numbers, of, packed, rows, text, write

OUT = ROOT / "crates/base/src/font/shape/tables.rs"

# --- How the letters of a word are joined

JOINS = "None Left Right Both Alaph Dalath Through Unknown".split()


def joins():
    out = ["Unknown"] * ALL
    for a, b, (_, how, group) in lines("ArabicShaping.txt"):
        special = {"ALAPH": "Alaph", "DALATH RISH": "Dalath"}.get(group)
        how = {"U": "None", "L": "Left", "R": "Right", "D": "Both", "C": "Both", "T": "Through"}[how]
        out[a:b + 1] = [special or how] * (b + 1 - a)
    return out


# --- The universal alphabets

# O: something else. B: base. N: number. GB: another base. CGJ: not seen. Sub: below another. H: it takes the vowel
# off. HN: joins numbers. R: repha. CS: with one on it. IS: stacks. Sk: sakot. G, J, SB, SE, HM, HR: hieroglyphs, what
# joins them, starts and ends a group, changes and mirrors them. HVM: H or a vowel. RK: moves and takes the vowel off.
# F, FM: end of the syllable, and what goes on it. M: in the middle. CM: on a consonant. V: vowel. VM: on a vowel.
# SM: on a symbol. The place of each one: above, below, after or before.
UNIVERSAL = ("O B N GB CGJ Sub H HN ZWNJ WJ R CS IS Sk G J SB SE HVM HM HR RK FAbv FBlw FPst MAbv MBlw MPst MPre CMAbv "
             "CMBlw VAbv VBlw VPst VPre VMAbv VMBlw VMPst VMPre SMAbv SMBlw FMAbv FMBlw FMPst").split()
PLACES = {
    "F": {"Top": "Abv", "Bottom": "Blw", "Right": "Pst"},
    "FM": {"Top": "Abv", "Bottom": "Blw", None: "Pst"},
    "M": {"Top": "Abv", "Bottom": "Blw", "Bottom_And_Left": "Blw", "Bottom_And_Right": "Blw", "Right": "Pst",
          "Left": "Pre", "Top_And_Bottom_And_Left": "Pre"},
    "CM": {"Top": "Abv", "Bottom": "Blw", "Overstruck": "Blw"},
    "V": {"Top": "Abv", "Top_And_Bottom": "Abv", "Top_And_Bottom_And_Right": "Abv", "Top_And_Right": "Abv",
          "Bottom": "Blw", "Overstruck": "Blw", "Bottom_And_Right": "Blw", "Right": "Pst", "Left": "Pre",
          "Top_And_Left": "Pre", "Top_And_Left_And_Right": "Pre", "Left_And_Right": "Pre"},
    "VM": {"Top": "Abv", "Bottom": "Blw", "Overstruck": "Blw", "Right": "Pst", "Left": "Pre", None: "Abv"},
}
# What Unicode says of a letter for its syllable, and what it is here.
OF_SYLLABLE = {
    "Consonant_Placeholder": "GB", "Number": "B", "Consonant": "B", "Consonant_Head_Letter": "B", "Tone_Letter": "B",
    "Vowel_Independent": "B", "Brahmi_Joining_Number": "N", "Joiner": "CGJ", "Non_Joiner": "ZWNJ",
    "Consonant_Subjoined": "Sub", "Consonant_With_Stacker": "CS", "Virama": "H", "Invisible_Stacker": "IS",
    "Number_Joiner": "HN", "Reordering_Killer": "RK", "Consonant_Preceding_Repha": "R", "Consonant_Prefixed": "R",
    "Consonant_Final": "F", "Consonant_Succeeding_Repha": "F", "Syllable_Modifier": "FM", "Consonant_Medial": "M",
    "Consonant_Initial_Postfixed": "M", "Nukta": "CM", "Gemination_Mark": "CM", "Consonant_Killer": "CM",
    "Pure_Killer": "V", "Vowel": "V", "Vowel_Dependent": "V", "Tone_Mark": "VM", "Cantillation_Mark": "VM",
    "Register_Shifter": "VM", "Visarga": "VM", "Bindu": "VM",
}
# If they are letters and not marks, they are a base.
IF_LETTERS = ("Avagraha Bindu Consonant_Final Consonant_Medial Consonant_Subjoined Vowel Vowel_Dependent").split()
# Alphabets of whose letters it says nothing.
WHOLE = ("Khitan_Small_Script Duployan Miao Tifinagh Nyiakeng_Puachue_Hmong Yezidi Wancho Vithkuqi Ol_Onal Toto "
         "Nag_Mundari Garay Adlam Hanifi_Rohingya Manichaean Tibetan").split()
# They have rules of their own.
OTHERS = "Arabic Lao Samaritan Syriac Thai".split()
# What is not what it says, or is not said.
UNIVERSAL_OWN = {
    "SB": "5B 7B 27E6 27E8 2E22 2E24 13437",
    "SE": "5D 7D 27E7 27E9 2E23 2E25 13438",
    "VMAbv": "7EB-7F3 7FD F86-F87 17CF 193A 1A7B-1A7C AA29 10D24-10D26 11302-11303 113CE 114C1 16B30-16B36 "
             "1E130-1E136 1E2AE 1E2EC-1E2EF",
    "CMBlw": "859-85B F71 18A9 10A38 10AE5-10AE6 10F82-10F85 113CF 16F4F 1BC9D-1BC9E",
    "HVM": "DCA",
    "B": "F01 F04-F06 1800 25CC 2D6F 10D4E 10D6F 10F45 111DA 16AC0-16AC9 16B00-16B2F 16FE4 1E137-1E13D 1E14E-1E14F 1E4EB "
         "1E94B",
    "VBlw": "F18-F19 F72 F7A-F7D F80 AAB0 AAB2-AAB3 AAB7-AAB8 AABE 11127-11129 1112D 11130 16F51-16F87 1E5EE-1E5EF",
    "VPst": "F3E 10A0C",
    "VPre": "F3F",
    "VAbv": "F74 1A18 AAB4 10D69-10D6D 10EAB-10EAC 1112A-1112B 11131-11132 1E4EC-1E4EF",
    "O": "F7F 115F-1160 3164 FFA0 10D40-10D49 16F50 1BCA0-1BCA3",
    "GB": "1880-1884",
    "CMAbv": "1885-1886 10D27 11134 1E944-1E94A",
    "VMBlw": "1A7F 1CE2-1CE8 1CED 10A0D 10F46-10F50 16F8F-16F92",
    "SMAbv": "1B6B 1B6C-1B73",
    "H": "2D7F",
    "Sk": "1A60",
    "MPst": "A9BE 11942",
    "MAbv": "AA35",
    "Sub": "11A3B-11A3E",
    "J": "13430-13436 13439-1343B",
    "G": "1343C-1343F",
    "HR": "13440",
    "HM": "13447-13455",
}


def own(all_):
    """The letters of a list of exceptions, and what they are."""
    for what, where in all_.items():
        for part in where.split():
            a, _, b = part.partition("-")
            for c in range(int(a, 16), int(b or a, 16) + 1):
                yield c, what


def universal(data):
    exceptions = dict(own(UNIVERSAL_OWN))

    def kind(c):
        what, general, script = data.syllable[c], data.general[c], data.script[c]
        if script in OTHERS:
            return "O"
        if c in exceptions and general != "Cn":
            return exceptions[c]
        if script == "Egyptian_Hieroglyphs" and general == "Lo":
            return "G"
        if what == "Other" and script in WHOLE and general in ("Lo", "Lu", "Ll", "Nd"):
            return "B"
        if what in IF_LETTERS and general == "Lo":
            return "B"
        if data.joins[c] in ("Left", "Right", "Both", "Alaph", "Dalath") and what != "Joiner":
            return "B"
        if data.silent[c] and general in ("Mc", "Me", "Mn"):
            return "CGJ"
        kind = OF_SYLLABLE.get(what)
        if kind in PLACES:
            return kind + PLACES[kind][data.side[c]]
        return kind or ("WJ" if data.silent[c] else "O")

    return [kind(c) for c in range(ALL)]


# --- The alphabets of India, Khmer and Burmese

# X: something else. C: consonant. V: vowel. N: nukta. H: it takes the vowel off. M: vowel on another. SM: on a
# syllable. A: how it is sung. RS: register. Ra: the consonant r. CM: in the middle. CS: with one on it.
INDIC = ("X C V N H ZWNJ ZWJ M SM A Placeholder Circle RS MPst Repha Ra CM Symbol CS VAbv VBlw VPre VPst Robatic "
         "Xgroup Ygroup As MH MR MW MY PT VS ML SMPst").split()
# Where they go, from the first one: what is on the base goes after it.
INDIC_PLACES = ("Start Reph PreM PreC Base AfterMain Above BeforeSub Below AfterSub BeforePost Post AfterPost Smvd "
                "End").split()
INDIC_BLOCKS = {"Basic Latin", "Latin-1 Supplement", "Devanagari", "Bengali", "Gurmukhi", "Gujarati", "Oriya", "Tamil",
                "Telugu", "Kannada", "Malayalam", "Myanmar", "Khmer", "Vedic Extensions", "Superscripts and Subscripts",
                "General Punctuation", "Devanagari Extended", "Myanmar Extended-A", "Myanmar Extended-B",
                "Myanmar Extended-C"}
INDIC_OF = {
    "Other": "X", "Avagraha": "Symbol", "Bindu": "SM", "Brahmi_Joining_Number": "Placeholder",
    "Cantillation_Mark": "A", "Consonant": "C", "Consonant_Dead": "C", "Consonant_Final": "CM",
    "Consonant_Head_Letter": "C", "Consonant_Initial_Postfixed": "C", "Consonant_Killer": "M",
    "Consonant_Medial": "CM", "Consonant_Placeholder": "Placeholder", "Consonant_Preceding_Repha": "Repha",
    "Consonant_Prefixed": "X", "Consonant_Subjoined": "CM", "Consonant_Succeeding_Repha": "CM",
    "Consonant_With_Stacker": "CS", "Gemination_Mark": "SM", "Invisible_Stacker": "H", "Joiner": "ZWJ",
    "Modifying_Letter": "X", "Non_Joiner": "ZWNJ", "Nukta": "N", "Number": "Placeholder",
    "Number_Joiner": "Placeholder", "Pure_Killer": "M", "Register_Shifter": "RS", "Reordering_Killer": "M",
    "Syllable_Modifier": "SM", "Tone_Letter": "X", "Tone_Mark": "N", "Virama": "H", "Visarga": "SM", "Vowel": "V",
    "Vowel_Dependent": "M", "Vowel_Independent": "V",
}
INDIC_OWN = {
    "SMPst": "B2-B3 2074 2082-2084",
    "Ra": "930 9B0 9F0 A30 AB0 B30 BB0 C30 CB0 D30 1004 101B 105A 179A",
    "SM": "953-954 1087-108D 108F 109A-109C 11301-11303",
    "Placeholder": "9FC C80 D04 104A 17D9 2015 2022 25FB-25FE",
    "Circle": "25CC",
    "MPst": "A40",
    "M": "A51",
    "C": "A72-A73 104E",
    "N": "AFB B55 1133B-1133C AA7D",
    "A": "1032 1036 1CE2-1CE8 1CED",
    "Symbol": "1CE9-1CEC 1CEE-1CF1 A8F2-A8F7",
    "VS": "FE00-FE0F",
    # Burmese
    "As": "103A", "MY": "103B 105E-105F", "MR": "103C", "MW": "103D 1082", "MH": "103E", "ML": "1060",
    "PT": "1063-1064 1069-106D AA7B",
    # Khmer
    "Robatic": "17C9-17CA 17CC", "Xgroup": "17C6 17CB 17CD-17D1", "Ygroup": "17C7-17C8 17D3 17DD",
    "VAbv": "17BE",
}
# Where the vowels of each alphabet go, by the side they are written at.
AFTER = {
    "Right": {"Devanagari": "AfterSub", "Telugu": "", "Kannada": "", None: "AfterPost"},
    "Top": {"Gurmukhi": "AfterPost", "Oriya": "AfterMain", "Telugu": "BeforeSub", "Kannada": "BeforeSub",
            None: "AfterSub"},
    "Bottom": {"Gurmukhi": "AfterPost", "Gujarati": "AfterPost", "Tamil": "AfterPost", "Malayalam": "AfterPost",
               "Telugu": "BeforeSub", "Kannada": "BeforeSub", None: "AfterSub"},
}


def vowel_place(c, block, side):
    if side is None:
        return "End"
    if side == "Left":
        return "PreM"
    side = {"Top_And_Bottom": "Bottom", "Top_And_Left": "Top"}.get(side, side)
    all_ = AFTER.get(side, AFTER["Right"])
    place = all_.get(block, all_[None])
    if place:
        return place
    # The two halves of Telugu and Kannada.
    first = c <= 0xC42 if block == "Telugu" else c < 0xCC3 or c > 0xCD6
    return "BeforeSub" if first else "AfterSub"


def indic(data):
    exceptions = dict(own(INDIC_OWN))

    def kind(c):
        block, side = data.block[c], data.side[c]
        if data.general[c] == "Cn" or block not in INDIC_BLOCKS and c not in exceptions:
            return "X", "End"
        kind = exceptions.get(c) or INDIC_OF[data.syllable[c]]
        if block == "Khmer" or block.startswith("Myanmar"):
            if kind == "M":
                kind = {"Left": "VPre", "Top": "VAbv", "Bottom": "VBlw"}.get(side, "VPst")
            return kind, "End"
        if c == 0xA51:
            return kind, "Below"
        if c == 0xB01:
            return kind, "BeforeSub"
        if kind in ("C", "CS", "Ra", "CM", "V", "Placeholder", "Circle"):
            return kind, "Base"
        if kind in ("M", "MPst"):
            return kind, vowel_place(c, block, side)
        if kind == "H":
            return kind, {"Top": "Above", "Bottom": "Below"}.get(side, "End")
        return kind, "Smvd" if kind in ("SM", "SMPst", "A", "Symbol") else "End"

    return [kind(c) for c in range(ALL)]


# Two vowels that together look like another one: they are parted, so that it
# is seen that it was not written well.
WRONG = """905:93A,93B,93E,945,946,949,94A,94B,94C,94F,956,957 906:93A,945,946,947,948 909:941 90F:945,946,947 985:9BE
98B:9C3 98C:9E2 A05:A3E,A48,A4C A72:A3F,A40,A47 A73:A41,A42,A4B A85:ABE,AC5,AC7,AC8,AC9,ACB,ACC AC5:ABE B05:B3E B0F:B57
B13:B57 B85:BC2 C12:C4C,C55 C3F:C55 C46:C55 C4A:C55 C89:CBE C8B:CBE C92:CCC D07:D57 D09:D57 D0E:D46 D12:D3E,D57
D85:DCF,DD0,DD1 D8B:DDF D8D:DD8 D8F:DDF D91:DCA,DD9,DDA,DDC,DDD,DDE D94:DDF 11005:11038 1100B:1103E 1100F:11042
11200:1122C,11231,11233 11206:1122C 1122C:11230,11231 11240:1122E 112B0:112E0,112E5,112E6,112E7,112E8 11481:114B0
1148B:114BA 1148D:114BA 114AA:114B5,114B6 11600:11639,1163A 11601:11639,1163A 11680:116AD,116B4,116B5 11686:116B2"""

# --- The syllables

# How they are written: as in a regular expression, with the kinds of the
# letters. The last ones are what a syllable can be; the longest one is taken,
# and the first one if there are many.
SYLLABLES = {
    "INDIC": (INDIC, """
        c = C | Ra
        n = (ZWNJ? RS)? (N N?)?
        z = ZWJ | ZWNJ
        reph = Ra H | Repha
        sm = SM | SMPst
        cn = c ZWJ? n?
        vowels = z* (M | sm? MPst) N? H?
        end = (z? sm sm? ZWNJ?)? A*
        halant = z? H (ZWJ N?)?
        rest = (halant cn)* CM? (halant | H ZWNJ | vowels*) end
        Consonant: (Repha | CS)? cn rest
        Vowel: reph? V n? (ZWJ | rest)
        Alone: ((Repha | CS)? Placeholder | reph? Circle) n? rest
        Symbol: Symbol N? end
        Other: SMPst
        Broken: reph? n? rest
        Other: any"""),
    "KHMER": (INDIC, """
        c = C | Ra | V
        cn = c ((ZWJ | ZWNJ)? Robatic)?
        j = ZWJ | ZWNJ
        x = (j* Xgroup)*
        vowels = VPre? x VBlw? x (j? VAbv)? x VPst?
        rest = Robatic? (H cn)* (H | x vowels x (H c)? Ygroup*)
        Consonant: (cn | Placeholder | Circle) rest
        Broken: rest
        Other: any"""),
    "MYANMAR": (INDIC, """
        j = ZWJ | ZWNJ
        kinzi = Ra As H
        sm = SM | SMPst
        c = C | Ra
        middle = MY? As? MR? ((MW MH? ML? | MH ML? | ML) As?)?
        vowels = (VPre VS?)* VAbv* VBlw* A* (N As?)?
        after = VPst MH? ML? As* VAbv* A* (N As?)?
        tone = sm | PT A* N? As?
        rest = (H (c | V) VS?)* (H | As* middle vowels after* tone* j?)
        Consonant: (kinzi | CS)? (c | V | Placeholder | Circle) VS? rest
        Other: j | SMPst
        Broken: kinzi? VS? rest
        Other: any"""),
    "UNIVERSAL": (UNIVERSAL, """
        h = H | HVM | IS | Sk
        on = CMAbv* CMBlw* ((h B | Sub) CMAbv* CMBlw*)*
        middle = MPre? MAbv? MBlw? MPst?
        vowels = VPre* VAbv* VBlw* VPst* | H
        on_vowels = HVM? VMPre* VMAbv* VMBlw* VMPst*
        finals = FAbv* FBlw* FPst* (FMAbv* FMBlw* | FMPst?)
        first = (R | CS)? (B | GB)
        body = on middle vowels on_vowels (Sk B)*
        symbols = SMAbv+ SMBlw* | SMBlw+
        killed = on (IS | RK)
        rest = body finals | body Sk | symbols | killed
        Killed: first killed ZWNJ?
        Sakot: first body Sk ZWNJ?
        Usual: first body finals ZWNJ?
        Joiner: N (HN N)* HN ZWNJ?
        Number: N (HN N)* ZWNJ?
        Symbol: (O | GB | SB) rest? ZWNJ?
        Hieroglyph: SB* G HR? HM? SE* (J SB* (G HR? HM? SE*)?)* ZWNJ?
        Other: FMPst
        Broken: R? (rest | (HN N)* HN | (HN N)+) ZWNJ?
        Other: any"""),
}
WHAT = ("None Other Consonant Vowel Alone Symbol Broken Killed Sakot Usual Joiner Number Hieroglyph").split()


class Machine:
    """What a grammar says, as a table: from where it is and the kind of the
    next letter, where it goes."""

    def __init__(self, kinds, grammar):
        self.kinds, self.parts, self.edges, self.empty = kinds, {}, [], []
        first, self.ends = self.state(), {}
        for line in grammar.strip().splitlines():
            name, sign, rest = re.match(r"\s*(\w+)\s*([=:])\s*(.*)", line).groups()
            if sign == "=":
                self.parts[name] = rest
            else:
                a, b = self.build(rest)
                self.empty[first].append(a)
                self.ends[b] = (len(self.ends), WHAT.index(name))
        self.run(first)

    def state(self):
        self.edges.append([])
        self.empty.append([])
        return len(self.edges) - 1

    def build(self, rule):
        """The states of a rule: the first and the last one."""
        self.words = re.findall(r"\w+|[()|*+?]", rule)
        out = self.either()
        assert not self.words, rule
        return out

    def either(self):
        a, b = self.state(), self.state()
        while True:
            c, d = self.one_after_another()
            self.empty[a].append(c)
            self.empty[d].append(b)
            if self.words[:1] != ["|"]:
                return a, b
            self.words.pop(0)

    def one_after_another(self):
        a = b = self.state()
        while self.words and self.words[0] not in ")|":
            c, d = self.piece()
            self.empty[b].append(c)
            b = d
        return a, b

    def piece(self):
        word = self.words.pop(0)
        if word == "(":
            a, b = self.either()
            self.words.pop(0)
        elif word in self.parts:
            left, self.words = self.words, None
            a, b = self.build(self.parts[word])
            self.words = left
        else:
            a, b = self.state(), self.state()
            all_ = range(len(self.kinds)) if word == "any" else [self.kinds.index(word)]
            self.edges[a] += [(k, b) for k in all_]
        while self.words and self.words[0] in "*+?":
            sign, c, d = self.words.pop(0), self.state(), self.state()
            self.empty[c].append(a)
            self.empty[b].append(d)
            if sign in "*?":
                self.empty[c].append(d)
            if sign in "*+":
                self.empty[b].append(a)
            a, b = c, d
        return a, b

    def with_empty(self, states):
        out, left = set(states), list(states)
        while left:
            for s in self.empty[left.pop()]:
                if s not in out:
                    out.add(s)
                    left.append(s)
        return frozenset(out)

    def run(self, first):
        found, left, next_ = {self.with_empty([first]): 1}, [self.with_empty([first])], {}
        while left:
            states = left.pop()
            for k in range(len(self.kinds)):
                to = self.with_empty([b for s in states for (e, b) in self.edges[s] if e == k])
                if to and to not in found:
                    found[to] = len(found) + 1
                    left.append(to)
                next_[found[states], k] = found.get(to, 0)
        n = len(found) + 1
        table = [[next_.get((s, k), 0) for k in range(len(self.kinds))] for s in range(n)]
        end = [0] * n
        for states, s in found.items():
            end[s] = min((self.ends[x] for x in states if x in self.ends), default=(0, 0))[1]
        # The states that do the same are one. The first is the one for nothing.
        group = end
        while True:
            seen, new = {}, []
            for s in range(n):
                key = (s == 0, group[s], tuple(group[t] if t else -1 for t in table[s]))
                new.append(seen.setdefault(key, len(seen)))
            if len(set(new)) == len(set(group)):
                break
            group = new
        group = new
        one = {g: s for s, g in reversed(list(enumerate(group)))}
        self.start = group[1]
        self.next = [group[t] for g in sorted(one) for t in table[one[g]]]
        self.end = [end[one[g]] for g in sorted(one)]


class Data:
    def __init__(self):
        self.general, _, _ = main_file()
        self.syllable = of("IndicSyllabicCategory.txt", start="Other")
        self.side = of("IndicPositionalCategory.txt")
        self.script = of("Scripts.txt", missing=True, start="Unknown")
        self.block = of("Blocks.txt", start="No_Block")
        self.silent = [bool(v) for v in of("DerivedCoreProperties.txt", only="Default_Ignorable_Code_Point")]
        self.joins = joins()


def tables():
    data = Data()
    kinds, of_letter = {}, []
    for j, u, (i, p) in zip(data.joins, universal(data), indic(data)):
        kind = (JOINS.index(j), UNIVERSAL.index(u), INDIC.index(i), INDIC_PLACES.index(p))
        of_letter.append(kinds.setdefault(kind, len(kinds)))
    assert len(kinds) < 256
    mirrors = sorted((a, int(f[0], 16)) for a, _, f in lines("BidiMirroring.txt"))
    wrong = [(int(a, 16), int(b, 16)) for w in WRONG.split() for a, _, all_ in [w.partition(":")]
             for b in all_.split(",")]
    assert wrong == sorted(wrong)
    out = f"""// SPDX-License-Identifier: GPL-3.0-or-later AND Unicode-3.0 AND MIT
// Copyright © 1991-2025 Unicode, Inc. Copyright © HarfBuzz developers. Written
// by tools/alphabets.py from the data files of Unicode {VERSION}, where it says
// what each name is: change that, not this.

pub mod join {{
{names(JOINS, "u8")}}}
pub mod universal {{
{names(UNIVERSAL, "u8")}}}
pub mod indic {{
{names(INDIC, "u8")}}}
pub mod place {{
{names(INDIC_PLACES, "u8")}}}
/// What a syllable is.
pub mod what {{
{names(WHAT, "u8")}}}

/// What can come after what: see `syllables`.
pub struct Machine {{
    pub start: u8,
    pub kinds: usize,
    pub next: &'static [u8],
    pub end: &'static [u8],
}}

"""
    out += packed(of_letter, "u8")
    out += "/// How it is joined; what it is in the universal alphabets, and in the ones of India; and where it goes.\n"
    out += numbers("KINDS", "[u8; 4]", [f"[{', '.join(map(str, k))}]" for k in kinds], 8)
    out += "/// A letter, and the one that is like it in a mirror.\n"
    out += rows("MIRRORS", "(u32, u32)", [(f"{a:#x}", f"{b:#x}") for a, b in mirrors])
    out += "/// Two vowels that cannot go together.\n"
    out += rows("WRONG", "(u32, u32)", [(f"{a:#x}", f"{b:#x}") for a, b in wrong])
    for name, (kinds_, grammar) in SYLLABLES.items():
        m = Machine(kinds_, grammar)
        assert len(m.end) < 256
        out += f"/// {len(m.end)} states.\npub static {name}: Machine = Machine {{ start: {m.start}, kinds: {len(kinds_)}, "
        out += f"next: &[{', '.join(map(str, m.next))}], end: &[{', '.join(map(str, m.end))}] }};\n"
    return in_order(out)


if __name__ == "__main__":
    write(OUT, tables())
