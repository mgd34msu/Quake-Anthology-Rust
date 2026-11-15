// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease nav.
use super::*;
use crate::navigation::graph_build::{NavigationGraph, TraceOutcome};
use crate::navigation::movement::{TraversalAdmission, TraversalRequest};
use crate::navigation::runtime::{NavWorld, NavigationRoutePrediction, NavigationRuntime};
use crate::navigation::{
    NavEntityState, NavKind, NavigationEntityBinding, NavigationNode, NavigationProfile,
    NavigationSource, TravelMode, KEX_TRAVEL_TRAIN,
};
use quake_contracts::math::{bounds, vec3, Vec3};

#[test]
fn link_and_steer() {
    assert!(nav_link_is_jump(1));
    assert!(nav_link_is_jump(5));
    assert!(!nav_link_is_jump(0));
    assert!(nav_link_is_entity(2));
    assert!(nav_link_is_entity(7));
    assert!(!nav_link_is_entity(1));
    assert_eq!(PLAN_START_ABOVE, 56.0);
    let caps = NavTraverseCaps::default_caps();
    assert!(caps.jump && caps.swim);
    assert_eq!(
        steer_direction((0.0, 0.0, 0.0), (0.0, 0.0, 0.0)),
        (0.0, 0.0, 0.0)
    );
    assert_eq!(nav_link_type_from_int(3), Some(3));
    assert_eq!(nav_link_type_from_int(11), None);
    let d = steer_direction((0.0, 0.0, 0.0), (3.0, 4.0, 9.0));
    assert!((d.0 - 0.6).abs() < 0.001 && (d.1 - 0.8).abs() < 0.001);
}

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    vec3(x, y, z)
}

fn prof() -> NavigationProfile {
    NavigationProfile {
        shape_bounds: bounds(v(-16.0, -16.0, -24.0), v(16.0, 16.0, 0.0)),
        crouched_shape_bounds: None,
        has_crouch: false,
        capabilities: [
            TravelMode::Walk,
            TravelMode::Crouch,
            TravelMode::Mover,
            TravelMode::Swim,
            TravelMode::Jump,
            TravelMode::Drop,
            TravelMode::Ladder,
            TravelMode::Teleport,
        ]
        .into_iter()
        .collect(),
        team: None,
        monster: false,
        maximum_step: 18.0,
        maximum_drop: 128.0,
        minimum_floor_normal: 0.7,
        movement_family: crate::navigation::MovementFamily::Q2,
        policy_family: crate::navigation::MovementFamily::Q2,
        movement_kind: crate::navigation::movement::MovementKind::Q2Classic,
        movement_id: 0,
    }
}

fn node(id: u32) -> NavigationNode {
    NavigationNode {
        id,
        origin: v(id as f32 * 10.0, 0.0, 0.0),
        bounds: bounds(
            v(id as f32 * 10.0 - 1.0, -1.0, -1.0),
            v(id as f32 * 10.0 + 1.0, 1.0, 1.0),
        ),
        radius: 0.0,
        contents: 0,
        flags: 0,
        presence: 0,
        source_cluster: None,
        source: NavigationSource::Nav {
            kind: NavKind::Nav3,
            node: id,
            link: None,
        },
    }
}

fn edge(id: u32, from: u32, to: u32, mode: TravelMode) -> crate::navigation::NavigationEdge {
    crate::navigation::NavigationEdge {
        id,
        from,
        to,
        mode,
        start: v(from as f32 * 10.0, 0.0, 0.0),
        end: v(to as f32 * 10.0, 0.0, 0.0),
        travel_seconds: 0.5,
        source_travel_type: 2,
        source_flags: 0,
        hint: None,
        entity: None,
        source: NavigationSource::Nav {
            kind: NavKind::Nav3,
            node: from,
            link: Some(id),
        },
    }
}

fn mover_train_edge(id: u32, from: u32, to: u32) -> crate::navigation::NavigationEdge {
    crate::navigation::NavigationEdge {
        id,
        from,
        to,
        mode: TravelMode::Mover,
        start: v(from as f32 * 10.0, 0.0, 0.0),
        end: v(to as f32 * 10.0, 0.0, 0.0),
        travel_seconds: 0.5,
        source_travel_type: KEX_TRAVEL_TRAIN,
        source_flags: 0,
        hint: None,
        entity: Some(NavigationEntityBinding {
            model: Some(7),
            bounds: bounds(v(-1.0, -1.0, -1.0), v(1.0, 1.0, 1.0)),
            raw: vec![],
        }),
        source: NavigationSource::Nav {
            kind: NavKind::Nav3,
            node: from,
            link: Some(id),
        },
    }
}

struct World;

impl crate::navigation::graph_build::NavWorld for World {
    fn trace_for(&self, _profile: &NavigationProfile, _start: Vec3, end: Vec3) -> TraceOutcome {
        TraceOutcome {
            start_solid: false,
            all_solid: false,
            fraction: 1.0,
            end,
            plane_normal_z: Some(1.0),
            hit_actor: None,
        }
    }
    fn contents_for(&self, _profile: &NavigationProfile, _point: Vec3) -> u32 {
        0
    }
}

impl NavWorld for World {
    fn revision(&self) -> u32 {
        1
    }
    fn pass_actor(&self) -> Option<u32> {
        None
    }
    fn entity(&self, _binding: &NavigationEntityBinding) -> Option<NavEntityState> {
        None
    }
    fn hazard(&self, _bounds: quake_contracts::math::Bounds) -> bool {
        false
    }
    fn admit(
        &mut self,
        _request: &TraversalRequest,
        _profile: &NavigationProfile,
    ) -> TraversalAdmission {
        TraversalAdmission::Admitted {
            seconds: 0.25,
            trajectory: vec![v(0.0, 0.0, 0.0), v(1.0, 1.0, 1.0)],
        }
    }
    fn begin_route(&mut self, _profile: &NavigationProfile) -> Box<dyn NavigationRoutePrediction> {
        struct RoutePrediction;
        impl NavigationRoutePrediction for RoutePrediction {
            fn admit(&mut self, request: &TraversalRequest) -> TraversalAdmission {
                TraversalAdmission::Admitted {
                    seconds: 0.25,
                    trajectory: vec![request.from, request.to],
                }
            }
        }
        Box::new(RoutePrediction)
    }
}

fn adapter(
    nodes: Vec<NavigationNode>,
    edges: Vec<crate::navigation::NavigationEdge>,
) -> SourceRereleaseNavigation<'static> {
    let graph = NavigationGraph {
        map: crate::navigation::graph_build::NavMapIdentity {
            name: "mymap".to_string(),
            format: "q2".to_string(),
            digest: "d1".to_string(),
        },
        profile: prof(),
        nodes,
        edges,
        clusters: vec![],
        rejected: vec![],
    };
    let world: &'static mut World = Box::leak(Box::new(World));
    let runtime = NavigationRuntime::new(graph, None, 1.0, world).expect("runtime");
    SourceRereleaseNavigation::new(runtime, None)
}

#[test]
fn link_type_mapping() {
    let caps = NavTraverseCaps::default_caps();
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::Walk)), Some(0));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::Swim)), Some(0));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::Crouch)), Some(9));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::Ladder)), Some(10));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::Drop)), Some(3));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::Teleport)), Some(2));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::JumpPad)), Some(4));
    assert_eq!(nav_link_type(&mover_train_edge(0, 1, 2)), Some(7));
    assert_eq!(nav_link_type(&edge(0, 1, 2, TravelMode::RocketJump)), None);
    // Caps filter: no jump admits the walk edge but not the jump edge.
    assert!(plan_edge_eligible(&edge(0, 1, 2, TravelMode::Walk), &caps));
    let no_jump = NavTraverseCaps {
        jump: false,
        walk_off_ledge: true,
        entity_traversal: true,
        swim: true,
        max_drop: 0.0,
        max_jump_height: 0.0,
        avoid: None,
    };
    assert!(plan_edge_eligible(&edge(0, 1, 2, TravelMode::Jump), &caps));
    assert!(!plan_edge_eligible(
        &edge(0, 1, 2, TravelMode::Jump),
        &no_jump
    ));
    assert!(plan_edge_eligible(
        &edge(0, 1, 2, TravelMode::Walk),
        &no_jump
    ));
}

#[test]
fn adapter_plan_and_valid() {
    let mut nav = adapter(
        vec![node(1), node(2)],
        vec![edge(0, 1, 2, TravelMode::Walk)],
    );
    assert_eq!(nav.node_count(), 2);
    let options = NavPlanOptions::new();
    let path = nav
        .plan_path((10.0, 0.0, 0.0), (20.0, 0.0, 0.0), &options)
        .expect("path");
    assert_eq!(path.nodes, vec![1, 2]);
    assert_eq!(path.map_digest, "d1");
    assert!(nav.path_valid(&path));
    assert!(path.cost >= 0.0);
    // A tampered digest invalidates.
    let mut bad = path.clone();
    bad.map_digest = "other".to_string();
    assert!(!nav.path_valid(&bad));
    // Transport only answers for train links.
    let train_link = NavGraphLink {
        from: 1,
        to: 2,
        link_type: 7,
        traversal: None,
        entity_bounds: None,
    };
    let step = nav.transport(&train_link, (10.0, 0.0, 0.0));
    assert!(matches!(
        step,
        Some(crate::behavior::rerelease::path_follow::BotTransportStep::Unavailable)
    ));
    let walk_link = NavGraphLink {
        from: 1,
        to: 2,
        link_type: 0,
        traversal: None,
        entity_bounds: None,
    };
    assert!(nav.transport(&walk_link, (10.0, 0.0, 0.0)).is_none());
}
