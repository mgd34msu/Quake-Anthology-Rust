// SPDX-License-Identifier: GPL-2.0-or-later
//! Projected dynamic lights (ProjectDlightTexture, R_TransformDlights,
//! R_DlightSurface and R_DlightBmodel).
//! Port of `src/materials/dlight.ts` (renderer/tr_shade.c, tr_world.c
//! and tr_light.c).

use crate::materials::fog::FogPlane;
use crate::materials::geometry::MaterialGeometry;
use crate::materials::legacy::{LegacyBatchTexturing, LegacyDrawBatch, LegacyRenderVertex};
use crate::materials::material_iterator::MaterialIteratorKind;
use crate::materials::q3_lighting::DynamicLight;
use crate::submissions::{AlphaTest, BlendFactor, CullMode, DepthTest, RenderState, RendererImage};
use crate::vmath::{Vec3f64, Vec4f64};
use quake_contracts::math::Bounds;
use std::rc::Rc;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn sub3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x - b.x),
        y: fround(a.y - b.y),
        z: fround(a.z - b.z),
    }
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
}

/// JS `ToInt32` (modulo 2^32).
fn to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut remainder = value.trunc() % 4294967296.0;
    if remainder < 0.0 {
        remainder += 4294967296.0;
    }
    (remainder as i64) as i32
}

/// JS `1 << index` (shift count masked to 5 bits).
fn bit(index: usize) -> i32 {
    1i32.wrapping_shl((index as u32) & 31)
}

pub fn transform_dlights(
    lights: &[DynamicLight],
    origin: Vec3f64,
    axis: &[Vec3f64; 3],
) -> Vec<DynamicLight> {
    lights
        .iter()
        .map(|light| {
            let relative = sub3(light.origin, origin);
            DynamicLight {
                origin: Vec3f64 {
                    x: dot3(relative, axis[0]),
                    y: dot3(relative, axis[1]),
                    z: dot3(relative, axis[2]),
                },
                ..*light
            }
        })
        .collect()
}

pub fn split_dlight_mask(lights: &[DynamicLight], mask: f64, plane: &FogPlane) -> (i32, i32) {
    let mask_i = to_int32(mask);
    if mask_i == 0 {
        return (0, 0);
    }
    let mut front = 0i32;
    let mut back = 0i32;
    for (index, light) in lights.iter().enumerate() {
        let bit = bit(index);
        if mask_i & bit == 0 {
            continue;
        }
        let distance = fround(dot3(light.origin, plane.normal) - plane.distance);
        if distance > -light.radius {
            front |= bit;
        }
        if distance < light.radius {
            back |= bit;
        }
    }
    let _ = mask_i;
    (front, back)
}

pub fn face_dlight_mask(lights: &[DynamicLight], mask: f64, plane: &FogPlane) -> i32 {
    let mut mask = to_int32(mask);
    for (index, light) in lights.iter().enumerate() {
        let bit = bit(index);
        if mask & bit == 0 {
            continue;
        }
        let distance = fround(dot3(light.origin, plane.normal) - plane.distance);
        if distance < -light.radius || distance > light.radius {
            mask &= !bit;
        }
    }
    mask
}

pub fn grid_dlight_mask(lights: &[DynamicLight], mask: f64, bounds: &Bounds) -> i32 {
    let mut mask = to_int32(mask);
    for (index, light) in lights.iter().enumerate() {
        let bit = bit(index);
        if mask & bit == 0 {
            continue;
        }
        let origin = light.origin;
        let radius = light.radius;
        let max = bounds.max;
        let min = bounds.min;
        if fround(origin.x - radius) > max.x as f64
            || fround(origin.x + radius) < min.x as f64
            || fround(origin.y - radius) > max.y as f64
            || fround(origin.y + radius) < min.y as f64
            || fround(origin.z - radius) > max.z as f64
            || fround(origin.z + radius) < min.z as f64
        {
            mask &= !bit;
        }
    }
    mask
}

/** Bmodel culling uses transformed origins and a different subtraction order. */
pub fn bmodel_dlight_mask(lights: &[DynamicLight], bounds: &Bounds) -> i32 {
    let mut mask = 0i32;
    for (index, light) in lights.iter().enumerate() {
        let origin = light.origin;
        let radius = light.radius;
        let max = bounds.max;
        let min = bounds.min;
        if fround(origin.x - max.x as f64) > radius
            || fround(min.x as f64 - origin.x) > radius
            || fround(origin.y - max.y as f64) > radius
            || fround(min.y as f64 - origin.y) > radius
            || fround(origin.z - max.z as f64) > radius
            || fround(min.z as f64 - origin.z) > radius
        {
            continue;
        }
        mask |= bit(index);
    }
    mask
}

/// `CompiledMaterial` facet read by `receivesProjectedDlights` (staged
/// until `compile.ts` ports).
#[derive(Clone, Debug, PartialEq)]
pub struct DlightCompiledMaterial {
    pub sort: f64,
    pub iterator_kind: crate::materials::material_iterator::MaterialIteratorKind,
    pub surface_parms: Vec<String>,
}

/** The two optimized source iterators do not repeat the generic surface-flag gate. */
pub fn receives_projected_dlights(material: &DlightCompiledMaterial) -> bool {
    if material.sort > 3.0 {
        return false;
    }
    // Sky clouds call the generic iterator; skyParms alone does not set SURF_SKY.
    (material.iterator_kind != MaterialIteratorKind::Generic
        && material.iterator_kind != MaterialIteratorKind::Sky)
        || !material
            .surface_parms
            .iter()
            .any(|flag| flag == "nodlight" || flag == "sky")
}

pub fn project_dlight_texture(
    geometry: &MaterialGeometry,
    mask: f64,
    lights: &[DynamicLight],
    image: RendererImage,
    project: &dyn Fn(Vec3f64) -> Vec4f64,
    cull: CullMode,
) -> Vec<LegacyDrawBatch> {
    let mask = to_int32(mask);
    let mut batches: Vec<LegacyDrawBatch> = Vec::new();
    for (index, light) in lights.iter().enumerate() {
        if mask & bit(index) == 0 {
            continue;
        }
        let radius = light.radius;
        let scale = fround(1.0 / radius);
        let color = Vec3f64 {
            x: fround(light.color.x * 255.0),
            y: fround(light.color.y * 255.0),
            z: fround(light.color.z * 255.0),
        };
        let mut clip_bits: Vec<i64> = Vec::new();
        let vertices: Vec<LegacyRenderVertex> = geometry
            .vertices
            .iter()
            .map(|vertex| {
                let distance = sub3(light.origin, vertex.position);
                let tex_coord = crate::vmath::Vec2f64 {
                    x: fround(0.5 + fround(distance.x * scale)),
                    y: fround(0.5 + fround(distance.y * scale)),
                };
                let mut clip = (if tex_coord.x < 0.0 {
                    1
                } else if tex_coord.x > 1.0 {
                    2
                } else {
                    0
                }) | (if tex_coord.y < 0.0 {
                    4
                } else if tex_coord.y > 1.0 {
                    8
                } else {
                    0
                });
                let modulate: f64;
                if distance.z > radius {
                    clip |= 16;
                    modulate = 0.0;
                } else if distance.z < -radius {
                    clip |= 32;
                    modulate = 0.0;
                } else {
                    let height = distance.z.abs();
                    modulate = if height < fround(radius * 0.5) {
                        1.0
                    } else {
                        fround(fround(2.0 * fround(radius - height)) * scale)
                    };
                }
                clip_bits.push(clip as i64);
                // Linux myftol is truncation; assignment to byte preserves the low eight bits.
                let byte =
                    |component: f64| (to_int32(fround(component * modulate)) & 255) as f64 / 255.0;
                LegacyRenderVertex {
                    position: project(vertex.position),
                    tex_coord,
                    color: Vec4f64 {
                        x: byte(color.x),
                        y: byte(color.y),
                        z: byte(color.z),
                        w: 1.0,
                    },
                }
            })
            .collect();
        let mut indices: Vec<u32> = Vec::new();
        let mut offset = 0usize;
        while offset < geometry.indices.len() {
            let (a, b, c) = (
                geometry.indices.get(offset),
                geometry.indices.get(offset + 1),
                geometry.indices.get(offset + 2),
            );
            let (a, b, c) = match (a, b, c) {
                (Some(a), Some(b), Some(c)) => (*a, *b, *c),
                _ => panic!("dlight triangle indices are incomplete"),
            };
            let (ac, bc, cc) = (
                clip_bits.get(a as usize),
                clip_bits.get(b as usize),
                clip_bits.get(c as usize),
            );
            let (ac, bc, cc) = match (ac, bc, cc) {
                (Some(ac), Some(bc), Some(cc)) => (*ac, *bc, *cc),
                _ => panic!(
                    "ProjectDlightTexture: triangle has no active clipBits entry; inactive source scratch is indeterminate"
                ),
            };
            if (ac & bc & cc) == 0 {
                indices.push(a as u32);
                indices.push(b as u32);
                indices.push(c as u32);
            }
            offset += 3;
        }
        if indices.is_empty() {
            continue;
        }
        batches.push(LegacyDrawBatch {
            fog: None,
            indices,
            texture: Rc::new(crate::submissions::TextureBinding::BindImage {
                image: Rc::new(image),
            }),
            state: RenderState {
                blend_source: if light.additive {
                    BlendFactor::One
                } else {
                    BlendFactor::DstColor
                },
                blend_destination: BlendFactor::One,
                depth_test: DepthTest::Equal,
                depth_write: false,
                alpha_test: AlphaTest::None,
                cull,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            lighting: crate::submissions::BatchLighting::Vertex,
            texturing: LegacyBatchTexturing::Single { vertices },
        });
    }
    batches
}

#[cfg(test)]
mod tests;
