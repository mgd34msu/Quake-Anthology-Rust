// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("res-512", "512"),
    ("res-100", "128"),
    ("res-0cap", "1024"),
    ("res-neg", "256"),
    ("pack", "[{\"x\":0,\"y\":0,\"width\":1024,\"height\":1024},{\"x\":1024,\"y\":0,\"width\":512,\"height\":512},{\"x\":0,\"y\":1024,\"width\":1024,\"height\":1024}]"),
    ("pack-over", "[null]"),
    ("pack-zero", "[null]"),
    ("mult", "2,0,0,0,0,2,0,0,0,0,-1,-1,6,8,-5,-4"),
    ("proj", "{\"x\":20,\"y\":40,\"z\":-30,\"w\":-29}"),
    ("fov-1", "0"),
    ("fov-05", "138"),
    ("cone", "0,1.0951250791549683,0,0,-1.0951250791549683,0,0,0,0,0,-1.0161290168762207,-1,21.902502059936523,-10.951251029968262,22.419353485107422,30"),
    ("cone-null", "Error:A cone projection requires a spotlight direction"),
    ("caster", "5,1"),
    ("caster-zero", "64"),
    ("filter-in", "true"),
    ("filter-out", "false"),
    ("filter-none", "false"),
    ("filter-bad", "false"),
    ("faces", "1,0,0;-1,0,0;0,1,0;0,-1,0;0,0,1;0,0,-1"),
    ("mesh", "1,0"),
];

pub const DIGEST_OBS: &[(&str, &str)] = &[
    ("digest-quad", "3b7411af"),
    ("digest-empty", "811c9dc5"),
    ("digest-multi", "3f29315a"),
    ("digest-caster", "4.038873605350878"),
];

pub const PASS_OBS: &[(&str, &str)] = &[
    ("pass-cube", "draws=2 clear=1 head=50,-50,-62.5,-50|0,1,2,0,2,3|none|2,4;50,-50,-62.5,-50|0,1,2,0,2,3|none|1,2"),
    ("pass-fit", "0,0,768,512"),
];

pub const SCENE_OBS: &[(&str, &str)] = &[
    (
        "scene-cube",
        "passes=6 faces=6 lights=1 cached=0 rebuilt=1 casters=1 atlas=true lightShadow=project",
    ),
    ("scene-cached", "ops=0 cached=1 rebuilt=0 faces=0"),
    ("scene-cone", "faces=1 rebuilt=1"),
    ("scene-off", "ops=0 atlas=false lights=0"),
];
