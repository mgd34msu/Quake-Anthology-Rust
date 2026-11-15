// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("finish-order", "1-3-2-2-1"),
    ("finish-flush", "draw,cull,draw|2"),
    ("merge-vertex", "2,1,0-1"),
    ("merge-block", "2"),
    ("merge-lines", "2"),
    ("merge-fog", "2"),
    ("merge-shared", "1,2,0-1-1-2"),
    ("merge-diffprim", "2"),
    ("merge-pair", "2"),
    ("merge-passthru", "draw,depth-range,draw"),
    ("reserve-ok", "0"),
    (
        "reserve-over",
        "RangeError:Source view exceeds the refentity draw-sort field",
    ),
    (
        "reserve-frac",
        "RangeError:Source view exceeds the refentity draw-sort field",
    ),
    (
        "reserve-neg",
        "RangeError:Source view exceeds the refentity draw-sort field",
    ),
    ("src-ok", "source"),
    (
        "src-surf",
        "RangeError:Source surface index must be nonnegative",
    ),
    (
        "src-ref",
        "RangeError:Source refentity index exceeds the draw-sort field",
    ),
    (
        "src-fog",
        "RangeError:Source fog index exceeds the draw-sort field",
    ),
    (
        "src-dl",
        "RangeError:Source light flag exceeds the draw-sort field",
    ),
    (
        "src-alien",
        "Error:Source material belongs to another scene",
    ),
    ("src-empty", "0"),
    ("finish-source", "22-11"),
    ("finish-source-len", "2"),
    (
        "finish-ghost",
        "Error:Source material has no published shader rank",
    ),
    ("shadow-compiled", "compiled,1"),
    ("shadow-source", "source,true"),
    ("model-batches", "1"),
];
