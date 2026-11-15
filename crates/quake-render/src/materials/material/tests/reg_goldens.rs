// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations from `bun /tmp/reg_golden.ts` and `/tmp/reg2.ts`
//! against the real registration program in the TS tree. Ordinal
//! counters reset per case; labels stand in for image identities.

#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    (
        "missing-image",
        "kind=defaulted\nname=m\nstages=missing\nsky=null\nfailure=missing-image:textures/a\nwarn=WARNING: R_FindImageFile could not find 'textures/a' in shader 'm'",
    ),
    (
        "sky-sun",
        "kind=defined\nname=s\nstages=\nsky=outer+inner@256\nsun=applied\nfinds=outer:rt,bk,lf,ft,up,dn;inner:rt,bk,lf,ft,up,dn",
    ),
    (
        "anim-video",
        "kind=defined\nname=v\nstages=0:images:animation@5:2,0:video:video\nsky=null\nfailure=none\nwarn=",
    ),
    (
        "source-text",
        "kind=defaulted\nname=b\nstages=0:images\nsky=null\nfailure=source-text:5:1\nwarn=WARNING: unknown parameter 'bogus' in shader 'b'",
    ),
    ("drop", "drop:ERROR: too many tcMod stages in shader 'x'\n"),
];
