// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 pusher movement kernels.
//! Port of the pure halves of `src/movement/q1/pusher.ts`:
//! `overlap`/`rider` classification, the zero-displacement fast
//! path, and the solid/corpse collapse shape. The
//! service-driven transaction (`pushQ1Pusher`/`moveQ1Pusher`/
//! `stepQ1Pusher`) stays host-bound with the world services.

use quake_contracts::math::{Bounds, Vec3};

/// `overlap` in `movement/q1/pusher.ts`.
pub fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x < b.max.x
        && a.min.y < b.max.y
        && a.min.z < b.max.z
        && a.max.x > b.min.x
        && a.max.y > b.min.y
        && a.max.z > b.min.z
}

/// `rider` in `movement/q1/pusher.ts`: an on-ground actor whose
/// ground is the pusher.
pub fn rider(onground: bool, ground_actor: Option<&str>, pusher: &str) -> bool {
    onground && ground_actor == Some(pusher)
}

/// Zero-displacement fast path (`pushQ1Pusher`): only local time
/// advances.
pub fn is_stationary(displacement: Vec3, angular: Vec3) -> bool {
    displacement.x == 0.0
        && displacement.y == 0.0
        && displacement.z == 0.0
        && angular.x == 0.0
        && angular.y == 0.0
        && angular.z == 0.0
}

/// `Q1_MOVE_*` ids in `movement/q1/types.ts`.
pub const Q1_MOVE_NONE: i32 = 0;
/// `Q1_MOVE_PUSH`.
pub const Q1_MOVE_PUSH: i32 = 1;
/// `Q1_MOVE_WALK`.
pub const Q1_MOVE_WALK: i32 = 2;
/// `Q1_MOVE_NOCLIP`.
pub const Q1_MOVE_NOCLIP: i32 = 3;
/// `Q1_FLAG_ONGROUND`.
pub const Q1_FLAG_ONGROUND: i32 = 1;

/// Whether a mover type is skipped by the pusher sweep.
pub fn move_type_skipped(move_type: i32) -> bool {
    move_type == Q1_MOVE_PUSH || move_type == Q1_MOVE_NONE || move_type == Q1_MOVE_NOCLIP
}

/// Collapsed bounds for not/trigger/corpse solids: `min = max =
/// (0, 0, bounds.min.z)`.
pub fn collapse_bounds(bounds: &Bounds) -> Bounds {
    let minimum = Vec3 {
        x: 0.0,
        y: 0.0,
        z: bounds.min.z,
    };
    Bounds {
        min: minimum,
        max: minimum,
    }
}

/// Whether the solid must collapse after a successful push.
pub fn must_collapse(solid: &str) -> bool {
    solid == "not" || solid == "trigger" || solid == "corpse"
}

/// Native Q1 pusher source merge: physical plus source ltime,
/// think time, and flags.
pub fn merge_native_pusher(
    physical: Option<(f64, f64, i32)>,
    source: Option<(f64, f64, i32)>,
) -> Option<(f64, f64, i32)> {
    match (physical, source) {
        (Some(value), Some(source_value)) => Some(source_value),
        (Some(value), None) => Some(value),
        _ => None,
    }
}

/// Whether the merge writes back to the source.
pub fn merge_writes(physical_present: bool) -> bool {
    physical_present
}

/// Rotating-pusher displacement: delta plus the rotated offset
/// difference (`pushQ1Pusher` rotating arm). `forward`/`right`/`up`
/// are the negated-angle axes from `m.angles`.
pub fn rotating_displacement(
    entity_origin: Vec3,
    delta: Vec3,
    pusher_origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
) -> Vec3 {
    let offset = Vec3 {
        x: entity_origin.x + delta.x - pusher_origin.x,
        y: entity_origin.y + delta.y - pusher_origin.y,
        z: entity_origin.z + delta.z - pusher_origin.z,
    };
    let dot = |a: Vec3, b: Vec3| a.x * b.x + a.y * b.y + a.z * b.z;
    let rotated = Vec3 {
        x: dot(offset, forward),
        y: -dot(offset, right),
        z: dot(offset, up),
    };
    Vec3 {
        x: delta.x + (rotated.x - offset.x),
        y: delta.y + (rotated.y - offset.y),
        z: delta.z + (rotated.z - offset.z),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_and_classify() {
        let a = Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
        };
        let b = Bounds {
            min: Vec3 { x: 0.5, y: 0.5, z: 0.5 },
            max: Vec3 { x: 2.0, y: 2.0, z: 2.0 },
        };
        assert!(overlap(&a, &b));
        assert!(rider(true, Some("a"), "a"));
        assert!(!rider(false, Some("a"), "a"));
        assert!(!rider(true, None, "a"));
        assert!(move_type_skipped(Q1_MOVE_PUSH));
        assert!(!move_type_skipped(Q1_MOVE_WALK));
    }

    #[test]
    fn collapse() {
        let bounds = Bounds {
            min: Vec3 { x: 1.0, y: 2.0, z: 42.0 },
            max: Vec3 { x: 3.0, y: 4.0, z: 50.0 },
        };
        let collapsed = collapse_bounds(&bounds);
        assert_eq!(collapsed.min.z, 42.0);
        assert_eq!(collapsed.min, collapsed.max);
        assert!(must_collapse("corpse"));
        assert!(!must_collapse("bbox"));
        assert_eq!(merge_native_pusher(Some((1.0, 2.0, 3)), Some((4.0, 5.0, 6))), Some((4.0, 5.0, 6)));
        assert_eq!(merge_native_pusher(Some((1.0, 2.0, 3)), None), Some((1.0, 2.0, 3)));
        assert_eq!(merge_native_pusher(None, Some((4.0, 5.0, 6))), None);
        assert!(merge_writes(true));
        assert!(!merge_writes(false));
    }

    #[test]
    fn stationary() {
        assert!(is_stationary(Vec3 { x: 0.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: 0.0 }));
        assert!(!is_stationary(Vec3 { x: 1.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: 0.0 }));
    }

    #[test]
    fn rotating() {
        let displacement = rotating_displacement(
            Vec3 { x: 10.0, y: 0.0, z: 0.0 },
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            Vec3 { x: -1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 1.0 },
        );
        // offset (11,0,0) -> rotated (0,-(-11)?): forward·o = 0,
        // right·o = -11, so y' = 11 -> displacement y = 11 - 0 = 11.
        assert_eq!(displacement.y, 11.0);
    }
}
