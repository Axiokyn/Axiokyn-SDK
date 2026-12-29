# Third-party components

The Axiokyn SDK is © Axiokyn and is licensed under the
[GNU General Public License v3.0 or later](LICENSE), and so are the apps made
with it. The parts below come from other projects and keep their own licenses.
An app that adds something from others says it in a THIRD-PARTY.md of its own,
which starts from this one; without it, its packages carry this one.

## In the kit

| Component | Author | License | Where |
|---|---|---|---|
| Interface icons, based on [Feather Icons](https://feathericons.com) | Cole Bemis | MIT (below) | `crates/kit/icons` |

## Rust crates built into the apps

Their copyright notices and license texts are in
[licenses/crates.txt](licenses/crates.txt), written by `tools/licenses.py`,
which the packages carry; an app has its own list, with the crates it adds.
They are used under these licenses, all compatible with the GPL-3.0:
MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0 and
BSL-1.0.

Three of them are in `vendor/` with small changes, marked "Axiokyn:": `parley`
(text layout), `softbuffer` (the window's pixels) and `zbus` (D-Bus).

## Fonts

They are distributed under the SIL Open Font License 1.1; each font's license
is in `crates/kit/fonts/<font>/OFL.txt`, and in the packages.

| Font | Copyright |
|---|---|
| Inter (the default) | © 2016 The Inter Project Authors — https://github.com/rsms/inter |
| Manrope | © 2019 The Manrope Project Authors — https://github.com/google/fonts/tree/main/ofl/manrope |
| Plus Jakarta Sans | © 2020 The Plus Jakarta Sans Project Authors — https://github.com/tokotype/PlusJakartaSans |
| Figtree | © 2022 The Figtree Project Authors — https://github.com/erikdkennedy/figtree |
| Outfit | © 2021 The Outfit Project Authors — https://github.com/Outfitio/Outfit-Fonts |
| DM Sans | © 2014 The DM Sans Project Authors — https://github.com/googlefonts/dm-fonts |
| Nunito Sans | © 2016 The Nunito Sans Project Authors — https://github.com/Fonthausen/NunitoSans |
| Rubik | © 2015 The Rubik Project Authors — https://github.com/googlefonts/rubik |
| Sora (the app's name in the top bar only) | © 2019 The Sora Project Authors — https://github.com/sora-xor/sora-font |

## In the AppImages only

An AppImage starts with AppImage's own
[type 2 runtime](https://github.com/AppImage/type2-runtime), unchanged, a
separate program that mounts the file and starts the app. It is the only part
that comes already built.

| Component | License |
|---|---|
| [type2-runtime](https://github.com/AppImage/type2-runtime) | MIT |
| [libfuse](https://github.com/libfuse/libfuse) | LGPL-2.1 ([licenses/LGPL-2.1.txt](licenses/LGPL-2.1.txt)) |
| [squashfuse](https://github.com/vasi/squashfuse) | BSD-2-Clause |
| [Zstandard](https://github.com/facebook/zstd) | BSD-3-Clause |
| [zlib](https://zlib.net) | Zlib |
| [musl](https://musl.libc.org) | MIT |
| [mimalloc](https://github.com/microsoft/mimalloc) | MIT |

## Used at run time

| Component | License | Notes |
|---|---|---|
| [fontconfig](https://www.freedesktop.org/wiki/Software/fontconfig/) | MIT-style (HPND) | Linux only, loaded from the system (also by the AppImage): finds the system's fonts |

## Feather Icons license

```
The MIT License (MIT)

Copyright (c) 2013-2023 Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
