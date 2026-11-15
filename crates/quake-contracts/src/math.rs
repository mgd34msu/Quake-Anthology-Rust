// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared math shapes.
//! Port of `src/contracts/math.ts` / `src/core/math.ts` families.
//!
//! All vector components are stored as `f32`, matching the TS
//! `Math.fround` pipeline. Use [`vec3`] and friends to construct.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MutableVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl From<Vec3> for MutableVec3 {
    fn from(v: Vec3) -> Self {
        Self {
            x: v.x,
            y: v.y,
            z: v.z,
        }
    }
}
impl From<MutableVec3> for Vec3 {
    fn from(v: MutableVec3) -> Self {
        Self {
            x: v.x,
            y: v.y,
            z: v.z,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plane {
    pub normal: Vec3,
    pub distance: f32,
}

/// Quake axes are forward, left, up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Axis {
    pub forward: Vec3,
    pub left: Vec3,
    pub up: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AngleVectors {
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

/// Column-major storage for column vectors, matching OpenGL.
pub type Mat4 = [f32; 16];

pub const ZERO_VEC3: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

#[inline]
pub fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}
#[inline]

/// `mutableVec3` in `core/math.ts`: a default-zero mutable vector.
pub fn mutable_vec3() -> MutableVec3 {
    MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

/// `mutableVec3` with explicit components.
pub fn mutable_vec3_components(x: f32, y: f32, z: f32) -> MutableVec3 {
    MutableVec3 { x, y, z }
}

pub fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}
#[inline]
pub fn vec4(x: f32, y: f32, z: f32, w: f32) -> Vec4 {
    Vec4 { x, y, z, w }
}
#[inline]
pub fn bounds(min: Vec3, max: Vec3) -> Bounds {
    Bounds { min, max }
}
#[inline]
pub fn plane(normal: Vec3, distance: f32) -> Plane {
    Plane { normal, distance }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shapes_default_to_zero() {
        assert_eq!(Vec3::default(), ZERO_VEC3);
    }
}
