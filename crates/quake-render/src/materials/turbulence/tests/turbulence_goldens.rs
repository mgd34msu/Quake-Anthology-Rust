// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations from `bun /tmp/turb_oracle.ts` against the real
//! `sourceTurbulence` in the TS tree (JS shortest-round-trip numbers).

#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("p0-q1", "0,q1,0"),
    ("p05-q1", "0.5,q1,3.771169900894165"),
    ("p1-q2", "1,q2,3.3258800506591797"),
    ("p314-q2", "3.14,q2,0.09816499799489975"),
    ("p100-q1", "100,q1,-4.112820148468018"),
    ("pm1-q2", "-1,q2,-3.3258800506591797"),
    ("p2pi-q1", "6.283185307179586,q1,0"),
];
