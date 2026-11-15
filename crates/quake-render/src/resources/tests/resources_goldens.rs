// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("register", "0,2,3,generated"),
    ("drain", "create-image|1"),
    ("epoch", "0"),
    ("epoch2", "1"),
    ("resident", "true"),
    ("require-ok", "ok:undefined"),
    ("alloc", "1|4,5"),
    ("alloc-nodrain", "0"),
    ("commit", "ok:undefined|true"),
    (
        "commit-again",
        "Error:Image allocation is already resident or belongs to another owner",
    ),
    ("update", "ok:undefined"),
    ("release", "ok:undefined|false"),
    ("drain3", "update-image,release-image"),
    (
        "require-gone",
        "Error:Scene image belongs to another resource owner or has been released",
    ),
    ("texmode", "texture-mode:linear"),
    ("fork", "2|false|true"),
    ("fork-drain", "create-image:2"),
    ("isolate", "42|texture-mode:nearest|0"),
    ("track", "0"),
    ("anim", "1000|0"),
    ("stop", "1|1"),
    ("stop2", "1"),
    ("track-dup", "ok:undefined"),
    ("closed", "true|true"),
    ("register-closed", "Error:Scene image registry is closed"),
    ("fork-closed", "Error:Scene image registry is closed"),
    ("rgba", "rgba8,0"),
];
