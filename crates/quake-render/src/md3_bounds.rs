// SPDX-License-Identifier: GPL-2.0-or-later
//! MD3 world-space frame envelope (port of `src/render/scene/models/md3-bounds.ts`).
//! Decoded model positions are immutable; authored bounds remain the LOD/fog
//! authority. Bounds order the same binary32 operations used by
//! `interpolateMd3Frames`. The TS WeakMap cache is an implementation detail
//! and is not reproduced (envelopes recompute per call).

use crate::transform::{model_world_bounds, ModelTransform};
use quake_contracts::math::{Bounds, Vec3};
use quake_core::math::vec3;

/// One decoded surface frame: vertex positions and the texcoord count guard.
#[derive(Clone, Debug)]
pub struct Md3SurfaceFrame {
    pub positions: Vec<Vec3>,
    pub texcoord_count: usize,
}

/// Decoded Q3 mesh model surface frames (bounds-relevant subset).
#[derive(Clone, Debug)]
pub struct Md3Model {
    pub surfaces: Vec<Vec<Md3SurfaceFrame>>,
}

struct FrameEnvelope {
    bounds: Bounds,
    counts: Vec<usize>,
}

fn finite(bounds: &Bounds) -> bool {
    bounds.min.x.is_finite()
        && bounds.min.y.is_finite()
        && bounds.min.z.is_finite()
        && bounds.max.x.is_finite()
        && bounds.max.y.is_finite()
        && bounds.max.z.is_finite()
        && bounds.min.x <= bounds.max.x
        && bounds.min.y <= bounds.max.y
        && bounds.min.z <= bounds.max.z
}

fn empty_bounds() -> Bounds {
    Bounds {
        min: vec3(99999.0, 99999.0, 99999.0),
        max: vec3(-99999.0, -99999.0, -99999.0),
    }
}

fn add_point_to_bounds(bounds: &Bounds, point: Vec3) -> Bounds {
    Bounds {
        min: vec3(
            if point.x < bounds.min.x {
                point.x
            } else {
                bounds.min.x
            },
            if point.y < bounds.min.y {
                point.y
            } else {
                bounds.min.y
            },
            if point.z < bounds.min.z {
                point.z
            } else {
                bounds.min.z
            },
        ),
        max: vec3(
            if point.x > bounds.max.x {
                point.x
            } else {
                bounds.max.x
            },
            if point.y > bounds.max.y {
                point.y
            } else {
                bounds.max.y
            },
            if point.z > bounds.max.z {
                point.z
            } else {
                bounds.max.z
            },
        ),
    }
}

fn frame_envelope(model: &Md3Model, index: usize) -> Option<FrameEnvelope> {
    let mut bounds = empty_bounds();
    let mut counts = Vec::new();
    for surface in &model.surfaces {
        let frame = surface.get(index)?;
        if frame.positions.len() > frame.texcoord_count {
            return None;
        }
        counts.push(frame.positions.len());
        for point in &frame.positions {
            if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
                return None;
            }
            bounds = add_point_to_bounds(&bounds, *point);
        }
    }
    if finite(&bounds) {
        Some(FrameEnvelope { bounds, counts })
    } else {
        None
    }
}

fn f32_of(value: f32) -> f32 {
    value
}

/// `md3WorldEnvelope` in `render/scene/models/md3-bounds.ts`.
pub fn md3_world_envelope(
    model: &Md3Model,
    frame: usize,
    previous_frame: usize,
    back_lerp: f32,
    transform: &ModelTransform,
) -> Option<Bounds> {
    let current = frame_envelope(model, frame)?;
    if !back_lerp.is_finite() {
        return None;
    }
    let mut bounds = current.bounds;
    if back_lerp != 0.0 {
        let previous = frame_envelope(model, previous_frame)?;
        if current
            .counts
            .iter()
            .zip(previous.counts.iter())
            .any(|(count, previous_count)| count != previous_count)
        {
            return None;
        }
        let back = f32_of(back_lerp);
        let front = f32_of(1.0 - back);
        let old_scale = f32_of((1.0f32 / 64.0) * back);
        let new_scale = f32_of((1.0f32 / 64.0) * front);
        if !old_scale.is_finite() || !new_scale.is_finite() {
            return None;
        }
        let component = |old: f32, next: f32| -> f32 {
            f32_of(f32_of(f32_of(old * 64.0) * old_scale) + f32_of(f32_of(next * 64.0) * new_scale))
        };
        let (old_min, old_max) = if old_scale < 0.0 {
            (previous.bounds.max, previous.bounds.min)
        } else {
            (previous.bounds.min, previous.bounds.max)
        };
        let (new_min, new_max) = if new_scale < 0.0 {
            (current.bounds.max, current.bounds.min)
        } else {
            (current.bounds.min, current.bounds.max)
        };
        bounds = Bounds {
            min: vec3(
                component(old_min.x, new_min.x),
                component(old_min.y, new_min.y),
                component(old_min.z, new_min.z),
            ),
            max: vec3(
                component(old_max.x, new_max.x),
                component(old_max.y, new_max.y),
                component(old_max.z, new_max.z),
            ),
        };
    }
    if !finite(&bounds) {
        return None;
    }
    let world = model_world_bounds(transform, &bounds);
    if finite(&world) {
        Some(world)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
