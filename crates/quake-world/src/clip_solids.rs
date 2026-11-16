// SPDX-License-Identifier: GPL-2.0-or-later
//! Derived Q1 clip solids (`world/geometry/q1-solid/clipspace.ts`).
//! A compiled hull S for actor box A represents solid expanded by -A; S
//! eroded by -A equals the complement of free(S) expanded by A.

use crate::cells::{
    add, box_cell_bounds, box_separating_planes, cell_vertices, dot, scale, split_cell, sub,
    ConvexCell, FPlane, FVec3, AXES,
};
use crate::collision::{Q1ClipChild, Q1Hull};
use quake_contracts::math::Bounds;
use std::collections::HashMap;

fn free_cells(hull: &Q1Hull, envelope: (FVec3, FVec3)) -> Vec<ConvexCell> {
    let mut cells = Vec::new();
    let root = if hull.first_clipnode < 0 {
        Q1ClipChild::Contents {
            value: hull.first_clipnode,
        }
    } else {
        Q1ClipChild::ClipNode {
            index: hull.first_clipnode as u32,
        }
    };
    let mut stack = vec![(root, box_cell_bounds(envelope), 0usize)];
    while let Some((child, cell, depth)) = stack.pop() {
        if let Q1ClipChild::Contents { value } = child {
            if value != -2 {
                cells.push(cell);
            }
            continue;
        }
        if depth > hull.clipnodes.len() {
            panic!("Cycle in Quake clip-space BSP");
        }
        let node = match child {
            Q1ClipChild::ClipNode { index } => hull.clipnodes.get(index as usize),
            Q1ClipChild::Contents { .. } => None,
        };
        let plane = node
            .and_then(|node| hull.planes.get(node.plane as usize))
            .map(|plane| FPlane::from(*plane));
        let (node, plane) = match (node, plane) {
            (Some(node), Some(plane)) => (node, plane),
            _ => panic!("Invalid Quake clip-space node"),
        };
        let (front, back) = split_cell(&cell, plane);
        if let Some(back) = back {
            stack.push((node.children[1], back, depth + 1));
        }
        if let Some(front) = front {
            stack.push((node.children[0], front, depth + 1));
        }
    }
    cells
}

fn subtract_region(cell: &ConvexCell, planes: &[FPlane]) -> Vec<ConvexCell> {
    let mut outside = Vec::new();
    let mut inside = Some(cell.clone());
    for plane in planes {
        let (remainder, back) = split_cell(inside.as_ref().unwrap(), *plane);
        if let Some(remainder) = remainder {
            outside.push(remainder);
        }
        inside = back;
        if inside.is_none() {
            break;
        }
    }
    outside
}

fn expanded_planes(free: &ConvexCell, hull: &Q1Hull) -> Vec<FPlane> {
    let size = hull.clip_bounds;
    let center = scale(add(size.min.into(), size.max.into()), 0.5);
    let extents = scale(sub(size.max.into(), size.min.into()), 0.5);
    box_separating_planes(free, &AXES)
        .into_iter()
        .map(|plane| FPlane {
            distance: plane.distance
                + dot(plane.normal, center)
                + plane.normal.x.abs() * extents.x
                + plane.normal.y.abs() * extents.y
                + plane.normal.z.abs() * extents.z,
            ..plane
        })
        .collect()
}

pub fn derive_q1_clip_solids(hulls: &[Q1Hull], envelope: &Bounds) -> Vec<ConvexCell> {
    let mut solids: Vec<ConvexCell> =
        vec![box_cell_bounds((envelope.min.into(), envelope.max.into()))];
    let mut used = false;
    let one = FVec3 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };
    for hull in hulls.iter().skip(1) {
        if hull.first_clipnode < 0 && hull.first_clipnode != -2 {
            continue;
        }
        used = true;
        let size = hull.clip_bounds;
        let free_envelope = (
            sub(envelope.min.into(), add(size.max.into(), one)),
            sub(envelope.max.into(), sub(size.min.into(), one)),
        );
        for free in free_cells(hull, free_envelope) {
            let expanded = expanded_planes(&free, hull);
            solids = solids
                .iter()
                .flat_map(|cell| subtract_region(cell, &expanded))
                .collect();
            if solids.is_empty() {
                return solids;
            }
        }
    }
    if used {
        solids
    } else {
        Vec::new()
    }
}

fn cell_bounds(cell: &ConvexCell) -> (FVec3, FVec3) {
    let mut min = FVec3 {
        x: f64::INFINITY,
        y: f64::INFINITY,
        z: f64::INFINITY,
    };
    let mut max = FVec3 {
        x: f64::NEG_INFINITY,
        y: f64::NEG_INFINITY,
        z: f64::NEG_INFINITY,
    };
    for vertex in cell_vertices(cell) {
        min.x = min.x.min(vertex.x);
        min.y = min.y.min(vertex.y);
        min.z = min.z.min(vertex.z);
        max.x = max.x.max(vertex.x);
        max.y = max.y.max(vertex.y);
        max.z = max.z.max(vertex.z);
    }
    (min, max)
}

fn overlaps(a: (FVec3, FVec3), b: (FVec3, FVec3)) -> bool {
    a.0.x <= b.1.x
        && a.1.x >= b.0.x
        && a.0.y <= b.1.y
        && a.1.y >= b.0.y
        && a.0.z <= b.1.z
        && a.1.z >= b.0.z
}

struct PreparedFreeCell {
    bounds: (FVec3, FVec3),
    expanded: Vec<FPlane>,
}

struct IndexedHull {
    entries: Vec<PreparedFreeCell>,
    grid: HashMap<(i64, i64, i64), Vec<usize>>,
    always: Vec<usize>,
    seen: Vec<i32>,
    stamp: i32,
}

pub struct PreparedClipDeriver {
    used: bool,
    prepared: (FVec3, FVec3),
    indexed: Vec<IndexedHull>,
}

pub fn prepare_q1_clip_solids(hulls: &[Q1Hull]) -> PreparedClipDeriver {
    const MARGIN: f64 = 4096.0;
    let mut bounds: Option<(FVec3, FVec3)> = None;
    let mut used = false;
    for hull in hulls.iter().skip(1) {
        if hull.first_clipnode < 0 && hull.first_clipnode != -2 {
            continue;
        }
        used = true;
        let size = hull.clip_bounds;
        bounds = Some(match bounds {
            None => (size.min.into(), size.max.into()),
            Some((lo, hi)) => (
                FVec3 {
                    x: lo.x.min(size.min.x as f64),
                    y: lo.y.min(size.min.y as f64),
                    z: lo.z.min(size.min.z as f64),
                },
                FVec3 {
                    x: hi.x.max(size.max.x as f64),
                    y: hi.y.max(size.max.y as f64),
                    z: hi.z.max(size.max.z as f64),
                },
            ),
        });
    }
    let (lo, hi) = match (used, bounds) {
        (true, Some(bounds)) => bounds,
        _ => {
            return PreparedClipDeriver {
                used: false,
                prepared: (FVec3::default(), FVec3::default()),
                indexed: Vec::new(),
            }
        }
    };
    let prepared = (
        FVec3 {
            x: lo.x - MARGIN,
            y: lo.y - MARGIN,
            z: lo.z - MARGIN,
        },
        FVec3 {
            x: hi.x + MARGIN,
            y: hi.y + MARGIN,
            z: hi.z + MARGIN,
        },
    );
    const GRID: f64 = 512.0;
    let mut indexed = Vec::new();
    let one = FVec3 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };
    for hull in hulls.iter().skip(1) {
        if hull.first_clipnode < 0 && hull.first_clipnode != -2 {
            continue;
        }
        let size = hull.clip_bounds;
        let size_max: FVec3 = size.max.into();
        let size_min: FVec3 = size.min.into();
        let free_envelope = (
            sub(prepared.0, add(size_max, one)),
            sub(prepared.1, sub(size_min, one)),
        );
        let mut entries = Vec::new();
        for free in free_cells(hull, free_envelope) {
            let expanded = expanded_planes(&free, hull);
            let free_bounds = cell_bounds(&free);
            entries.push(PreparedFreeCell {
                expanded,
                bounds: (
                    sub(free_bounds.0, add(size_max, one)),
                    sub(free_bounds.1, sub(size_min, one)),
                ),
            });
        }
        let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        let mut always = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let x0 = (entry.bounds.0.x / GRID).floor() as i64;
            let x1 = (entry.bounds.1.x / GRID).floor() as i64;
            let y0 = (entry.bounds.0.y / GRID).floor() as i64;
            let y1 = (entry.bounds.1.y / GRID).floor() as i64;
            let z0 = (entry.bounds.0.z / GRID).floor() as i64;
            let z1 = (entry.bounds.1.z / GRID).floor() as i64;
            if (x1 - x0 + 1) * (y1 - y0 + 1) * (z1 - z0 + 1) > 16 {
                always.push(index);
                continue;
            }
            for x in x0..=x1 {
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        grid.entry((x, y, z)).or_default().push(index);
                    }
                }
            }
        }
        let seen = vec![0; entries.len()];
        indexed.push(IndexedHull {
            entries,
            grid,
            always,
            seen,
            stamp: 0,
        });
    }
    PreparedClipDeriver {
        used: true,
        prepared,
        indexed,
    }
}

#[cfg(test)]
mod clip_solids_tests {
    use super::*;
    use crate::collision::{Q1ClipChild, Q1ClipNode, Q1Hull};
    use quake_contracts::math::{vec3, Plane};

    fn envelope() -> Bounds {
        Bounds {
            min: vec3(-50.0, -50.0, -50.0),
            max: vec3(50.0, 50.0, 50.0),
        }
    }

    fn hull(first_clipnode: i32) -> Q1Hull {
        Q1Hull {
            planes: vec![Plane {
                normal: vec3(1.0, 0.0, 0.0),
                distance: 0.0,
            }],
            clipnodes: vec![Q1ClipNode {
                plane: 0,
                children: [
                    Q1ClipChild::Contents { value: -1 },
                    Q1ClipChild::Contents { value: -2 },
                ],
            }],
            first_clipnode,
            last_clipnode: 0,
            clip_bounds: Bounds {
                min: vec3(-16.0, -16.0, -24.0),
                max: vec3(16.0, 16.0, 24.0),
            },
        }
    }

    #[test]
    fn unused_hulls_yield_nothing() {
        // Only hull 0 (skipped) or contents other than -1/-2: unused.
        let hulls = vec![hull(-1)];
        assert!(derive_q1_clip_solids(&hulls, &envelope()).is_empty());
        let hulls = vec![hull(0), hull(-3)];
        assert!(derive_q1_clip_solids(&hulls, &envelope()).is_empty());
    }

    #[test]
    fn solid_hull_keeps_envelope() {
        // first_clipnode -2: no free cells, nothing subtracted.
        let hulls = vec![hull(-1), hull(-2)];
        let solids = derive_q1_clip_solids(&hulls, &envelope());
        assert_eq!(solids.len(), 1);
        let (min, max) = cell_bounds(&solids[0]);
        assert_eq!(min, FVec3 { x: -50.0, y: -50.0, z: -50.0 });
        assert_eq!(max, FVec3 { x: 50.0, y: 50.0, z: 50.0 });
    }

    #[test]
    fn empty_hull_clears_envelope() {
        // first_clipnode -1: the whole free envelope, expanded, covers
        // the query envelope, so no solids remain.
        let hulls = vec![hull(-1), hull(-1)];
        let solids = derive_q1_clip_solids(&hulls, &envelope());
        assert!(solids.is_empty());
    }

    #[test]
    fn prepared_matches_derive_for_solid() {
        let hulls = vec![hull(-1), hull(-2)];
        let mut prepared = prepare_q1_clip_solids(&hulls);
        assert_eq!(prepared.derive(&envelope()).map(|cells| cells.len()), Some(1));
        // Envelope outside the prepared bounds reports None.
        let far = Bounds {
            min: vec3(100000.0, 0.0, 0.0),
            max: vec3(100100.0, 10.0, 10.0),
        };
        assert!(prepared.derive(&far).is_none());
    }

    #[test]
    fn prepared_without_hulls_is_empty() {
        let hulls: Vec<Q1Hull> = Vec::new();
        let mut prepared = prepare_q1_clip_solids(&hulls);
        assert_eq!(prepared.derive(&envelope()), Some(Vec::new()));
    }
}

impl PreparedClipDeriver {
    pub fn derive(&mut self, envelope: &Bounds) -> Option<Vec<ConvexCell>> {
        if !self.used {
            return Some(Vec::new());
        }
        let env: (FVec3, FVec3) = (envelope.min.into(), envelope.max.into());
        if !overlaps(env, self.prepared)
            || env.0.x < self.prepared.0.x
            || env.0.y < self.prepared.0.y
            || env.0.z < self.prepared.0.z
            || env.1.x > self.prepared.1.x
            || env.1.y > self.prepared.1.y
            || env.1.z > self.prepared.1.z
        {
            return None;
        }
        const GRID: f64 = 512.0;
        let mut solids: Vec<ConvexCell> = vec![box_cell_bounds(env)];
        let x0 = (env.0.x / GRID).floor() as i64;
        let x1 = (env.1.x / GRID).floor() as i64;
        let y0 = (env.0.y / GRID).floor() as i64;
        let y1 = (env.1.y / GRID).floor() as i64;
        let z0 = (env.0.z / GRID).floor() as i64;
        let z1 = (env.1.z / GRID).floor() as i64;
        for hull_index in self.indexed.iter_mut() {
            hull_index.stamp += 1;
            let stamp = hull_index.stamp;
            let consider = |index: usize,
                            hull_index: &mut IndexedHull,
                            solids: &mut Vec<ConvexCell>|
             -> bool {
                if hull_index.seen[index] == stamp {
                    return true;
                }
                hull_index.seen[index] = stamp;
                let entry = &hull_index.entries[index];
                if overlaps(entry.bounds, env) {
                    *solids = solids
                        .iter()
                        .flat_map(|cell| subtract_region(cell, &entry.expanded))
                        .collect();
                }
                !solids.is_empty()
            };
            for index in hull_index.always.clone() {
                if !consider(index, hull_index, &mut solids) {
                    return Some(solids);
                }
            }
            for x in x0..=x1 {
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        if let Some(list) = hull_index.grid.get(&(x, y, z)).cloned() {
                            for index in list {
                                if !consider(index, hull_index, &mut solids) {
                                    return Some(solids);
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(solids)
    }
}
