// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene query dispatcher (`world/collision/index.ts`): the Q1 provider with
//! actor tracing, plus the `SharedSceneQueries` dispatch over the
//! per-family providers. Q2/Q3 dispatches are geometry-only (only the Q1
//! provider carries actors). PVS/PHS cluster visibility is ported
//! (`crate::pvs`).

use crate::actor_trace::trace_actor_body;
use crate::body::LinkedBody;
use crate::collision::hull_point_contents;
use crate::collision2::{actor_contents, contents_block, CollisionFamily};
use crate::q1_provider::{derived_sweep_trace, native_hull_trace, swept_bounds};
use crate::q2_scene::Q2SceneQueries;
use crate::q3_clip_models::SourceClipModels;
use crate::q3_collision::Q3Collision;
use crate::q3_map::CollisionMapData;
use crate::spatial::{ActorCollisionShape, CollisionRole, SpatialActor, SpatialIndex};
use quake_contracts::identity::{same_actor, ActorId};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::{
    BspNode, DecodedWorld, Q1Face, Q1Leaf, Q1Texture, Q1TextureInfo, Q1WorldGeometry,
    Q1WorldGeometryFull, Q1WorldModel, Q2Area, Q2Brush, Q2Leaf, Q2TextureInfo, Q2WorldGeometry,
    Q2WorldGeometryFull, Q2WorldModel, Q3BspBrush, Q3BspBrushSide, Q3BspLeaf, Q3BspModel,
    Q3BspSurface, Q3BspVertex, Q3WorldGeometry, Q3WorldGeometryFull,
};
mod sgem {
    pub use quake_contracts::scene::BspChild;
}
use quake_contracts::scene_trace::{
    LeafQueryResult, PointContentsQuery, PointContentsResult, TraceContact, TraceFields, TraceHit,
    TracePolicy, TraceQuery, TraceResult,
};
use quake_core::numeric::NumericOperations;

pub struct Q1SceneQueries<'a> {
    pub geometry: &'a Q1WorldGeometry,
    pub spatial: SpatialIndex,
    numeric: NumericOperations,
    visibility: crate::pvs::Q1Visibility,
}

impl<'a> Q1SceneQueries<'a> {
    pub fn new(geometry: &'a Q1WorldGeometry, numeric: NumericOperations) -> Self {
        let model_bounds = geometry
            .models
            .first()
            .map(|model| model.bounds)
            .unwrap_or(Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(0.0, 0.0, 0.0),
            });
        Self {
            geometry,
            spatial: SpatialIndex::new(model_bounds),
            numeric,
            visibility: crate::pvs::Q1Visibility::new(),
        }
    }

    /// `clusterVisible` in `src/world/collision/index.ts` (PVS/PHS).
    pub fn cluster_visible(&mut self, from: i32, to: i32, phs: bool) -> bool {
        self.visibility
            .cluster_visible(self.geometry, from, to, phs)
    }

    pub fn link(
        &mut self,
        body: LinkedBody,
        collision: crate::spatial::ActorCollision,
    ) -> Result<(), String> {
        self.spatial.link(body, collision)
    }

    pub fn unlink(&mut self, actor: &ActorId) {
        self.spatial.unlink(actor);
    }

    pub fn linked_actor(&self, actor: &ActorId) -> Option<&SpatialActor> {
        self.spatial.get(actor)
    }

    pub fn point_leaf(&self, point: Vec3) -> u32 {
        leaf_at(self.geometry, point, 0)
    }

    pub fn leaf_cluster(leaf: u32) -> i32 {
        if leaf == 0 {
            -1
        } else {
            leaf as i32 - 1
        }
    }

    pub fn leaf_area(_leaf: u32) -> i32 {
        0
    }

    pub fn model_bounds(&self, model: usize) -> Bounds {
        model_bounds_of(self.geometry, model)
    }

    pub fn areas_connected(first: u32, second: u32) -> bool {
        first == 0 && second == 0
    }

    pub fn area_bits(_area: u32) -> Vec<u8> {
        vec![1]
    }

    pub fn box_leaves(&self, bounds: &Bounds, limit: usize) -> BoxLeaves {
        let root = self
            .geometry
            .models
            .first()
            .and_then(|model| model.headnodes.first().copied())
            .unwrap_or_else(|| panic!("Missing Quake world root"));
        let center = vec3(
            (bounds.min.x + bounds.max.x) * 0.5,
            (bounds.min.y + bounds.max.y) * 0.5,
            (bounds.min.z + bounds.max.z) * 0.5,
        );
        let extents = vec3(
            (bounds.max.x - bounds.min.x) * 0.5,
            (bounds.max.y - bounds.min.y) * 0.5,
            (bounds.max.z - bounds.min.z) * 0.5,
        );
        let mut leaves: Vec<u32> = Vec::new();
        let mut seen: Vec<bool> = vec![false; self.geometry.leaves.len()];
        let mut topnode: Option<u32> = None;
        let mut overflow = false;
        let mut stack: Vec<sgem::BspChild> = vec![if root < 0 {
            sgem::BspChild::Leaf {
                index: (-1 - root) as u32,
            }
        } else {
            sgem::BspChild::Node { index: root as u32 }
        }];
        while let Some(child) = stack.pop() {
            if let sgem::BspChild::Leaf { index } = child {
                if index == 0 || seen.get(index as usize).copied().unwrap_or(false) {
                    continue;
                }
                if let Some(slot) = seen.get_mut(index as usize) {
                    *slot = true;
                }
                if leaves.len() < limit {
                    leaves.push(index);
                } else {
                    overflow = true;
                }
                continue;
            }
            let sgem::BspChild::Node { index } = child else {
                continue;
            };
            let node = self.geometry.nodes.get(index as usize);
            let plane = node.and_then(|node| self.geometry.planes.get(node.plane as usize));
            let (node, plane) = match (node, plane) {
                (Some(node), Some(plane)) => (node, plane),
                _ => panic!("Invalid Quake leaf query node"),
            };
            let normal = plane.plane.normal;
            let d = center.x * normal.x + center.y * normal.y + center.z * normal.z
                - plane.plane.distance;
            let r = normal.x.abs() * extents.x
                + normal.y.abs() * extents.y
                + normal.z.abs() * extents.z;
            if d >= r {
                stack.push(node.children[0]);
            } else if d < -r {
                stack.push(node.children[1]);
            } else {
                if topnode.is_none() {
                    topnode = Some(index);
                }
                stack.push(node.children[1]);
                stack.push(node.children[0]);
            }
        }
        BoxLeaves {
            leaves,
            topnode,
            overflow,
        }
    }

    fn geometry_trace(&self, query: &TraceQuery) -> TraceResult {
        let mut query = query.clone();
        if matches!(query.shape, quake_contracts::scene_trace::TraceShape::Box { bounds } if bounds.min.x == 0.0 && bounds.min.y == 0.0 && bounds.min.z == 0.0 && bounds.max.x == 0.0 && bounds.max.y == 0.0 && bounds.max.z == 0.0)
        {
            query.shape = quake_contracts::scene_trace::TraceShape::Point;
        }
        let (model_index, origin, angles) = match &query.target {
            quake_contracts::scene_trace::QueryTarget::World => {
                (0usize, vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0))
            }
            quake_contracts::scene_trace::QueryTarget::Model {
                model,
                origin,
                angles,
            } => (*model as usize, *origin, *angles),
        };
        let trace = if crate::q1_provider::select_hull_index(&query).is_some() {
            native_hull_trace(self.geometry, &query, model_index, origin, angles)
        } else {
            let policy = match &query.policy {
                TracePolicy::Q1 { .. } => crate::collision2::TracePolicy::Q1,
                TracePolicy::Q2 { contents_mask, .. } => crate::collision2::TracePolicy::Q2 {
                    contents_mask: *contents_mask,
                },
                TracePolicy::Q3 { contents_mask, .. } => crate::collision2::TracePolicy::Q3 {
                    contents_mask: *contents_mask,
                },
            };
            derived_sweep_trace(
                self.geometry,
                &query,
                model_index,
                origin,
                angles,
                |contents| contents_block(contents, CollisionFamily::Q1, policy),
            )
        };
        q1_to_union(trace, model_index as u32, &query)
    }

    pub fn trace(&self, query: &TraceQuery) -> TraceResult {
        self.trace_inner(query, &[])
    }

    pub fn trace_excluding(&self, query: &TraceQuery, excluded: &[ActorId]) -> TraceResult {
        self.trace_inner(query, excluded)
    }

    fn trace_inner(&self, query: &TraceQuery, excluded: &[ActorId]) -> TraceResult {
        let mut result = self.geometry_trace(query);
        if matches!(
            query.target,
            quake_contracts::scene_trace::QueryTarget::Model { .. }
        ) || result.fields().all_solid
            || (!matches!(query.policy, TracePolicy::Q1 { .. }) && result.fields().fraction == 0.0)
        {
            return result;
        }
        let mut envelope = swept_bounds(query);
        if matches!(
            &query.policy,
            TracePolicy::Q1 {
                movement: quake_contracts::scene_trace::Q1MoveKind::Missile,
                ..
            }
        ) {
            let mut missile = query.clone();
            missile.shape = quake_contracts::scene_trace::TraceShape::Box {
                bounds: Bounds {
                    min: vec3(-15.0, -15.0, -15.0),
                    max: vec3(15.0, 15.0, 15.0),
                },
            };
            envelope = swept_bounds(&missile);
        }
        let pass_owner = query.pass_actor.as_ref().and_then(|actor| {
            self.spatial
                .get(actor)
                .and_then(|linked| linked.collision.owner.clone())
        });
        let pass_state_sized = query.pass_actor.as_ref().and_then(|actor| {
            self.spatial.get(actor).map(|linked| {
                let bounds = linked.body.state.bounds;
                matches!(query.policy, TracePolicy::Q1 { .. }) && bounds.min.x != bounds.max.x
            })
        });
        let mut visited: Vec<SpatialActor> = Vec::new();
        self.spatial.visit(&envelope, &mut |linked| {
            visited.push(linked.clone());
            crate::spatial::VisitAction::Continue
        });
        for linked in visited {
            let id = linked.body.actor.clone();
            let collision = linked.collision.clone();
            if collision.role != CollisionRole::Solid {
                continue;
            }
            if excluded.iter().any(|actor| same_actor(actor, &id)) {
                continue;
            }
            if let Some(pass) = &query.pass_actor {
                if same_actor(pass, &id) {
                    continue;
                }
                if let Some(owner) = &collision.owner {
                    if same_actor(pass, owner) {
                        continue;
                    }
                }
            }
            if let Some(owner) = &pass_owner {
                if same_actor(owner, &id) {
                    continue;
                }
            }
            if let TracePolicy::Q1 {
                movement: quake_contracts::scene_trace::Q1MoveKind::NoMonsters,
                ..
            } = &query.policy
            {
                if !matches!(collision.shape, ActorCollisionShape::Model(_)) {
                    continue;
                }
            }
            let blocks = match &query.policy {
                TracePolicy::Q1 { .. } => {
                    actor_contents(
                        collision.family,
                        &collision.shape,
                        collision.contents,
                        collision.dead_monster,
                        CollisionFamily::Q1,
                    ) == -2
                }
                TracePolicy::Q2 { contents_mask, .. } => {
                    (actor_contents(
                        collision.family,
                        &collision.shape,
                        collision.contents,
                        collision.dead_monster,
                        CollisionFamily::Q2,
                    ) & contents_mask)
                        != 0
                }
                TracePolicy::Q3 { contents_mask, .. } => {
                    (actor_contents(
                        collision.family,
                        &collision.shape,
                        collision.contents,
                        collision.dead_monster,
                        CollisionFamily::Q3,
                    ) & contents_mask)
                        != 0
                }
            };
            if !blocks {
                continue;
            }
            if pass_state_sized.unwrap_or(false)
                && matches!(collision.shape, ActorCollisionShape::Box)
                && linked.body.state.bounds.min.x == linked.body.state.bounds.max.x
            {
                continue;
            }
            let hit = trace_actor_body(query, &linked, &self.numeric);
            if hit.fields().all_solid
                || hit.fields().fraction < result.fields().fraction
                || (matches!(
                    query.policy,
                    TracePolicy::Q1 { .. } | TracePolicy::Q2 { .. }
                ) && hit.fields().start_solid)
            {
                let start_solid = hit.fields().start_solid || result.fields().start_solid;
                result = with_start_solid(hit, start_solid);
            } else if hit.fields().start_solid {
                result = with_start_solid(result, true);
            }
        }
        result
    }

    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        let (model_index, point) = match &query.target {
            quake_contracts::scene_trace::QueryTarget::World => (0, query.point),
            quake_contracts::scene_trace::QueryTarget::Model {
                model,
                origin,
                angles,
            } => {
                let hulls = crate::q1_provider::create_q1_hulls(self.geometry, *model as usize);
                let hull = hulls.first().expect("Missing Quake point hull");
                let _ = angles;
                let local = vec3(
                    query.point.x - origin.x,
                    query.point.y - origin.y,
                    query.point.z - origin.z,
                );
                let _ = hull;
                (*model as usize, local)
            }
        };
        let _ = model_index;
        let hulls = crate::q1_provider::create_q1_hulls(
            self.geometry,
            match &query.target {
                quake_contracts::scene_trace::QueryTarget::World => 0,
                quake_contracts::scene_trace::QueryTarget::Model { model, .. } => *model as usize,
            },
        );
        let hull = hulls.first().expect("Missing Quake point hull");
        let contents = hull_point_contents(hull, point);
        let result = PointContentsResult::Q1 { contents };
        crate::adapt::adapt_point_contents(&result, &query.policy)
    }
}

pub struct BoxLeaves {
    pub leaves: Vec<u32>,
    pub topnode: Option<u32>,
    pub overflow: bool,
}

/// `SharedSceneQueries` in `index.ts`, dispatched over the per-family
/// providers (`GeometryCollision`). The TS session owns one `SpatialIndex`
/// for world and actor queries; the Rust Q2/Q3 providers carry no spatial
/// index, so only the Q1 dispatch traces actors.
pub enum SharedSceneQueries<'a> {
    Q1(Q1SceneQueries<'a>),
    Q2(Q2SceneQueries<'a>),
    Q3(Q3Collision<'a>),
}

/// `createSceneQueries` in `index.ts` over Q1 geometry (`"q1-bsp"`).
pub fn create_scene_queries_q1<'a>(
    geometry: &'a Q1WorldGeometry,
    numeric: NumericOperations,
) -> SharedSceneQueries<'a> {
    SharedSceneQueries::Q1(Q1SceneQueries::new(geometry, numeric))
}

/// `createSceneQueries` in `index.ts` over Q2 geometry (`"q2-bsp"`).
pub fn create_scene_queries_q2<'a>(
    geometry: &'a Q2WorldGeometry,
    numeric: NumericOperations,
) -> SharedSceneQueries<'a> {
    SharedSceneQueries::Q2(Q2SceneQueries::new(geometry, numeric))
}

/// `createSceneQueries` in `index.ts` over Q3 geometry (`"q3-bsp"`).
/// The collision map is the `decoded_collision_map` output that
/// `Q3Collision::new` borrows (`createQ3Collision` equivalent).
pub fn create_scene_queries_q3<'a>(map: &'a CollisionMapData) -> SharedSceneQueries<'a> {
    SharedSceneQueries::Q3(Q3Collision::new(map))
}

// ---------------------------------------------------------------------------
// Single decoded-world entry (`createSceneQueries(world: DecodedWorld)`
// in `world/collision/index.ts`): Full -> Slim geometry conversion.
// The per-family providers borrow slim geometry, so the single-world
// entry converts the codec-full `DecodedWorld` into owned slim
// geometry; the host then borrows it with `create_scene_queries_q1` /
// `q2` / `q3` (Q3 via `decoded_collision_map` + `Q3Collision`).
// ---------------------------------------------------------------------------

fn index_range_tuple(range: quake_contracts::scene::IndexRange) -> (i32, i32) {
    (range.first, range.count)
}

/// `Q1WorldGeometry` (collision subset) from its codec-full shape
/// (`Q1WorldGeometryFull`).
pub fn q1_geometry_from_full(full: &Q1WorldGeometryFull) -> Q1WorldGeometry {
    Q1WorldGeometry {
        planes: full.planes.clone(),
        nodes: full
            .nodes
            .iter()
            .map(|node| BspNode {
                plane: node.plane,
                children: node.children,
            })
            .collect(),
        leaves: full
            .leaves
            .iter()
            .map(|leaf| Q1Leaf {
                contents: leaf.contents,
                visibility_offset: leaf.visibility_offset,
            })
            .collect(),
        models: full
            .models
            .iter()
            .map(|model| Q1WorldModel {
                bounds: model.bounds,
                headnodes: model.headnodes.clone(),
                faces: index_range_tuple(model.faces),
                visible_leaves: model.visible_leaves,
            })
            .collect(),
        clipnodes: full.clipnodes.clone(),
        vertices: full.vertices.clone(),
        edges: full
            .edges
            .iter()
            .map(|edge| (edge.vertices[0], edge.vertices[1]))
            .collect(),
        surface_edges: full.surface_edges.clone(),
        faces: full
            .faces
            .iter()
            .map(|face| Q1Face {
                plane: face.plane,
                texture_info: face.texture_info,
                edges: index_range_tuple(face.edges),
                back: face.back,
            })
            .collect(),
        textures: full
            .textures
            .iter()
            .map(|texture| match texture {
                Some(texture) => Q1Texture {
                    name: texture.name().to_string(),
                },
                None => Q1Texture {
                    name: String::new(),
                },
            })
            .collect(),
        texture_info: full
            .texture_info
            .iter()
            .map(|info| Q1TextureInfo {
                texture: info.texture,
            })
            .collect(),
        visibility: full.visibility.clone(),
        brush_list: full.brush_list.clone(),
    }
}

/// `Q2WorldGeometry` (trace subset) from its codec-full shape
/// (`Q2WorldGeometryFull`).
pub fn q2_geometry_from_full(full: &Q2WorldGeometryFull) -> Q2WorldGeometry {
    Q2WorldGeometry {
        planes: full.planes.clone(),
        nodes: full
            .nodes
            .iter()
            .map(|node| BspNode {
                plane: node.plane,
                children: node.children,
            })
            .collect(),
        leaves: full
            .leaves
            .iter()
            .map(|leaf| Q2Leaf {
                contents: leaf.contents,
                merged_contents: leaf.merged_contents,
                cluster: leaf.cluster,
                area: leaf.area,
                brushes: index_range_tuple(leaf.brushes),
            })
            .collect(),
        leaf_brushes: full.leaf_brushes.clone(),
        texture_info: full
            .texture_info
            .iter()
            .map(|info| Q2TextureInfo {
                name: info.name.clone(),
                flags: info.flags,
                value: info.value,
                material: info.material.clone(),
            })
            .collect(),
        brushes: full
            .brushes
            .iter()
            .map(|brush| Q2Brush {
                sides: index_range_tuple(brush.sides),
                contents: brush.contents,
            })
            .collect(),
        brush_sides: full.brush_sides.clone(),
        models: full
            .models
            .iter()
            .map(|model| Q2WorldModel {
                bounds: model.bounds,
                headnode: model.headnode,
            })
            .collect(),
        areas: full
            .areas
            .iter()
            .map(|area| Q2Area {
                portals: index_range_tuple(area.portals),
            })
            .collect(),
        area_portals: full.area_portals.clone(),
        visibility: full.visibility.clone(),
    }
}

/// `Q3WorldGeometry` (collision subset) from its codec-full shape
/// (`Q3WorldGeometryFull`).
pub fn q3_geometry_from_full(full: &Q3WorldGeometryFull) -> Q3WorldGeometry {
    Q3WorldGeometry {
        entities: full.entities.clone(),
        shaders: full.shaders.clone(),
        planes: full.planes.clone(),
        nodes: full
            .nodes
            .iter()
            .map(|node| BspNode {
                plane: node.plane,
                children: node.children,
            })
            .collect(),
        leaves: full
            .leaves
            .iter()
            .map(|leaf| Q3BspLeaf {
                cluster: leaf.cluster,
                area: leaf.area,
                bounds: leaf.bounds,
                surfaces: index_range_tuple(leaf.surfaces),
                brushes: index_range_tuple(leaf.brushes),
            })
            .collect(),
        leaf_surfaces: full.leaf_surfaces.clone(),
        leaf_brushes: full.leaf_brushes.clone(),
        models: full
            .models
            .iter()
            .map(|model| Q3BspModel {
                bounds: model.bounds,
                surfaces: index_range_tuple(model.surfaces),
                brushes: index_range_tuple(model.brushes),
            })
            .collect(),
        brushes: full
            .brushes
            .iter()
            .map(|brush| Q3BspBrush {
                sides: index_range_tuple(brush.sides),
                shader: brush.shader,
            })
            .collect(),
        brush_sides: full
            .brush_sides
            .iter()
            .map(|side| Q3BspBrushSide {
                plane: side.plane,
                shader: side.shader,
            })
            .collect(),
        vertices: full
            .vertices
            .iter()
            .map(|vertex| Q3BspVertex {
                position: vertex.position,
            })
            .collect(),
        indices: full.indices.clone(),
        surfaces: full
            .surfaces
            .iter()
            .map(|surface| Q3BspSurface {
                shader: surface.shader,
                fog: surface.fog,
                vertices: index_range_tuple(surface.vertices),
                indices: index_range_tuple(surface.indices),
                kind: surface.kind,
                width: surface.width,
                height: surface.height,
            })
            .collect(),
        visibility: full.visibility.clone(),
    }
}

/// Owned collision subset of a `DecodedWorld` (the slim geometries
/// the per-family providers borrow).
#[derive(Clone, Debug, PartialEq)]
pub enum DecodedSlimWorld {
    Q1(Q1WorldGeometry),
    Q2(Q2WorldGeometry),
    Q3(Q3WorldGeometry),
}

/// `createSceneQueries(world: DecodedWorld)` in `world/collision/index.ts`:
/// the single decoded-world entry point. Providers borrow the slim
/// geometry, so this returns owned geometry; the host then borrows
/// it for `create_scene_queries_q1`/`q2`/`q3` (or the Q3
/// `decoded_collision_map` + `Q3Collision` pair).
pub fn create_scene_queries(world: &DecodedWorld) -> DecodedSlimWorld {
    match world {
        DecodedWorld::Q1(geometry) => DecodedSlimWorld::Q1(q1_geometry_from_full(geometry)),
        DecodedWorld::Q2(geometry) => DecodedSlimWorld::Q2(q2_geometry_from_full(geometry)),
        DecodedWorld::Q3(geometry) => DecodedSlimWorld::Q3(q3_geometry_from_full(geometry)),
    }
}

/// Geometry family of a decoded world (`geometry.kind` in `index.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedSceneGeometryKind {
    Q1,
    Q2,
    Q3,
}

impl SharedSceneGeometryKind {
    pub fn from_decoded(world: &DecodedWorld) -> Self {
        match world {
            DecodedWorld::Q1(_) => SharedSceneGeometryKind::Q1,
            DecodedWorld::Q2(_) => SharedSceneGeometryKind::Q2,
            DecodedWorld::Q3(_) => SharedSceneGeometryKind::Q3,
        }
    }

    pub fn from_slim(world: &DecodedSlimWorld) -> Self {
        match world {
            DecodedSlimWorld::Q1(_) => SharedSceneGeometryKind::Q1,
            DecodedSlimWorld::Q2(_) => SharedSceneGeometryKind::Q2,
            DecodedSlimWorld::Q3(_) => SharedSceneGeometryKind::Q3,
        }
    }

    pub fn is_q1(self) -> bool {
        self == SharedSceneGeometryKind::Q1
    }

    pub fn is_q2(self) -> bool {
        self == SharedSceneGeometryKind::Q2
    }

    pub fn is_q3(self) -> bool {
        self == SharedSceneGeometryKind::Q3
    }
}

impl DecodedSlimWorld {
    /// Borrowed provider dispatch over the owned slim geometry: the
    /// Q1/Q2 legs of the single-world entry. Q3 needs a
    /// `CollisionMapData` derived from slim Q3 geometry
    /// (`decoded_collision_map`); the host passes that map to
    /// `create_scene_queries_q3`.
    pub fn queries<'a>(&'a self, numeric: NumericOperations) -> Option<SharedSceneQueries<'a>> {
        match self {
            DecodedSlimWorld::Q1(geometry) => Some(create_scene_queries_q1(geometry, numeric)),
            DecodedSlimWorld::Q2(geometry) => Some(create_scene_queries_q2(geometry, numeric)),
            DecodedSlimWorld::Q3(_) => None,
        }
    }
}

impl<'a> SharedSceneQueries<'a> {
    /// `SharedSceneQueries.trace` in `index.ts`.
    pub fn trace(&mut self, query: &TraceQuery) -> TraceResult {
        match self {
            SharedSceneQueries::Q1(scene) => scene.trace(query),
            SharedSceneQueries::Q2(scene) => scene.trace(query),
            SharedSceneQueries::Q3(scene) => scene.trace(query),
        }
    }

    /// `SharedSceneQueries.traceExcluding` in `index.ts`. The Q2/Q3
    /// providers have no actor loop, so the exclusion list is ignored
    /// there (geometry-only dispatch, matching their TS behavior when no
    /// actors are linked).
    pub fn trace_excluding(&mut self, query: &TraceQuery, excluded: &[ActorId]) -> TraceResult {
        match self {
            SharedSceneQueries::Q1(scene) => scene.trace_excluding(query, excluded),
            SharedSceneQueries::Q2(scene) => scene.trace(query),
            SharedSceneQueries::Q3(scene) => scene.trace(query),
        }
    }

    /// `SharedSceneQueries.pointContents` in `index.ts`.
    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        match self {
            SharedSceneQueries::Q1(scene) => scene.point_contents(query),
            SharedSceneQueries::Q2(scene) => scene.point_contents(query),
            SharedSceneQueries::Q3(scene) => scene.point_contents(query),
        }
    }

    /// `SharedSceneQueries.pointLeaf` in `index.ts`.
    pub fn point_leaf(&self, point: Vec3) -> i32 {
        match self {
            SharedSceneQueries::Q1(scene) => scene.point_leaf(point) as i32,
            SharedSceneQueries::Q2(scene) => scene.point_leaf(point) as i32,
            SharedSceneQueries::Q3(scene) => scene.point_leaf(point),
        }
    }

    /// `SharedSceneQueries.leafCluster` in `index.ts`.
    pub fn leaf_cluster(&self, leaf: i32) -> i32 {
        match self {
            SharedSceneQueries::Q1(_) => Q1SceneQueries::leaf_cluster(leaf as u32),
            SharedSceneQueries::Q2(scene) => scene.leaf_cluster(leaf as u32),
            SharedSceneQueries::Q3(scene) => scene.leaf_cluster(leaf),
        }
    }

    /// `SharedSceneQueries.leafArea` in `index.ts`.
    pub fn leaf_area(&self, leaf: i32) -> i32 {
        match self {
            SharedSceneQueries::Q1(_) => Q1SceneQueries::leaf_area(leaf as u32),
            SharedSceneQueries::Q2(scene) => scene.leaf_area(leaf as u32),
            SharedSceneQueries::Q3(scene) => scene.leaf_area(leaf),
        }
    }

    /// `SharedSceneQueries.modelBounds` in `index.ts`.
    pub fn model_bounds(&self, model: usize) -> Bounds {
        match self {
            SharedSceneQueries::Q1(scene) => scene.model_bounds(model),
            SharedSceneQueries::Q2(scene) => scene.model_bounds(model),
            SharedSceneQueries::Q3(scene) => scene.model_bounds(model),
        }
    }

    /// `SharedSceneQueries.boxLeaves` in `index.ts`.
    pub fn box_leaves(&self, bounds: &Bounds, limit: usize) -> LeafQueryResult {
        match self {
            SharedSceneQueries::Q1(scene) => box_leaves_to_result(scene.box_leaves(bounds, limit)),
            SharedSceneQueries::Q2(scene) => box_leaves_to_result(scene.box_leaves(bounds, limit)),
            SharedSceneQueries::Q3(scene) => {
                q3_box_leaves_to_result(scene.box_leaves(bounds, limit))
            }
        }
    }

    /// `SharedSceneQueries.areasConnected` in `index.ts`.
    pub fn areas_connected(&self, first: i32, second: i32) -> bool {
        match self {
            SharedSceneQueries::Q1(_) => {
                Q1SceneQueries::areas_connected(first as u32, second as u32)
            }
            SharedSceneQueries::Q2(scene) => scene.areas_connected(first as u32, second as u32),
            SharedSceneQueries::Q3(scene) => scene.areas_connected(first, second),
        }
    }

    /// `SharedSceneQueries.areaBits` in `index.ts`.
    pub fn area_bits(&self, area: i32) -> Vec<u8> {
        match self {
            SharedSceneQueries::Q1(_) => Q1SceneQueries::area_bits(area as u32),
            SharedSceneQueries::Q2(scene) => scene.area_bits(area as u32),
            SharedSceneQueries::Q3(scene) => scene.area_bits(area),
        }
    }

    /// `SharedSceneQueries.clusterVisible` in `index.ts` (`phs` selects the
    /// PHS table, otherwise the PVS table).
    pub fn cluster_visible(&mut self, from: i32, to: i32, phs: bool) -> bool {
        match self {
            SharedSceneQueries::Q1(scene) => scene.cluster_visible(from, to, phs),
            SharedSceneQueries::Q2(scene) => scene.cluster_visible(from, to, phs),
            SharedSceneQueries::Q3(scene) => scene.cluster_visible(from, to, phs),
        }
    }

    /// `SharedSceneQueries.setAreaPortalState` in `index.ts` (Q2 only).
    /// Direct provider write: with no contribution entries this matches
    /// the TS `open || count > 0` effective value; the contribution
    /// composition lives in the host session (`SharedSceneLink`).
    pub fn set_area_portal_state(&mut self, portal: i32, open: bool) -> Result<(), String> {
        match self {
            SharedSceneQueries::Q1(_) | SharedSceneQueries::Q3(_) => {
                Err("Portal identifiers belong to Quake II maps".to_string())
            }
            SharedSceneQueries::Q2(scene) => {
                scene.set_area_portal_state(portal, open);
                Ok(())
            }
        }
    }

    /// `SharedSceneQueries.q2PortalState` in `index.ts` (Q2 only).
    pub fn q2_portal_state(&self) -> Result<Vec<i32>, String> {
        match self {
            SharedSceneQueries::Q1(_) | SharedSceneQueries::Q3(_) => {
                Err("Portal identifiers belong to Quake II maps".to_string())
            }
            SharedSceneQueries::Q2(scene) => Ok(scene.portal_state()),
        }
    }

    /// `SharedSceneQueries.adjustAreaPortalState` in `index.ts` (Q3 only).
    pub fn adjust_area_portal_state(
        &self,
        first: i32,
        second: i32,
        open: bool,
    ) -> Result<(), String> {
        match self {
            SharedSceneQueries::Q1(_) | SharedSceneQueries::Q2(_) => {
                Err("Area-pair portal references belong to Quake III maps".to_string())
            }
            SharedSceneQueries::Q3(scene) => {
                scene.adjust_area_portal_state(first, second, open);
                Ok(())
            }
        }
    }

    /// `SharedSceneQueries.nativeQ3ClipModels` in `index.ts`: the source
    /// clip models for Q3 geometry (`None` for Q1/Q2, the TS `null`).
    pub fn native_q3_clip_models(&self) -> Option<SourceClipModels<'_, 'a>> {
        match self {
            SharedSceneQueries::Q1(_) | SharedSceneQueries::Q2(_) => None,
            SharedSceneQueries::Q3(scene) => Some(SourceClipModels::new(scene.world())),
        }
    }
}

fn box_leaves_to_result(leaves: BoxLeaves) -> LeafQueryResult {
    LeafQueryResult {
        leaves: leaves.leaves.into_iter().map(|leaf| leaf as i32).collect(),
        topnode: leaves.topnode.map(|top| top as i32),
        overflow: leaves.overflow,
    }
}

fn q3_box_leaves_to_result(leaves: crate::q3_collision::LeafQueryResult) -> LeafQueryResult {
    LeafQueryResult {
        leaves: leaves.leaves.into_iter().map(|leaf| leaf as i32).collect(),
        topnode: leaves.topnode.map(|top| top as i32),
        overflow: leaves.overflowed,
    }
}

fn model_bounds_of(geometry: &Q1WorldGeometry, model: usize) -> Bounds {
    geometry
        .models
        .get(model)
        .map(|model| model.bounds)
        .unwrap_or_else(|| panic!("Unknown Quake model {model}"))
}

fn leaf_at(geometry: &Q1WorldGeometry, point: Vec3, model: usize) -> u32 {
    let root = geometry
        .models
        .get(model)
        .and_then(|model| model.headnodes.first().copied())
        .unwrap_or_else(|| panic!("Unknown Quake model {model}"));
    let mut child = if root < 0 {
        sgem::BspChild::Leaf {
            index: (-1 - root) as u32,
        }
    } else {
        sgem::BspChild::Node { index: root as u32 }
    };
    for _ in 0..=geometry.nodes.len() {
        if let sgem::BspChild::Leaf { index } = child {
            return index;
        }
        let sgem::BspChild::Node { index } = child else {
            continue;
        };
        let node = geometry.nodes.get(index as usize);
        let plane = node.and_then(|node| geometry.planes.get(node.plane as usize));
        let (node, plane) = match (node, plane) {
            (Some(node), Some(plane)) => (node, plane),
            _ => panic!("Invalid Quake BSP node"),
        };
        let d = point.x * plane.plane.normal.x
            + point.y * plane.plane.normal.y
            + point.z * plane.plane.normal.z
            - plane.plane.distance;
        child = node.children[if d < 0.0 { 1 } else { 0 }];
    }
    panic!("Cycle in Quake BSP");
}

fn q1_to_union(
    trace: crate::collision::TraceResult,
    model: u32,
    _query: &TraceQuery,
) -> TraceResult {
    let plane = trace.plane.unwrap_or_default();
    TraceResult::Q1 {
        fields: TraceFields {
            fraction: trace.fraction,
            end: trace.endpos,
            start_solid: trace.startsolid,
            all_solid: trace.allsolid,
            contact: if trace.fraction < 1.0 {
                TraceContact::Plane { plane }
            } else {
                TraceContact::None
            },
            hit: if trace.fraction < 1.0 || trace.startsolid {
                TraceHit::World { model }
            } else {
                TraceHit::None
            },
        },
        in_open: trace.in_open,
        in_water: trace.in_water,
        source_plane: plane,
        surface_flags: trace.surface_flags,
        contents: Some(trace.contents),
    }
}

fn with_start_solid(result: TraceResult, start_solid: bool) -> TraceResult {
    let mut fields = result.fields().clone();
    fields.start_solid = start_solid;
    match result {
        TraceResult::Q1 {
            fields: _,
            in_open,
            in_water,
            source_plane,
            surface_flags,
            contents,
        } => TraceResult::Q1 {
            fields,
            in_open,
            in_water,
            source_plane,
            surface_flags,
            contents,
        },
        TraceResult::Q2 {
            fields: _,
            contents,
            surface,
            source_plane,
            secondary,
        } => TraceResult::Q2 {
            fields,
            contents,
            surface,
            source_plane,
            secondary,
        },
        TraceResult::Q3 {
            fields: _,
            contents,
            surface_flags,
            source_plane,
        } => TraceResult::Q3 {
            fields,
            contents,
            surface_flags,
            source_plane,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::{translated_body_bounds, BodyState};
    use crate::spatial::ActorCollision;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::scene_trace::{Q1MoveKind, QueryTarget, TraceShape};

    #[test]
    fn symmetric_owner_passthrough_skips_pass_actors_owner() {
        let geom = Q1WorldGeometry {
            planes: Vec::new(),
            nodes: Vec::new(),
            leaves: vec![Q1Leaf {
                contents: -1,
                visibility_offset: None,
            }],
            models: vec![Q1WorldModel {
                bounds: Bounds {
                    min: vec3(-512.0, -512.0, -512.0),
                    max: vec3(512.0, 512.0, 512.0),
                },
                headnodes: vec![-1, -1, -1, -1],
                faces: (0, 0),
                visible_leaves: 0,
            }],
            clipnodes: Vec::new(),
            vertices: Vec::new(),
            edges: Vec::new(),
            surface_edges: Vec::new(),
            faces: Vec::new(),
            textures: Vec::new(),
            texture_info: Vec::new(),
            visibility: Vec::new(),
            brush_list: None,
        };
        let mut scene = Q1SceneQueries::new(
            &geom,
            NumericOperations::new(quake_contracts::numeric::NumericProfile::q3_binary32()),
        );
        let id_owner = create_identity_owner("test");
        let shooter = id_owner.actor(1, 0);
        let missile = id_owner.actor(2, 0);

        let shooter_state = BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            bounds: Bounds {
                min: vec3(-16.0, -16.0, -24.0),
                max: vec3(16.0, 16.0, 32.0),
            },
            ground: None,
        };
        scene
            .link(
                LinkedBody {
                    actor: shooter.clone(),
                    absolute_bounds: translated_body_bounds(&shooter_state),
                    state: shooter_state,
                    link_count: 1,
                },
                ActorCollision {
                    family: CollisionFamily::Q1,
                    shape: ActorCollisionShape::Box,
                    contents: -2,
                    owner: None,
                    q3_owner: None,
                    role: CollisionRole::Solid,
                    monster: false,
                    dead_monster: false,
                    q1_corpse: false,
                },
            )
            .unwrap();

        let missile_state = BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(1000.0, 0.0, 0.0),
            bounds: Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(0.0, 0.0, 0.0),
            },
            ground: None,
        };
        scene
            .link(
                LinkedBody {
                    actor: missile.clone(),
                    absolute_bounds: translated_body_bounds(&missile_state),
                    state: missile_state,
                    link_count: 1,
                },
                ActorCollision {
                    family: CollisionFamily::Q1,
                    shape: ActorCollisionShape::Box,
                    contents: -2,
                    owner: Some(shooter.clone()),
                    q3_owner: None,
                    role: CollisionRole::Solid,
                    monster: false,
                    dead_monster: false,
                    q1_corpse: false,
                },
            )
            .unwrap();

        // Tracing with pass_actor = missile must NOT collide with shooter (missile's owner).
        let query = TraceQuery {
            start: vec3(-20.0, 0.0, 0.0),
            end: vec3(40.0, 0.0, 0.0),
            shape: TraceShape::Point,
            target: QueryTarget::World,
            policy: TracePolicy::Q1 {
                movement: Q1MoveKind::Normal,
                hull: None,
                derived: false,
            },
            pass_actor: Some(missile),
        };
        let result = scene.trace(&query);
        assert_eq!(
            result.fields().fraction,
            1.0,
            "missile trace must pass through its own owner edict"
        );
        assert_eq!(result.fields().hit, TraceHit::None);
    }
}
