// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    (
        "err-basic",
        "FreeTypeError:FT_Init_FreeType failed with FreeType error 16:FT_Init_FreeType:16",
    ),
    ("err-neg", "FT_Done_Face failed with FreeType error -6"),
    ("size-1", "ok"),
    ("size-12", "ok"),
    ("size-max", "ok"),
    (
        "size-0",
        "ERR:RangeError:FreeType size must be a positive int32 26.6 pixel size",
    ),
    (
        "size-neg",
        "ERR:RangeError:FreeType size must be a positive int32 26.6 pixel size",
    ),
    (
        "size-over",
        "ERR:RangeError:FreeType size must be a positive int32 26.6 pixel size",
    ),
    (
        "size-frac",
        "ERR:RangeError:FreeType size must be a positive int32 26.6 pixel size",
    ),
    ("len-max", "ok"),
    (
        "len-over",
        "ERR:RangeError:FreeType font exceeds signed long length",
    ),
    ("code-a", "ok"),
    ("code-max", "ok"),
    ("code-0", "ok"),
    (
        "code-over",
        "ERR:RangeError:FreeType code point must be a Unicode scalar value",
    ),
    (
        "code-neg",
        "ERR:RangeError:FreeType code point must be a Unicode scalar value",
    ),
    (
        "code-surr-lo",
        "ERR:RangeError:FreeType code point must be a Unicode scalar value",
    ),
    (
        "code-surr-hi",
        "ERR:RangeError:FreeType code point must be a Unicode scalar value",
    ),
    (
        "code-frac",
        "ERR:RangeError:FreeType code point must be a Unicode scalar value",
    ),
    ("geo-typical", "64/448/512/64/6/7/8/8/64/6"),
    ("geo-exact", "128/384/640/128/4/8/4/11/128/6"),
    ("geo-zero", "0/0/0/0/0/0/0/1/0/1"),
    ("geo-neg-bear", "-128/128/128/-128/4/4/4/2/-128/2"),
    ("geo-neg-odd", "-128/128/128/-128/4/4/4/2/-128/2"),
    (
        "geo-w-neg",
        "ERR:RangeError:FreeType outline translation exceeds source int32",
    ),
    (
        "geo-h-neg",
        "ERR:RangeError:FreeType outline translation exceeds source int32",
    ),
    (
        "geo-huge-left",
        "2147483520/2147483648/0/-128/2/2/4/1/-128/1",
    ),
    ("geo-bitmap-shape", "0/128/128/0/2/2/4/2/0/2"),
    ("copy-ok", "ok"),
    (
        "copy-null",
        "ERR:RangeError:Invalid FreeType native memory range",
    ),
    (
        "copy-neg",
        "ERR:RangeError:Invalid FreeType native memory range",
    ),
    (
        "copy-over",
        "ERR:RangeError:Invalid FreeType native memory range",
    ),
    (
        "copy-edge",
        "ERR:RangeError:Invalid FreeType native memory range",
    ),
    (
        "copy-over2",
        "ERR:RangeError:Invalid FreeType native memory range",
    ),
    ("copy-empty", "ok"),
    ("fields-lp64", "152/128/136"),
    ("fields-llp64", "104/88/92"),
];
