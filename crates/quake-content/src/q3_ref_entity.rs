// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 ref-entity kernels. Pure core of
//! `src/content/q3/presentation/ref-entity.ts`: RF flags, scene
//! coordinate admission, and beam radius.

pub const RF_MINLIGHT: i32 = 1;
pub const RF_THIRD_PERSON: i32 = 2;
pub const RF_FIRST_PERSON: i32 = 4;
pub const RF_DEPTHHACK: i32 = 8;
pub const RF_NOSHADOW: i32 = 64;
pub const RF_LIGHTING_ORIGIN: i32 = 128;
pub const RF_SHADOW_PLANE: i32 = 256;
pub const SCENE_COORDINATE_LIMIT: f64 = 1e9;
pub const BEAM_RADIUS: f64 = 4.0;
pub const DEFAULT_MODEL_PATH: &str = "*default";

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Scene coordinate admission: finite and within 1e9.
pub fn scene_coordinate(value: f64) -> bool {
    value.is_finite() && value.abs() <= SCENE_COORDINATE_LIMIT
}

/// Scene vector admission.
pub fn scene_vector(x: f64, y: f64, z: f64) -> bool {
    scene_coordinate(x) && scene_coordinate(y) && scene_coordinate(z)
}

/// Scalar admission (radius, rotation, shadow plane, back lerp, shader
/// time): finite only.
pub fn scene_scalar(value: f64) -> bool {
    value.is_finite()
}

/// Model default marker.
pub fn is_default_model(path: &str) -> bool {
    path == DEFAULT_MODEL_PATH
}

#[cfg(test)]
mod q3_ref_entity_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(RF_MINLIGHT, 1);
        assert_eq!(RF_THIRD_PERSON, 2);
        assert_eq!(RF_FIRST_PERSON, 4);
        assert_eq!(RF_DEPTHHACK, 8);
        assert_eq!(RF_NOSHADOW, 64);
        assert_eq!(RF_LIGHTING_ORIGIN, 128);
        assert_eq!(RF_SHADOW_PLANE, 256);
        assert_eq!(BEAM_RADIUS, 4.0);
        assert_eq!(DEFAULT_MODEL_PATH, "*default");
        assert!(is_default_model("*default"));
        assert!(!is_default_model("models/x.md3"));
    }

    #[test]
    fn admission() {
        assert!(scene_coordinate(0.0));
        assert!(scene_coordinate(1e9));
        assert!(scene_coordinate(-1e9));
        assert!(!scene_coordinate(1.5e9));
        assert!(!scene_coordinate(f64::INFINITY));
        assert!(!scene_coordinate(f64::NAN));
        assert!(scene_vector(1.0, 2.0, 3.0));
        assert!(!scene_vector(1.0, 2.0, 1.5e9));
        assert!(!scene_vector(1.0, f64::INFINITY, 3.0));
        assert!(scene_scalar(3.0));
        assert!(!scene_scalar(f64::NAN));
        assert!(!scene_scalar(f64::INFINITY));
    }
}
