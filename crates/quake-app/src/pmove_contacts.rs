// SPDX-License-Identifier: GPL-2.0-or-later
//! Native pmove contact helpers.
//! Port of `src/app/bootstrap/simulation/native-pmove-contacts.ts`
//! (`NativeSliceContact`, `NativePmoveTouch`, `WALKABLE_NORMAL_Z`,
//! `reportedGroundPlane`, `overlapPlane`, `pmoveTouchList`): reported
//! walkable ground planes, minimum-penetration contact planes, and
//! slot-deduplicated touch lists.
//!
//! The TS math shapes (`Vec3`, `Bounds`, `Plane`) and actor identity
//! (`ActorId`) come from `quake-contracts`, the Rust port of the same
//! `contracts/math.ts` / `contracts/identity.ts` family, so they are
//! re-exported here instead of duplicated.

pub use quake_contracts::math::{Bounds, Plane, Vec3};

/// `NativeSliceContact`: one reported slice contact (actor may be absent).
#[derive(Clone, Debug, PartialEq)]
pub struct SliceContact {
    pub actor: Option<String>,
    pub plane: Option<Plane>,
}

/// `NativeSliceContact` under its TypeScript name.
pub type NativeSliceContact = SliceContact;

/// `NativePmoveTouch`: one deduplicated touch entry.
#[derive(Clone, Debug, PartialEq)]
pub struct PmoveTouch {
    pub slot: usize,
    pub plane: Plane,
}

/// `NativePmoveTouch` under its TypeScript name.
pub type NativePmoveTouch = PmoveTouch;

/// Quake's walkable-slope threshold (cos of the steepest standable plane).
pub const WALKABLE_NORMAL_Z: f32 = 0.7;

/// `reportedGroundPlane`: the most recent reported contact that a player
/// could stand on.
pub fn reported_ground_plane(contacts: &[SliceContact]) -> Option<Plane> {
    contacts.iter().rev().find_map(|contact| {
        contact
            .plane
            .filter(|plane| plane.normal.z >= WALKABLE_NORMAL_Z)
    })
}

/// `overlapPlane`: minimum-depth penetration plane of the first bounds
/// (offset by origin) against the second.
pub fn overlap_plane(origin: Vec3, bounds: &Bounds, other: &Bounds) -> Plane {
    let min = Vec3 {
        x: origin.x + bounds.min.x,
        y: origin.y + bounds.min.y,
        z: origin.z + bounds.min.z,
    };
    let max = Vec3 {
        x: origin.x + bounds.max.x,
        y: origin.y + bounds.max.y,
        z: origin.z + bounds.max.z,
    };
    let candidates = [
        (
            (min.x - other.max.x).abs(),
            Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            other.max.x,
        ),
        (
            (max.x - other.min.x).abs(),
            Vec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            -other.min.x,
        ),
        (
            (min.y - other.max.y).abs(),
            Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            other.max.y,
        ),
        (
            (max.y - other.min.y).abs(),
            Vec3 {
                x: 0.0,
                y: -1.0,
                z: 0.0,
            },
            -other.min.y,
        ),
        (
            (min.z - other.max.z).abs(),
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            other.max.z,
        ),
        (
            (max.z - other.min.z).abs(),
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            -other.min.z,
        ),
    ];
    let mut best = candidates[0];
    for candidate in &candidates {
        if candidate.0 < best.0 {
            best = *candidate;
        }
    }
    Plane {
        normal: best.1,
        distance: best.2,
    }
}

/// `pmoveTouchList`: merge reported and overlapped contacts, deduplicated
/// by actor slot (reported contacts win).
pub fn pmove_touch_list(
    reported: &[SliceContact],
    overlapped: &[(String, Plane)],
    slot_of: &dyn Fn(&str) -> Option<usize>,
) -> Vec<PmoveTouch> {
    let mut seen = std::collections::HashSet::new();
    let mut touches = Vec::new();
    let add = |actor: &str,
               plane: Plane,
               seen: &mut std::collections::HashSet<usize>,
               touches: &mut Vec<PmoveTouch>| {
        if let Some(slot) = slot_of(actor) {
            if seen.insert(slot) {
                touches.push(PmoveTouch { slot, plane });
            }
        }
    };
    for contact in reported {
        if let (Some(actor), Some(plane)) = (&contact.actor, &contact.plane) {
            add(actor, *plane, &mut seen, &mut touches);
        }
    }
    for (actor, plane) in overlapped {
        add(actor, *plane, &mut seen, &mut touches);
    }
    touches
}
