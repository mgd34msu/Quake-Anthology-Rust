// SPDX-License-Identifier: GPL-2.0-or-later
//! Slide move with bump count.
//! Port of `src/movement/q3/slide-move.ts` (PM_SlideMove subset).

use quake_contracts::math::Vec3;

use crate::walk::clip_velocity;
use quake_core::math::length3;

pub const MAX_BUMPS: usize = 4;

/// Slides `velocity` along `normal`, returning the clipped result.
/// Mirrors `clipVelocity` with the Q3 overbounce (1.001).
pub fn slide_clip(velocity: Vec3, normal: Vec3) -> Vec3 {
    clip_velocity(velocity, normal, 1.001)
}

/// Walks velocity into a set of plane normals, bumping up to four times.
/// Returns (final velocity, bump count).
pub fn slide_move(velocity: Vec3, normals: &[Vec3], max_bumps: usize) -> (Vec3, usize) {
    let mut current = velocity;
    let mut bumps = 0usize;
    let mut index = 0usize;
    while bumps < max_bumps && index < normals.len() {
        let before = length3(current);
        current = slide_clip(current, normals[index]);
        if (length3(current) - before).abs() > 0.001 {
            bumps += 1;
        }
        index += 1;
        if length3(current) < 0.5 {
            break;
        }
    }
    (current, bumps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn slides_into_floor() {
        let velocity = vec3(10.0, 0.0, -10.0);
        let (slid, bumps) = slide_move(velocity, &[vec3(0.0, 0.0, 1.0)], MAX_BUMPS);
        assert!(bumps >= 1);
        assert!(slid.z.abs() < 0.5 || slid.z == 0.0);
    }

    #[test]
    fn empty_normals_noop() {
        let velocity = vec3(1.0, 2.0, 3.0);
        let (slid, bumps) = slide_move(velocity, &[], MAX_BUMPS);
        assert_eq!(slid, velocity);
        assert_eq!(bumps, 0);
    }
}
