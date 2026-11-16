// SPDX-License-Identifier: GPL-2.0-or-later
//! Collision query and trace contracts.
//! Port of `src/contracts/scene-trace.ts`.

use crate::identity::ActorId;
use crate::math::{Bounds, Plane, Vec3};
use crate::scene::BspPlane;

#[derive(Clone, Debug, PartialEq)]
pub enum TraceShape {
    Point,
    Box { bounds: Bounds },
    Capsule { bounds: Bounds },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TracePolicy {
    Q1 {
        movement: Q1MoveKind,
        hull: Option<u32>,
        /// `derived?: true` in `src/contracts/scene-trace.ts`: box queries
        /// take the derived cell-sweep path instead of a native hull.
        derived: bool,
    },
    Q2 {
        contents_mask: i32,
        leaf_contents: LeafContentsKind,
    },
    Q3 {
        contents_mask: i32,
        curves: bool,
        player_curve_clip: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1MoveKind {
    Normal,
    NoMonsters,
    Missile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafContentsKind {
    Stored,
    Merged,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QueryTarget {
    World,
    Model {
        model: u32,
        origin: Vec3,
        angles: Vec3,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: TraceShape,
    pub target: QueryTarget,
    pub policy: TracePolicy,
    pub pass_actor: Option<ActorId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TraceContact {
    None,
    Plane { plane: Plane },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TraceHit {
    None,
    World { model: u32 },
    Actor { actor: ActorId },
}

/// `TraceFields` in `src/contracts/scene-trace.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceFields {
    pub fraction: f32,
    pub end: Vec3,
    pub start_solid: bool,
    pub all_solid: bool,
    pub contact: TraceContact,
    pub hit: TraceHit,
}

/// `Q2SurfaceInfo` in `src/contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SurfaceInfo {
    pub name: String,
    pub flags: i32,
    pub value: i32,
    pub material: String,
}

/// `TraceResult` in `src/contracts/scene-trace.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TraceResult {
    Q1 {
        fields: TraceFields,
        in_open: bool,
        in_water: bool,
        source_plane: Plane,
        surface_flags: Option<i32>,
        contents: Option<i32>,
    },
    Q2 {
        fields: TraceFields,
        contents: i32,
        surface: Option<Q2SurfaceInfo>,
        source_plane: BspPlane,
        secondary: Option<(BspPlane, Option<Q2SurfaceInfo>)>,
    },
    Q3 {
        fields: TraceFields,
        contents: i32,
        surface_flags: i32,
        source_plane: BspPlane,
    },
}

impl TraceResult {
    pub fn fields(&self) -> &TraceFields {
        match self {
            TraceResult::Q1 { fields, .. } => fields,
            TraceResult::Q2 { fields, .. } => fields,
            TraceResult::Q3 { fields, .. } => fields,
        }
    }

    pub fn kind_family(&self) -> crate::scene::CollisionFamily {
        match self {
            TraceResult::Q1 { .. } => crate::scene::CollisionFamily::Q1,
            TraceResult::Q2 { .. } => crate::scene::CollisionFamily::Q2,
            TraceResult::Q3 { .. } => crate::scene::CollisionFamily::Q3,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointContentsQuery {
    pub point: Vec3,
    pub target: QueryTarget,
    pub policy: TracePolicy,
    pub pass_actor: Option<ActorId>,
}

/// `PointContentsResult` in `src/contracts/scene-trace.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum PointContentsResult {
    Q1 { contents: i32 },
    Q2 { stored: i32, merged: i32 },
    Q3 { contents: i32 },
}

impl PointContentsResult {
    pub fn kind_family(&self) -> crate::scene::CollisionFamily {
        match self {
            PointContentsResult::Q1 { .. } => crate::scene::CollisionFamily::Q1,
            PointContentsResult::Q2 { .. } => crate::scene::CollisionFamily::Q2,
            PointContentsResult::Q3 { .. } => crate::scene::CollisionFamily::Q3,
        }
    }
}

pub struct LeafQueryResult {
    pub leaves: Vec<i32>,
    pub topnode: Option<i32>,
    pub overflow: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(fraction: f32) -> TraceFields {
        TraceFields {
            fraction,
            end: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            start_solid: false,
            all_solid: false,
            contact: TraceContact::None,
            hit: TraceHit::None,
        }
    }

    #[test]
    fn trace_fields_project_from_every_family() {
        // `TraceResult` in `contracts/scene-trace.ts` shares `TraceFields`
        // across the Q1/Q2/Q3 variants.
        let q1 = TraceResult::Q1 {
            fields: fields(1.0),
            in_open: true,
            in_water: false,
            source_plane: Plane {
                normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                distance: 0.0,
            },
            surface_flags: None,
            contents: None,
        };
        assert_eq!(q1.fields().fraction, 1.0);
        assert_eq!(q1.kind_family(), crate::scene::CollisionFamily::Q1);
    }

    #[test]
    fn point_contents_q2_carries_stored_and_merged() {
        // `PointContentsResult` Q2 keeps stored and merged contents apart
        // (`LeafContentsKind` in `contracts/scene-trace.ts`).
        let result = PointContentsResult::Q2 {
            stored: 5,
            merged: 7,
        };
        match result {
            PointContentsResult::Q2 { stored, merged } => {
                assert_eq!(stored, 5);
                assert_eq!(merged, 7);
            }
            _ => panic!("expected Q2 variant"),
        }
        assert_eq!(result.kind_family(), crate::scene::CollisionFamily::Q2);
        let q3 = PointContentsResult::Q3 { contents: 1 };
        assert_eq!(q3.kind_family(), crate::scene::CollisionFamily::Q3);
    }

    #[test]
    fn trace_query_round_trips_shape_and_policy() {
        // `TraceQuery` in `contracts/scene-trace.ts` carries the shape,
        // target and per-family policy together.
        let query = TraceQuery {
            start: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            end: Vec3 { x: 10.0, y: 0.0, z: 0.0 },
            shape: TraceShape::Point,
            target: QueryTarget::World,
            policy: TracePolicy::Q2 {
                contents_mask: 1,
                leaf_contents: LeafContentsKind::Merged,
            },
            pass_actor: None,
        };
        assert!(matches!(query.shape, TraceShape::Point));
        assert!(matches!(
            query.policy,
            TracePolicy::Q2 {
                leaf_contents: LeafContentsKind::Merged,
                ..
            }
        ));
    }

    #[test]
    fn q1_derived_flag_is_kept() {
        // Q1 box queries take the derived cell-sweep path when flagged
        // (`derived?: true` in `contracts/scene-trace.ts`).
        let policy = TracePolicy::Q1 {
            movement: Q1MoveKind::Normal,
            hull: Some(2),
            derived: true,
        };
        assert!(matches!(policy, TracePolicy::Q1 { derived: true, .. }));
    }
}

pub trait SceneQueries {
    fn trace(&self, query: &TraceQuery) -> TraceResult;
    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult;
    fn box_leaves(&self, bounds: &crate::math::Bounds, limit: usize) -> LeafQueryResult;
    fn areas_connected(&self, first: i32, second: i32) -> bool;
    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool;
}
