// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy particle pipeline (port of `render/scene/particles/legacy.ts`):
//! rgba/indexed particle geometry, Q2 six-sided beams, particle images,
//! the Q1/Q2 particle state samplers, and the `DrawBatch` builders that
//! project them into the staged `submissions` contract. Vector math is f32
//! with per-operation rounding, matching the TS `Math.fround` pipeline.

use crate::particles_primitives::{sprite_geometry, EntityGeometry, MaterialVertex, SpritePose};
use crate::resources::{ImageLevel, RenderImage};
use crate::submissions::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendFactor, CullMode,
    DepthTest, DrawBatch, RenderState, RenderVertex, RendererImage, TextureBinding,
};
use crate::view::{ClipKind, SceneCamera};
use quake_contracts::math::{Axis, Vec3, Vec4};
use quake_core::math::{
    add3, length3, normalize3, perpendicular_vector, rotate_point_around_vector, scale3, sub3,
};
use std::rc::Rc;

/// `SceneParticle` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneParticle {
    Indexed {
        origin: Vec3,
        palette_index: i64,
        alpha: f64,
        size: f64,
    },
    Rgba {
        origin: Vec3,
        color: Vec4,
        size: f64,
        rotation: f64,
    },
}

/// `Q2ParticleState` in `render/scene/particles/legacy.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ParticleState {
    pub spawn_milliseconds: f64,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub acceleration: Vec3,
    pub color: i64,
    pub alpha: f64,
    pub alpha_velocity: f64,
}

/// `sampleQ2Particle` in `render/scene/particles/legacy.ts`.
pub fn sample_q2_particle(particle: &Q2ParticleState, milliseconds: f64) -> Option<SceneParticle> {
    let seconds = if particle.alpha_velocity == -10000.0 {
        0.0
    } else {
        (milliseconds - particle.spawn_milliseconds) * 0.001
    };
    let alpha = particle.alpha + seconds * particle.alpha_velocity;
    if alpha <= 0.0 {
        return None;
    }
    let square = seconds * seconds;
    Some(SceneParticle::Indexed {
        palette_index: particle.color,
        alpha: alpha.min(1.0),
        size: 1.0,
        origin: Vec3 {
            x: (particle.origin.x as f64
                + particle.velocity.x as f64 * seconds
                + particle.acceleration.x as f64 * square) as f32,
            y: (particle.origin.y as f64
                + particle.velocity.y as f64 * seconds
                + particle.acceleration.y as f64 * square) as f32,
            z: (particle.origin.z as f64
                + particle.velocity.z as f64 * seconds
                + particle.acceleration.z as f64 * square) as f32,
        },
    })
}

/// `Q1ParticleType` in `render/scene/particles/legacy.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ParticleType {
    Static,
    Fire,
    Explode,
    Explode2,
    Blob,
    Blob2,
    Gravity,
    SlowGravity,
}

/// `Q1ParticleState` in `render/scene/particles/legacy.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ParticleState {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub color: i64,
    pub ramp: f64,
    pub die: f64,
    pub kind: Q1ParticleType,
}

const RAMP1: [i64; 8] = [111, 109, 107, 105, 103, 101, 99, 97];
const RAMP2: [i64; 8] = [111, 110, 109, 108, 107, 106, 104, 102];
const RAMP3: [i64; 8] = [109, 107, 6, 5, 4, 3, 0, 0];

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `advanceQ1Particle` in `render/scene/particles/legacy.ts`.
pub fn advance_q1_particle(
    particle: &Q1ParticleState,
    seconds: f64,
    gravity: f64,
) -> Q1ParticleState {
    let origin = Vec3 {
        x: (particle.origin.x as f64 + particle.velocity.x as f64 * seconds) as f32,
        y: (particle.origin.y as f64 + particle.velocity.y as f64 * seconds) as f32,
        z: (particle.origin.z as f64 + particle.velocity.z as f64 * seconds) as f32,
    };
    let (mut velocity, mut ramp, mut die, mut color) = (
        particle.velocity,
        particle.ramp,
        particle.die,
        particle.color,
    );
    let grav = seconds * gravity * 0.05;
    let dvel = 4.0 * seconds;
    let scale = |velocity: Vec3, amount: f64, z: bool| Vec3 {
        x: (velocity.x as f64 + velocity.x as f64 * amount) as f32,
        y: (velocity.y as f64 + velocity.y as f64 * amount) as f32,
        z: if z {
            (velocity.z as f64 + velocity.z as f64 * amount) as f32
        } else {
            velocity.z
        },
    };
    match particle.kind {
        Q1ParticleType::Static => {}
        Q1ParticleType::Fire => {
            ramp = fround(ramp + seconds * 5.0);
            if ramp >= 6.0 {
                die = -1.0;
            } else {
                let index = ramp.trunc();
                if index >= 0.0 && index < RAMP3.len() as f64 {
                    color = RAMP3[index as usize];
                }
            }
            velocity.z = (velocity.z as f64 + grav) as f32;
        }
        Q1ParticleType::Explode => {
            ramp = fround(ramp + seconds * 10.0);
            if ramp >= 8.0 {
                die = -1.0;
            } else {
                let index = ramp.trunc();
                if index >= 0.0 && index < RAMP1.len() as f64 {
                    color = RAMP1[index as usize];
                }
            }
            velocity = scale(velocity, dvel, true);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleType::Explode2 => {
            ramp = fround(ramp + seconds * 15.0);
            if ramp >= 8.0 {
                die = -1.0;
            } else {
                let index = ramp.trunc();
                if index >= 0.0 && index < RAMP2.len() as f64 {
                    color = RAMP2[index as usize];
                }
            }
            velocity = scale(velocity, -seconds, true);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleType::Blob => {
            velocity = scale(velocity, dvel, true);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleType::Blob2 => {
            velocity = scale(velocity, -dvel, false);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleType::Gravity | Q1ParticleType::SlowGravity => {
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
    }
    Q1ParticleState {
        origin,
        velocity,
        ramp,
        die,
        color,
        kind: particle.kind,
    }
}

/// `legacyParticleImage` in `render/scene/particles/legacy.ts`.
pub fn legacy_particle_image(q1: bool) -> RenderImage {
    let dot: [&str; 8] = if q1 {
        [
            "01100000", "11110000", "11110000", "01100000", "00000000", "00000000", "00000000",
            "00000000",
        ]
    } else {
        [
            "00000000", "00110000", "01111000", "01111000", "00110000", "00000000", "00000000",
            "00000000",
        ]
    };
    let mut pixels = vec![0u8; 8 * 8 * 4];
    for y in 0..8 {
        for (x, row) in dot.iter().enumerate() {
            let alpha = if row.as_bytes().get(y) == Some(&b'1') {
                255
            } else {
                0
            };
            let o = (y * 8 + x) * 4;
            pixels[o] = 255;
            pixels[o + 1] = 255;
            pixels[o + 2] = 255;
            pixels[o + 3] = alpha;
        }
    }
    RenderImage::Rgba8 {
        levels: vec![ImageLevel {
            width: 8,
            height: 8,
            pixels,
        }],
        border_color: Vec4::default(),
    }
}

/// `q2BeamGeometry` in `render/scene/particles/legacy.ts`.
pub fn q2_beam_geometry(
    origin: Vec3,
    old_origin: Vec3,
    diameter: f64,
    color: Vec4,
) -> EntityGeometry {
    let delta = sub3(old_origin, origin);
    if length3(delta) == 0.0 {
        return EntityGeometry::default();
    }
    let direction = normalize3(delta);
    let perpendicular = scale3(perpendicular_vector(direction), (diameter / 2.0) as f32);
    let mut vertices: Vec<MaterialVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for segment in 0..6 {
        let normal = rotate_point_around_vector(direction, perpendicular, (segment * 60) as f32);
        let start = add3(origin, normal);
        let end = add3(start, delta);
        for position in [start, end] {
            vertices.push(MaterialVertex {
                position,
                normal: normalize3(normal),
                tex_coord: Default::default(),
                lightmap_coord: Default::default(),
                color,
            });
        }
        let a = segment * 2;
        let b = ((segment + 1) % 6) * 2;
        indices.extend_from_slice(&[
            a as u32,
            (a + 1) as u32,
            b as u32,
            b as u32,
            (a + 1) as u32,
            (b + 1) as u32,
        ]);
    }
    EntityGeometry { vertices, indices }
}

fn prepare_particle_geometry_inner(
    particles: &[SceneParticle],
    camera_origin: Vec3,
    camera_axis: &Axis,
    mirror: bool,
    indexed_profile_q1: bool,
    palette_color: &dyn Fn(i64) -> Vec3,
) -> EntityGeometry {
    let mut vertices: Vec<MaterialVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for particle in particles {
        let offset = vertices.len();
        match *particle {
            SceneParticle::Rgba {
                origin,
                color,
                size,
                rotation,
            } => {
                let geometry = sprite_geometry(
                    &SpritePose {
                        origin,
                        radius: size,
                        rotation,
                        shader_rgba: Vec4 {
                            x: color.x * 255.0,
                            y: color.y * 255.0,
                            z: color.z * 255.0,
                            w: color.w * 255.0,
                        },
                    },
                    camera_axis,
                    mirror,
                );
                vertices.extend_from_slice(&geometry.vertices);
                indices.extend(geometry.indices.iter().map(|i| i + offset as u32));
            }
            SceneParticle::Indexed {
                origin,
                palette_index,
                alpha,
                size,
            } => {
                let delta = sub3(origin, camera_origin);
                let forward = camera_axis.forward;
                let depth = delta.x * forward.x + delta.y * forward.y + delta.z * forward.z;
                let scale = ((if depth < 20.0 {
                    1.0
                } else {
                    1.0 + depth as f64 * 0.004
                }) * size) as f32;
                let palette = palette_color(palette_index);
                let alpha_byte = if indexed_profile_q1 {
                    255
                } else {
                    (alpha * 255.0) as i64 & 255
                };
                let color = Vec4 {
                    x: palette.x,
                    y: palette.y,
                    z: palette.z,
                    w: alpha_byte as u8 as f32,
                };
                let normal = scale3(forward, -1.0);
                let up = scale3(camera_axis.up, 1.5 * scale);
                let right = scale3(camera_axis.left, -1.5 * scale);
                let uv = if indexed_profile_q1 { 0.0 } else { 0.0625 };
                let vertex = |position: Vec3, s: f32, t: f32| MaterialVertex {
                    position,
                    normal,
                    color,
                    tex_coord: quake_contracts::math::Vec2 { x: s, y: t },
                    lightmap_coord: Default::default(),
                };
                vertices.push(vertex(origin, uv, uv));
                vertices.push(vertex(add3(origin, up), 1.0 + uv, uv));
                vertices.push(vertex(add3(origin, right), uv, 1.0 + uv));
                indices.extend_from_slice(&[
                    offset as u32,
                    (offset + 1) as u32,
                    (offset + 2) as u32,
                ]);
            }
        }
    }
    EntityGeometry { vertices, indices }
}

/// `indexedProfile` in `render/scene/particles/legacy.ts`
/// (`ParticlePreparationContext.indexedProfile`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexedProfile {
    Q1,
    Q2,
}

impl IndexedProfile {
    pub fn is_q1(self) -> bool {
        self == IndexedProfile::Q1
    }
}

/// `ParticlePreparationContext` in `render/scene/particles/legacy.ts`.
#[derive(Clone, Copy)]
pub struct ParticlePreparationContext<'a> {
    pub camera: &'a SceneCamera,
    pub indexed_profile: IndexedProfile,
    pub palette_color: &'a dyn Fn(i64) -> Vec3,
}

/// `prepareParticleGeometry` in `render/scene/particles/legacy.ts`
/// (camera decomposed into origin/axis; no portal mirror).
pub fn prepare_particle_geometry(
    particles: &[SceneParticle],
    camera_origin: Vec3,
    camera_axis: &Axis,
    indexed_profile_q1: bool,
    palette_color: &impl Fn(i64) -> Vec3,
) -> EntityGeometry {
    prepare_particle_geometry_inner(
        particles,
        camera_origin,
        camera_axis,
        false,
        indexed_profile_q1,
        palette_color,
    )
}

/// `prepareParticleGeometry` in `render/scene/particles/legacy.ts`
/// (full `ParticlePreparationContext`, including the portal-mirror sprite
/// flip from `camera.clip`).
pub fn prepare_particle_geometry_with_context(
    particles: &[SceneParticle],
    context: &ParticlePreparationContext<'_>,
) -> EntityGeometry {
    let mirror = match &context.camera.clip {
        ClipKind::Portal { mirror, .. } => *mirror,
        ClipKind::None => false,
    };
    prepare_particle_geometry_inner(
        particles,
        context.camera.origin,
        &context.camera.axis,
        mirror,
        context.indexed_profile.is_q1(),
        context.palette_color,
    )
}

fn particle_batch_vertices(
    geometry: &EntityGeometry,
    project: &dyn Fn(Vec3) -> Vec4,
) -> Vec<RenderVertex> {
    geometry
        .vertices
        .iter()
        .map(|vertex| RenderVertex {
            position: project(vertex.position),
            tex_coord: vertex.tex_coord,
            color: Vec4 {
                x: vertex.color.x / 255.0,
                y: vertex.color.y / 255.0,
                z: vertex.color.z / 255.0,
                w: vertex.color.w / 255.0,
            },
        })
        .collect()
}

/// `prepareParticleBatch` in `render/scene/particles/legacy.ts`.
pub fn prepare_particle_batch(
    particles: &[SceneParticle],
    context: &ParticlePreparationContext<'_>,
    texture: RendererImage,
    project: &dyn Fn(Vec3) -> Vec4,
) -> DrawBatch {
    let geometry = prepare_particle_geometry_with_context(particles, context);
    let vertices = particle_batch_vertices(&geometry, project);
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: geometry.indices,
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(texture),
        }),
        state: RenderState {
            blend_source: BlendFactor::SrcAlpha,
            blend_destination: BlendFactor::OneMinusSrcAlpha,
            depth_test: DepthTest::LessEqual,
            depth_write: context.indexed_profile.is_q1(),
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single { vertices },
    }
}

/// `q2BeamBatch` in `render/scene/particles/legacy.ts`.
pub fn q2_beam_batch(
    origin: Vec3,
    old_origin: Vec3,
    diameter: f64,
    color: Vec4,
    project: &dyn Fn(Vec3) -> Vec4,
    white_image: RendererImage,
    state: RenderState,
) -> DrawBatch {
    let geometry = q2_beam_geometry(origin, old_origin, diameter, color);
    let vertices = particle_batch_vertices(&geometry, project);
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: geometry.indices,
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(white_image),
        }),
        state: RenderState {
            blend_source: BlendFactor::SrcAlpha,
            blend_destination: BlendFactor::OneMinusSrcAlpha,
            depth_write: false,
            alpha_test: AlphaTest::None,
            ..state
        },
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single { vertices },
    }
}
