// NEEDS-LIB-REGISTRATION: add `pub mod flare;` to crates/quake-contracts/src/lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene flare contracts.
//! Port of `src/contracts/flare.ts` (`SceneFlare`).
//!
//! A flare is a billboard image used for lens flares and additive
//! glows. Validated on construction by [`validate_scene_flare`];
//! renderers consume the validated record. Fade evaluation and
//! camera-facing orientation stay with the render layers; this
//! crate only carries the descriptive fields.

use crate::math::Vec3;

/// A scene flare: the image, its fade window and scale, and its tint.
/// Port of `SceneFlare` in `src/contracts/flare.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneFlare {
    /// Resource image name.
    pub image: String,
    /// Fade-in start, as a fraction of the view distance (0..=1).
    pub fade_start: f64,
    /// Fade-out end, as a fraction of the view distance (0..=1).
    pub fade_end: f64,
    /// World-space scale of the billboard.
    pub scale: f64,
    /// Color multiplier.
    pub color: Vec3,
    /// Optional rim color (for `lockAngle` billboards).
    pub rim_color: Option<Vec3>,
    /// Whether the flare keeps its angle instead of facing the camera.
    pub lock_angle: bool,
}

fn finite_vec3(value: Vec3) -> bool {
    value.x.is_finite() && value.y.is_finite() && value.z.is_finite()
}

/// Validates a [`SceneFlare`]: nonempty image, `fade_start` before
/// `fade_end`, positive finite scale, and finite color vectors.
pub fn validate_scene_flare(flare: &SceneFlare) -> Result<(), String> {
    if flare.image.trim().is_empty() {
        return Err("Scene flare image must be nonempty".to_string());
    }
    if !flare.fade_start.is_finite() || !flare.fade_end.is_finite() {
        return Err("Scene flare fade window must be finite".to_string());
    }
    if !(0.0..=1.0).contains(&flare.fade_start) || !(0.0..=1.0).contains(&flare.fade_end) {
        return Err("Scene flare fade window must lie in 0..=1".to_string());
    }
    if flare.fade_start > flare.fade_end {
        return Err("Scene flare fade start exceeds its fade end".to_string());
    }
    if !flare.scale.is_finite() || flare.scale <= 0.0 {
        return Err("Scene flare scale must be positive and finite".to_string());
    }
    if !finite_vec3(flare.color) {
        return Err("Scene flare color must be finite".to_string());
    }
    if let Some(rim) = flare.rim_color {
        if !finite_vec3(rim) {
            return Err("Scene flare rim color must be finite".to_string());
        }
    }
    Ok(())
}

/// Builds and validates a [`SceneFlare`].
pub fn scene_flare(
    image: &str,
    fade_start: f64,
    fade_end: f64,
    scale: f64,
    color: Vec3,
    rim_color: Option<Vec3>,
    lock_angle: bool,
) -> Result<SceneFlare, String> {
    let flare = SceneFlare {
        image: image.to_string(),
        fade_start,
        fade_end,
        scale,
        color,
        rim_color,
        lock_angle,
    };
    validate_scene_flare(&flare)?;
    Ok(flare)
}
