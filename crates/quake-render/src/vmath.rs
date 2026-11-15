// SPDX-License-Identifier: GPL-2.0-or-later
//! Double-precision vectors for the CPU raster path. TS numbers are
//! IEEE-754 doubles, so these stay f64 until the final byte conversion.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2f64 {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3f64 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec4f64 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}
