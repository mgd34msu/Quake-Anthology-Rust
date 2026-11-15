// SPDX-License-Identifier: GPL-2.0-or-later
//! MD5 shadow envelope bounds (port of `src/render/scene/models/shadow-bounds.ts`).
//! The TS `WeakMap` mesh cache is not staged; the envelope is recomputed per
//! call, which is behaviorally identical.
use crate::shadows::ShadowSphere;
use crate::transform::ModelTransform;
use quake_contracts::math::Vec3;
use quake_formats::md5::{Md5Mesh, SkeletonJointPose};
use quake_formats::quaternion::{rotate_quaternion_axis, Vec3f64, Vec4f64};

const ROUNDOFF: f64 = 2.384185791015625e-7;
const UNDERFLOW: f64 = 1e-30;
const MAXIMUM: f64 = 1e30;

fn length(v: Vec3f64) -> f64 {
    v.x.hypot(v.y).hypot(v.z)
}

fn bounded(value: f64) -> bool {
    value.is_finite() && value >= 0.0 && value <= MAXIMUM
}

fn dot(a: Vec3f64, b: Vec3f64) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn v64(v: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: v.x as f64,
        y: v.y as f64,
        z: v.z as f64,
    }
}

struct WeightEnvelope {
    joints: Vec<(i64, f64)>,
    bias_sum: f64,
    count: i64,
}

fn weights(mesh: &Md5Mesh) -> Option<WeightEnvelope> {
    let mut joints: Vec<(i64, f64)> = Vec::new();
    let mut bias_sum: f64 = 0.0;
    let mut count: i64 = 0;
    for vertex in &mesh.vertices {
        if vertex.weights.count < 0 || vertex.weights.count > 4096 || vertex.weights.first < 0 {
            return None;
        }
        count = count.max(vertex.weights.count);
        let mut sum: f64 = 0.0;
        for i in 0..vertex.weights.count {
            let weight = mesh.weights.get((vertex.weights.first + i) as usize)?;
            if weight.joint < 0 {
                return None;
            }
            let radius = length(weight.position);
            sum += weight.bias.abs();
            if !bounded(radius) || !bounded(sum) {
                return None;
            }
            let entry = joints.iter_mut().find(|(j, _)| *j == weight.joint);
            match entry {
                Some((_, r)) => *r = r.max(radius),
                None => joints.push((weight.joint, radius)),
            }
        }
        bias_sum = bias_sum.max(sum);
    }
    Some(WeightEnvelope {
        joints,
        bias_sum: bias_sum * (1.0 + ROUNDOFF),
        count,
    })
}

fn operator_norm(columns: [Vec3f64; 3]) -> f64 {
    let (a, b, c) = (columns[0], columns[1], columns[2]);
    let ab = dot(a, b).abs();
    let ac = dot(a, c).abs();
    let bc = dot(b, c).abs();
    (dot(a, a) + ab + ac)
        .max(dot(b, b) + ab + bc)
        .max(dot(c, c) + ac + bc)
        .sqrt()
        * (1.0 + ROUNDOFF)
}

/// `md5ShadowEnvelope` in `render/scene/models/shadow-bounds.ts`.
pub fn md5_shadow_envelope(
    meshes: &[Md5Mesh],
    joints: &[SkeletonJointPose],
    transform: &ModelTransform,
) -> Option<ShadowSphere> {
    let mut radius: f64 = 0.0;
    for mesh in meshes {
        let metadata = weights(mesh)?;
        let mut point_radius: f64 = 0.0;
        for (index, weight_radius) in &metadata.joints {
            let joint = joints.get(*index as usize)?;
            if !bounded(joint.scale.abs()) {
                return None;
            }
            let unit = [
                Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            ];
            let rotation: [Vec3f64; 3] = [
                rotate_quaternion_axis(&joint.orientation, unit[0]),
                rotate_quaternion_axis(&joint.orientation, unit[1]),
                rotate_quaternion_axis(&joint.orientation, unit[2]),
            ];
            let norm = operator_norm(rotation);
            let position = length(joint.position);
            let rotated = norm * weight_radius * (1.0 + ROUNDOFF) + UNDERFLOW;
            let point = (position + joint.scale.abs() * rotated) * (1.0 + ROUNDOFF) + UNDERFLOW;
            if ![norm, position, rotated, point].iter().all(|v| bounded(*v)) {
                return None;
            }
            point_radius = point_radius.max(point);
        }
        let accumulated = (metadata.bias_sum * point_radius + metadata.count as f64 * UNDERFLOW)
            * (1.0 + ROUNDOFF).powi(metadata.count as i32);
        if !bounded(accumulated) {
            return None;
        }
        radius = radius.max(accumulated);
    }
    let scale_norm_bound = [
        transform.scale.x.abs() as f64,
        transform.scale.y.abs() as f64,
        transform.scale.z.abs() as f64,
        radius * transform.scale.x.abs() as f64,
        radius * transform.scale.y.abs() as f64,
        radius * transform.scale.z.abs() as f64,
    ];
    let axis_lengths = [
        length(v64(transform.axis.forward)),
        length(v64(transform.axis.left)),
        length(v64(transform.axis.up)),
    ];
    if !scale_norm_bound
        .iter()
        .chain(axis_lengths.iter())
        .all(|v| bounded(*v))
    {
        return None;
    }
    let scale = |axis: Vec3, s: f32| Vec3f64 {
        x: axis.x as f64 * s as f64,
        y: axis.y as f64 * s as f64,
        z: axis.z as f64 * s as f64,
    };
    let columns: [Vec3f64; 3] = [
        scale(transform.axis.forward, transform.scale.x),
        scale(transform.axis.left, transform.scale.y),
        scale(transform.axis.up, transform.scale.z),
    ];
    let norm = operator_norm(columns);
    let frobenius = length(columns[0])
        .hypot(length(columns[1]))
        .hypot(length(columns[2]));
    let origin = length(v64(transform.origin));
    let transformed = norm * radius;
    let products = frobenius * radius;
    if ![norm, frobenius, origin, transformed, products]
        .iter()
        .all(|v| bounded(*v))
    {
        return None;
    }
    let world_radius = transformed + 32.0 * ROUNDOFF * (products + origin) + UNDERFLOW;
    if bounded(world_radius) {
        Some(ShadowSphere {
            origin: transform.origin,
            radius: world_radius.max(64.0),
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
