// SPDX-License-Identifier: GPL-2.0-or-later
// Oracle observations from `bun /tmp/textures_golden.ts` against the real
// `SceneTextureLoader` in the TS tree; every string must match Rust output.

#![allow(dead_code)]

pub const OBS: &[&str] = &[
    "white|*white,1,1,rgba8,1x1,levels:1,fb:0,ord:0,sum:1020",
    "missing|*default,16,16,rgba8,16x16,levels:5,fb:0,ord:1,sum:129996",
    "white-q3|true",
    "absent|ok",
    "absent-null|null",
    "png|a.png,2,2,rgba8,2x2,levels:2,fb:0,ord:2,sum:1809",
    "png-cache|true",
    "sample|a.png,2,2,rgba8,2x2,levels:1,fb:0,ord:3,sum:1809|cached:true",
    "sample-repeat|true",
    "no-mipmap|a.png,2,2,rgba8,2x2,levels:1,fb:0,ord:4,sum:1809",
    "extless|c,2,2,rgba8,2x2,levels:2,fb:0,ord:2,sum:1809",
    "wal|textures/w.wal,4,4,indexed8,4x4,levels:4,fb:0,ord:2,sum:3704",
    "lmp|p.lmp,4,4,indexed8,4x4,levels:1,fb:1,ord:2,sum:360",
    "pcx|x.pcx,4,4,rgba8,4x4,levels:3,fb:0,ord:2,sum:5208",
    "gif|g.gif,2,2,rgba8,2x2,levels:2,fb:0,ord:2,sum:1785",
    "gif-anim|1",
    "gif-sample|frames:2",
    "strict-bad|bad.tga:0: truncated TGA header",
    "nonstrict-skip|good.png,2,2,rgba8,2x2,levels:2,fb:0,ord:2,sum:1809",
    "nonstrict-bad-null|null",
    "nopalette|Quake picture textures require their content palette",
    "closed-load|Scene texture loader is closed",
    "q1emb|x,4,4,indexed8,4x4,levels:4,fb:1,ord:2,sum:136",
    "q1ext|null",
    "q1fence|{f,2,2,indexed8,2x2,levels:4,fb:1,ord:4,sum:10",
    "fb-first|true|2x2",
];
