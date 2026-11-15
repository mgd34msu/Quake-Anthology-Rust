// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations from `bun /tmp/wad_golden.ts` against the real
//! `decodeWad`/`decodeWadImage` in the TS tree. Error strings use the
//! Rust `BinaryError` display form `{source}:{offset}: {message}`.

#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    (
        "wad2",
        "WAD2|conch0,66,0,108,20,20,1789;pal,64,0,128,768,768,97920;txt,50,0,896,3,3,6",
    ),
    ("qpic", "3x4:1782"),
    ("palette", "97920"),
    ("raw", "txt"),
    (
        "wad3-mip",
        "miptex|embedded|16x16|32640|4576|1784|486|97920",
    ),
    ("wad3-ext", "miptex|external|null"),
    ("bad-kind", "t.wad:0: Expected WAD2 or WAD3"),
    ("compression", "t.wad:44: WAD compression 1 is unsupported"),
    ("mismatch", "t.wad:44: Uncompressed WAD lump size mismatch"),
    ("neg-count", "t.wad:4: Negative WAD lump count"),
    (
        "wad3-badpal",
        "t.wad:380: WAD3 miptex requires 256 palette colors",
    ),
    ("lower", "upper"),
];
