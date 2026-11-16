// SPDX-License-Identifier: GPL-2.0-or-later
//! Shadow flags, the shadow-material deformation leg, and the stencil
//! finish quad (port of `src/render/scene/shadow-geometry.ts`).

use crate::materials::compile::CompiledMaterial;
use crate::materials::deform::{deform_geometry, DeformView, ProjectionShadowContext, RendererNoise};
use crate::materials::geometry::{MaterialDeformState, MaterialGeometry};
use crate::materials::material::{VertexDeformation, SkyFaceName};
use crate::materials::material_iterator::MaterialIteratorKind;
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

/// `shadowMaterialGeometry` in `render/scene/shadow-geometry.ts`: run the
/// same deformation and shader clock as the color pass before projection.
/// Returns `None` for sky/sort>3/nodraw/trans/water/slime/lava materials
/// and for autosprite/projectionshadow deformations. Time is the shader
/// clock minus the remap time offset, clamped at `definition.clampTime`.
#[allow(clippy::too_many_arguments)]
pub fn shadow_material_geometry(
    compiled: &CompiledMaterial,
    geometry: &MaterialGeometry,
    deform_view: &DeformView,
    time: f64,
    time_offset: f64,
    refdef_time: f64,
    render_text: &[String],
    noise: &RendererNoise,
    projection_shadow: Option<&ProjectionShadowContext>,
) -> Result<Option<MaterialGeometry>, String> {
    let definition = &compiled.registered.definition;
    if compiled.finished.iterator.kind == MaterialIteratorKind::Sky
        || compiled.finished.sort > 3
        || definition
            .surface_parms
            .iter()
            .any(|value| ["nodraw", "trans", "water", "slime", "lava"].contains(&value.as_str()))
        || definition.deforms.iter().any(|value| {
            matches!(
                value,
                VertexDeformation::AutoSprite
                    | VertexDeformation::AutoSprite2
                    | VertexDeformation::ProjectionShadow
            )
        })
    {
        return Ok(None);
    }
    let mut shader_time = time - time_offset;
    if definition.clamp_time != 0.0 && shader_time >= definition.clamp_time {
        shader_time = definition.clamp_time;
    }
    let mut state = MaterialDeformState::new(
        geometry.clone(),
        refdef_time,
        render_text.to_vec(),
        Some(definition.name.clone()),
    );
    Ok(Some(deform_geometry(
        &mut state,
        &definition.deforms,
        deform_view,
        shader_time as f32 as f64,
        noise,
        projection_shadow,
    )?))
}

/// `RegisteredSkyBox.image` suffix table for `SKY_FACE_SUFFIXES` order
/// (rt, lf, bk, ft, up, dn); kept with the sky-operation callers as a
/// plain mapping into [`SkyFaceName`].
pub fn sky_face_name(face: i64) -> Option<SkyFaceName> {
    match face {
        0 => Some(SkyFaceName::Rt),
        1 => Some(SkyFaceName::Lf),
        2 => Some(SkyFaceName::Bk),
        3 => Some(SkyFaceName::Ft),
        4 => Some(SkyFaceName::Up),
        5 => Some(SkyFaceName::Dn),
        _ => None,
    }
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
