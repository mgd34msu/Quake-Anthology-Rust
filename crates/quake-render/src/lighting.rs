// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 fragment and shadow equations (`render/cpu/lighting.ts`).
//! All math is f64 to match TS exactly.

use crate::q2_lighting::calc_dynamic_light_contribution_into;
use crate::triangle::Sample;
use crate::vmath::{Vec3f64, Vec4f64};

/// `DepthImageLevel` in `contracts/render.ts` (f64 flavor for shadow depths).
#[derive(Clone, Debug, PartialEq)]
pub struct DepthImageLevel {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<f32>,
}

/// `Q2ShadowProjection` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ShadowProjection {
    None,
    Cone {
        matrix: [f64; 16],
        atlas_rect: Vec4f64,
    },
    Point {
        atlas_rect: Vec4f64,
    },
}

/// `Q2ShadowAtlas` in `contracts/render.ts`. The `image` owner handle is
/// not read by the ported math and is omitted.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ShadowAtlas {
    pub texel_size: f64,
    pub near_plane: f64,
}

/// Cone light in `Q2FragmentLight`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Cone {
    pub direction: Vec3f64,
    pub cos_half_angle: f64,
}

/// `Q2FragmentLight` in `contracts/render.ts` (f64 flavor).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FragmentLight {
    pub origin: Vec3f64,
    pub radius: f64,
    /// A negative red channel retains Q2's fullbright sentinel.
    pub color: Vec3f64,
    pub scale: f64,
    pub cone: Option<Q2Cone>,
    pub shadow: Q2ShadowProjection,
}

/// `Q2ModelShadowLight` in `contracts/render.ts` (f64 flavor).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ModelShadowLight {
    pub origin: Vec3f64,
    pub radius: f64,
    pub fraction: Vec3f64,
    pub shadow: Q2ShadowProjection,
}

/// q2-world pass: lightmap, texture, or material-lightmap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2WorldPassKind {
    Lightmap,
    Texture,
    MaterialLightmap,
}

/// `BatchLighting` in `contracts/render.ts` (f64 flavor).
#[derive(Clone, Debug, PartialEq)]
pub enum BatchLighting {
    Vertex,
    Q2World {
        world_positions: Vec<Vec3f64>,
        normals: Vec<Vec3f64>,
        atlas: Option<Q2ShadowAtlas>,
        pass: Q2WorldPass,
    },
    Q2ModelShadow {
        world_positions: Vec<Vec3f64>,
        lights: Vec<Q2ModelShadowLight>,
        shade_scale: f64,
        atlas: Q2ShadowAtlas,
    },
}

/// The two q2-world pass shapes in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2WorldPass {
    Simple {
        kind: Q2WorldPassKind,
        lights: Vec<Q2FragmentLight>,
    },
    Model {
        lights: Vec<Q2FragmentLightWithFraction>,
        shade_scale: Option<f64>,
    },
}

/// `Q2FragmentLight & { fraction }` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FragmentLightWithFraction {
    pub light: Q2FragmentLight,
    pub fraction: Vec3f64,
}

/// `CpuLighting` in `render/cpu/lighting.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CpuLighting {
    pub parameters: BatchLighting,
    pub depth: Option<DepthImageLevel>,
}

/// `CpuTriangleLighting` in `render/cpu/lighting.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CpuTriangleLighting {
    pub parameters: BatchLighting,
    pub depth: Option<DepthImageLevel>,
    pub positions: [Vec3f64; 3],
    pub normals: [Vec3f64; 3],
}

fn light_reach(light: &Q2FragmentLight) -> f64 {
    light.radius + if light.cone.is_none() { 16.0 } else { 0.0 }
}

fn light_keep(light: &Q2FragmentLight, bounds: &[Vec3f64; 3]) -> bool {
    if light.scale == 0.0 || (light.color.x == 0.0 && light.color.y == 0.0 && light.color.z == 0.0)
    {
        return false;
    }
    let reach = light_reach(light);
    let (min_x, max_x) = (
        bounds[0].x.min(bounds[1].x).min(bounds[2].x),
        bounds[0].x.max(bounds[1].x).max(bounds[2].x),
    );
    let (min_y, max_y) = (
        bounds[0].y.min(bounds[1].y).min(bounds[2].y),
        bounds[0].y.max(bounds[1].y).max(bounds[2].y),
    );
    let (min_z, max_z) = (
        bounds[0].z.min(bounds[1].z).min(bounds[2].z),
        bounds[0].z.max(bounds[1].z).max(bounds[2].z),
    );
    let dx = if light.origin.x < min_x {
        min_x - light.origin.x
    } else if light.origin.x > max_x {
        light.origin.x - max_x
    } else {
        0.0
    };
    let dy = if light.origin.y < min_y {
        min_y - light.origin.y
    } else if light.origin.y > max_y {
        light.origin.y - max_y
    } else {
        0.0
    };
    let dz = if light.origin.z < min_z {
        min_z - light.origin.z
    } else if light.origin.z > max_z {
        light.origin.z - max_z
    } else {
        0.0
    };
    dx * dx + dy * dy + dz * dz <= reach * reach
}

/// Drop dynamic lights that cannot reach any fragment of this triangle.
/// Falloff is exactly zero beyond reach, and every fragment position lies
/// inside the triangle's AABB, so culling by AABB distance is exact.
pub fn cull_triangle_lights(lighting: &CpuTriangleLighting) -> CpuTriangleLighting {
    let BatchLighting::Q2World { pass, .. } = &lighting.parameters else {
        return lighting.clone();
    };
    match pass {
        Q2WorldPass::Simple { kind, lights } if !lights.is_empty() => {
            let kept: Vec<Q2FragmentLight> = lights
                .iter()
                .filter(|light| light_keep(light, &lighting.positions))
                .cloned()
                .collect();
            if kept.len() == lights.len() {
                return lighting.clone();
            }
            let mut result = lighting.clone();
            if let BatchLighting::Q2World { pass, .. } = &mut result.parameters {
                *pass = Q2WorldPass::Simple {
                    kind: *kind,
                    lights: kept,
                };
            }
            result
        }
        Q2WorldPass::Model {
            lights,
            shade_scale,
        } if !lights.is_empty() => {
            let kept: Vec<Q2FragmentLightWithFraction> = lights
                .iter()
                .filter(|entry| light_keep(&entry.light, &lighting.positions))
                .cloned()
                .collect();
            if kept.len() == lights.len() {
                return lighting.clone();
            }
            let mut result = lighting.clone();
            if let BatchLighting::Q2World { pass, .. } = &mut result.parameters {
                *pass = Q2WorldPass::Model {
                    lights: kept,
                    shade_scale: *shade_scale,
                };
            }
            result
        }
        _ => lighting.clone(),
    }
}

fn bound(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

fn depth_sample(image: &DepthImageLevel, u: f64, v: f64) -> f64 {
    let x = ((u * image.width as f64).floor() as usize).min(image.width as usize - 1);
    let y = ((v * image.height as f64).floor() as usize).min(image.height as usize - 1);
    image.pixels[y * image.width as usize + x] as f64
}

/// Cone normalized depth bias and cube world-unit slope bias follow the donor GLSL.
pub fn shadow_visibility(
    position: Vec3f64,
    origin: Vec3f64,
    radius: f64,
    shadow: &Q2ShadowProjection,
    atlas: &Q2ShadowAtlas,
    depth: &DepthImageLevel,
    model: bool,
) -> f64 {
    let rect = match shadow {
        Q2ShadowProjection::None => return 1.0,
        Q2ShadowProjection::Cone { atlas_rect, .. } => *atlas_rect,
        Q2ShadowProjection::Point { atlas_rect } => *atlas_rect,
    };
    let texel = atlas.texel_size;
    let base_x: f64;
    let base_y: f64;
    let low_x: f64;
    let low_y: f64;
    let high_x: f64;
    let high_y: f64;
    let visible: Box<dyn Fn(f64) -> bool> = if let Q2ShadowProjection::Cone { matrix, .. } = shadow
    {
        let clip_w =
            matrix[3] * position.x + matrix[7] * position.y + matrix[11] * position.z + matrix[15];
        if clip_w <= 0.0 {
            return 1.0;
        }
        let x =
            (matrix[0] * position.x + matrix[4] * position.y + matrix[8] * position.z + matrix[12])
                / clip_w;
        let y =
            (matrix[1] * position.x + matrix[5] * position.y + matrix[9] * position.z + matrix[13])
                / clip_w;
        let z = (matrix[2] * position.x
            + matrix[6] * position.y
            + matrix[10] * position.z
            + matrix[14])
            / clip_w;
        if x < 0.0 || x > 1.0 || y < 0.0 || y > 1.0 || z > 1.0 {
            return 1.0;
        }
        base_x = x * rect.z + rect.x;
        base_y = y * rect.w + rect.y;
        low_x = rect.x + texel;
        low_y = rect.y + texel;
        high_x = rect.x + rect.z - texel;
        high_y = rect.y + rect.w - texel;
        let cone_limit = z - if model { 0.0025 } else { 0.0005 };
        Box::new(move |stored: f64| cone_limit <= stored)
    } else {
        let x = position.x - origin.x;
        let y = position.y - origin.y;
        let z = position.z - origin.z;
        let ax = x.abs();
        let ay = y.abs();
        let az = z.abs();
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
            return 1.0;
        }
        let far = radius.max(near * 2.0);
        let pa = (far + near) / (near - far);
        let pb = (2.0 * far * near) / (near - far);
        let cell_width = rect.z / 3.0;
        let cell_height = rect.w / 2.0;
        let cell_x = rect.x + (face % 3) as f64 * cell_width;
        let cell_y = rect.y + (face / 3) as f64 * cell_height;
        base_x = cell_x + ((right / axial) * 0.5 + 0.5) * cell_width;
        base_y = cell_y + ((up / axial) * 0.5 + 0.5) * cell_height;
        low_x = cell_x + texel;
        low_y = cell_y + texel;
        high_x = cell_x + cell_width - texel;
        high_y = cell_y + cell_height - texel;
        let bias = (if model { 5.0 } else { 1.0 })
            + axial * (2.0 / (cell_width / texel)) * if model { 6.0 } else { 2.0 };
        Box::new(move |stored: f64| axial - bias <= pb / (2.0 * stored - 1.0 + pa))
    };
    let mut lit = 0;
    for y in 0..2 {
        for x in 0..2 {
            let sample = depth_sample(
                depth,
                bound(base_x + (x as f64 - 0.5) * texel, low_x, high_x),
                bound(base_y + (y as f64 - 0.5) * texel, low_y, high_y),
            );
            if visible(sample) {
                lit += 1;
            }
        }
    }
    lit as f64 * 0.25
}

fn alias_shade(
    position: Vec3f64,
    vertex: Vec4f64,
    scale: f64,
    lights: &[Q2ModelShadowLight],
    atlas: &Q2ShadowAtlas,
    depth: &DepthImageLevel,
) -> Vec3f64 {
    let mut keep = [1.0f64; 3];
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
            );
        keep[0] -= light.fraction.x * occluded;
        keep[1] -= light.fraction.y * occluded;
        keep[2] -= light.fraction.z * occluded;
    }
    Vec3f64 {
        x: (vertex.x * scale * keep[0].max(0.0)).min(1.0),
        y: (vertex.y * scale * keep[1].max(0.0)).min(1.0),
        z: (vertex.z * scale * keep[2].max(0.0)).min(1.0),
    }
}

/// `shadeQ2Fragment` in `render/cpu/lighting.ts`.
pub fn shade_q2_fragment(
    lighting: &CpuLighting,
    position: Vec3f64,
    normal: Vec3f64,
    vertex: Vec4f64,
    texel: &Sample,
) -> Sample {
    let mut out = Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    shade_q2_fragment_into(&mut out, lighting, position, normal, vertex, texel);
    out
}

fn accumulate_light(
    light: &Q2FragmentLight,
    position: Vec3f64,
    normal: Vec3f64,
    atlas: &Option<Q2ShadowAtlas>,
    depth: &Option<DepthImageLevel>,
    rgb: &mut [f64; 3],
) {
    if light.scale == 0.0 || (light.color.x == 0.0 && light.color.y == 0.0 && light.color.z == 0.0)
    {
        return;
    }
    // Falloff reaches zero at the light radius; point lights shift 16 units
    // along the (at most unit) interpolated normal first.
    let dx = light.origin.x - position.x;
    let dy = light.origin.y - position.y;
    let dz = light.origin.z - position.z;
    let reach = light_reach(light);
    if dx * dx + dy * dy + dz * dz > reach * reach {
        return;
    }
    let mut contribution = Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    calc_dynamic_light_contribution_into(&mut contribution, light, position, normal);
    if contribution.x == 0.0 && contribution.y == 0.0 && contribution.z == 0.0 {
        return;
    }
    let mut visibility = 1.0;
    if light.shadow != Q2ShadowProjection::None {
        let atlas = atlas
            .as_ref()
            .expect("CPU shadow light requires its depth atlas");
        let depth = depth
            .as_ref()
            .expect("CPU shadow light requires its depth atlas");
        visibility = shadow_visibility(
            position,
            light.origin,
            light.radius,
            &light.shadow,
            atlas,
            depth,
            false,
        );
    }
    rgb[0] += contribution.x * visibility;
    rgb[1] += contribution.y * visibility;
    rgb[2] += contribution.z * visibility;
}

/// `shadeQ2FragmentInto` in `render/cpu/lighting.ts`.
/// Allocation-free form for per-fragment loops; identical arithmetic.
pub fn shade_q2_fragment_into(
    out: &mut Sample,
    lighting: &CpuLighting,
    position: Vec3f64,
    normal: Vec3f64,
    vertex: Vec4f64,
    texel: &Sample,
) {
    match &lighting.parameters {
        BatchLighting::Vertex => {
            out.r = vertex.x * texel.r;
            out.g = vertex.y * texel.g;
            out.b = vertex.z * texel.b;
            out.a = vertex.w * texel.a;
        }
        BatchLighting::Q2World { pass, atlas, .. } => {
            let mut rgb: [f64; 3];
            let mut is_model = false;
            let mut is_material_lightmap = false;
            let mut is_lightmap = false;
            match pass {
                Q2WorldPass::Simple { kind, lights } => {
                    match kind {
                        // model pass: vertex color; texture: texel; material-lightmap: texel.
                        Q2WorldPassKind::Lightmap => {
                            is_lightmap = true;
                            rgb = [texel.r, texel.g, texel.b];
                        }
                        Q2WorldPassKind::Texture => {
                            rgb = [texel.r * vertex.x, texel.g * vertex.y, texel.b * vertex.z];
                        }
                        // Material-lightmap starts from the texel like lightmap
                        // and is modulated by the vertex color after lights.
                        Q2WorldPassKind::MaterialLightmap => {
                            is_material_lightmap = true;
                            rgb = [texel.r, texel.g, texel.b];
                        }
                    }
                    for light in lights {
                        accumulate_light(light, position, normal, atlas, &lighting.depth, &mut rgb);
                    }
                }
                Q2WorldPass::Model {
                    lights,
                    shade_scale,
                } => {
                    is_model = true;
                    rgb = [vertex.x, vertex.y, vertex.z];
                    if let Some(scale) = shade_scale {
                        let Some(depth) = &lighting.depth else {
                            panic!("CPU model shadows require their depth atlas");
                        };
                        let atlas = atlas
                            .as_ref()
                            .expect("CPU model shadows require their depth atlas");
                        let shadows: Vec<Q2ModelShadowLight> = lights
                            .iter()
                            .map(|entry| Q2ModelShadowLight {
                                origin: entry.light.origin,
                                radius: entry.light.radius,
                                fraction: entry.fraction,
                                shadow: entry.light.shadow.clone(),
                            })
                            .collect();
                        let shade = alias_shade(position, vertex, *scale, &shadows, atlas, depth);
                        rgb = [shade.x, shade.y, shade.z];
                    }
                    for entry in lights {
                        accumulate_light(
                            &entry.light,
                            position,
                            normal,
                            atlas,
                            &lighting.depth,
                            &mut rgb,
                        );
                    }
                }
            }
            if is_model {
                rgb[0] *= texel.r;
                rgb[1] *= texel.g;
                rgb[2] *= texel.b;
            }
            if is_material_lightmap {
                rgb[0] *= vertex.x;
                rgb[1] *= vertex.y;
                rgb[2] *= vertex.z;
            }
            out.r = rgb[0];
            out.g = rgb[1];
            out.b = rgb[2];
            out.a = if is_lightmap { 1.0 } else { texel.a * vertex.w };
        }
        BatchLighting::Q2ModelShadow {
            lights,
            shade_scale,
            atlas,
            ..
        } => {
            let Some(depth) = &lighting.depth else {
                panic!("CPU model shadows require their depth atlas");
            };
            let shade = alias_shade(position, vertex, *shade_scale, lights, atlas, depth);
            out.r = texel.r * shade.x;
            out.g = texel.g * shade.y;
            out.b = texel.b * shade.z;
            out.a = texel.a * vertex.w;
        }
    }
}

/// `interpolateWorld` in `render/cpu/lighting.ts`.
pub fn interpolate_world(a: Vec3f64, b: Vec3f64, c: Vec3f64, wa: f64, wb: f64, wc: f64) -> Vec3f64 {
    Vec3f64 {
        x: a.x * wa + b.x * wb + c.x * wc,
        y: a.y * wa + b.y * wb + c.y * wc,
        z: a.z * wa + b.z * wb + c.z * wc,
    }
}

/// `interpolateWorldInto` in `render/cpu/lighting.ts`.
pub fn interpolate_world_into(
    out: &mut Vec3f64,
    a: Vec3f64,
    b: Vec3f64,
    c: Vec3f64,
    wa: f64,
    wb: f64,
    wc: f64,
) {
    out.x = a.x * wa + b.x * wb + c.x * wc;
    out.y = a.y * wa + b.y * wb + c.y * wc;
    out.z = a.z * wa + b.z * wb + c.z * wc;
}
