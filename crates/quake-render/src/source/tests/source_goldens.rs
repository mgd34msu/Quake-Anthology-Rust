// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("mode-0-f", "array-strips"),
    ("mode-0-t", "elements"),
    ("mode-1", "array-strips"),
    ("mode-2", "elements"),
    ("mode-3", "discrete-strips"),
    ("mode-4", "none"),
    ("mode-neg", "none"),
    ("strips-empty", ""),
    ("strips-one", "begin;e1;e2;e3;end"),
    ("strips-two", "begin;e1;e2;e3;end;begin;e4;e5;e6;end"),
    ("strips-cont", "begin;e1;e2;e3;e4;end;begin;e4;e2;e5;end"),
    ("strips-break", "begin;e1;e2;e3;end;begin;e7;e8;e9;end"),
    (
        "strips-badlen",
        "RangeError:Source triangle strips require complete index triples",
    ),
    (
        "strips-cont2",
        "begin;e10;e20;e30;e40;end;begin;e40;e20;e50;e60;end",
    ),
];
