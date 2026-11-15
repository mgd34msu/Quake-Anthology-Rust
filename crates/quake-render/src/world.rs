// SPDX-License-Identifier: GPL-2.0-or-later
//! World view surface helpers (`render/scene/world.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Pure emission helpers: the default light styles tables, the index
//! accessor, and the Q3 lightmap packing; the culling predicates
//! (`localBoxCulled`, `surfaceCulled`), the frontend light mask
//! (`frontendLightMask`), surface admission (`admitSurface`), model
//! ranges, legacy surface ordering, and translucent deferral used by
//! the `WorldScene` worldspawn/brush emission in `scene_world`.

use crate::materials::lighting::Q2LightStyle;
use crate::materials::fog::FogPlane;
use crate::materials::q3_lighting::DynamicLight;
use crate::view::{camera_frustum, model_scale, world_point, SceneCamera, ViewModelTransform};
use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_core::math::{add3, dot3, length3, scale3, sub3};
use std::collections::{HashMap, HashSet};

/// `worldAt` in `render/scene/world.ts`.
pub fn world_at<T>(items: &[T], index: usize) -> Result<&T, String> {
    items
        .get(index)
        .ok_or_else(|| format!("Scene world index {index} outside {}", items.len()))
}

/// `q1DefaultStyles` in `render/scene/world.ts`.
pub fn q1_default_styles() -> Vec<f64> {
    vec![256.0; 256]
}

/// `q2DefaultStyles` in `render/scene/world.ts`.
pub fn q2_default_styles() -> Vec<Q2LightStyle> {
    (0..256)
        .map(|_| Q2LightStyle {
            rgb: crate::vmath::Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            white: 3.0,
        })
        .collect()
}

/// `q3Lightmap` in `render/scene/world.ts`: 128x128 RGB with a bit shift,
/// then a max-capping normalize to 0..=255.
pub fn q3_lightmap(bytes: &[u8], shift: i64) -> Result<Vec<u8>, String> {
    if bytes.len() != 128 * 128 * 3 {
        return Err("Q3 lightmap must contain 128x128 RGB samples".to_string());
    }
    let mut pixels = vec![0u8; 128 * 128 * 4];
    for pixel in 0..128 * 128 {
        let mut r = (i64::from(bytes[pixel * 3]) << shift) as f64;
        let mut g = (i64::from(bytes[pixel * 3 + 1]) << shift) as f64;
        let mut b = (i64::from(bytes[pixel * 3 + 2]) << shift) as f64;
        let maximum = r.max(g).max(b);
        if maximum > 255.0 {
            r = (r * 255.0 / maximum).trunc();
            g = (g * 255.0 / maximum).trunc();
            b = (b * 255.0 / maximum).trunc();
        }
        let out = pixel * 4;
        pixels[out] = r as u8;
        pixels[out + 1] = g as u8;
        pixels[out + 2] = b as u8;
        pixels[out + 3] = 255;
    }
    Ok(pixels)
}

/// `WorldSurfaceAdmission` in `render/scene/world.ts`: the shared context
/// between the world-operation and view passes of one accepted view.
pub struct WorldSurfaceAdmission {
    pub view_is_source_order: bool,
    pub world_operations: Vec<()>,
    pub submitted_surfaces: HashMap<u32, HashSet<usize>>,
    pub world_visibility_empty_count: usize,
}

/// `createWorldSurfaceAdmission` in `render/scene/world.ts`.
pub fn create_world_surface_admission() -> WorldSurfaceAdmission {
    WorldSurfaceAdmission {
        view_is_source_order: true,
        world_operations: Vec::new(),
        submitted_surfaces: HashMap::new(),
        world_visibility_empty_count: 0,
    }
}

/// `admitSurface` in `render/scene/world.ts`: one admission per surface
/// index per world owner; the first admission wins, repeats are
/// skipped. `world` is the `WorldScene` identity (staged as the
/// surface-table owner id).
pub fn admit_surface(admission: &mut WorldSurfaceAdmission, world: u32, index: usize) -> bool {
    let submitted = admission
        .submitted_surfaces
        .entry(world)
        .or_insert_with(HashSet::new);
    submitted.insert(index)
}

/// `sourceSurfaceOrder` in `render/scene/world.ts`: the source-order
/// key for a world surface (`fog = fogIndex + 1` for Q3 surfaces,
/// `dlight = 1` when the light mask is nonzero).
pub fn source_surface_order_fields(fog_index: Option<usize>, mask: i32) -> (f64, f64) {
    let fog = match fog_index {
        Some(index) => (index + 1) as f64,
        None => 0.0,
    };
    (fog, if mask != 0 { 1.0 } else { 0.0 })
}

/// `localBoxCulled` in `render/scene/world.ts`: the world-space box
/// corners (8) miss every one of the four frustum side planes.
pub fn local_box_culled(
    bounds: &Bounds,
    camera: &SceneCamera,
    model: Option<&ViewModelTransform>,
) -> Result<bool, String> {
    let scale = match model {
        Some(model) => model_scale(model)?,
        None => 1.0,
    };
    let mut corners: Vec<Vec3> = Vec::with_capacity(8);
    for index in 0..8usize {
        let x = if index & 1 == 0 { bounds.min.x } else { bounds.max.x };
        let y = if index & 2 == 0 { bounds.min.y } else { bounds.max.y };
        let z = if index & 4 == 0 { bounds.min.z } else { bounds.max.z };
        corners.push(match model {
            None => Vec3 { x, y, z },
            Some(model) => add3(
                add3(
                    add3(model.origin, scale3(model.axis.forward, (x * scale))),
                    scale3(model.axis.left, (y * scale)),
                ),
                scale3(model.axis.up, (z * scale)),
            ),
        });
    }
    let frustum = camera_frustum(camera);
    for plane in frustum.iter().take(4) {
        if !corners.iter().any(|corner| dot3(*corner, plane.normal) > plane.distance) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `surfaceCulled` patch branch in `render/scene/world.ts`: the patch
/// bounding sphere clears a side plane outright (`distance < -radius`);
/// when the sphere only clips, fall back to the box test.
pub fn patch_sphere_culled(
    bounds: &Bounds,
    camera: &SceneCamera,
    model: Option<&ViewModelTransform>,
) -> Result<bool, String> {
    let center = scale3(add3(bounds.min, bounds.max), 0.5);
    let radius_f32 = length3(sub3(bounds.min, center))
        * match model {
            Some(model) => model_scale(model)?.abs(),
            None => 1.0,
        };
    let origin = match model {
        None => center,
        Some(model) => world_point(center, model)?,
    };
    let frustum = camera_frustum(camera);
    let mut clipped = false;
    for plane in frustum.iter().take(4) {
        let distance = (dot3(origin, plane.normal) - plane.distance) as f64;
        if distance < -(radius_f32 as f64) {
            return Ok(true);
        }
        if distance <= radius_f32 as f64 {
            clipped = true;
        }
    }
    if clipped {
        local_box_culled(bounds, camera, model)
    } else {
        Ok(false)
    }
}

/// `surfaceCulled` planar branch in `render/scene/world.ts`: front-face
/// culling keeps the back side, back-face culling keeps the front side,
/// with the source 8-unit view offset (`Math.fround`).
pub fn planar_culled(view_origin: Vec3, plane: &Plane, front: bool) -> bool {
    let viewer = dot3(view_origin, plane.normal) as f64;
    let distance = plane.distance as f64;
    if front {
        viewer < ((distance - 8.0) as f32) as f64
    } else {
        viewer > ((distance + 8.0) as f32) as f64
    }
}

/// Surface kind driving `frontendLightMask` in `render/scene/world.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceLightKind {
    /// `flare`/`skip` surfaces receive no projected lights.
    FlareOrSkip,
    /// `triangles` surfaces keep the incoming mask unchanged.
    Triangles,
    /// `patch` surfaces use the grid (bounds) mask.
    Patch,
    /// Other surfaces use the plane mask when a plane exists.
    PlanarOrOther,
}

/// JS `ToInt32` (modulo 2^32), matching `materials/dlight.ts`.
fn mask_to_i32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut remainder = value.trunc() % 4294967296.0;
    if remainder < 0.0 {
        remainder += 4294967296.0;
    }
    (remainder as i64) as i32
}

/// `frontendLightMask` in `render/scene/world.ts` (mask as `f64`, the
/// TS number convention; `incoming == 0` short-circuits).
pub fn frontend_light_mask(
    kind: SurfaceLightKind,
    incoming: f64,
    lights: &[DynamicLight],
    plane: Option<&FogPlane>,
    bounds: &Bounds,
) -> i32 {
    if incoming == 0.0 {
        return 0;
    }
    match kind {
        SurfaceLightKind::FlareOrSkip => 0,
        SurfaceLightKind::Triangles => mask_to_i32(incoming),
        SurfaceLightKind::Patch => crate::materials::dlight::grid_dlight_mask(lights, incoming, bounds),
        SurfaceLightKind::PlanarOrOther => match plane {
            Some(plane) => crate::materials::dlight::face_dlight_mask(lights, incoming, plane),
            None => crate::materials::dlight::grid_dlight_mask(lights, incoming, bounds),
        },
    }
}

/// `WorldScene.fragmentLights` in `render/scene/world.ts`: one modulate
/// application across all lights, with the shadow-only filter
/// (cones and projected lights).
pub fn fragment_lights(
    lights: &[crate::shadows::Q2FragmentLight],
    modulate: f64,
    shadow_only: bool,
) -> Vec<crate::shadows::Q2FragmentLight> {
    lights
        .iter()
        .filter(|light| {
            !shadow_only
                || light.cone.is_some()
                || !matches!(light.shadow, crate::shadows::Q2ShadowKind::None)
        })
        .map(|light| crate::shadows::Q2FragmentLight {
            origin: light.origin,
            radius: light.radius,
            scale: light.scale * modulate,
            cone: light.cone,
            shadow: light.shadow,
        })
        .collect()
}

/// A model face/surface range (`DecodedWorld.models[i].faces` for Q1/Q2,
/// `.surfaces` for Q3 in `contracts/scene.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelFaceRange {
    pub first: usize,
    pub count: usize,
}

/// `WorldScene.prepareWorldOperations` world range in
/// `render/scene/world.ts`: `map.models[0]` (worldspawn) or the whole
/// surface table when the map carries no models.
pub fn worldspawn_range(
    models: &[ModelFaceRange],
    surface_count: usize,
) -> ModelFaceRange {
    match models.first() {
        Some(range) => ModelFaceRange {
            first: range.first,
            count: range.count,
        },
        None => ModelFaceRange {
            first: 0,
            count: surface_count,
        },
    }
}

/// `WorldScene.prepareModel` model range in `render/scene/world.ts`:
/// the range for a brush-model index (`map.models[modelIndex]`).
/// Error kind: RangeError.
pub fn model_face_range(models: &[ModelFaceRange], index: usize) -> Result<ModelFaceRange, String> {
    models
        .get(index)
        .copied()
        .ok_or_else(|| format!("Scene world index {index} outside {}", models.len()))
}

/// `prepareWorldOperations` sort key in `render/scene/world.ts` for a
/// legacy surface without a registered shader: sky surfaces draw first
/// (2), translucent next (9), opaque last (3). Q1 sky comes from
/// `Q1SurfaceKind::Sky`; Q2 sky from surface flag 4.
pub fn legacy_surface_order_rank(material_alpha: f64, is_sky: bool) -> f64 {
    if is_sky {
        2.0
    } else if material_alpha < 1.0 {
        9.0
    } else {
        3.0
    }
}

/// `prepareView` translucent predicate in `render/scene/world.ts`:
/// `operation.kind === "scene-group" && operation.order.kind ===
/// "sequence" && operation.order.phase === "translucent"`.
pub fn is_translucent_operation(operation: &crate::submissions::SceneOperation) -> bool {
    matches!(
        operation,
        crate::submissions::SceneOperation::Group(group)
            if matches!(
                group.order,
                crate::submissions::SceneGroupOrder::Sequence {
                    phase: crate::submissions::SequencePhase::Translucent
                }
            )
    )
}

/// `prepareView` submit split in `render/scene/world.ts`: translucent
/// sequence groups defer until opaque entity submission is complete,
/// preserving relative order inside each class.
pub fn split_translucent(
    operations: Vec<crate::submissions::SceneOperation>,
) -> (Vec<crate::submissions::SceneOperation>, Vec<crate::submissions::SceneOperation>) {
    let mut front = Vec::new();
    let mut deferred = Vec::new();
    for operation in operations {
        if is_translucent_operation(&operation) {
            deferred.push(operation);
        } else {
            front.push(operation);
        }
    }
    (front, deferred)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod emission_tests {
    use super::*;

    #[test]
    fn worldspawn_and_model_ranges() {
        let models = vec![
            ModelFaceRange { first: 0, count: 2 },
            ModelFaceRange { first: 2, count: 3 },
        ];
        assert_eq!(worldspawn_range(&models, 10), ModelFaceRange { first: 0, count: 2 });
        assert_eq!(worldspawn_range(&[], 4), ModelFaceRange { first: 0, count: 4 });
        assert_eq!(model_face_range(&models, 1), Ok(ModelFaceRange { first: 2, count: 3 }));
        assert_eq!(
            model_face_range(&models, 2),
            Err("Scene world index 2 outside 2".to_string())
        );
    }

    #[test]
    fn legacy_order_rank_branches() {
        assert_eq!(legacy_surface_order_rank(0.5, true), 2.0);
        assert_eq!(legacy_surface_order_rank(1.0, true), 2.0);
        assert_eq!(legacy_surface_order_rank(0.66, false), 9.0);
        assert_eq!(legacy_surface_order_rank(1.0, false), 3.0);
    }

    #[test]
    fn translucent_split_preserves_order() {
        use crate::submissions::{
            sequence_draw_group, DrawBatch, RenderOperation, SceneOperation, BatchLighting,
            BatchSpace, BatchPrimitive, RenderState, BlendFactor, DepthTest, AlphaTest, CullMode,
            TextureBinding,
        };
        use std::rc::Rc;
        fn batch(state: RenderState) -> DrawBatch {
            DrawBatch {
                fog: None,
                texture_effect: None,
                space: BatchSpace::Clip,
                primitive: Rc::new(BatchPrimitive::Triangles),
                indices: vec![0, 1, 2],
                texture: Rc::new(TextureBinding::BindImage {
                    image: Rc::new(crate::submissions::RendererImage { ordinal: 1 }),
                }),
                state,
                lighting: BatchLighting::Vertex,
                texturing: crate::submissions::BatchTexturing::Single { vertices: Vec::new() },
            }
        }
        let opaque_state = RenderState {
            blend_source: BlendFactor::One,
            blend_destination: BlendFactor::Zero,
            depth_test: DepthTest::LessEqual,
            depth_write: true,
            alpha_test: AlphaTest::None,
            cull: CullMode::Back,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        };
        let translucent_state = RenderState {
            blend_source: BlendFactor::SrcAlpha,
            blend_destination: BlendFactor::OneMinusSrcAlpha,
            depth_test: DepthTest::LessEqual,
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::Back,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        };
        let operations = vec![
            SceneOperation::Group(sequence_draw_group(
                crate::submissions::SequencePhase::Translucent,
                vec![batch(translucent_state.clone())],
            )),
            SceneOperation::Group(sequence_draw_group(
                crate::submissions::SequencePhase::Opaque,
                vec![batch(opaque_state)],
            )),
            SceneOperation::Group(sequence_draw_group(
                crate::submissions::SequencePhase::Translucent,
                vec![batch(translucent_state)],
            )),
            SceneOperation::Operation(RenderOperation::Draw { batches: vec![] }),
        ];
        let (front, deferred) = split_translucent(operations);
        assert_eq!(front.len(), 2);
        assert_eq!(deferred.len(), 2);
        assert!(is_translucent_operation(&deferred[0]));
        assert!(!is_translucent_operation(&front[0]));
    }
}
