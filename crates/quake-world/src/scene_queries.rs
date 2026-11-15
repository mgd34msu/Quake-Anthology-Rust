// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene query dispatcher skeleton (`world/collision/index.ts`).
//! Q1 geometry only: world traces go through the native-hull path,
//! all actors through `trace_actor_body`; Q2/Q3 providers are not yet
//! ported. PVS/PHS cluster visibility is ported (`crate::pvs`).

use crate::actor_trace::trace_actor_body;
use crate::body::LinkedBody;
use crate::collision::hull_point_contents;
use crate::collision2::{actor_contents, contents_block, CollisionFamily};
use crate::q1_provider::{derived_sweep_trace, native_hull_trace, swept_bounds};
use crate::spatial::{ActorCollisionShape, CollisionRole, SpatialActor, SpatialIndex};
use quake_contracts::identity::{same_actor, ActorId};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::Q1WorldGeometry;
mod sgem {
    pub use quake_contracts::scene::BspChild;
}
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, TraceContact, TraceFields, TraceHit, TracePolicy,
    TraceQuery, TraceResult,
};
use quake_core::numeric::NumericOperations;

#[path = "scene_goldens.rs"]
#[allow(dead_code)]
mod scene_goldens;

#[path = "scene2_goldens.rs"]
#[allow(dead_code)]
mod scene2_goldens;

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
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Plane;
    use quake_contracts::numeric::NumericProfile;

    fn num(value: f32) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        format!("{}", value as f64)
    }

    fn result_string(result: &TraceResult) -> String {
        let fields = result.fields();
        let base = format!(
            "fraction={},allSolid={},startSolid={},hit={},contents={}",
            num(fields.fraction),
            fields.all_solid,
            fields.start_solid,
            match fields.hit {
                TraceHit::None => "none",
                TraceHit::World { .. } => "world",
                TraceHit::Actor { .. } => "actor",
            },
            match result {
                TraceResult::Q1 { contents, .. } =>
                    contents.map_or("undef".to_string(), |c| c.to_string()),
                TraceResult::Q2 { contents, .. } => contents.to_string(),
                TraceResult::Q3 { .. } => "q3".to_string(),
            }
        );
        base
    }

    fn geometry() -> Q1WorldGeometry {
        use quake_contracts::scene::{BspNode, BspPlane, Q1Leaf, Q1WorldModel};
        Q1WorldGeometry {
            planes: vec![BspPlane {
                plane: Plane {
                    normal: vec3(1.0, 0.0, 0.0),
                    distance: 0.0,
                },
                plane_type: 0,
                signbits: 0,
            }],
            nodes: vec![BspNode {
                plane: 0,
                children: [
                    sgem::BspChild::Leaf { index: 0 },
                    sgem::BspChild::Leaf { index: 1 },
                ],
            }],
            leaves: vec![
                Q1Leaf {
                    contents: -2,
                    visibility_offset: None,
                },
                Q1Leaf {
                    contents: -1,
                    visibility_offset: None,
                },
            ],
            models: vec![Q1WorldModel {
                bounds: Bounds {
                    min: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    max: Vec3 {
                        x: 16.0,
                        y: 16.0,
                        z: 16.0,
                    },
                },
                headnodes: vec![0, 0, 0, 0],
                faces: (0, 0),
                visible_leaves: 1,
            }],
            vertices: Vec::new(),
            edges: Vec::new(),
            surface_edges: Vec::new(),
            faces: Vec::new(),
            textures: Vec::new(),
            texture_info: Vec::new(),
            visibility: Vec::new(),
            brush_list: None,
            clipnodes: vec![quake_contracts::scene::Q1ClipNode {
                plane: 0,
                children: [
                    quake_contracts::scene::Q1ClipChild::Contents { value: -1 },
                    quake_contracts::scene::Q1ClipChild::Contents { value: -2 },
                ],
            }],
        }
    }

    fn link_actor(
        owner: &quake_contracts::identity::IdentityOwner,
    ) -> (LinkedBody, crate::spatial::ActorCollision) {
        let origin = vec3(-4.0, 0.0, 0.0);
        let body = LinkedBody {
            actor: owner.actor(1, 1),
            state: crate::body::BodyState {
                origin,
                angles: vec3(0.0, 0.0, 0.0),
                velocity: vec3(0.0, 0.0, 0.0),
                bounds: Bounds {
                    min: vec3(-6.0, -2.0, -2.0),
                    max: vec3(-2.0, 2.0, 2.0),
                },
                ground: None,
            },
            absolute_bounds: Bounds {
                min: vec3(-6.0, -2.0, -2.0),
                max: vec3(-2.0, 2.0, 2.0),
            },
            link_count: 1,
        };
        let collision = crate::spatial::ActorCollision {
            family: CollisionFamily::Q1,
            shape: ActorCollisionShape::Box,
            contents: -2,
            owner: None,
            q3_owner: None,
            role: CollisionRole::Solid,
            monster: false,
            dead_monster: false,
            q1_corpse: false,
        };
        (body, collision)
    }

    fn run_case(case: &scene_goldens::SceneCase) -> Vec<(String, String)> {
        let owner = create_identity_owner("scene-test");
        let numeric = NumericOperations::new(NumericProfile::q3_binary32());
        let query = TraceQuery {
            start: vec3(-8.0, 0.0, 0.0),
            end: vec3(8.0, 0.0, 0.0),
            shape: quake_contracts::scene_trace::TraceShape::Point,
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: TracePolicy::Q1 {
                movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
                hull: None,
                derived: false,
            },
            pass_actor: None,
        };
        let mut out = Vec::new();
        match case.name {
            "scene" => {
                let geom = geometry();
                let scene = Q1SceneQueries::new(
                    &geom,
                    NumericOperations::new(NumericProfile::q3_binary32()),
                );
                out.push((
                    "scene-world".to_string(),
                    result_string(&scene.trace(&query)),
                ));
                let mut scene = Q1SceneQueries::new(
                    &geom,
                    NumericOperations::new(NumericProfile::q3_binary32()),
                );
                let (body, collision) = link_actor(&owner);
                scene.link(body, collision).unwrap();
                out.push((
                    "scene-actor".to_string(),
                    result_string(&scene.trace(&query)),
                ));
                let mut scene = Q1SceneQueries::new(&geom, numeric);
                let (body, collision) = link_actor(&owner);
                let actor = body.actor.clone();
                scene.link(body, collision).unwrap();
                out.push((
                    "scene-excluded".to_string(),
                    result_string(&scene.trace_excluding(&query, &[actor])),
                ));
            }
            _ => panic!("unknown case {}", case.name),
        }
        out
    }

    #[test]
    fn scene_match_oracle() {
        for &case in scene_goldens::SCENE_CASES {
            let got = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(got, expected, "scene case {}", case.name);
        }
    }

    #[test]
    fn scene_derived_match_oracle() {
        use quake_contracts::scene_trace::{Q1MoveKind, TraceShape};
        let geometry = geometry();
        let scene = Q1SceneQueries::new(
            &geometry,
            NumericOperations::new(NumericProfile::q3_binary32()),
        );
        let capsule = TraceShape::Capsule {
            bounds: Bounds {
                min: vec3(-1.0, -1.0, -2.0),
                max: vec3(1.0, 1.0, 2.0),
            },
        };
        let box_shape = TraceShape::Box {
            bounds: Bounds {
                min: vec3(-1.0, -1.0, -1.0),
                max: vec3(1.0, 1.0, 1.0),
            },
        };
        let policy = |derived| TracePolicy::Q1 {
            movement: Q1MoveKind::Normal,
            hull: None,
            derived,
        };
        let query = |start: Vec3, end: Vec3, shape: TraceShape, derived| TraceQuery {
            start,
            end,
            shape,
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: policy(derived),
            pass_actor: None,
        };
        let far = vec3(-8.0, 8.0, 8.0);
        let near = vec3(8.0, 8.0, 8.0);
        let short = vec3(-4.0, 8.0, 8.0);
        let got = vec![
            (
                "disp-capsule-hit".to_string(),
                result_string(&scene.trace(&query(far, near, capsule.clone(), false))),
            ),
            (
                "disp-capsule-miss".to_string(),
                result_string(&scene.trace(&query(far, short, capsule.clone(), false))),
            ),
            (
                "disp-box-derived-hit".to_string(),
                result_string(&scene.trace(&query(far, near, box_shape.clone(), true))),
            ),
            (
                "disp-box-native-hit".to_string(),
                result_string(&scene.trace(&query(far, near, box_shape.clone(), false))),
            ),
        ];
        let expected: Vec<(String, String)> = scene2_goldens::SCENE2_CASES[0]
            .obs
            .iter()
            .map(|obs| (obs.key.to_string(), obs.value.to_string()))
            .collect();
        assert_eq!(got, expected, "scene2 case");
    }
}
