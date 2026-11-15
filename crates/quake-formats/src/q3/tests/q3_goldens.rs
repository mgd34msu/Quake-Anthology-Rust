// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("pcx-indexed", "2x2:300|100-200-0-0|768"),
    ("pcx-expand", "2x2:1428|44-45-46-255"),
    ("pcx-rgb", "2x2:1428"),
    ("pcx-reject", "rejected"),
    ("pcx-short", "BinaryError:<buffer>:0: truncated PCX header"),
    ("q3bmp-32", "2x2:136|11-10-9-12"),
    ("q3bmp-neg", "2x2:136"),
    ("q3bmp-8", "2x1:528|3-2-1-255-6-4-2-255"),
    (
        "q3bmp-id",
        "BmpDropError:LoadBMP: only Windows-style BMP files supported (<buffer>)
",
    ),
    (
        "q3bmp-size",
        "BmpDropError:LoadBMP: header size does not match file size (0 vs. 54) (<buffer>)
",
    ),
];
