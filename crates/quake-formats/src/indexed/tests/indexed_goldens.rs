// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    (
        "miptex",
        "embedded,testname,16x16|16x16:32640|8x8:4576|4x4:1784|2x2:486",
    ),
    (
        "miptex-ext",
        "{\"kind\":\"external\",\"name\":\"testname\",\"width\":16,\"height\":16}",
    ),
    (
        "miptex-bad",
        "BinaryError:<miptex>:16: Q1 mip dimensions must be multiples of 16",
    ),
    (
        "miptex-overlap",
        "BinaryError:<miptex>:10: Mip data overlaps the header",
    ),
    ("wal", "wall,16x16,,7,-1,3|32640|8864|1832|130"),
    ("qpic", "3x4:1782"),
    (
        "qpic-neg",
        "BinaryError:<qpic>:0: Invalid image dimensions -3x4",
    ),
    ("pcx-enc", "907:98819:0,4"),
    ("pcx-dec", "3x2|1-200-3-4-5-250|768:97920"),
    (
        "pcx-bad",
        "BinaryError:<pcx>:0: Expected version 5, RLE, 8-bit PCX",
    ),
    ("lit", "6"),
    (
        "lit-bad",
        "BinaryError:<lit>:0: expected \"QLIT\", got \"RLIT\"",
    ),
];
