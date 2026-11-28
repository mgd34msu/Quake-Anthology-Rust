// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 shadow atlas preparation (port of `src/render/scene/shadows.ts`,
//! adapted from the reference port gl_shadowmap.ts; the TS donor adds depth
//! maps for KEX shadow lights).
//!
//! Vec3 helpers here are plain doubles (the TS uses unfround'd object
//! literals), so all geometry runs through `geometry::Vec3f64`.

use crate::geometry::Vec3f64;
use crate::sprites::MaterialGeometry;
use quake_contracts::math::{Mat4, Vec3};

/// `Q2_SHADOW_ATLAS_SIZE` in `render/scene/shadows.ts`.
pub const Q2_SHADOW_ATLAS_SIZE: f64 = 2048.0;
/// `Q2_SHADOW_NEAR` in `render/scene/shadows.ts`.
pub const Q2_SHADOW_NEAR: f64 = 4.0;

const MINIMUM_RESOLUTION: f64 = 128.0;
const MAXIMUM_LIGHTS: usize = 8;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `ShadowMesh` in `render/scene/shadows.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowMesh {
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
}

/// `ShadowSphere` in `render/scene/shadows.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowSphere {
    pub origin: Vec3,
    pub radius: f64,
}

/// `ShadowCaster` in `render/scene/shadows.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowCaster {
    pub origin: Vec3,
    pub radius: f64,
    pub meshes: Vec<ShadowMesh>,
}

/// `FaceBasis` in `render/scene/shadows.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceBasis {
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

/// `Q2_SHADOW_CUBE_FACES` in `render/scene/shadows.ts`.
pub const Q2_SHADOW_CUBE_FACES: [FaceBasis; 6] = [
    FaceBasis {
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        right: Vec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    },
    FaceBasis {
        forward: Vec3 {
            x: -1.0,
            y: 0.0,
            z: 0.0,
        },
        right: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    },
    FaceBasis {
        forward: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        right: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    },
    FaceBasis {
        forward: Vec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        },
        right: Vec3 {
            x: -1.0,
            y: 0.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    },
    FaceBasis {
        forward: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        right: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    },
    FaceBasis {
        forward: Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
        right: Vec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    },
];

fn dot(a: Vec3f64, b: Vec3f64) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn cross(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

fn unit(a: Vec3f64) -> Vec3f64 {
    let size = (a.x * a.x + a.y * a.y + a.z * a.z).sqrt();
    Vec3f64 {
        x: a.x / size,
        y: a.y / size,
        z: a.z / size,
    }
}

/// `shadowMesh` in `render/scene/shadows.ts`.
pub fn shadow_mesh(geometry: &MaterialGeometry) -> ShadowMesh {
    ShadowMesh {
        positions: geometry
            .vertices
            .iter()
            .map(|vertex| vertex.position)
            .collect(),
        indices: geometry.indices.clone(),
    }
}

/// `shadowCaster` in `render/scene/shadows.ts`.
pub fn shadow_caster(origin: Vec3, meshes: Vec<ShadowMesh>) -> ShadowCaster {
    let mut radius_squared = 0.0f64;
    for mesh in &meshes {
        for position in &mesh.positions {
            let dx = f64::from(position.x - origin.x);
            let dy = f64::from(position.y - origin.y);
            let dz = f64::from(position.z - origin.z);
            radius_squared = radius_squared.max(dx * dx + dy * dy + dz * dz);
        }
    }
    let radius = radius_squared.sqrt();
    ShadowCaster {
        origin,
        radius: if radius > 0.0 { radius } else { 64.0 },
        meshes,
    }
}

/// `shadowMapResolution` in `render/scene/shadows.ts`.
pub fn shadow_map_resolution(requested: f64, cap: f64) -> f64 {
    let maximum = MINIMUM_RESOLUTION.max((if cap > 0.0 { cap } else { 1024.0 }).min(1024.0));
    let wanted =
        MINIMUM_RESOLUTION.max((if requested > 0.0 { requested } else { 512.0 }).min(maximum));
    2f64.powf(wanted.log2().floor())
}

/// `Rect` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `packShadowAtlas` in `render/scene/shadows.ts`.
pub fn pack_shadow_atlas(requests: &[(f64, f64)], size: f64) -> Vec<Option<ShadowRect>> {
    let mut x = 0.0;
    let mut y = 0.0;
    let mut shelf_height = 0.0;
    let mut result = Vec::new();
    for (width, height) in requests {
        let (width, height) = (*width, *height);
        if width <= 0.0 || height <= 0.0 || width > size || height > size {
            result.push(None);
            continue;
        }
        if x + width > size {
            y += shelf_height;
            shelf_height = 0.0;
            x = 0.0;
        }
        if y + height > size {
            result.push(None);
            continue;
        }
        result.push(Some(ShadowRect {
            x,
            y,
            width,
            height,
        }));
        x += width;
        shelf_height = shelf_height.max(height);
    }
    result
}

/// `shadowMatrixMultiply` in `render/scene/shadows.ts`: binary64
/// accumulation with one rounding per stored cell.
pub fn shadow_matrix_multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    let cell = |column: usize, row: usize| -> f32 {
        let mut result = 0.0f64;
        for k in 0..4 {
            result += f64::from(a[k * 4 + row]) * f64::from(b[column + k]);
        }
        fround(result) as f32
    };
    [
        cell(0, 0),
        cell(0, 1),
        cell(0, 2),
        cell(0, 3),
        cell(4, 0),
        cell(4, 1),
        cell(4, 2),
        cell(4, 3),
        cell(8, 0),
        cell(8, 1),
        cell(8, 2),
        cell(8, 3),
        cell(12, 0),
        cell(12, 1),
        cell(12, 2),
        cell(12, 3),
    ]
}

/// `shadowProject` in `render/scene/shadows.ts` (f64 components).
pub fn shadow_project(matrix: &Mat4, position: Vec3) -> [f64; 4] {
    let x = f64::from(position.x);
    let y = f64::from(position.y);
    let z = f64::from(position.z);
    [
        f64::from(matrix[0]) * x
            + f64::from(matrix[4]) * y
            + f64::from(matrix[8]) * z
            + f64::from(matrix[12]),
        f64::from(matrix[1]) * x
            + f64::from(matrix[5]) * y
            + f64::from(matrix[9]) * z
            + f64::from(matrix[13]),
        f64::from(matrix[2]) * x
            + f64::from(matrix[6]) * y
            + f64::from(matrix[10]) * z
            + f64::from(matrix[14]),
        f64::from(matrix[3]) * x
            + f64::from(matrix[7]) * y
            + f64::from(matrix[11]) * z
            + f64::from(matrix[15]),
    ]
}

/// `shadowConeFov` in `render/scene/shadows.ts`.
pub fn shadow_cone_fov(cos_half_angle: f64) -> f64 {
    ((cos_half_angle.clamp(-1.0, 1.0).acos() * 180.0) / std::f64::consts::PI * 2.0 * 1.15)
        .min(175.0)
}

fn perspective(fov: f64, radius: f64) -> Mat4 {
    let scale = 1.0 / ((fov * std::f64::consts::PI) / 360.0).tan();
    let far = radius.max(8.0);
    let near = Q2_SHADOW_NEAR;
    [
        fround(scale) as f32,
        0.0,
        0.0,
        0.0,
        0.0,
        fround(scale) as f32,
        0.0,
        0.0,
        0.0,
        0.0,
        fround((far + near) / (near - far)) as f32,
        -1.0,
        0.0,
        0.0,
        fround((2.0 * far * near) / (near - far)) as f32,
        0.0,
    ]
}

fn view(origin: Vec3, basis: &FaceBasis) -> Mat4 {
    let origin = Vec3f64::from(origin);
    let r = Vec3f64::from(basis.right);
    let u = Vec3f64::from(basis.up);
    let v = Vec3f64::from(basis.forward);
    [
        fround(r.x) as f32,
        fround(u.x) as f32,
        fround(-v.x) as f32,
        0.0,
        fround(r.y) as f32,
        fround(u.y) as f32,
        fround(-v.y) as f32,
        0.0,
        fround(r.z) as f32,
        fround(u.z) as f32,
        fround(-v.z) as f32,
        0.0,
        fround(-dot(r, origin)) as f32,
        fround(-dot(u, origin)) as f32,
        fround(dot(v, origin)) as f32,
        1.0,
    ]
}

fn cone_basis(direction: Vec3) -> FaceBasis {
    let direction = Vec3f64::from(direction);
    let forward =
        if (direction.x * direction.x + direction.y * direction.y + direction.z * direction.z)
            .sqrt()
            < 1e-6
        {
            Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            }
        } else {
            unit(direction)
        };
    let reference = if forward.z.abs() >= 0.99 {
        Vec3f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        }
    } else {
        Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }
    };
    let right = unit(cross(forward, reference));
    let up = cross(right, forward);
    let to_vec3 = |value: Vec3f64| Vec3 {
        x: value.x as f32,
        y: value.y as f32,
        z: value.z as f32,
    };
    FaceBasis {
        forward: to_vec3(forward),
        right: to_vec3(right),
        up: to_vec3(up),
    }
}

/// `Q2FragmentLight` cone (subset used by the shadow passes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightCone {
    pub direction: Vec3,
    pub cos_half_angle: f64,
}

/// `Q2ShadowProjection` in `render/scene/shadows.ts` (staged slice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ShadowKind {
    None,
    Project,
}

/// `Q2FragmentLight` in `render/scene/shadows.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2FragmentLight {
    pub origin: Vec3,
    pub radius: f64,
    pub scale: f64,
    pub cone: Option<LightCone>,
    /// `light.shadow.kind !== "none"` in `fragmentLights` (Q2ShadowProjection).
    pub shadow: Q2ShadowKind,
}

/// `shadowConeMatrix` in `render/scene/shadows.ts`.
pub fn shadow_cone_matrix(light: &Q2FragmentLight) -> Result<Mat4, String> {
    let cone = light
        .cone
        .ok_or_else(|| "A cone projection requires a spotlight direction".to_string())?;
    Ok(shadow_matrix_multiply(
        &perspective(shadow_cone_fov(cone.cos_half_angle), light.radius),
        &view(light.origin, &cone_basis(cone.direction)),
    ))
}

fn light_contains_sphere(light: &Q2FragmentLight) -> impl Fn(ShadowSphere) -> bool {
    let cone = light.cone;
    let diagonal = match cone {
        None => std::f64::consts::PI,
        Some(cone) => (std::f64::consts::SQRT_2
            * (shadow_cone_fov(cone.cos_half_angle) * std::f64::consts::PI / 360.0)
                .min(87.0 * std::f64::consts::PI / 180.0)
                .tan())
        .atan(),
    };
    let limit = diagonal.cos();
    let light = *light;
    move |caster: ShadowSphere| {
        let origin = Vec3f64::from(caster.origin);
        let light_origin = Vec3f64::from(light.origin);
        let delta = Vec3f64 {
            x: origin.x - light_origin.x,
            y: origin.y - light_origin.y,
            z: origin.z - light_origin.z,
        };
        let distance = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        if distance > light.radius + caster.radius {
            return false;
        }
        if let Some(cone) = cone {
            if distance > caster.radius {
                let direction = Vec3f64::from(cone.direction);
                let cos = (dot(delta, direction) / distance).clamp(-1.0, 1.0);
                let angle = cos.acos();
                let separation = angle - (caster.radius / distance).min(1.0).asin();
                if separation.clamp(0.0, std::f64::consts::PI).cos() < limit {
                    return false;
                }
            }
        }
        true
    }
}

/// `depthBias` in `render/scene/shadows.ts`.
pub const DEPTH_BIAS: Mat4 = [
    0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5, 0.5, 0.5, 1.0,
];

/// `meshSphere` in `render/scene/shadows.ts` (the WeakMap cache is a
/// perf-only memo; the result is a pure function of the mesh).
pub fn mesh_sphere(mesh: &ShadowMesh) -> ShadowSphere {
    let mut min = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for position in &mesh.positions {
        let (x, y, z) = (
            f64::from(position.x),
            f64::from(position.y),
            f64::from(position.z),
        );
        min.0 = min.0.min(x);
        min.1 = min.1.min(y);
        min.2 = min.2.min(z);
        max.0 = max.0.max(x);
        max.1 = max.1.max(y);
        max.2 = max.2.max(z);
    }
    let center = if mesh.positions.is_empty() {
        Vec3f64::default()
    } else {
        Vec3f64 {
            x: (min.0 + max.0) / 2.0,
            y: (min.1 + max.1) / 2.0,
            z: (min.2 + max.2) / 2.0,
        }
    };
    let mut radius = 0.0f64;
    for position in &mesh.positions {
        let delta = Vec3f64 {
            x: f64::from(position.x) - center.x,
            y: f64::from(position.y) - center.y,
            z: f64::from(position.z) - center.z,
        };
        radius = radius.max((delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt());
    }
    ShadowSphere {
        origin: Vec3 {
            x: center.x as f32,
            y: center.y as f32,
            z: center.z as f32,
        },
        radius,
    }
}

/// `worldMeshVisible` in `render/scene/shadows.ts`.
pub fn world_mesh_visible(
    mesh: &ShadowMesh,
    light: &Q2FragmentLight,
    forward: Option<&Vec3>,
) -> bool {
    let sphere = mesh_sphere(mesh);
    let delta = Vec3f64 {
        x: f64::from(sphere.origin.x) - f64::from(light.origin.x),
        y: f64::from(sphere.origin.y) - f64::from(light.origin.y),
        z: f64::from(sphere.origin.z) - f64::from(light.origin.z),
    };
    if (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt()
        > light.radius.max(8.0) + sphere.radius
    {
        return false;
    }
    forward.is_none_or(|direction| dot(delta, Vec3f64::from(*direction)) + sphere.radius > 0.0)
}

/// `draw` in `render/scene/shadows.ts`: clip-space positions via the scene
/// projection, cull `none`, entity/world polygon-offset factors.
pub fn shadow_draw(
    mesh: &ShadowMesh,
    matrix: &Mat4,
    entity: bool,
) -> crate::submissions::DepthAtlasDraw {
    let mut positions = Vec::with_capacity(mesh.positions.len() * 4);
    for position in &mesh.positions {
        let [x, y, z, w] = shadow_project(matrix, *position);
        positions.push(x);
        positions.push(y);
        positions.push(z);
        positions.push(w);
    }
    crate::submissions::DepthAtlasDraw {
        positions,
        indices: mesh.indices.clone(),
        cull: crate::submissions::CullMode::None,
        polygon_offset: Some(if entity { (1.0, 2.0) } else { (2.0, 4.0) }),
    }
}

/// `Candidate` in `render/scene/shadows.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowCandidate {
    pub index: usize,
    pub light: Q2FragmentLight,
    pub face: f64,
    pub casters: Vec<ShadowCaster>,
}

fn candidate_extent(candidate: &ShadowCandidate) -> (f64, f64) {
    if candidate.light.cone.is_none() {
        (candidate.face * 3.0, candidate.face * 2.0)
    } else {
        (candidate.face, candidate.face)
    }
}

/// `fit` in `render/scene/shadows.ts`: area-descending shelf pack with up to
/// four halving retries that only shrink point (non-cone) candidates. The
/// candidates array is sorted in place, so slots come back in sorted order
/// exactly as `prepare` consumes them.
pub fn fit_shadow_candidates(candidates: &mut [ShadowCandidate]) -> Vec<Option<ShadowRect>> {
    let pack = |candidates: &mut [ShadowCandidate]| {
        candidates.sort_by(|a, b| {
            let first = candidate_extent(a);
            let second = candidate_extent(b);
            (second.0 * second.1)
                .partial_cmp(&(first.0 * first.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        pack_shadow_atlas(
            &candidates.iter().map(candidate_extent).collect::<Vec<_>>(),
            Q2_SHADOW_ATLAS_SIZE,
        )
    };
    let mut slots = pack(candidates);
    for _ in 0..4 {
        if !slots.iter().any(Option::is_none) {
            break;
        }
        let mut shrank = false;
        for candidate in candidates.iter_mut() {
            if candidate.light.cone.is_none() && candidate.face > MINIMUM_RESOLUTION {
                candidate.face /= 2.0;
                shrank = true;
            }
        }
        if !shrank {
            break;
        }
        slots = pack(candidates);
    }
    slots
}

/// `depthPass` in `render/scene/shadows.ts`.
pub fn depth_pass(
    candidate: &ShadowCandidate,
    viewport: crate::submissions::Rect,
    matrix: &Mat4,
    mut draws: Vec<crate::submissions::DepthAtlasDraw>,
    forward: Option<&Vec3>,
) -> crate::submissions::DepthAtlasPass {
    for caster in &candidate.casters {
        if let Some(direction) = forward {
            let delta = Vec3f64 {
                x: f64::from(caster.origin.x) - f64::from(candidate.light.origin.x),
                y: f64::from(caster.origin.y) - f64::from(candidate.light.origin.y),
                z: f64::from(caster.origin.z) - f64::from(candidate.light.origin.z),
            };
            if dot(delta, Vec3f64::from(*direction)) + caster.radius <= 0.0 {
                continue;
            }
        }
        for mesh in &caster.meshes {
            draws.push(shadow_draw(mesh, matrix, true));
        }
    }
    crate::submissions::DepthAtlasPass {
        viewport,
        clear_depth: Some(1.0),
        draws,
    }
}

/// Q2 scene light (subset read by `eligibleShadowLight`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2SceneLight {
    pub origin: Vec3,
    pub radius: f64,
    pub shadow_cast: bool,
    pub cone: Option<LightCone>,
}

/// `shadowBodyFilter` in `render/scene/shadows.ts`: the first eight lights,
/// then shadow-eligibility, then sphere containment OR-ed together.
pub fn shadow_body_filter(lights: &[Q2SceneLight]) -> Box<dyn Fn(ShadowSphere) -> bool> {
    let tests: Vec<Box<dyn Fn(ShadowSphere) -> bool>> = lights
        .iter()
        .take(MAXIMUM_LIGHTS)
        .filter(|light| (light.radius > 0.0) && (light.shadow_cast || light.cone.is_some()))
        .map(|light| {
            Box::new(light_contains_sphere(&Q2FragmentLight {
                origin: light.origin,
                radius: light.radius,
                scale: 1.0,
                cone: light.cone,
                shadow: if light.shadow_cast {
                    Q2ShadowKind::Project
                } else {
                    Q2ShadowKind::None
                },
            })) as Box<dyn Fn(ShadowSphere) -> bool>
        })
        .collect();
    Box::new(move |sphere| tests.iter().any(|test| test(sphere)))
}

/// `geometryDigest` in `render/scene/shadows.ts`: FNV-1a over float32 bit
/// patterns (positions/counts covariant). Only detects unchanged geometry.
/// `SceneLightProfile` in `contracts/scene.ts` (staged).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneLightProfile {
    Q1,
    Q3,
    Q2 {
        scale: f64,
        cone: Option<LightCone>,
        shadow: Q2SceneShadow,
    },
}

/// `SceneLight.shadow` in `contracts/scene.ts` (`SceneLightProfile` q2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2SceneShadow {
    None,
    Cast { resolution: f64 },
}

/// `SceneLight` in `contracts/scene.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLight {
    pub origin: Vec3,
    pub color: Vec3,
    pub radius: f64,
    pub additive: bool,
    pub profile: SceneLightProfile,
}

/// `eligibleShadowLight` in `render/scene/shadows.ts`: q2 profile, positive
/// radius, and either a cast shadow or a cone.
pub fn eligible_shadow_light(light: &SceneLight) -> bool {
    light.radius > 0.0
        && (matches!(
            light.profile,
            SceneLightProfile::Q2 {
                shadow: Q2SceneShadow::Cast { .. },
                ..
            }
        ) || light.profile_q2_cone())
}

impl SceneLight {
    fn profile_q2_cone(&self) -> bool {
        matches!(self.profile, SceneLightProfile::Q2 { cone: Some(_), .. })
    }
}

/// `LightSignature` in `render/scene/shadows.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub struct LightSignature {
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub radius: f64,
    pub cone: Option<(f64, f64, f64, f64)>,
    pub slot_x: f64,
    pub slot_y: f64,
    pub slot_width: f64,
    pub slot_height: f64,
    pub world_key: String,
    pub casters: Vec<CasterSignature>,
}

/// `CasterSignature` in `render/scene/shadows.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CasterSignature {
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub radius: f64,
    pub key: String,
}

fn same_number(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

/// `sameSignature` in `render/scene/shadows.ts` (JSON number equality).
pub fn same_signature(a: Option<&LightSignature>, b: &LightSignature) -> bool {
    let Some(a) = a else { return false };
    if !same_number(a.ox, b.ox)
        || !same_number(a.oy, b.oy)
        || !same_number(a.oz, b.oz)
        || !same_number(a.radius, b.radius)
    {
        return false;
    }
    match (&a.cone, &b.cone) {
        (None, None) => {}
        (Some(ac), Some(bc)) => {
            if !same_number(ac.0, bc.0)
                || !same_number(ac.1, bc.1)
                || !same_number(ac.2, bc.2)
                || !same_number(ac.3, bc.3)
            {
                return false;
            }
        }
        _ => return false,
    }
    if !same_number(a.slot_x, b.slot_x)
        || !same_number(a.slot_y, b.slot_y)
        || !same_number(a.slot_width, b.slot_width)
        || !same_number(a.slot_height, b.slot_height)
    {
        return false;
    }
    if a.world_key != b.world_key || a.casters.len() != b.casters.len() {
        return false;
    }
    for (first, second) in a.casters.iter().zip(b.casters.iter()) {
        if first.key != second.key
            || !same_number(first.ox, second.ox)
            || !same_number(first.oy, second.oy)
            || !same_number(first.oz, second.oz)
            || !same_number(first.radius, second.radius)
        {
            return false;
        }
    }
    true
}

/// `PreparedShadows` in `render/scene/shadows.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedShadows {
    pub lights: Vec<Q2FragmentLight>,
    pub atlas: Option<crate::submissions::Q2ShadowAtlas>,
    pub operations: Vec<crate::submissions::RenderOperation>,
    pub stats: ShadowSceneStats,
}

/// `PreparedShadows.stats` in `render/scene/shadows.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShadowSceneStats {
    pub lights: usize,
    pub cached_lights: usize,
    pub rebuilt_lights: usize,
    pub faces_rendered: usize,
    pub entity_casters: usize,
}

/// `ShadowAtlasOptions` in `render/scene/shadows.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShadowAtlasOptions {
    pub enabled: bool,
    pub resolution_cap: Option<f64>,
}

/// `Q2ShadowScene` in `render/scene/shadows.ts`.
pub struct Q2ShadowScene {
    image: Option<std::rc::Rc<crate::resources::RendererImage>>,
    cached: std::collections::HashMap<usize, LightSignature>,
    epoch: u64,
    world_draw_cache: std::collections::HashMap<String, Vec<crate::submissions::DepthAtlasDraw>>,
}

impl Q2ShadowScene {
    pub fn new(images: &crate::resources::SceneImageRegistry) -> Self {
        Self {
            image: None,
            cached: std::collections::HashMap::new(),
            epoch: images.backend_epoch(),
            world_draw_cache: std::collections::HashMap::new(),
        }
    }

    fn world_draws(
        &mut self,
        key: String,
        compute: impl FnOnce() -> Vec<crate::submissions::DepthAtlasDraw>,
    ) -> Vec<crate::submissions::DepthAtlasDraw> {
        if let Some(cached) = self.world_draw_cache.get(&key) {
            return cached.clone();
        }
        if self.world_draw_cache.len() >= 256 {
            self.world_draw_cache.clear();
        }
        let draws = compute();
        self.world_draw_cache.insert(key, draws.clone());
        draws
    }

    /// `Q2ShadowScene.prepare` in `render/scene/shadows.ts`.
    pub fn prepare(
        &mut self,
        images: &crate::resources::SceneImageRegistry,
        source: &[SceneLight],
        world_input: &ShadowWorldInput,
        casters: &[ShadowCaster],
        options: &ShadowAtlasOptions,
    ) -> Result<PreparedShadows, String> {
        let q2_source: Vec<&SceneLight> = source
            .iter()
            .filter(|light| matches!(light.profile, SceneLightProfile::Q2 { .. }))
            .collect();
        let max_lights = q2_source.len().min(8);
        let mut lights: Vec<Q2FragmentLight> = q2_source[..max_lights]
            .iter()
            .map(|light| match light.profile {
                SceneLightProfile::Q2 { scale, cone, .. } => Q2FragmentLight {
                    origin: light.origin,
                    radius: light.radius,
                    scale,
                    cone,
                    shadow: Q2ShadowKind::None,
                },
                _ => unreachable!(),
            })
            .collect();
        let mut candidates: Vec<ShadowCandidate> = Vec::new();
        if options.enabled {
            for (index, light) in lights.iter().enumerate().take(8) {
                let Some(original) = q2_source.get(index) else {
                    continue;
                };
                if !eligible_shadow_light(original) {
                    continue;
                }
                let resolution = match original.profile {
                    SceneLightProfile::Q2 {
                        shadow: Q2SceneShadow::Cast { resolution },
                        ..
                    } => resolution,
                    _ => 0.0,
                };
                let face =
                    shadow_map_resolution(resolution, options.resolution_cap.unwrap_or(1024.0));
                let contains = light_contains_sphere(light);
                candidates.push(ShadowCandidate {
                    index,
                    light: *light,
                    face,
                    casters: casters
                        .iter()
                        .filter(|caster| {
                            contains(ShadowSphere {
                                origin: caster.origin,
                                radius: caster.radius,
                            })
                        })
                        .cloned()
                        .collect(),
                });
            }
        }
        if self.epoch != images.backend_epoch() {
            self.epoch = images.backend_epoch();
            self.cached.clear();
        }
        if !options.enabled {
            self.close(images);
        }
        if candidates.is_empty() {
            return Ok(PreparedShadows {
                lights,
                atlas: None,
                operations: Vec::new(),
                stats: ShadowSceneStats::default(),
            });
        }
        if self.image.is_none() {
            let size = Q2_SHADOW_ATLAS_SIZE as usize;
            let image = images.register(
                "*q2-shadow-atlas",
                crate::resources::RenderImage::Depth32f {
                    levels: vec![crate::resources::DepthImageLevel {
                        width: size,
                        height: size,
                        pixels: vec![1.0; size * size],
                    }],
                },
                crate::resources::TextureSampling {
                    wrap_repeat: false,
                    filter: crate::resources::TextureFilter::Nearest,
                },
                None,
            )?;
            self.image = Some(image);
        }
        let slots = fit_shadow_candidates(&mut candidates);
        let mut passes: Vec<crate::submissions::DepthAtlasPass> = Vec::new();
        let mut signatures = std::collections::HashMap::new();
        let (world_meshes, world_key) = match world_input {
            ShadowWorldInput::Meshes(meshes) => (meshes.to_vec(), geometry_digest(meshes)),
            ShadowWorldInput::World(world) => (world.meshes().to_vec(), world.digest()),
        };
        let mut caster_keys: std::collections::HashMap<*const ShadowCaster, String> =
            std::collections::HashMap::new();
        let (mut cached_lights, mut rebuilt_lights, mut entity_casters) = (0, 0, 0);
        for (index, candidate) in candidates.iter().enumerate() {
            let Some(slot) = slots[index] else {
                continue;
            };
            let light = candidate.light;
            let matrix = if light.cone.is_none() {
                None
            } else {
                Some(shadow_cone_matrix(&light)?)
            };
            lights[candidate.index] = Q2FragmentLight {
                origin: light.origin,
                radius: light.radius,
                scale: light.scale,
                cone: light.cone,
                shadow: Q2ShadowKind::Project,
            };
            let signature = LightSignature {
                ox: f64::from(light.origin.x),
                oy: f64::from(light.origin.y),
                oz: f64::from(light.origin.z),
                radius: light.radius,
                cone: light.cone.map(|cone| {
                    (
                        f64::from(cone.direction.x),
                        f64::from(cone.direction.y),
                        f64::from(cone.direction.z),
                        cone.cos_half_angle,
                    )
                }),
                slot_x: slot.x,
                slot_y: slot.y,
                slot_width: slot.width,
                slot_height: slot.height,
                world_key: world_key.clone(),
                casters: candidate
                    .casters
                    .iter()
                    .map(|caster| CasterSignature {
                        ox: f64::from(caster.origin.x),
                        oy: f64::from(caster.origin.y),
                        oz: f64::from(caster.origin.z),
                        radius: caster.radius,
                        key: caster_keys
                            .entry(caster as *const ShadowCaster)
                            .or_insert_with(|| geometry_digest(&caster.meshes))
                            .clone(),
                    })
                    .collect(),
            };
            signatures.insert(candidate.index, signature.clone());
            if same_signature(self.cached.get(&candidate.index), &signature) {
                cached_lights += 1;
                continue;
            }
            rebuilt_lights += 1;
            entity_casters += candidate.casters.len();
            let world_key_prefix = format!(
                "{:?}",
                (
                    candidate.index,
                    slot,
                    light.origin,
                    light.radius,
                    light.cone,
                    &world_key
                )
            );
            if let Some(cone_matrix) = matrix {
                let world_draws = self.world_draws(format!("{world_key_prefix}|cone"), || {
                    world_meshes
                        .iter()
                        .filter(|mesh| world_mesh_visible(mesh, &light, None))
                        .map(|mesh| shadow_draw(mesh, &cone_matrix, false))
                        .collect()
                });
                passes.push(depth_pass(
                    candidate,
                    crate::submissions::Rect {
                        x: slot.x,
                        y: slot.y,
                        width: slot.width,
                        height: slot.height,
                    },
                    &cone_matrix,
                    world_draws,
                    None,
                ));
            } else {
                for (face, basis) in Q2_SHADOW_CUBE_FACES.iter().enumerate() {
                    let projection = shadow_matrix_multiply(
                        &perspective(90.0, light.radius),
                        &view(light.origin, basis),
                    );
                    let world_draws =
                        self.world_draws(format!("{world_key_prefix}|{face}"), || {
                            world_meshes
                                .iter()
                                .filter(|mesh| {
                                    world_mesh_visible(mesh, &light, Some(&basis.forward))
                                })
                                .map(|mesh| shadow_draw(mesh, &projection, false))
                                .collect()
                        });
                    passes.push(depth_pass(
                        candidate,
                        crate::submissions::Rect {
                            x: slot.x + (face % 3) as f64 * candidate.face,
                            y: slot.y + (face / 3) as f64 * candidate.face,
                            width: candidate.face,
                            height: candidate.face,
                        },
                        &projection,
                        world_draws,
                        Some(&basis.forward),
                    ));
                }
            }
        }
        self.cached = signatures;
        let image = self.image.clone().expect("atlas registered above");
        let atlas = crate::submissions::Q2ShadowAtlas {
            id: image.ordinal as u32,
            texel_size: 1.0 / Q2_SHADOW_ATLAS_SIZE,
            near_plane: Q2_SHADOW_NEAR,
        };
        let faces_rendered = passes.len();
        Ok(PreparedShadows {
            lights,
            atlas: Some(atlas),
            operations: if passes.is_empty() {
                Vec::new()
            } else {
                vec![crate::submissions::RenderOperation::DepthAtlas {
                    image: crate::submissions::RendererImage {
                        ordinal: image.ordinal as u32,
                    },
                    passes,
                }]
            },
            stats: ShadowSceneStats {
                lights: cached_lights + rebuilt_lights,
                cached_lights,
                rebuilt_lights,
                faces_rendered,
                entity_casters,
            },
        })
    }

    /// `Q2ShadowScene.close` in `render/scene/shadows.ts`.
    pub fn close(&mut self, images: &crate::resources::SceneImageRegistry) {
        if let Some(image) = self.image.take() {
            let _ = images.release(&image);
        }
        self.cached.clear();
        self.world_draw_cache.clear();
    }
}

/// World input for `Q2ShadowScene.prepare`: raw meshes or a frozen world.
#[derive(Clone)]
pub enum ShadowWorldInput<'a> {
    Meshes(&'a [ShadowMesh]),
    World(&'a StaticShadowWorld),
}

fn fnv_mix(hash: i32, value: f32) -> i32 {
    (hash ^ (value.to_bits() as i32)).wrapping_mul(0x01000193)
}

pub fn geometry_digest(meshes: &[ShadowMesh]) -> String {
    let mut hash: i32 = 0x811c9dc5u32 as i32;
    for mesh in meshes {
        hash = fnv_mix(hash, mesh.positions.len() as f32);
        hash = fnv_mix(hash, mesh.indices.len() as f32);
        for position in &mesh.positions {
            hash = fnv_mix(hash, position.x);
            hash = fnv_mix(hash, position.y);
            hash = fnv_mix(hash, position.z);
        }
        for index in &mesh.indices {
            hash = (hash ^ *index as i32).wrapping_mul(0x01000193);
        }
    }
    format!("{:x}", hash as u32)
}

/// `StaticShadowWorld` in `render/scene/shadows.ts`: frozen meshes plus a
/// cached `geometryDigest` (shared with `Q2ShadowScene` world keys).
pub struct StaticShadowWorld {
    meshes: Vec<ShadowMesh>,
    digest: std::cell::RefCell<Option<String>>,
}

impl StaticShadowWorld {
    pub fn new(meshes: Vec<ShadowMesh>) -> Self {
        Self {
            meshes,
            digest: std::cell::RefCell::new(None),
        }
    }

    pub fn meshes(&self) -> &[ShadowMesh] {
        &self.meshes
    }

    pub fn digest(&self) -> String {
        if let Some(cached) = self.digest.borrow().as_ref() {
            return cached.clone();
        }
        let computed = geometry_digest(&self.meshes);
        *self.digest.borrow_mut() = Some(computed.clone());
        computed
    }
}
