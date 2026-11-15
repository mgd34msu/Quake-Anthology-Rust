// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("leaf-l", "1"),
    ("leaf-n1", "0"),
    ("leaf-n2", "0"),
    ("leaf-empty", "-1"),
    ("leaf-emptyleaves", "0"),
    ("pvs-0", "255"),
    ("pvs-1", "0"),
    ("pvs-neg", "null"),
    ("pvs-trunc", "RangeError:World visibility index 5 outside 2"),
    ("pvs-badrun", "RangeError:Invalid Q2 PVS run"),
    ("pvs-badrun2", "RangeError:Invalid Q2 PVS run"),
    ("pvs-negnum", "null"),
    ("frustum-front", "0"),
    ("frustum-out", "null"),
    ("anc-parents", "[-1,0]/[0,1,1]/false"),
];

pub const WORLD_OBS: &[(&str, &str)] = &[
    ("vis-q2", "leaf=0 leaves=0 surfaces=10,11 masks=10:0,11:0"),
    (
        "vis-novisl",
        "leaf=0 leaves=0 surfaces=10,11 masks=10:0,11:0",
    ),
    (
        "vis-nocull",
        "leaf=0 leaves=0 surfaces=10,11 masks=10:0,11:0",
    ),
    ("vis-q1", "leaf=0 leaves= surfaces= masks="),
];
