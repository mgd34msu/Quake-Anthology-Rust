// SPDX-License-Identifier: GPL-2.0-or-later
//! Material text preparation (`render/commands/material2d.ts`).
//!
//! Material fonts and menu pictures use their registered stages
//! within one seat: clip the draw to the viewport, build the
//! four-vertex [`MaterialGeometry`], run the material evaluator
//! with the viewport NDC projection and no fog, and force the
//! batch state to always-test / no-write / unculled.
//!
//! Remap selection (`currentRemap` in TS) resolves through
//! [`crate::material_registrations::SceneMaterialRegistrations`]:
//! [`prepare_material_text_live`] executes the TS lookup by shader
//! name + registration and bridges the replacement's
//! `RegisteredSceneMaterial` back to its `CompiledMaterial` through
//! the caller's registry lookup; [`prepare_material_text`] keeps
//! the pre-resolved form.

use crate::material_registrations::SceneMaterialRegistrations;
use crate::materials::compile::CompiledMaterial;
use crate::materials::evaluate::{prepare_material_batches, MaterialDrawContext};
use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
use crate::materials::legacy::LegacyDrawBatch;
use crate::submissions::{CullMode, DepthTest, Rect, RegisteredSceneMaterial, ShaderRegistration};
use crate::text_draw2d::{clip_picture, TextureRect};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use std::rc::Rc;

/// `MaterialPicture` in `text/draw2d.ts`.
pub struct MaterialPicture {
    pub name: String,
    pub material: Rc<CompiledMaterial>,
}

/// `MaterialTextDraw` in `text/draw2d.ts`.
pub struct MaterialTextDraw {
    pub rect: Rect,
    pub uv: TextureRect,
    pub color: Vec4f64,
    pub picture: MaterialPicture,
}

/// Text quad geometry for a clipped rect/uv/color: indices
/// `[0, 1, 2, 0, 2, 3]` with unit +z normals and zero lightmap
/// coordinates, as in `prepareMaterialText`.
pub fn text_quad_geometry(rect: &Rect, uv: &TextureRect, color: Vec4f64) -> MaterialGeometry {
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    let corner = |x: f64, y: f64, s: f64, t: f64| MaterialVertex {
        position: Vec3f64 { x, y, z: 0.0 },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        tex_coord: Vec2f64 { x: s, y: t },
        lightmap_coord: Vec2f64 { x: 0.0, y: 0.0 },
        color,
    };
    MaterialGeometry {
        vertices: vec![
            corner(rect.x, rect.y, uv.s, uv.t),
            corner(right, rect.y, uv.s2, uv.t),
            corner(right, bottom, uv.s2, uv.t2),
            corner(rect.x, bottom, uv.s, uv.t2),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// Viewport NDC projector in `prepareMaterialText`:
/// `x: (2*(pos.x - viewport.x))/viewport.width - 1`,
/// `y: 1 - (2*(pos.y - viewport.y))/viewport.height`, `z: 0, w: 1`.
pub fn viewport_projector(viewport: &Rect) -> impl Fn(Vec3f64) -> Vec4f64 + '_ {
    let viewport = *viewport;
    move |position: Vec3f64| Vec4f64 {
        x: (2.0 * (position.x - viewport.x)) / viewport.width - 1.0,
        y: 1.0 - (2.0 * (position.y - viewport.y)) / viewport.height,
        z: 0.0,
        w: 1.0,
    }
}

/// `prepareMaterialText` in `render/commands/material2d.ts`.
///
/// `remap` is the `currentRemap(original)` outcome: the
/// replacement material and its time offset, when a remap is
/// active. Fully clipped draws yield no batches.
pub fn prepare_material_text<'a>(
    draw: &MaterialTextDraw,
    viewport: &Rect,
    context: &MaterialDrawContext<'a>,
    remap: Option<(&CompiledMaterial, f64)>,
) -> Vec<LegacyDrawBatch> {
    let Some((clipped_rect, clipped_uv)) = clip_picture(&draw.rect, &draw.uv, viewport) else {
        return Vec::new();
    };
    let color = Vec4f64 {
        x: draw.color.x * 255.0,
        y: draw.color.y * 255.0,
        z: draw.color.z * 255.0,
        w: draw.color.w * 255.0,
    };
    let geometry = text_quad_geometry(&clipped_rect, &clipped_uv, color);
    let (material, time_offset): (&CompiledMaterial, f64) = match remap {
        Some((replacement, offset)) => (replacement, offset),
        None => (draw.picture.material.as_ref(), 0.0),
    };
    let project = viewport_projector(viewport);
    let staged = MaterialDrawContext {
        time: context.time,
        time_offset: context.time_offset + time_offset,
        refdef_time: context.refdef_time,
        shader_tex_coord: context.shader_tex_coord,
        deform_view: context.deform_view.clone(),
        projection_shadow: context.projection_shadow.clone(),
        render_text: context.render_text.clone(),
        noise: context.noise,
        identity_light: context.identity_light,
        entity_rgba: color,
        lighting: context.lighting.clone(),
        view_origin: context.view_origin,
        local_view_origin: context.local_view_origin,
        dynamic_lights: context.dynamic_lights.clone(),
        dynamic_light_batches: context.dynamic_light_batches,
        model_lighting: context.model_lighting,
        lightmap_lighting: context.lightmap_lighting,
        depth_range: context.depth_range,
        polygon_offset: context.polygon_offset,
        q1_fog: context.q1_fog.clone(),
        fog: None,
        project: &project,
    };
    prepare_material_batches(material, &geometry, &staged)
        .into_iter()
        .map(|mut batch| {
            batch.state.depth_test = DepthTest::Always;
            batch.state.depth_write = false;
            batch.state.cull = CullMode::None;
            batch
        })
        .collect()
}

/// `prepareMaterialText` in `render/commands/material2d.ts`, full
/// execution including its internal `currentRemap(original)`:
/// resolve the effective remap for `registration` under the
/// picture's shader name, bridge the replacement material to its
/// compiled form via `compiled_of` (the scene registry's
/// `compiled_material` lookup), and evaluate with the remap's
/// time offset. Without a registration — or when the bridge
/// misses — the original material evaluates, as a non-handle
/// material does in TS (`currentRemap` returns null).
pub fn prepare_material_text_live<'a>(
    draw: &MaterialTextDraw,
    viewport: &Rect,
    context: &MaterialDrawContext<'a>,
    registrations: Option<&SceneMaterialRegistrations>,
    registration: Option<&ShaderRegistration>,
    compiled_of: &dyn Fn(&RegisteredSceneMaterial) -> Option<CompiledMaterial>,
) -> Vec<LegacyDrawBatch> {
    let resolved = registrations.zip(registration).and_then(|(scene, registration)| {
        let remap = scene.current_remap_by(registration, &draw.picture.name)?;
        compiled_of(&remap.material).map(|compiled| (compiled, remap.time_offset))
    });
    match &resolved {
        Some((compiled, time_offset)) => {
            prepare_material_text(draw, viewport, context, Some((compiled, *time_offset)))
        }
        None => prepare_material_text(draw, viewport, context, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw() -> MaterialTextDraw {
        MaterialTextDraw {
            rect: Rect {
                x: 10.0,
                y: 20.0,
                width: 30.0,
                height: 40.0,
            },
            uv: TextureRect {
                s: 0.0,
                t: 0.0,
                s2: 1.0,
                t2: 1.0,
            },
            color: Vec4f64 {
                x: 1.0,
                y: 0.5,
                z: 0.0,
                w: 0.25,
            },
            picture: MaterialPicture {
                name: "menu".to_string(),
                material: Rc::new(crate::materials::compile::compile_implicit_material(
                    &crate::materials::material_finish::FinishImplicitShaderInput {
                        kind: crate::materials::material_finish::ImplicitShaderKind::Picture,
                        name: "menu".to_string(),
                        base_image: crate::materials::material::RegisteredShaderStage::Loaded {
                            tmu: 0,
                            binding: crate::materials::material::FinishedStageBinding::RetainCurrentTexture,
                        },
                        profile: crate::materials::compile::default_shader_profile(),
                        white_image: None,
                        lightmap_index: None,
                        lightmap_image: None,
                    },
                )),
            },
        }
    }

    #[test]
    fn quad_geometry_corners_and_indices() {
        let draw = draw();
        let geometry = text_quad_geometry(&draw.rect, &draw.uv, draw.color);
        assert_eq!(geometry.indices, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(geometry.vertices.len(), 4);
        assert_eq!(
            geometry.vertices[0].position,
            Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 0.0
            }
        );
        assert_eq!(
            geometry.vertices[2].position,
            Vec3f64 {
                x: 40.0,
                y: 60.0,
                z: 0.0
            }
        );
        assert_eq!(
            geometry.vertices[0].color,
            Vec4f64 {
                x: 1.0,
                y: 0.5,
                z: 0.0,
                w: 0.25
            }
        );
    }

    #[test]
    fn viewport_projector_maps_corners() {
        let viewport = Rect {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 40.0,
        };
        let project = viewport_projector(&viewport);
        assert_eq!(
            project(Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 0.0
            }),
            Vec4f64 {
                x: -1.0,
                y: 1.0,
                z: 0.0,
                w: 1.0
            }
        );
        assert_eq!(
            project(Vec3f64 {
                x: 40.0,
                y: 60.0,
                z: 0.0
            }),
            Vec4f64 {
                x: 1.0,
                y: -1.0,
                z: 0.0,
                w: 1.0
            }
        );
    }

    #[test]
    fn clipped_draw_produces_unculled_batches() {
        use crate::materials::deform::{DeformView, RendererNoise};
        use crate::vmath::Vec2f64;
        let first = draw();
        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let noise = RendererNoise::new();
        let project = |position: Vec3f64| Vec4f64 {
            x: position.x,
            y: position.y,
            z: 0.0,
            w: 1.0,
        };
        let context = MaterialDrawContext {
            time: 0.0,
            time_offset: 0.0,
            refdef_time: 0.0,
            shader_tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
            deform_view: DeformView {
                axis: crate::materials::deform::Axis {
                    forward: Vec3f64 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    left: Vec3f64 {
                        x: 0.0,
                        y: 1.0,
                        z: 0.0,
                    },
                    up: Vec3f64 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                },
                mirror: false,
                entity_axis: None,
                non_normalized_axis: None,
            },
            projection_shadow: None,
            render_text: Vec::new(),
            noise: &noise,
            identity_light: 1.0,
            entity_rgba: Vec4f64 {
                x: 255.0,
                y: 255.0,
                z: 255.0,
                w: 255.0,
            },
            lighting: None,
            view_origin: Vec3f64::default(),
            local_view_origin: Vec3f64::default(),
            dynamic_lights: None,
            dynamic_light_batches: None,
            model_lighting: None,
            lightmap_lighting: None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
            q1_fog: None,
            fog: None,
            project: &project,
        };
        let batches = prepare_material_text(&first, &viewport, &context, None);
        assert!(!batches.is_empty());
        for batch in &batches {
            assert_eq!(batch.state.depth_test, DepthTest::Always);
            assert_eq!(batch.state.depth_write, false);
            assert_eq!(batch.state.cull, CullMode::None);
        }
        let mut outside = draw();
        outside.rect = Rect {
            x: 500.0,
            y: 500.0,
            width: 10.0,
            height: 10.0,
        };
        assert!(prepare_material_text(&outside, &viewport, &context, None).is_empty());
    }
}
