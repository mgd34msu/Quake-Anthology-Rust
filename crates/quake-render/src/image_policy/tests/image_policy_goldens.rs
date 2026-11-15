// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("fmt-all", "png,jpg,tga,jpeg,bmp,gif"),
    ("fmt-letters", "png,jpg,tga,bmp,gif"),
    ("fmt-mixed", "png,jpg,tga"),
    ("fmt-empty", "[]"),
    ("fmt-dup", "jpg,png"),
    ("fmt-junk", ""),
    ("fmt-spaces", "png,jpg"),
    ("fmt-quoted", "png,jpg"),
    ("policy-mask", "{\"overrideLevel\":2,\"overrideUsages\":[\"skin\",\"wall\"],\"formats\":[\"png\"]}"),
    ("policy-source", "{\"overrideLevel\":0,\"overrideUsages\":[]}"),
    ("policy-default", "{\"overrideLevel\":1,\"overrideUsages\":[\"skin\",\"sprite\",\"wall\",\"picture\",\"sky\"],\"formats\":[\"png\",\"jpg\",\"tga\",\"jpeg\",\"bmp\",\"gif\"]}"),
    ("policy-snap", "{\"overrideLevel\":1,\"overrideUsages\":[\"skin\",\"sprite\",\"wall\",\"picture\",\"sky\"],\"formats\":[\"png\",\"jpg\",\"tga\",\"jpeg\",\"bmp\",\"gif\"]}"),
];
