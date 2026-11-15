// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("fog-applied", "[{\"kind\":\"exp2\",\"density\":0.02,\"color\":{\"x\":10,\"y\":20,\"z\":30}},{\"kind\":\"exp2\",\"density\":0.02,\"color\":{\"x\":0,\"y\":0,\"z\":0}},{\"kind\":\"constant\",\"color\":{\"x\":1,\"y\":1,\"z\":1},\"amount\":0.5}]"),
    ("fog-off", "1"),
    ("fog-zero", "[{\"kind\":\"draw\",\"batches\":[{\"indices\":[0],\"texture\":{\"kind\":\"retain-current-texture\"},\"state\":{\"blend\":{\"source\":\"src-alpha\",\"destination\":\"one-minus-src-alpha\"},\"depthTest\":\"less-equal\",\"depthWrite\":true,\"alphaTest\":\"none\",\"cull\":\"none\",\"depthRange\":[0,1],\"polygonOffset\":null},\"lighting\":{\"kind\":\"vertex\"},\"primitive\":{\"primitive\":\"triangles\"},\"texturing\":\"single\",\"vertices\":[{\"position\":[0,0,0,1],\"texCoord\":[0,0],\"color\":[1,1,1,1]}]}]}]"),
    ("fog-passthru", "depth-range"),
    ("fog-opacity", "exp2"),
];
