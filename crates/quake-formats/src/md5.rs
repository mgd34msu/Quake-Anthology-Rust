// SPDX-License-Identifier: GPL-2.0-or-later
//! MD5 v10 mesh, animation, scales and skinning adapted from the Q1/Q2
//! rerelease ports and q2repro refresh/models.c and mesh.c.
//! Port of `src/formats/q3-model/md5.ts`.

use crate::q3_model_text::{indexed_records, ModelTextError, ModelTokens, ModelVector};
use crate::quaternion::{
    conjugate_quaternion, md5_quaternion, multiply_quaternion, normalize_quaternion,
    quaternion_rotation_rows, rotate_quaternion, rotate_quaternion_rows, slerp_quaternion,
    QuaternionRotationRows, Vec3f64, Vec4f64,
};
use quake_core::math::BoundsOut as Bounds2;
use std::collections::HashMap;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `Md5Joint` in `contracts/scene.ts` (as read by `parseMd5Mesh`).
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Joint {
    pub name: String,
    pub parent: i64,
    pub scale_positions: bool,
}

/// `SkeletonJointPose` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonJointPose {
    pub position: Vec3f64,
    pub orientation: Vec4f64,
    pub scale: f64,
}

/// Model vertex (parsed; normals assigned by `computeNormals`).
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Vertex {
    pub tex_coord: ModelVector,
    pub weights: ModelWeights,
    pub normal: Vec3f64,
}

/// vertex weight range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelWeights {
    pub first: i64,
    pub count: i64,
}

/// MD5 mesh weight.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Weight {
    pub joint: i64,
    pub bias: f64,
    pub position: Vec3f64,
}

/// `Md5Mesh` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Mesh {
    pub shader: String,
    pub vertices: Vec<Md5Vertex>,
    pub indices: Vec<i64>,
    pub weights: Vec<Md5Weight>,
}

/// `Md5MeshFile` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5MeshFile {
    pub source: String,
    pub command_line: String,
    pub joints: Vec<Md5Joint>,
    /// Mesh joint positions are already in model space.
    pub bind_pose: Vec<SkeletonJointPose>,
    pub meshes: Vec<Md5Mesh>,
}

/// `Md5HierarchyJoint` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5HierarchyJoint {
    pub name: String,
    pub parent: i64,
    pub flags: i64,
    pub start_index: i64,
    pub scale_positions: bool,
}

/// `Md5AnimationFrame` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5AnimationFrame {
    pub bounds: Bounds2,
    pub components: Vec<f64>,
    pub local_joints: Vec<SkeletonJointPose>,
    pub joints: Vec<SkeletonJointPose>,
}

/// `Md5Animation` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Animation {
    pub source: String,
    pub command_line: String,
    pub frame_rate: i64,
    pub hierarchy: Vec<Md5HierarchyJoint>,
    pub base_frame: Vec<SkeletonJointPose>,
    pub frames: Vec<Md5AnimationFrame>,
    pub scale_source: Option<String>,
    pub diagnostics: Vec<String>,
}

/// `DecodedMd5Model` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedMd5Model {
    pub mesh_source: String,
    pub mesh_command_line: String,
    pub mesh_joints: Vec<Md5Joint>,
    pub bind_pose: Vec<SkeletonJointPose>,
    pub animation: Md5Animation,
}

/// `Md5ScaleSource` in `formats/q3-model/md5.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5ScaleSource {
    pub source: String,
    pub text: String,
}

fn vec3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(x),
        y: fround(y),
        z: fround(z),
    }
}

fn add3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x + b.x),
        y: fround(a.y + b.y),
        z: fround(a.z + b.z),
    }
}

fn scale3(value: Vec3f64, scale: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * scale),
        y: fround(value.y * scale),
        z: fround(value.z * scale),
    }
}

fn header(tokens: &mut ModelTokens) -> Result<String, ModelTextError> {
    tokens.expect("MD5Version")?;
    tokens.expect("10")?;
    tokens.expect("commandline")?;
    tokens.token()
}

fn tokens_vec3(tokens: &mut ModelTokens) -> Result<Vec3f64, ModelTextError> {
    let position = tokens.vector()?;
    Ok(Vec3f64 {
        x: position.x,
        y: position.y,
        z: position.z,
    })
}

fn read_mesh(
    tokens: &mut ModelTokens,
    joints: &[SkeletonJointPose],
) -> Result<Md5Mesh, ModelTextError> {
    tokens.expect("mesh")?;
    tokens.expect("{")?;
    tokens.expect("shader")?;
    let shader = tokens.token()?;
    tokens.expect("numverts")?;
    let vertex_count = tokens.integer(0, 65535)?;
    let vertices: Vec<Md5Vertex> = indexed_records(
        tokens,
        vertex_count as usize,
        "vert",
        &mut |tokens: &mut ModelTokens| {
            tokens.expect("(")?;
            let tex_coord = ModelVector {
                x: tokens.float()?,
                y: tokens.float()?,
                z: 0.0,
            };
            tokens.expect(")")?;
            Ok(Md5Vertex {
                tex_coord,
                weights: ModelWeights {
                    first: tokens.integer(0, i64::MAX)?,
                    count: tokens.integer(0, i64::MAX)?,
                },
                normal: vec3(0.0, 0.0, 0.0),
            })
        },
    )?;
    tokens.expect("numtris")?;
    let triangle_count = tokens.integer(0, 65535)?;
    let triangles = indexed_records(
        tokens,
        triangle_count as usize,
        "tri",
        &mut |tokens: &mut ModelTokens| {
            Ok((
                tokens.integer(0, vertex_count - 1)?,
                tokens.integer(0, vertex_count - 1)?,
                tokens.integer(0, vertex_count - 1)?,
            ))
        },
    )?;
    tokens.expect("numweights")?;
    let weight_count = tokens.integer(0, 1048576)?;
    let weights = indexed_records(
        tokens,
        weight_count as usize,
        "weight",
        &mut |tokens: &mut ModelTokens| {
            let joint = tokens.integer(0, joints.len() as i64 - 1)?;
            let bias = tokens.float()?;
            if bias < 0.0 || bias > 1.0 {
                return Err(tokens.fail(format!("weight bias {bias} outside 0..1")));
            }
            Ok(Md5Weight {
                joint,
                bias,
                position: tokens_vec3(tokens)?,
            })
        },
    )?;
    tokens.expect("}")?;
    for vertex in &vertices {
        if vertex.weights.first > weight_count - vertex.weights.count {
            return Err(tokens.fail("vertex weight range exceeds mesh weights"));
        }
    }
    let mut mesh = Md5Mesh {
        shader,
        vertices,
        indices: triangles
            .iter()
            .flat_map(|tri| [tri.0, tri.1, tri.2])
            .collect(),
        weights,
    };
    mesh.vertices = compute_normals(&mesh, joints);
    Ok(mesh)
}

/// `parseMd5Mesh` in `formats/q3-model/md5.ts`.
pub fn parse_md5_mesh(text: &str, source: &str) -> Result<Md5MeshFile, ModelTextError> {
    let mut tokens = ModelTokens::new(text, source);
    let command_line = header(&mut tokens)?;
    tokens.expect("numJoints")?;
    let joint_count = tokens.integer(1, 256)?;
    tokens.expect("numMeshes")?;
    let mesh_count = tokens.integer(1, 32)?;
    tokens.expect("joints")?;
    tokens.expect("{")?;
    let mut joints: Vec<Md5Joint> = Vec::new();
    let mut bind_pose: Vec<SkeletonJointPose> = Vec::new();
    for _ in 0..joint_count {
        // Mesh parent order is metadata; model-space bind joints need no
        // hierarchy traversal.
        joints.push(Md5Joint {
            name: tokens.token()?,
            parent: tokens.integer(-1, joint_count - 1)?,
            scale_positions: false,
        });
        bind_pose.push(SkeletonJointPose {
            position: tokens_vec3(&mut tokens)?,
            orientation: md5_quaternion(tokens_vec3(&mut tokens)?),
            scale: 1.0,
        });
    }
    tokens.expect("}")?;
    let mut meshes: Vec<Md5Mesh> = Vec::new();
    for _ in 0..mesh_count {
        meshes.push(read_mesh(&mut tokens, &bind_pose)?);
    }
    tokens.end()?;
    Ok(Md5MeshFile {
        source: source.to_string(),
        command_line,
        joints,
        bind_pose,
        meshes,
    })
}

fn vector_normal(value: Vec3f64) -> Vec3f64 {
    let length = (value.x * value.x + value.y * value.y + value.z * value.z).sqrt();
    if length == 0.0 {
        value
    } else {
        scale3(value, 1.0 / length)
    }
}

fn compute_normals(mesh: &Md5Mesh, bind_pose: &[SkeletonJointPose]) -> Vec<Md5Vertex> {
    let mut positions: Vec<Vec3f64> = Vec::new();
    for vertex in &mesh.vertices {
        let mut position = vec3(0.0, 0.0, 0.0);
        for i in 0..vertex.weights.count as usize {
            let weight = mesh.weights[(vertex.weights.first as usize) + i].clone();
            let joint = bind_pose[weight.joint as usize].clone();
            let rotated = rotate_quaternion(joint.orientation, weight.position);
            let world = add3(joint.position, rotated);
            position = vec3(
                position.x + world.x * weight.bias,
                position.y + world.y * weight.bias,
                position.z + world.z * weight.bias,
            );
        }
        positions.push(position);
    }
    let mut normals: HashMap<String, Vec3f64> = HashMap::new();
    let key = |p: &Vec3f64| format!("{}|{}|{}", p.x, p.y, p.z);
    for index in (0..mesh.indices.len()).step_by(3) {
        let a = positions[mesh.indices[index] as usize];
        let b = positions[mesh.indices[index + 1] as usize];
        let c = positions[mesh.indices[index + 2] as usize];
        let d1 = vector_normal(vec3(c.x - a.x, c.y - a.y, c.z - a.z));
        let d2 = vector_normal(vec3(b.x - a.x, b.y - a.y, b.z - a.z));
        let normal = vector_normal(vec3(
            d1.y * d2.z - d1.z * d2.y,
            d1.z * d2.x - d1.x * d2.z,
            d1.x * d2.y - d1.y * d2.x,
        ));
        let cosine = (d1.x * d2.x + d1.y * d2.y + d1.z * d2.z).clamp(-1.0, 1.0);
        let angle = cosine.acos();
        let weighted = scale3(normal, angle);
        for position in [a, b, c] {
            normals.insert(
                key(&position),
                add3(
                    normals.get(&key(&position)).copied().unwrap_or_default(),
                    weighted,
                ),
            );
        }
    }
    for normal in normals.values_mut() {
        *normal = vector_normal(*normal);
    }
    mesh.vertices
        .iter()
        .enumerate()
        .map(|(index, vertex)| {
            let mut normal = vec3(0.0, 0.0, 0.0);
            let world_normal = normals
                .get(&key(&positions[index]))
                .copied()
                .unwrap_or_default();
            for i in 0..vertex.weights.count as usize {
                let weight = mesh.weights[(vertex.weights.first as usize) + i].clone();
                let joint = bind_pose[weight.joint as usize].clone();
                let local =
                    rotate_quaternion(conjugate_quaternion(joint.orientation), world_normal);
                normal = vec3(
                    normal.x + weight.bias * local.x,
                    normal.y + weight.bias * local.y,
                    normal.z + weight.bias * local.z,
                );
            }
            Md5Vertex {
                tex_coord: vertex.tex_coord,
                weights: vertex.weights,
                normal,
            }
        })
        .collect()
}

fn object_entries(value: &serde_json::Value) -> Option<Vec<(String, serde_json::Value)>> {
    match value {
        serde_json::Value::Object(map) => Some(
            map.iter()
                .map(|(key, entry)| (key.clone(), entry.clone()))
                .collect(),
        ),
        _ => None,
    }
}

/// Optional scale failures are diagnostics, matching q2repro's fallback to
/// unit scales (`parseScales` in `formats/q3-model/md5.ts`).
pub fn parse_scales(
    source: Option<&Md5ScaleSource>,
    hierarchy: &[Md5HierarchyJoint],
    frame_count: i64,
) -> (Vec<Md5HierarchyJoint>, HashMap<i64, f64>, Vec<String>) {
    let _scales: HashMap<i64, f64> = HashMap::new();
    let mut result = (hierarchy.to_vec(), HashMap::new(), Vec::new());
    if let Some(source) = source {
        let text = source.text.trim_end_matches('\0').to_string();
        let root: serde_json::Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => serde_json::Value::Null,
        };
        if let Some(entries) = object_entries(&root) {
            result.1 = HashMap::new();
            let joint_names: Vec<String> =
                hierarchy.iter().map(|joint| joint.name.clone()).collect();
            for (name, entry) in entries {
                let joint = match joint_names.iter().position(|value| *value == name) {
                    Some(index) => index as i64,
                    None => {
                        result
                            .2
                            .push(format!("{}: No such joint {}", source.source, name));
                        continue;
                    }
                };
                let values = object_entries(&entry);
                if values.is_none() {
                    result.2.push(format!(
                        "{}: Invalid scale entry for {}",
                        source.source, name
                    ));
                    continue;
                }
                let scale_positions = false;
                for (key, value) in values.unwrap() {
                    if key == "scale_positions" {
                        if value == serde_json::Value::Bool(true) {
                            result.0[joint as usize].scale_positions = true;
                        }
                    } else if let serde_json::Value::Number(number) = value {
                        let frame = key.parse::<i64>().unwrap_or(i64::MIN);
                        let parsed = number.as_f64().unwrap_or(f64::NAN);
                        let rounded = (parsed as f32) as f64;
                        if !key.is_empty()
                            && frame.to_string() == key
                            && (0..frame_count).contains(&frame)
                            && rounded.is_finite()
                        {
                            result
                                .1
                                .insert(frame * hierarchy.len() as i64 + joint, rounded);
                        } else {
                            result.2.push(format!(
                                "{}: Invalid frame scale {name}/{key}",
                                source.source
                            ));
                        }
                    } else {
                        result.2.push(format!(
                            "{}: Invalid frame scale {name}/{key}",
                            source.source
                        ));
                    }
                }
                let _ = scale_positions;
            }
        } else {
            result
                .2
                .push(format!("{}: Invalid JSON scale object", source.source));
        }
    }
    result
}

/// `parseMd5Anim` in `formats/q3-model/md5.ts`.
pub fn parse_md5_anim(
    text: &str,
    source: &str,
    scale_source: Option<&Md5ScaleSource>,
) -> Result<Md5Animation, ModelTextError> {
    let mut tokens = ModelTokens::new(text, source);
    let command_line = header(&mut tokens)?;
    tokens.expect("numFrames")?;
    let frame_count = tokens.integer(1, 65535)?;
    tokens.expect("numJoints")?;
    let joint_count = tokens.integer(1, 256)?;
    tokens.expect("frameRate")?;
    let frame_rate = tokens.integer(1, 1000)?;
    tokens.expect("numAnimatedComponents")?;
    let component_count = tokens.integer(0, joint_count * 6)?;
    // Each frame expands into per-joint pose objects, so bound the expansion
    // by the input and by an absolute budget.
    if frame_count * joint_count > (500_000i64).min((text.len() as i64).max(4096)) {
        return Err(tokens.fail("animation expands far beyond its data"));
    }
    tokens.expect("hierarchy")?;
    tokens.expect("{")?;
    let mut raw_hierarchy: Vec<Md5HierarchyJoint> = Vec::new();
    for i in 0..joint_count {
        let name = tokens.token()?;
        let parent = tokens.integer(-1, i - 1)?;
        let flags = tokens.integer(0, 63)?;
        let start_index = tokens.integer(0, component_count)?;
        let mut count = 0;
        for bit in 0..6 {
            if (flags & (1 << bit)) != 0 {
                count += 1;
            }
        }
        if start_index + count > component_count {
            return Err(tokens.fail("animated joint components exceed frame"));
        }
        raw_hierarchy.push(Md5HierarchyJoint {
            name,
            parent,
            flags,
            start_index,
            scale_positions: false,
        });
    }
    tokens.expect("}")?;
    tokens.expect("bounds")?;
    tokens.expect("{")?;
    let mut bounds: Vec<Bounds2> = Vec::new();
    for _ in 0..frame_count {
        bounds.push(Bounds2 {
            min: tokens_vec3contracts(&mut tokens)?,
            max: tokens_vec3contracts(&mut tokens)?,
        });
    }
    tokens.expect("}")?;
    tokens.expect("baseframe")?;
    tokens.expect("{")?;
    let mut base_frame: Vec<SkeletonJointPose> = Vec::new();
    for _ in 0..joint_count {
        base_frame.push(SkeletonJointPose {
            position: tokens_vec3(&mut tokens)?,
            orientation: md5_quaternion(tokens_vec3(&mut tokens)?),
            scale: 1.0,
        });
    }
    tokens.expect("}")?;
    let (hierarchy, scales, diagnostics) = parse_scales(scale_source, &raw_hierarchy, frame_count);
    let raw_frames: Vec<Vec<f64>> = indexed_records(
        &mut tokens,
        frame_count as usize,
        "frame",
        &mut |tokens: &mut ModelTokens| {
            tokens.expect("{")?;
            let mut components: Vec<f64> = Vec::new();
            for _ in 0..component_count {
                components.push(tokens.float()?);
            }
            tokens.expect("}")?;
            Ok(components)
        },
    )?;
    tokens.end()?;
    let frames: Vec<Md5AnimationFrame> = raw_frames
        .into_iter()
        .enumerate()
        .map(|(frame, components)| {
            let mut local_joints: Vec<SkeletonJointPose> = Vec::new();
            let mut joints: Vec<SkeletonJointPose> = Vec::new();
            for (i, info) in hierarchy.iter().enumerate() {
                let base = base_frame[i].clone();
                let mut component = info.start_index;
                let animated = |bit: i64, fallback: f64, component: &mut i64| -> f64 {
                    if (info.flags & bit) == 0 {
                        fallback
                    } else {
                        let value = components[*component as usize];
                        *component += 1;
                        value
                    }
                };
                let position = vec3(
                    animated(1, base.position.x, &mut component),
                    animated(2, base.position.y, &mut component),
                    animated(4, base.position.z, &mut component),
                );
                let orientation = md5_quaternion(vec3(
                    animated(8, base.orientation.x, &mut component),
                    animated(16, base.orientation.y, &mut component),
                    animated(32, base.orientation.z, &mut component),
                ));
                let scale = *scales
                    .get(&(frame as i64 * hierarchy.len() as i64 + i as i64))
                    .unwrap_or(&1.0);
                local_joints.push(SkeletonJointPose {
                    position,
                    orientation,
                    scale,
                });
                let scaled_position = if info.scale_positions {
                    scale3(position, scale)
                } else {
                    position
                };
                if info.parent < 0 {
                    joints.push(SkeletonJointPose {
                        position: scaled_position,
                        orientation,
                        scale,
                    });
                } else {
                    let parent = joints[info.parent as usize].clone();
                    joints.push(SkeletonJointPose {
                        position: add3(
                            parent.position,
                            rotate_quaternion(parent.orientation, scaled_position),
                        ),
                        orientation: normalize_quaternion(multiply_quaternion(
                            parent.orientation,
                            orientation,
                        )),
                        scale,
                    });
                }
            }
            Md5AnimationFrame {
                bounds: bounds[frame],
                components,
                local_joints,
                joints,
            }
        })
        .collect();
    Ok(Md5Animation {
        source: source.to_string(),
        command_line,
        frame_rate,
        hierarchy,
        base_frame,
        frames,
        scale_source: scale_source.map(|source| source.source.clone()),
        diagnostics,
    })
}

fn tokens_vec3contracts(
    tokens: &mut ModelTokens,
) -> Result<quake_core::math::Vec3Out, ModelTextError> {
    let position = tokens.vector()?;
    Ok(quake_core::math::Vec3Out {
        x: position.x as f32,
        y: position.y as f32,
        z: position.z as f32,
    })
}

/// `createMd5Model` in `formats/q3-model/md5.ts`.
pub fn create_md5_model(
    mesh: Md5MeshFile,
    animation: Md5Animation,
) -> Result<DecodedMd5Model, String> {
    if mesh.joints.len() != animation.hierarchy.len() {
        return Err(format!(
            "{}: mesh and animation joint counts differ",
            mesh.source
        ));
    }
    Ok(DecodedMd5Model {
        mesh_source: mesh.source.clone(),
        mesh_command_line: mesh.command_line.clone(),
        mesh_joints: mesh.joints.clone(),
        bind_pose: mesh.bind_pose.clone(),
        animation: animation.clone(),
    })
}

/// Interpolate positions and orientations directly from a borrowed frame slice
/// (zero-copy over cached pose slices).
pub fn sample_md5_pose_slice(
    frames: &[Vec<SkeletonJointPose>],
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
) -> Result<Vec<SkeletonJointPose>, String> {
    if frame < 0 || previous_frame < 0 || !back_lerp.is_finite() || frames.is_empty() {
        return Err("Invalid MD5 frame selection".to_string());
    }
    let current = &frames[(frame % frames.len() as i64) as usize];
    if back_lerp == 0.0 || frame == previous_frame {
        return Ok(current.clone());
    }
    let previous = &frames[(previous_frame % frames.len() as i64) as usize];
    Ok(current
        .iter()
        .enumerate()
        .map(|(index, joint)| {
            let old = &previous[index];
            SkeletonJointPose {
                position: vec3(
                    old.position.x * back_lerp + joint.position.x * (1.0 - back_lerp),
                    old.position.y * back_lerp + joint.position.y * (1.0 - back_lerp),
                    old.position.z * back_lerp + joint.position.z * (1.0 - back_lerp),
                ),
                orientation: slerp_quaternion(&old.orientation, &joint.orientation, back_lerp),
                scale: joint.scale,
            }
        })
        .collect())
}

/// Interpolate positions and orientations; Q2 uses the new frame's scale
/// directly (`sampleMd5Pose` in `formats/q3-model/md5.ts`).
pub fn sample_md5_pose(
    model: &DecodedMd5Model,
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
) -> Result<Vec<SkeletonJointPose>, String> {
    if frame < 0 || previous_frame < 0 || !back_lerp.is_finite() {
        return Err("Invalid MD5 frame selection".to_string());
    }
    let frames = &model.animation.frames;
    let current = &frames[(frame % frames.len() as i64) as usize].joints;
    if back_lerp == 0.0 || frame == previous_frame {
        return Ok(current.clone());
    }
    let previous = &frames[(previous_frame % frames.len() as i64) as usize].joints;
    Ok(current
        .iter()
        .enumerate()
        .map(|(index, joint)| {
            let old = &previous[index];
            SkeletonJointPose {
                position: vec3(
                    old.position.x * back_lerp + joint.position.x * (1.0 - back_lerp),
                    old.position.y * back_lerp + joint.position.y * (1.0 - back_lerp),
                    old.position.z * back_lerp + joint.position.z * (1.0 - back_lerp),
                ),
                orientation: slerp_quaternion(&old.orientation, &joint.orientation, back_lerp),
                scale: joint.scale,
            }
        })
        .collect())
}

/// Directly skin the mesh at joints with no additional frame
/// interpolation (`skinMd5Mesh` in `formats/q3-model/md5.ts`).
/// Uses a flat Vec indexed by `joint_index` instead of per-draw HashMap hashing.
pub fn skin_md5_mesh(mesh: &Md5Mesh, joints: &[SkeletonJointPose]) -> Vec<(Vec3f64, Vec3f64)> {
    let rotations: Vec<QuaternionRotationRows> = joints
        .iter()
        .map(|joint| quaternion_rotation_rows(&joint.orientation))
        .collect();
    mesh.vertices
        .iter()
        .map(|vertex| {
            let mut position = vec3(0.0, 0.0, 0.0);
            let mut normal = vec3(0.0, 0.0, 0.0);
            let first = vertex.weights.first as usize;
            let count = vertex.weights.count as usize;
            for weight in &mesh.weights[first..first + count] {
                let joint_index = weight.joint as usize;
                let joint = &joints[joint_index];
                let rows = &rotations[joint_index];
                let rotated = rotate_quaternion_rows(rows, weight.position);
                let point = vec3(
                    joint.position.x + joint.scale * rotated.x,
                    joint.position.y + joint.scale * rotated.y,
                    joint.position.z + joint.scale * rotated.z,
                );
                let direction = rotate_quaternion_rows(rows, vertex.normal);
                position = vec3(
                    position.x + weight.bias * point.x,
                    position.y + weight.bias * point.y,
                    position.z + weight.bias * point.z,
                );
                normal = vec3(
                    normal.x + weight.bias * direction.x,
                    normal.y + weight.bias * direction.y,
                    normal.z + weight.bias * direction.z,
                );
            }
            (position, normal)
        })
        .collect()
}
