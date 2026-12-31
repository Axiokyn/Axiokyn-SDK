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

## In the SDK's own code

| What | From | License | Where |
|---|---|---|---|
| What each letter is, and where words and lines are cut | [Unicode](https://www.unicode.org) 17.0 | Unicode-3.0 (below) | `crates/base/src/unicode/tables.rs`, `crates/base/src/font/shape/tables.rs` |
| The rules that turn letters into glyphs in each alphabet, and the kinds of letters and syllables they go by | [HarfBuzz](https://github.com/harfbuzz/harfbuzz), by its Rust version, [HarfRust](https://github.com/harfbuzz/harfrust) | MIT (below) | `crates/base/src/font/shape*` |
| The names and the shape of the messages of Wayland | [Wayland](https://gitlab.freedesktop.org/wayland/wayland) and its [protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) | MIT (below) | `crates/gui/src/native/wayland/protocol.rs` |
| The same of the bars on the edges of the screen | [wlr-layer-shell](https://gitlab.freedesktop.org/wlroots/wlr-protocols) | HPND (below) | `tools/protocols`, `crates/gui/src/native/wayland/protocol.rs` |
| The tables of numbers of the photographs of WebP | [RFC 6386](https://www.rfc-editor.org/rfc/rfc6386), by Google | BSD-3-Clause (below) | `crates/base/src/picture/vp8/tables.rs` |

## Rust crates

None, on Linux or on Windows: all the code of an app is its own and the SDK's,
besides [Rust](https://www.rust-lang.org)'s own library (MIT or Apache-2.0). An
app that adds crates of others has their notices in its `licenses/crates.txt`,
written by `tools/licenses.py`, and its packages carry it.

## Fonts

They are distributed under the SIL Open Font License 1.1; each font's license
is in `crates/kit/fonts/<font>/OFL.txt`, and in the packages. The files are not
the ones their authors publish: `tools/fonts.py` puts the weights of each one
together and leaves out what the SDK does not read.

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

They are the ones the system has, opened when they are needed, also from the
AppImage. None comes with an app.

| Component | License | What for |
|---|---|---|
| [libwayland](https://gitlab.freedesktop.org/wayland/wayland), or [libX11](https://gitlab.freedesktop.org/xorg/lib/libx11) with libXext, libXi, libXrandr and libXcursor | MIT | Linux: the windows |
| [libxkbcommon](https://github.com/xkbcommon/libxkbcommon) | MIT | Linux: what the keys write |
| [fontconfig](https://www.freedesktop.org/wiki/Software/fontconfig/) | MIT-style (HPND) | Linux: finds the system's fonts |
| OpenGL (EGL, or WGL on Windows) and Vulkan | Those of the graphics card's driver | Only when the windows are painted by the graphics card |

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

## HarfBuzz license

```
The MIT License (MIT)

Copyright (c) HarfBuzz developers
Copyright (c) 2020 Yevhenii Reizner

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

## Wayland protocols license

```
wayland.xml:
    Copyright © 2008-2011 Kristian Høgsberg
    Copyright © 2010-2011 Intel Corporation
    Copyright © 2012-2013 Collabora, Ltd.
xdg-shell.xml:
    Copyright © 2008-2013 Kristian Høgsberg
    Copyright © 2013 Rafael Antognolli
    Copyright © 2013 Jasper St. Pierre
    Copyright © 2010-2013 Intel Corporation
    Copyright © 2015-2017 Samsung Electronics Co., Ltd
    Copyright © 2015-2017 Red Hat Inc.
viewporter.xml:
    Copyright © 2013-2016 Collabora, Ltd.
fractional-scale-v1.xml:
    Copyright © 2022 Kenny Levinsen
cursor-shape-v1.xml:
    Copyright 2018 The Chromium Authors
    Copyright 2023 Simon Ser
color-management-v1.xml:
    Copyright 2019 Sebastian Wick
    Copyright 2019 Erwin Burema
    Copyright 2020 AMD
    Copyright 2020-2024 Collabora, Ltd.
    Copyright 2024 Xaver Hugl
    Copyright 2022-2025 Red Hat, Inc.
ext-background-effect-v1.xml:
    Copyright (C) 2015 Martin Gräßlin
    Copyright (C) 2015 Marco Martin
    Copyright (C) 2020 Vlad Zahorodnii
    Copyright (C) 2024 Xaver Hugl
xdg-activation-v1.xml:
    Copyright © 2020 Aleix Pol Gonzalez
    Copyright © 2020 Carlos Garnacho
xdg-decoration-unstable-v1.xml:
    Copyright © 2018 Simon Ser
text-input-unstable-v3.xml:
    Copyright © 2012, 2013 Intel Corporation
    Copyright © 2015, 2016 Jan Arne Petersen
    Copyright © 2017, 2018 Red Hat, Inc.
    Copyright © 2018 Purism SPC
primary-selection-unstable-v1.xml:
    Copyright © 2015, 2016 Red Hat
xdg-foreign-unstable-v2.xml:
    Copyright © 2015-2016 Red Hat Inc.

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

## wlr-layer-shell license

```
Copyright © 2017 Drew DeVault

Permission to use, copy, modify, distribute, and sell this
software and its documentation for any purpose is hereby granted
without fee, provided that the above copyright notice appear in
all copies and that both that copyright notice and this permission
notice appear in supporting documentation, and that the name of
the copyright holders not be used in advertising or publicity
pertaining to distribution of the software without specific,
written prior permission.  The copyright holders make no
representations about the suitability of this software for any
purpose.  It is provided "as is" without express or implied
warranty.

THE COPYRIGHT HOLDERS DISCLAIM ALL WARRANTIES WITH REGARD TO THIS
SOFTWARE, INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS, IN NO EVENT SHALL THE COPYRIGHT HOLDERS BE LIABLE FOR ANY
SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN
AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE.
```

## RFC 6386 license

```
Copyright (c) 2010, 2011, Google Inc. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

  * Redistributions of source code must retain the above copyright notice,
    this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright notice,
    this list of conditions and the following disclaimer in the documentation
    and/or other materials provided with the distribution.

  * Neither the name of Google nor the names of its contributors may be used
    to endorse or promote products derived from this software without specific
    prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## Unicode license

```
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2025 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```
