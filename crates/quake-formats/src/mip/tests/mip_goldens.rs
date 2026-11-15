// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("res-q1", "2x3:2676:148-185-222-3"),
    ("res-q2", "3x2:2868:40-77-114-151"),
    ("res-q3", "4x4:7776:74-111-148-57"),
    ("res-up", "6x5:12180:0-37-74-111"),
    ("res-odd", "3x3:3982:0-37-74-111"),
    ("res-err", "RangeError:Invalid resampled dimensions"),
    ("res-err2", "RangeError:Expected a complete RGBA8 image"),
    ("mip-box", "2x2:1944:114-87-124-97"),
    ("mip-box-odd", "2x1:892:124-97-134-107"),
    ("mip-box-1", "1x4:1752:74-111-148-57"),
    ("mip-1x1", "1x1:222:0-37-74-111"),
    ("mip-q3", "4x4:8130:109-132-140-106"),
    (
        "mip-q3-err",
        "RangeError:Q3 weighted mipmaps require power-of-two dimensions",
    ),
    ("mip-q3-1x", "1x2:780:0-37-74-111"),
    ("chain", "4x2:3504|2x1:876|1x1:438"),
    ("chain-1", "1x1"),
    (
        "chain-q3",
        "4x4:7776:0-37-74-111|2x2:1937:116-111-126-113|1x1:482:117-122-127-116",
    ),
];
