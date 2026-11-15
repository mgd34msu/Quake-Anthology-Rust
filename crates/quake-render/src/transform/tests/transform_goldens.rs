// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("world-point", "12,23,34"),
    ("world-direction", "2,6,12"),
    ("world-point-zero", "10,20,30"),
    ("rot-point", "0,5,0"),
    ("rot-dir", "-7,0,0"),
    ("scaled-point", "-11,13,9"),
    ("scaled-dir", "-1.5,-10,0.5"),
    ("view-identity", "10,0,0"),
    ("view-rotated", "10,0,0"),
    ("view-unnormalized", "10,0,0"),
    ("view-zero-axis", "0,0,0"),
    ("view-offset", "3,-3,6"),
    ("local-identity", "6,7,8"),
    ("local-rotated", "5,0,0"),
    ("local-scaled", "-22,-3.5,2"),
    (
        "local-singular",
        "ERR:RangeError:Model transform is singular",
    ),
    ("compose", "1,6,3|0,2,0;-2,0,0;0,0,2|1,1,1"),
    ("compose-identity", "0,0,0|-1,0,0;0,-1,0;0,0,1"),
    ("bounds", "8,14,18|18,35,54"),
    ("bounds-rotated", "-11,3,10|-5,7,11"),
    ("at-ok", "20"),
    ("at-oob", "ERR:RangeError:Missing entry 5"),
];
