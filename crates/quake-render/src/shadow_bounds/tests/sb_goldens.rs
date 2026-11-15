// SPDX-License-Identifier: GPL-2.0-or-later
#![allow(dead_code)]

pub const EXPECTED: &[&str] = &[
    "env1|10.0000000000000,-20.0000000000000,30.0000000000000|64.0000000000000",
    "env-empty|64.0000000000000",
    "env-big|null",
    "env-badjoint|null",
    "env-noweights|{\"origin\":{\"x\":10,\"y\":-20,\"z\":30},\"radius\":64}",
];
