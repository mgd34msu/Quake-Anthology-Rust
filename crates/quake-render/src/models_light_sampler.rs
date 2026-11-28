// SPDX-License-Identifier: GPL-2.0-or-later
//! Model light sampling (`render/scene/models/light-sampler.ts`):
//! R_LightPoint/RecursiveLightPoint from Q1/Q2 and Q3 entity grids.
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! The BSP geometry and world contracts are staged (`LegacyBspMap`,
//! `SamplerWorld`, `SamplerInput`): full `Q1WorldGeometry`/`Q2WorldGeometry`
//! / `WorldScene` contracts land with the world port. Q3 entity records
//! arrive pre-parsed (`parseEntities` is not staged here). Plane/vertex
//! coordinates are f64 because the TS trace path never frounds them.

use crate::materials::lighting::{
    lightmap_coordinates, BspLighting, DecoupledLightmap, LightmapFace, LightmapProjection, Plane,
    Q2LightStyle, SurfaceDynamicLight, TextureProjection,
};
use crate::materials::q2_lightgrid::{q2_light_grid_point, Q2Lightgrid, Q2LightingAdjustment};
use crate::materials::q3_lighting::{
    light_for_point, prepare_light_grid, setup_entity_lighting, DynamicLight, EntityLighting,
    EntityLightingState, LightGrid, LightingEntity, LightingMap, LightingScales,
};
use crate::models_pose::EntityFlags;
use crate::vmath::{Vec2f64, Vec3f64};
use std::collections::HashMap;

/// `Math.fround` (returns the rounded value as a double).
fn fr(value: f64) -> f64 {
    value as f32 as f64
}

fn vec3f(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 {
        x: fr(x),
        y: fr(y),
        z: fr(z),
    }
}

fn add3f(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    vec3f(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn sub3f(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    vec3f(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn scale3f(value: Vec3f64, scale: f64) -> Vec3f64 {
    vec3f(value.x * scale, value.y * scale, value.z * scale)
}

/// `dot3` in `core/math.ts` (fround per product and per add).
fn dot3f(a: Vec3f64, b: Vec3f64) -> f64 {
    fr(fr(fr(a.x * b.x) + fr(a.y * b.y)) + fr(a.z * b.z))
}

fn length3f(value: Vec3f64) -> f64 {
    fr(dot3f(value, value).sqrt())
}

/// `normalize3` in `core/math.ts`.
fn normalize3f(value: Vec3f64) -> Vec3f64 {
    let length = length3f(value);
    if length == 0.0 {
        vec3f(value.x, value.y, value.z)
    } else {
        scale3f(value, fr(1.0 / length))
    }
}

/// ECMA `ToInt32` for the sampler's `>>` paths.
fn to_int32(value: f64) -> i32 {
    if !value.is_finite() || value == 0.0 {
        return 0;
    }
    let truncated = value.trunc();
    let remainder = truncated % 4_294_967_296.0;
    let wrapped = if remainder < 0.0 {
        remainder + 4_294_967_296.0
    } else {
        remainder
    };
    wrapped as i32
}

/// `BspPlane` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BspPlane {
    pub normal: Vec3f64,
    pub distance: f64,
}

/// `BspChild` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BspChild {
    Node { index: i64 },
    Leaf { index: i64 },
}

/// `IndexRange` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IndexRange {
    pub first: i64,
    pub count: i64,
}

/// `BspNode` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspNode {
    pub plane: i64,
    pub children: [BspChild; 2],
    pub faces: IndexRange,
}

/// `BspEdge` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspEdge {
    pub vertices: [i64; 2],
}

/// `BspFace` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspFace {
    pub plane: i64,
    pub back: bool,
    pub edges: IndexRange,
    pub texture_info: i64,
    pub styles: Vec<i64>,
    pub lighting_offset: Option<i64>,
}

/// `Q1TextureInfo` / `Q2TextureInfo` in `contracts/scene.ts` (only the
/// projection is read by the sampler; remaining fields are staged for
/// fidelity with the source contract).
#[derive(Clone, Debug, PartialEq)]
pub enum LegacyTextureInfo {
    Q1 {
        projection: TextureProjection,
        texture: i64,
        flags: i64,
    },
    Q2 {
        projection: TextureProjection,
        name: String,
        flags: i64,
        value: i64,
        material: String,
        next: Option<i64>,
    },
}

impl LegacyTextureInfo {
    pub(crate) fn projection(&self) -> &TextureProjection {
        match self {
            LegacyTextureInfo::Q1 { projection, .. } | LegacyTextureInfo::Q2 { projection, .. } => {
                projection
            }
        }
    }
}

/// `Q1WorldGeometry` / `Q2WorldGeometry` staged slice (geometry needed by
/// the light sampler and brush-face lightmapping).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyBspMap {
    /// 0 = q1-bsp, 1 = q2-bsp.
    pub kind: u8,
    pub planes: Vec<BspPlane>,
    pub vertices: Vec<Vec3f64>,
    pub edges: Vec<BspEdge>,
    pub surface_edges: Vec<i64>,
    pub nodes: Vec<BspNode>,
    pub faces: Vec<BspFace>,
    pub texture_info: Vec<LegacyTextureInfo>,
    pub lighting: BspLighting,
    pub lightgrid: Option<Q2Lightgrid>,
    pub decoupled_lightmaps: Vec<Option<DecoupledLightmap>>,
}

/// `Brush surface index ${index} outside ${values.length}` in
/// `render/scene/geometry.ts`.
fn brush_at<T>(values: &[T], index: i64) -> Result<&T, String> {
    if index >= 0 && (index as usize) < values.len() {
        Ok(&values[index as usize])
    } else {
        Err(format!(
            "Brush surface index {index} outside {}",
            values.len()
        ))
    }
}

/// The lightmap half of `prepareBrushFace` in
/// `render/scene/geometry.ts` (the vertex assembly is not needed by the
/// light sampler and lands with the materials geometry port).
pub fn prepare_brush_face_lightmap(
    map: &LegacyBspMap,
    face_index: i64,
) -> Result<LightmapFace, String> {
    let face = brush_at(&map.faces, face_index)?;
    let info = *brush_at(&map.texture_info, face.texture_info)?.projection();
    let raw_plane = *brush_at(&map.planes, face.plane)?;
    let plane = if face.back {
        Plane {
            normal: scale3f(raw_plane.normal, -1.0),
            distance: -raw_plane.distance,
        }
    } else {
        Plane {
            normal: raw_plane.normal,
            distance: raw_plane.distance,
        }
    };
    let texture = |position: Vec3f64| Vec2f64 {
        x: dot3f(
            position,
            Vec3f64 {
                x: info.s.x,
                y: info.s.y,
                z: info.s.z,
            },
        ) + info.s.w,
        y: dot3f(
            position,
            Vec3f64 {
                x: info.t.x,
                y: info.t.y,
                z: info.t.z,
            },
        ) + info.t.w,
    };
    let mut min_s = f64::INFINITY;
    let mut min_t = f64::INFINITY;
    let mut max_s = f64::NEG_INFINITY;
    let mut max_t = f64::NEG_INFINITY;
    for edge_index in 0..face.edges.count {
        let signed = *brush_at(&map.surface_edges, face.edges.first + edge_index)?;
        let edge = brush_at(&map.edges, signed.unsigned_abs() as i64)?;
        let point = brush_at(&map.vertices, edge.vertices[usize::from(signed < 0)])?;
        let uv = texture(*point);
        min_s = min_s.min(uv.x);
        min_t = min_t.min(uv.y);
        max_s = max_s.max(uv.x);
        max_t = max_t.max(uv.y);
    }
    let mins = Vec2f64 {
        x: (min_s / 16.0).floor() * 16.0,
        y: (min_t / 16.0).floor() * 16.0,
    };
    let mapping = if face_index >= 0 {
        map.decoupled_lightmaps
            .get(face_index as usize)
            .and_then(|m| *m)
    } else {
        None
    };
    let (projection, width, height, sample_offset) = match mapping {
        None => (
            LightmapProjection::Classic {
                texture: info,
                texture_mins: mins,
            },
            (max_s / 16.0).ceil() - (min_s / 16.0).floor() + 1.0,
            (max_t / 16.0).ceil() - (min_t / 16.0).floor() + 1.0,
            face.lighting_offset.map(|offset| offset as f64),
        ),
        Some(mapping) => (
            LightmapProjection::Decoupled { mapping },
            mapping.width,
            mapping.height,
            mapping.lighting_offset,
        ),
    };
    // Q1 offsets count samples; Q2 offsets already count bytes in RGB data.
    let triple = map.kind == 0 && matches!(map.lighting, BspLighting::Rgb8 { .. });
    let offset = sample_offset.map(|offset| (offset * if triple { 3.0 } else { 1.0 }) as i64);
    Ok(LightmapFace {
        width,
        height,
        plane,
        projection,
        lighting: offset.map(|_| map.lighting.clone()),
        offset: offset.unwrap_or(0),
        styles: face.styles.clone(),
    })
}

/// `ModelLightSample` in `render/scene/models/light-sampler.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelLightSample {
    pub color: Vec3f64,
    pub floor: Option<SampleFloor>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleFloor {
    pub point: Vec3f64,
    pub plane: Plane,
}

/// Legacy surface material discriminator (`Q1Material` / `Q2Material`).
#[derive(Clone, Debug, PartialEq)]
pub enum SamplerSurfaceMaterial {
    Q1 { surface: String },
    Q2 { surface_flags: i64 },
}

/// `WorldSurface` legacy slice staged for the sampler.
#[derive(Clone, Debug, PartialEq)]
pub enum SamplerSurface {
    Legacy {
        index: i64,
        material: SamplerSurfaceMaterial,
        lightmap: Option<LightmapFace>,
    },
    Other,
}

/// `WorldScene` map slice staged for the sampler.
#[derive(Clone, Debug, PartialEq)]
pub enum SamplerMap {
    Q3 { map: LightingMap },
    Legacy(LegacyBspMap),
}

/// Staged `WorldScene` for `ModelLightSampler`.
#[derive(Clone, Debug, PartialEq)]
pub struct SamplerWorld {
    pub map: SamplerMap,
    pub surfaces: Vec<SamplerSurface>,
    pub q3_lightmap_overbright: Option<f64>,
    pub q2_light_modulate: Option<f64>,
    pub sun_direction: Option<Vec3f64>,
}

/// `WorldViewInput` slice staged for the sampler.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SamplerInput<'a> {
    pub q1_styles: Option<&'a [f64]>,
    pub q2_styles: Option<&'a [Q2LightStyle]>,
    pub lights: &'a [SurfaceDynamicLight],
    pub q3_lights: &'a [DynamicLight],
    pub identity_light: Option<f64>,
    pub no_world_model: bool,
}

/// `SceneEntity` transform slice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerEntityTransform {
    pub origin: Vec3f64,
    pub axis: [Vec3f64; 3],
    pub scale: Vec3f64,
}

/// `SceneEntity` slice staged for `entityLighting`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerEntity {
    pub transform: SamplerEntityTransform,
    pub lighting_origin: Vec3f64,
    pub flags: EntityFlags,
}

/// `ModelLightSampler` in `render/scene/models/light-sampler.ts`.
pub struct ModelLightSampler {
    grid: Option<LightGrid>,
    unlit_faces: HashMap<i64, LightmapFace>,
    world: SamplerWorld,
}

fn q2_default_styles() -> Vec<Q2LightStyle> {
    (0..256)
        .map(|_| Q2LightStyle {
            rgb: Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            white: 3.0,
        })
        .collect()
}

impl ModelLightSampler {
    /// `new ModelLightSampler(world)` in `render/scene/models/light-sampler.ts`.
    pub fn new(world: SamplerWorld) -> Result<ModelLightSampler, String> {
        let grid = match &world.map {
            SamplerMap::Q3 { map } => {
                prepare_light_grid(map, world.q3_lightmap_overbright.unwrap_or(2.0), 0.0).0
            }
            SamplerMap::Legacy(_) => None,
        };
        let mut unlit_faces: HashMap<i64, LightmapFace> = HashMap::new();
        if let SamplerMap::Legacy(map) = &world.map {
            for surface in &world.surfaces {
                let SamplerSurface::Legacy {
                    index,
                    material,
                    lightmap,
                } = surface
                else {
                    continue;
                };
                if lightmap.is_some() {
                    continue;
                }
                let ordinary = match material {
                    SamplerSurfaceMaterial::Q1 { surface } => {
                        surface == "ordinary" || surface == "fence"
                    }
                    SamplerSurfaceMaterial::Q2 { surface_flags } => surface_flags & (4 | 8) == 0,
                };
                if !ordinary {
                    continue;
                }
                if brush_at(&map.faces, *index).is_err() {
                    continue;
                }
                unlit_faces.insert(*index, prepare_brush_face_lightmap(map, *index)?);
            }
        }
        Ok(ModelLightSampler {
            grid,
            unlit_faces,
            world,
        })
    }

    fn dynamic(&self, color: Vec3f64, point: Vec3f64, input: &SamplerInput) -> Vec3f64 {
        let mut result = color;
        for light in input.lights {
            let amount = (light.radius - length3f(sub3f(point, light.origin))) / 256.0;
            if amount > 0.0 {
                result = add3f(result, scale3f(light.color, amount));
            }
        }
        result
    }

    /// `sample` in `render/scene/models/light-sampler.ts`.
    pub fn sample(
        &self,
        point: Vec3f64,
        input: &SamplerInput,
        include_dynamic: bool,
    ) -> Result<ModelLightSample, String> {
        if let SamplerMap::Q3 { .. } = &self.world.map {
            let light = light_for_point(
                self.grid.as_ref(),
                point,
                &LightingScales {
                    ambient_scale: 1.0,
                    directed_scale: 1.0,
                },
            );
            let white = Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            };
            let color = match light {
                None => white,
                Some(light) => scale3f(
                    add3f(light.ambient_light, light.directed_light),
                    1.0 / 255.0,
                ),
            };
            return Ok(ModelLightSample {
                color: if include_dynamic {
                    self.dynamic(color, point, input)
                } else {
                    color
                },
                floor: None,
            });
        }
        let SamplerMap::Legacy(map) = &self.world.map else {
            unreachable!()
        };
        let samples_empty = match &map.lighting {
            BspLighting::Luminance8 { samples } | BspLighting::Rgb8 { samples, .. } => {
                samples.is_empty()
            }
        };
        if samples_empty {
            return Ok(ModelLightSample {
                color: Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
                floor: None,
            });
        }
        let end = Vec3f64 {
            x: point.x,
            y: point.y,
            z: point.z - 2048.0,
        };
        let hit = if map.nodes.is_empty() {
            None
        } else {
            self.trace(map, BspChild::Node { index: 0 }, point, end, input)?
        };
        let grid_color = if map.kind == 1 {
            if let Some(lightgrid) = &map.lightgrid {
                let default_styles;
                let styles = match input.q2_styles {
                    Some(styles) => styles,
                    None => {
                        default_styles = q2_default_styles();
                        &default_styles
                    }
                };
                q2_light_grid_point(
                    lightgrid,
                    quake_contracts::math::Vec3 {
                        x: point.x as f32,
                        y: point.y as f32,
                        z: point.z as f32,
                    },
                    styles,
                    Q2LightingAdjustment {
                        add: 0.0,
                        modulate: 1.0,
                        saturation: 1.0,
                    },
                )
                .map(|c| Vec3f64 {
                    x: f64::from(c.x),
                    y: f64::from(c.y),
                    z: f64::from(c.z),
                })
            } else {
                None
            }
        } else {
            None
        };
        let floor = hit.and_then(|h| h.floor);
        let black = Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let raw = grid_color.or_else(|| hit.map(|h| h.color)).unwrap_or(black);
        let color = if map.kind == 1 {
            scale3f(raw, self.world.q2_light_modulate.unwrap_or(1.0))
        } else {
            raw
        };
        Ok(ModelLightSample {
            color: if include_dynamic {
                self.dynamic(color, point, input)
            } else {
                color
            },
            floor,
        })
    }

    fn trace(
        &self,
        map: &LegacyBspMap,
        child: BspChild,
        start: Vec3f64,
        end: Vec3f64,
        input: &SamplerInput,
    ) -> Result<Option<ModelLightSample>, String> {
        let BspChild::Node { index } = child else {
            return Ok(None);
        };
        let node = map
            .nodes
            .get(index as usize)
            .ok_or_else(|| format!("Missing light-trace BSP node {index}"))?;
        let plane = *map
            .planes
            .get(node.plane as usize)
            .ok_or_else(|| format!("Missing light-trace BSP plane {}", node.plane))?;
        let plane = Plane {
            normal: plane.normal,
            distance: plane.distance,
        };
        let front = dot3f(start, plane.normal) - plane.distance;
        let back = dot3f(end, plane.normal) - plane.distance;
        let side = usize::from(front < 0.0);
        if usize::from(back < 0.0) == side {
            return self.trace(map, node.children[side], start, end, input);
        }
        let fraction = front / (front - back);
        let middle = add3f(start, scale3f(sub3f(end, start), fraction));
        if let Some(near) = self.trace(map, node.children[side], start, middle, input)? {
            return Ok(Some(near));
        }
        for i in 0..node.faces.count {
            let Some(surface) = self.world.surfaces.get((node.faces.first + i) as usize) else {
                continue;
            };
            let SamplerSurface::Legacy {
                index: face_index,
                lightmap: surface_lightmap,
                ..
            } = surface
            else {
                continue;
            };
            let face = match surface_lightmap {
                Some(face) => face.clone(),
                None => {
                    let Some(face) = self.unlit_faces.get(face_index) else {
                        continue;
                    };
                    face.clone()
                }
            };
            // Classic R_LightPoint truncates world texture coordinates
            // before subtracting texture mins.
            let uv = match &face.projection {
                LightmapProjection::Classic {
                    texture,
                    texture_mins,
                } => Vec2f64 {
                    x: (dot3f(
                        middle,
                        Vec3f64 {
                            x: texture.s.x,
                            y: texture.s.y,
                            z: texture.s.z,
                        },
                    ) + texture.s.w)
                        .trunc()
                        - texture_mins.x,
                    y: (dot3f(
                        middle,
                        Vec3f64 {
                            x: texture.t.x,
                            y: texture.t.y,
                            z: texture.t.z,
                        },
                    ) + texture.t.w)
                        .trunc()
                        - texture_mins.y,
                },
                LightmapProjection::Decoupled { .. } => {
                    lightmap_coordinates(middle, &face.projection)
                }
            };
            let (uv_x, uv_y) = match &face.projection {
                LightmapProjection::Classic { .. } => (uv.x / 16.0, uv.y / 16.0),
                LightmapProjection::Decoupled { .. } => (uv.x, uv.y),
            };
            if uv_x < 0.0 || uv_y < 0.0 || uv_x > face.width - 1.0 || uv_y > face.height - 1.0 {
                continue;
            }
            let Some(lighting) = &face.lighting else {
                // Authentic Quake 1 (`gl_rlight.c` `SURF_DRAWTILED`): sky, water, and lava
                // faces carry no lightmaps and must NOT shadow entities hanging above them
                // (e.g., crucified zombies over the lava pit in `start.bsp`).
                if map.kind == 0 {
                    continue;
                }
                return Ok(Some(ModelLightSample {
                    color: Vec3f64 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    floor: Some(SampleFloor {
                        point: middle,
                        plane,
                    }),
                }));
            };
            let (samples, channels) = match lighting {
                BspLighting::Luminance8 { samples } => (samples.as_slice(), 1.0f64),
                BspLighting::Rgb8 { samples, .. } => (samples.as_slice(), 3.0f64),
            };
            let pixel = uv_y.trunc() * face.width + uv_x.trunc();
            let mut r = 0.0f64;
            let mut g = 0.0f64;
            let mut b = 0.0f64;
            for (layer, style) in face.styles.iter().enumerate() {
                if *style == 255 {
                    break;
                }
                let offset = face.offset as f64
                    + (layer as f64 * face.width * face.height + pixel) * channels;
                let read = |index: f64| -> f64 {
                    if index == index.trunc() && index >= 0.0 && (index as usize) < samples.len() {
                        samples[index as usize] as f64
                    } else {
                        0.0
                    }
                };
                let red = read(offset);
                let green = read(offset + if channels == 3.0 { 1.0 } else { 0.0 });
                let blue = read(offset + if channels == 3.0 { 2.0 } else { 0.0 });
                if map.kind == 0 {
                    let value = input
                        .q1_styles
                        .and_then(|styles| styles.get(*style as usize).copied())
                        .unwrap_or(256.0);
                    r += red * value;
                    g += green * value;
                    b += blue * value;
                } else {
                    let default_styles;
                    let styles = match input.q2_styles {
                        Some(styles) => styles,
                        None => {
                            default_styles = q2_default_styles();
                            &default_styles
                        }
                    };
                    let value = styles
                        .get(*style as usize)
                        .map(|style| style.rgb)
                        .unwrap_or(Vec3f64 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                        });
                    r += red * value.x;
                    g += green * value.y;
                    b += blue * value.z;
                }
            }
            if map.kind == 0 {
                return Ok(Some(ModelLightSample {
                    color: Vec3f64 {
                        x: (to_int32(r) >> 8) as f64 / 255.0,
                        y: (to_int32(g) >> 8) as f64 / 255.0,
                        z: (to_int32(b) >> 8) as f64 / 255.0,
                    },
                    floor: Some(SampleFloor {
                        point: middle,
                        plane,
                    }),
                }));
            }
            return Ok(Some(ModelLightSample {
                color: Vec3f64 {
                    x: r / 255.0,
                    y: g / 255.0,
                    z: b / 255.0,
                },
                floor: Some(SampleFloor {
                    point: middle,
                    plane,
                }),
            }));
        }
        self.trace(map, node.children[1 - side], middle, end, input)
    }

    /// `entityLighting` in `render/scene/models/light-sampler.ts`.
    pub fn entity_lighting(
        &self,
        entity: &SamplerEntity,
        input: &SamplerInput,
        no_world_model: bool,
    ) -> Result<EntityLighting, String> {
        let identity_light = input.identity_light.unwrap_or(1.0);
        let axis = [
            scale3f(entity.transform.axis[0], entity.transform.scale.x),
            scale3f(entity.transform.axis[1], entity.transform.scale.y),
            scale3f(entity.transform.axis[2], entity.transform.scale.z),
        ];
        if matches!(self.world.map, SamplerMap::Q3 { .. }) || no_world_model {
            let sun = match &self.world.sun_direction {
                Some(direction) => *direction,
                None => normalize3f(Vec3f64 {
                    x: 0.45,
                    y: 0.3,
                    z: 0.9,
                }),
            };
            return Ok(setup_entity_lighting(
                &LightingEntity {
                    origin: entity.transform.origin,
                    lighting_origin: entity.lighting_origin,
                    axis,
                    render_flags: match entity.flags {
                        EntityFlags::Q3 { bits } => bits as i32,
                        _ => 0,
                    },
                },
                &EntityLightingState {
                    ambient_scale: 1.0,
                    directed_scale: 1.0,
                    grid: self.grid.clone(),
                    no_world_model,
                    identity_light,
                    identity_light_byte: (identity_light * 255.0).trunc(),
                    sun_direction: sun,
                    dynamic_lights: input.q3_lights.to_vec(),
                },
                None,
                None,
            ));
        }
        let point = match entity.flags {
            EntityFlags::Q3 { bits } if bits & 128 != 0 => entity.lighting_origin,
            _ => entity.lighting_origin,
        };
        let color = self.sample(point, input, true)?.color;
        let ambient = Vec3f64 {
            x: (identity_light * 255.0).min(color.x * 255.0 + identity_light * 32.0),
            y: (identity_light * 255.0).min(color.y * 255.0 + identity_light * 32.0),
            z: (identity_light * 255.0).min(color.z * 255.0 + identity_light * 32.0),
        };
        let trunc_byte = |value: f64| -> u32 { (to_int32(value) & 0xff) as u32 };
        Ok(EntityLighting {
            ambient_light: ambient,
            directed_light: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            light_dir: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            ambient_light_int: trunc_byte(ambient.x)
                | (trunc_byte(ambient.y) << 8)
                | (trunc_byte(ambient.z) << 16)
                | 0xff00_0000,
        })
    }
}
