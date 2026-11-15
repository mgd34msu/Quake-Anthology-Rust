// SPDX-License-Identifier: GPL-2.0-or-later
//! Model match collision.
//! Port of `src/world/collision/q3/model.ts` bounds matching.

use quake_contracts::math::{bounds, Bounds, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct MatchModel {
    pub bounds: Bounds,
    pub capsule: bool,
}

impl MatchModel {
    pub fn box_model(bounds: Bounds) -> Self {
        Self {
            bounds,
            capsule: false,
        }
    }
    pub fn capsule_model(bounds: Bounds) -> Self {
        Self {
            bounds,
            capsule: true,
        }
    }

    pub fn contains(&self, point: Vec3) -> bool {
        point.x >= self.bounds.min.x
            && point.x <= self.bounds.max.x
            && point.y >= self.bounds.min.y
            && point.y <= self.bounds.max.y
            && point.z >= self.bounds.min.z
            && point.z <= self.bounds.max.z
    }
}

/// Trace fraction for a point segment vs the model AABB.
pub fn match_trace(model: &MatchModel, start: Vec3, end: Vec3) -> f32 {
    if model.contains(start) {
        return 0.0;
    }
    if model.contains(end) {
        return 1.0;
    }
    // Slab method per axis.
    let mut t_min = 0.0f32;
    let mut t_max = 1.0f32;
    for (start_component, end_component, min, max) in [
        (start.x, end.x, model.bounds.min.x, model.bounds.max.x),
        (start.y, end.y, model.bounds.min.y, model.bounds.max.y),
        (start.z, end.z, model.bounds.min.z, model.bounds.max.z),
    ] {
        let direction = end_component - start_component;
        if direction.abs() < 1e-9 {
            if start_component < min || start_component > max {
                return 1.0;
            }
            continue;
        }
        let mut t1 = (min - start_component) / direction;
        let mut t2 = (max - start_component) / direction;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        t_min = t_min.max(t1);
        t_max = t_max.min(t2);
        if t_min > t_max {
            return 1.0;
        }
    }
    t_min.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn hits_box_front() {
        let model =
            MatchModel::box_model(bounds(vec3(-10.0, -10.0, -10.0), vec3(10.0, 10.0, 10.0)));
        let fraction = match_trace(&model, vec3(20.0, 0.0, 0.0), vec3(-20.0, 0.0, 0.0));
        // Entry at x=10 is halfway.
        assert!((fraction - 0.25).abs() < 0.05);
    }

    #[test]
    fn misses_parallel() {
        let model =
            MatchModel::box_model(bounds(vec3(-10.0, -10.0, -10.0), vec3(10.0, 10.0, 10.0)));
        let fraction = match_trace(&model, vec3(20.0, 20.0, 0.0), vec3(20.0, -20.0, 0.0));
        assert_eq!(fraction, 1.0);
    }
}
