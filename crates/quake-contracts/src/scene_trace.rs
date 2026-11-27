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

pub trait SceneQueries {
    fn trace(&self, query: &TraceQuery) -> TraceResult;
    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult;
    fn box_leaves(&self, bounds: &crate::math::Bounds, limit: usize) -> LeafQueryResult;
    fn areas_connected(&self, first: i32, second: i32) -> bool;
    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool;
}
