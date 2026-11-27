// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU fragment light sampling: cone/cube shadow visibility, alias shade,
//! and the Q2 fragment lighting equations. Port of
//! `src/render/cpu/lighting.ts` (Q2 fragment and shadow equations ported
//! from the reference port; GPL-2.0-or-later).

use crate::q2_lighting::calc_dynamic_light_contribution_into;
use crate::resources::DepthImageLevel;
use crate::submissions::{
    BatchLighting, Q2FragmentLight, Q2ModelShadowLight, Q2ShadowAtlas, Q2ShadowProjection,
    Q2WorldPass,
};
use crate::triangle_kernel::Sample;
use crate::vmath::Vec3f64;
use quake_contracts::math::{Vec3, Vec4};

/// `CpuLighting` in `render/cpu/lighting.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuLighting {
    pub parameters: BatchLighting,
    pub depth: Option<DepthImageLevel>,
}

/// `CpuTriangleLighting` in `render/cpu/lighting.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuTriangleLighting {
    pub parameters: BatchLighting,
    pub depth: Option<DepthImageLevel>,
    pub positions: [Vec3; 3],
    pub normals: [Vec3; 3],
}

fn to_f64(v: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: v.x as f64,
        y: v.y as f64,
        z: v.z as f64,
    }
}

/// `cullTriangleLights` in `render/cpu/lighting.ts`.
pub fn cull_triangle_lights(
    lighting: &CpuLighting,
    positions: &[Vec3; 3],
) -> Result<CpuLighting, String> {
    let BatchLighting::Q2World { lights, .. } = &lighting.parameters else {
        return Ok(lighting.clone());
    };
    if lights.is_empty() {
        return Ok(lighting.clone());
    }
    let min = [0usize; 3];
    let (mut min_x, mut min_y, mut min_z) = (
        positions[0].x as f64,
        positions[0].y as f64,
        positions[0].z as f64,
    );
    let (mut max_x, mut max_y, mut max_z) = (min_x, min_y, min_z);
    let _ = min;
    for position in positions {
        min_x = min_x.min(position.x as f64);
        min_y = min_y.min(position.y as f64);
        min_z = min_z.min(position.z as f64);
        max_x = max_x.max(position.x as f64);
        max_y = max_y.max(position.y as f64);
        max_z = max_z.max(position.z as f64);
    }
    let keep = |light: &Q2FragmentLight| -> bool {
        if light.scale == 0.0
            || (light.color.x == 0.0 && light.color.y == 0.0 && light.color.z == 0.0)
        {
            return false;
        }
        let reach = light.radius + if light.cone.is_none() { 16.0 } else { 0.0 };
        let dx = (min_x - light.origin.x as f64)
            .max(light.origin.x as f64 - max_x)
            .max(0.0);
        let dy = (min_y - light.origin.y as f64)
            .max(light.origin.y as f64 - max_y)
            .max(0.0);
        let dz = (min_z - light.origin.z as f64)
            .max(light.origin.z as f64 - max_z)
            .max(0.0);
        dx * dx + dy * dy + dz * dz <= reach * reach
    };
    let kept: Vec<Q2FragmentLight> = lights.iter().filter(|light| keep(light)).cloned().collect();
    if kept.len() == lights.len() {
        return Ok(lighting.clone());
    }
    let parameters = match &lighting.parameters {
        BatchLighting::Q2World {
            pass,
            atlas,
            world_positions,
            normals,
            shade_scale,
            ..
        } => BatchLighting::Q2World {
            pass: *pass,
            atlas: atlas.clone(),
            lights: std::rc::Rc::new(kept),
            world_positions: world_positions.clone(),
            normals: normals.clone(),
            shade_scale: *shade_scale,
        },
        _ => unreachable!("q2-world filtered above"),
    };
    Ok(CpuLighting {
        parameters,
        depth: lighting.depth.clone(),
    })
}

/// `worldAttributes` in `render/cpu/lighting.ts`.
pub fn world_attributes(lighting: &BatchLighting, index: usize) -> Result<(Vec3, Vec3), String> {
    match lighting {
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => Ok((
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        )),
        BatchLighting::Q2World {
            world_positions,
            normals,
            ..
        } => {
            let position = world_positions.get(index).copied().ok_or_else(|| {
                "RangeError: CPU fragment lighting arrays do not cover the vertex".to_string()
            })?;
            let normal = normals.get(index).copied().ok_or_else(|| {
                "RangeError: CPU fragment lighting arrays do not cover the vertex".to_string()
            })?;
            Ok((position, normal))
        }
        BatchLighting::Q2ModelShadow {
            world_positions, ..
        } => {
            let position = world_positions.get(index).copied().ok_or_else(|| {
                "RangeError: CPU fragment lighting arrays do not cover the vertex".to_string()
            })?;
            Ok((
                position,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ))
        }
    }
}

fn bound(value: f64, low: f64, high: f64) -> f64 {
    value.min(high).max(low)
}

fn depth_sample(image: &DepthImageLevel, u: f64, v: f64) -> Result<f64, String> {
    let x = bound(
        (u * image.width as f64).floor(),
        0.0,
        image.width as f64 - 1.0,
    ) as usize;
    let y = bound(
        (v * image.height as f64).floor(),
        0.0,
        image.height as f64 - 1.0,
    ) as usize;
    image
        .pixels
        .get(y * image.width + x)
        .copied()
        .map(|value| value as f64)
        .ok_or_else(|| "CPU shadow atlas sample escaped its image".to_string())
}

/// `shadowVisibility` in `render/cpu/lighting.ts`.
pub fn shadow_visibility(
    position: Vec3,
    origin: Vec3,
    radius: f64,
    shadow: &Q2ShadowProjection,
    atlas: &Q2ShadowAtlas,
    depth: &DepthImageLevel,
    model: bool,
) -> Result<f64, String> {
    let rect = match shadow {
        Q2ShadowProjection::None => return Ok(1.0),
        Q2ShadowProjection::Point { atlas_rect } => *atlas_rect,
        Q2ShadowProjection::Cone { atlas_rect, .. } => *atlas_rect,
    };
    let texel = atlas.texel_size;
    let mut cone_limit = 0.0f64;
    let mut cube_axial = 0.0f64;
    let mut cube_bias = 0.0f64;
    let mut cube_pa = 0.0f64;
    let mut cube_pb = 0.0f64;
    let mut is_cone = false;
    let (base_x, base_y, low_x, low_y, high_x, high_y) = match shadow {
        Q2ShadowProjection::Cone { matrix, .. } => {
            let a = |index: usize| matrix[index] as f64;
            let px = position.x as f64;
            let py = position.y as f64;
            let pz = position.z as f64;
            let clip_w = a(3) * px + a(7) * py + a(11) * pz + a(15);
            if clip_w <= 0.0 {
                return Ok(1.0);
            }
            let x = (a(0) * px + a(4) * py + a(8) * pz + a(12)) / clip_w;
            let y = (a(1) * px + a(5) * py + a(9) * pz + a(13)) / clip_w;
            let z = (a(2) * px + a(6) * py + a(10) * pz + a(14)) / clip_w;
            if x < 0.0 || x > 1.0 || y < 0.0 || y > 1.0 || z > 1.0 {
                return Ok(1.0);
            }
            is_cone = true;
            cone_limit = z - if model { 0.0025 } else { 0.0005 };
            (
                x * rect.z as f64 + rect.x as f64,
                y * rect.w as f64 + rect.y as f64,
                rect.x as f64 + texel,
                rect.y as f64 + texel,
                rect.x as f64 + rect.z as f64 - texel,
                rect.y as f64 + rect.w as f64 - texel,
            )
        }
        Q2ShadowProjection::Point { .. } => {
            let x = position.x as f64 - origin.x as f64;
            let y = position.y as f64 - origin.y as f64;
            let z = position.z as f64 - origin.z as f64;
            let (ax, ay, az) = (x.abs(), y.abs(), z.abs());
            let (face, right, up, axial) = if ax >= ay && ax >= az {
                (
                    if x >= 0.0 { 0 } else { 1 },
                    if x >= 0.0 { -y } else { y },
                    z,
                    ax,
                )
            } else if ay >= az {
                (
                    if y >= 0.0 { 2 } else { 3 },
                    if y >= 0.0 { x } else { -x },
                    z,
                    ay,
                )
            } else {
                (
                    if z >= 0.0 { 4 } else { 5 },
                    if z >= 0.0 { y } else { -y },
                    x,
                    az,
                )
            };
            let near = atlas.near_plane;
            if axial <= near {
                return Ok(1.0);
            }
            let far = radius.max(near * 2.0);
            cube_pa = (far + near) / (near - far);
            cube_pb = (2.0 * far * near) / (near - far);
            let cell_width = rect.z as f64 / 3.0;
            let cell_height = rect.w as f64 / 2.0;
            let cell_x = rect.x as f64 + (face % 3) as f64 * cell_width;
            let cell_y = rect.y as f64 + ((face / 3) as f64) * cell_height;
            cube_axial = axial;
            cube_bias = if model { 5.0 } else { 1.0 }
                + axial * (2.0 / (cell_width / texel)) * if model { 6.0 } else { 2.0 };
            (
                cell_x + ((right / axial) * 0.5 + 0.5) * cell_width,
                cell_y + ((up / axial) * 0.5 + 0.5) * cell_height,
                cell_x + texel,
                cell_y + texel,
                cell_x + cell_width - texel,
                cell_y + cell_height - texel,
            )
        }
        Q2ShadowProjection::None => unreachable!(),
    };
    let mut lit = 0.0f64;
    for y in 0..2 {
        for x in 0..2 {
            let sample = depth_sample(
                depth,
                bound(base_x + (x as f64 - 0.5) * texel, low_x, high_x),
                bound(base_y + (y as f64 - 0.5) * texel, low_y, high_y),
            )?;
            let visible = if is_cone {
                cone_limit <= sample
            } else {
                cube_axial - cube_bias <= cube_pb / (2.0 * sample - 1.0 + cube_pa)
            };
            if visible {
                lit += 1.0;
            }
        }
    }
    Ok(lit * 0.25)
}

/// `aliasShade` in `render/cpu/lighting.ts` (typed like TS:
/// `Q2ModelShadowLight[]`; the model pass satisfies it through
/// `fraction`).
pub fn alias_shade(
    position: Vec3,
    vertex: Vec4,
    scale: f64,
    lights: &[Q2ModelShadowLight],
    atlas: &Q2ShadowAtlas,
    depth: &DepthImageLevel,
) -> Result<Vec3, String> {
    let (mut keep_r, mut keep_g, mut keep_b) = (1.0f64, 1.0f64, 1.0f64);
    for light in lights {
        if light.fraction.x == 0.0 && light.fraction.y == 0.0 && light.fraction.z == 0.0 {
            continue;
        }
        let occluded = 1.0
            - shadow_visibility(
                position,
                light.origin,
                light.radius,
                &light.shadow,
                atlas,
                depth,
                true,
            )?;
        keep_r -= light.fraction.x as f64 * occluded;
        keep_g -= light.fraction.y as f64 * occluded;
        keep_b -= light.fraction.z as f64 * occluded;
    }
    Ok(Vec3 {
        x: ((vertex.x as f64) * scale * keep_r.max(0.0)).min(1.0) as f32,
        y: ((vertex.y as f64) * scale * keep_g.max(0.0)).min(1.0) as f32,
        z: ((vertex.z as f64) * scale * keep_b.max(0.0)).min(1.0) as f32,
    })
}

/// The model-pass variant: `Q2FragmentLight` fractions are present by
/// construction (`fraction` is only absent outside the model pass).
fn alias_shade_fragment(
    position: Vec3,
    vertex: Vec4,
    scale: f64,
    lights: &[Q2FragmentLight],
    atlas: &Q2ShadowAtlas,
    depth: &DepthImageLevel,
) -> Result<Vec3, String> {
    let mut model_lights = Vec::new();
    for light in lights {
        let Some(fraction) = light.fraction else {
            continue;
        };
        model_lights.push(Q2ModelShadowLight {
            origin: light.origin,
            radius: light.radius,
            fraction,
            shadow: light.shadow.clone(),
        });
    }
    alias_shade(position, vertex, scale, &model_lights, atlas, depth)
}

/// `shadeQ2Fragment` in `render/cpu/lighting.ts`.
pub fn shade_q2_fragment(
    lighting: &CpuLighting,
    position: Vec3,
    normal: Vec3,
    vertex: Vec4,
    texel: &Sample,
) -> Result<Sample, String> {
    let mut out = Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    shade_q2_fragment_into(&mut out, lighting, position, normal, vertex, texel)?;
    Ok(out)
}

/// `shadeQ2FragmentInto` in `render/cpu/lighting.ts`.
pub fn shade_q2_fragment_into(
    out: &mut Sample,
    lighting: &CpuLighting,
    position: Vec3,
    normal: Vec3,
    vertex: Vec4,
    texel: &Sample,
) -> Result<(), String> {
    match &lighting.parameters {
        BatchLighting::Vertex => {
            out.r = vertex.x as f64 * texel.r;
            out.g = vertex.y as f64 * texel.g;
            out.b = vertex.z as f64 * texel.b;
            out.a = vertex.w as f64 * texel.a;
        }
        BatchLighting::VertexOverbright { scale } => {
            out.r = (vertex.x as f64 * texel.r * *scale).clamp(0.0, 1.0);
            out.g = (vertex.y as f64 * texel.g * *scale).clamp(0.0, 1.0);
            out.b = (vertex.z as f64 * texel.b * *scale).clamp(0.0, 1.0);
            out.a = vertex.w as f64 * texel.a;
        }
        BatchLighting::Q2World {
            pass,
            atlas,
            lights,
            shade_scale,
            ..
        } => {
            let (mut r, mut g, mut b) = if *pass == Q2WorldPass::Model {
                (vertex.x as f64, vertex.y as f64, vertex.z as f64)
            } else if *pass != Q2WorldPass::Texture {
                (texel.r, texel.g, texel.b)
            } else {
                (
                    texel.r * vertex.x as f64,
                    texel.g * vertex.y as f64,
                    texel.b * vertex.z as f64,
                )
            };
            if *pass == Q2WorldPass::Model {
                if let Some(scale) = shade_scale {
                    let shade = alias_shade_fragment(
                        position,
                        vertex,
                        *scale,
                        lights,
                        atlas.as_deref().ok_or_else(|| {
                            "CPU model shadows require their depth atlas".to_string()
                        })?,
                        lighting.depth.as_ref().ok_or_else(|| {
                            "CPU model shadows require their depth atlas".to_string()
                        })?,
                    )?;
                    r = shade.x as f64;
                    g = shade.y as f64;
                    b = shade.z as f64;
                }
            }
            for light in lights.iter() {
                if light.scale == 0.0
                    || (light.color.x == 0.0 && light.color.y == 0.0 && light.color.z == 0.0)
                {
                    continue;
                }
                // Falloff reaches zero at the light radius; point lights
                // shift 16 units along the (at most unit) interpolated
                // normal first.
                let (dx, dy, dz) = (
                    light.origin.x as f64 - position.x as f64,
                    light.origin.y as f64 - position.y as f64,
                    light.origin.z as f64 - position.z as f64,
                );
                let reach = light.radius + if light.cone.is_none() { 16.0 } else { 0.0 };
                if dx * dx + dy * dy + dz * dz > reach * reach {
                    continue;
                }
                // Staged `BatchLighting` uses the f32 light flavor; the
                // f64 flavor is canonical. Widening f32 components back
                // to f64 is exact.
                let contract_light = crate::lighting::Q2FragmentLight {
                    origin: crate::vmath::Vec3f64 {
                        x: light.origin.x as f64,
                        y: light.origin.y as f64,
                        z: light.origin.z as f64,
                    },
                    radius: light.radius,
                    color: crate::vmath::Vec3f64 {
                        x: light.color.x as f64,
                        y: light.color.y as f64,
                        z: light.color.z as f64,
                    },
                    scale: light.scale,
                    cone: light.cone.as_ref().map(|cone| crate::lighting::Q2Cone {
                        direction: crate::vmath::Vec3f64 {
                            x: cone.direction.x as f64,
                            y: cone.direction.y as f64,
                            z: cone.direction.z as f64,
                        },
                        cos_half_angle: cone.cos_half_angle,
                    }),
                    shadow: match &light.shadow {
                        Q2ShadowProjection::None => crate::lighting::Q2ShadowProjection::None,
                        Q2ShadowProjection::Point { atlas_rect } => {
                            crate::lighting::Q2ShadowProjection::Point {
                                atlas_rect: crate::vmath::Vec4f64 {
                                    x: atlas_rect.x as f64,
                                    y: atlas_rect.y as f64,
                                    z: atlas_rect.z as f64,
                                    w: atlas_rect.w as f64,
                                },
                            }
                        }
                        Q2ShadowProjection::Cone { matrix, atlas_rect } => {
                            crate::lighting::Q2ShadowProjection::Cone {
                                matrix: matrix.map(|cell| cell as f64),
                                atlas_rect: crate::vmath::Vec4f64 {
                                    x: atlas_rect.x as f64,
                                    y: atlas_rect.y as f64,
                                    z: atlas_rect.z as f64,
                                    w: atlas_rect.w as f64,
                                },
                            }
                        }
                    },
                };
                let mut contribution = crate::vmath::Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                };
                calc_dynamic_light_contribution_into(
                    &mut contribution,
                    &contract_light,
                    to_f64(position),
                    to_f64(normal),
                );
                if contribution.x == 0.0 && contribution.y == 0.0 && contribution.z == 0.0 {
                    continue;
                }
                let mut visibility = 1.0;
                if light.shadow != Q2ShadowProjection::None {
                    visibility = shadow_visibility(
                        position,
                        light.origin,
                        light.radius,
                        &light.shadow,
                        atlas.as_deref().ok_or_else(|| {
                            "CPU shadow light requires its depth atlas".to_string()
                        })?,
                        lighting.depth.as_ref().ok_or_else(|| {
                            "CPU shadow light requires its depth atlas".to_string()
                        })?,
                        false,
                    )?;
                }
                r += contribution.x * visibility;
                g += contribution.y * visibility;
                b += contribution.z * visibility;
            }
            if *pass == Q2WorldPass::Model {
                r *= texel.r;
                g *= texel.g;
                b *= texel.b;
            }
            if *pass == Q2WorldPass::MaterialLightmap {
                r *= vertex.x as f64;
                g *= vertex.y as f64;
                b *= vertex.z as f64;
            }
            out.r = r;
            out.g = g;
            out.b = b;
            out.a = if *pass == Q2WorldPass::Lightmap {
                1.0
            } else {
                texel.a * vertex.w as f64
            };
        }
        BatchLighting::Q2ModelShadow {
            lights,
            shade_scale,
            atlas,
            ..
        } => {
            let shade = alias_shade(
                position,
                vertex,
                *shade_scale,
                lights,
                atlas,
                lighting
                    .depth
                    .as_ref()
                    .ok_or_else(|| "CPU model shadows require their depth atlas".to_string())?,
            )?;
            out.r = texel.r * shade.x as f64;
            out.g = texel.g * shade.y as f64;
            out.b = texel.b * shade.z as f64;
            out.a = texel.a * vertex.w as f64;
        }
    }
    Ok(())
}

/// `interpolateWorld` in `render/cpu/lighting.ts`.
pub fn interpolate_world(a: Vec3, b: Vec3, c: Vec3, wa: f64, wb: f64, wc: f64) -> Vec3 {
    Vec3 {
        x: (a.x as f64 * wa + b.x as f64 * wb + c.x as f64 * wc) as f32,
        y: (a.y as f64 * wa + b.y as f64 * wb + c.y as f64 * wc) as f32,
        z: (a.z as f64 * wa + b.z as f64 * wb + c.z as f64 * wc) as f32,
    }
}

/// `interpolateWorldInto` in `render/cpu/lighting.ts`.
pub fn interpolate_world_into(
    out: &mut Vec3,
    a: Vec3,
    b: Vec3,
    c: Vec3,
    wa: f64,
    wb: f64,
    wc: f64,
) {
    out.x = (a.x as f64 * wa + b.x as f64 * wb + c.x as f64 * wc) as f32;
    out.y = (a.y as f64 * wa + b.y as f64 * wb + c.y as f64 * wc) as f32;
    out.z = (a.z as f64 * wa + b.z as f64 * wb + c.z as f64 * wc) as f32;
}
