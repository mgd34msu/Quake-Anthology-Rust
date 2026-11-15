// SPDX-License-Identifier: GPL-2.0-or-later
//! Native pmove contact helpers.
//! Port of `src/app/bootstrap/simulation/native-pmove-contacts.ts`
//! (`reportedGroundPlane`, `overlapPlane`, `pmoveTouchList`): reported
//! walkable ground planes, minimum-penetration contact planes, and
//! slot-deduplicated touch lists.

/// 3D vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Axis-aligned bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// Contact plane: unit normal plus distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: Vec3,
    pub distance: f32,
}

/// One reported slice contact (actor may be absent).
#[derive(Clone, Debug, PartialEq)]
pub struct SliceContact {
    pub actor: Option<String>,
    pub plane: Option<Plane>,
}

/// One deduplicated touch entry.
#[derive(Clone, Debug, PartialEq)]
pub struct PmoveTouch {
    pub slot: usize,
    pub plane: Plane,
}

/// Quake's walkable-slope threshold (cos of the steepest standable plane).
pub const WALKABLE_NORMAL_Z: f32 = 0.7;

/// `reportedGroundPlane`: the most recent reported contact that a player
/// could stand on.
pub fn reported_ground_plane(contacts: &[SliceContact]) -> Option<Plane> {
    contacts.iter().rev().find_map(|contact| {
        contact.plane.filter(|plane| plane.normal.z >= WALKABLE_NORMAL_Z)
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
        ((min.x - other.max.x).abs(), Vec3 { x: 1.0, y: 0.0, z: 0.0 }, other.max.x),
        ((max.x - other.min.x).abs(), Vec3 { x: -1.0, y: 0.0, z: 0.0 }, -other.min.x),
        ((min.y - other.max.y).abs(), Vec3 { x: 0.0, y: 1.0, z: 0.0 }, other.max.y),
        ((max.y - other.min.y).abs(), Vec3 { x: 0.0, y: -1.0, z: 0.0 }, -other.min.y),
        ((min.z - other.max.z).abs(), Vec3 { x: 0.0, y: 0.0, z: 1.0 }, other.max.z),
        ((max.z - other.min.z).abs(), Vec3 { x: 0.0, y: 0.0, z: -1.0 }, -other.min.z),
    ];
    let mut best = candidates[0];
    for candidate in &candidates {
        if candidate.0 < best.0 {
            best = *candidate;
        }
    }
    Plane { normal: best.1, distance: best.2 }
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
    let mut add = |actor: &str, plane: Plane, seen: &mut std::collections::HashSet<usize>, touches: &mut Vec<PmoveTouch>| {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(min: (f32, f32, f32), max: (f32, f32, f32)) -> Bounds {
        Bounds {
            min: Vec3 { x: min.0, y: min.1, z: min.2 },
            max: Vec3 { x: max.0, y: max.1, z: max.2 },
        }
    }

    #[test]
    fn reported_ground_plane_uses_latest_walkable_contact() {
        assert_eq!(WALKABLE_NORMAL_Z, 0.7);
        let wall = Plane { normal: Vec3 { x: 1.0, y: 0.0, z: 0.0 }, distance: 1.0 };
        let floor = Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 2.0 };
        let shallow = Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 0.69 }, distance: 3.0 };
        let contacts = [
            SliceContact { actor: None, plane: Some(wall) },
            SliceContact { actor: Some("a".to_string()), plane: Some(floor) },
            SliceContact { actor: Some("b".to_string()), plane: Some(shallow) },
            SliceContact { actor: None, plane: None },
        ];
        assert_eq!(reported_ground_plane(&contacts), Some(floor));
        assert_eq!(reported_ground_plane(&contacts[..1]), None);
        assert_eq!(reported_ground_plane(&[]), None);
    }

    #[test]
    fn overlap_picks_minimum_depth() {
        // First box penetrates most deeply along +x.
        let plane = overlap_plane(
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            &bounds((-1.0, -1.0, -1.0), (1.0, 1.0, 1.0)),
            &bounds((0.5, -5.0, -5.0), (5.0, 5.0, 5.0)),
        );
        assert_eq!(plane.normal.x, -1.0);
        assert_eq!(plane.distance, -0.5);
    }

    #[test]
    fn overlap_picks_negative_axis() {
        let plane = overlap_plane(
            Vec3 { x: 10.0, y: 0.0, z: 0.0 },
            &bounds((-1.0, -1.0, -1.0), (1.0, 1.0, 1.0)),
            &bounds((-5.0, -5.0, -5.0), (9.5, 5.0, 5.0)),
        );
        assert_eq!(plane.normal.x, 1.0);
        assert_eq!(plane.distance, 9.5);
    }

    #[test]
    fn touch_list_dedupes_by_slot() {
        let plane = Plane { normal: Vec3 { x: 1.0, y: 0.0, z: 0.0 }, distance: 1.0 };
        let reported = [
            SliceContact { actor: Some("a".to_string()), plane: Some(plane) },
            SliceContact { actor: None, plane: Some(plane) },
            SliceContact { actor: Some("a".to_string()), plane: Some(plane) },
        ];
        let overlapped = [("b".to_string(), plane)];
        let touches = pmove_touch_list(&reported, &overlapped, &|actor| match actor {
            "a" => Some(1),
            "b" => Some(2),
            _ => None,
        });
        assert_eq!(touches.len(), 2);
        assert_eq!(touches[0].slot, 1);
        assert_eq!(touches[1].slot, 2);
        // Unknown slots are skipped.
        assert!(pmove_touch_list(&reported, &[], &|_| None).is_empty());
    }
}
