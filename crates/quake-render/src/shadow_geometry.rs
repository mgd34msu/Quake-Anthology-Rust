// SPDX-License-Identifier: GPL-2.0-or-later
//! Shadow flags and the stencil finish quad (port of
//! `src/render/scene/shadow-geometry.ts`). The material-deformation leg
//! needs the unported materials compiler and stays out.

use crate::view::project_point;
use quake_contracts::math::{Mat4, Vec4};

/// `SceneEntity.flags` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityFlags {
    pub kind: EntityFlagKind,
    pub bits: i64,
}

/// Flag families in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityFlagKind {
    Q1,
    Q2,
    Q3,
}

/// `SceneEntity.model.kind` values read by `entityCastsShadow`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityModelKind {
    Q1Sprite,
    Q2Sprite,
    Other,
}

/// `sceneFlagsCastShadow` in `render/scene/shadow-geometry.ts`.
pub fn scene_flags_cast_shadow(flags: EntityFlags, alpha: f64, view_model: bool) -> bool {
    if view_model {
        return false;
    }
    match flags.kind {
        EntityFlagKind::Q2 => (flags.bits & (4 | 16 | 32 | 128 | 8192 | 0x0020_0000)) == 0,
        EntityFlagKind::Q3 => {
            if (flags.bits & (4 | 8 | 64)) != 0 {
                return false;
            }
            alpha >= 1.0
        }
        EntityFlagKind::Q1 => alpha >= 1.0,
    }
}

/// `entityCastsShadow` in `render/scene/shadow-geometry.ts` (flattened:
/// view models, transparent effects and sprites have no world silhouette).
pub fn entity_casts_shadow(
    model_kind: EntityModelKind,
    flags: EntityFlags,
    alpha: f64,
    view_model: bool,
) -> bool {
    if matches!(
        model_kind,
        EntityModelKind::Q1Sprite | EntityModelKind::Q2Sprite
    ) {
        return false;
    }
    scene_flags_cast_shadow(flags, alpha, view_model)
}

/// RB_ShadowFinish draws this quad at eye-space z = -10: `shadowFinishQuad`.
pub fn shadow_finish_quad(projection: &Mat4) -> [Vec4; 4] {
    let corner =
        |x: f32, y: f32| project_point(projection, quake_contracts::math::Vec3 { x, y, z: -10.0 });
    [
        corner(-100.0, 100.0),
        corner(100.0, 100.0),
        corner(100.0, -100.0),
        corner(-100.0, -100.0),
    ]
}

#[cfg(test)]
mod tests;
