// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease advisory path (`bots/navigation/rerelease-path.ts`).
//!
//! Source advisory paths share the live graph; native monsters
//! execute their own movement. Node/link predicates live in
//! [`super`] (`rerelease_node_allowed`, `rerelease_link_allowed`,
//! `rerelease_link_type`); this module is the nearest-node
//! scan, the Dijkstra search over the shared graph, and the
//! result shaping.
//!
//! The live point trace and the live edge gate (`edgeAllowed`)
//! are the host seam: [`RereleasePathWorld`] supplies both over
//! the caller's graph.

use super::graph_build::TraceOutcome;
use super::{distance, MinHeap, NavigationEdge, NavigationNode, RereleasePathRequest, TravelMode};
use quake_contracts::math::Vec3;
use std::collections::HashMap;

/// `RereleasePathRequest` in `rerelease-path.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleasePathQuery {
    pub start: Vec3,
    pub goal: Vec3,
    pub flags: u32,
    pub move_distance: f32,
    pub ignore_node_flags: bool,
    pub min_height: f32,
    pub max_height: f32,
    pub radius: f32,
    pub drop_height: f64,
    pub jump_height: f64,
}

impl RereleasePathQuery {
    fn predicates(&self) -> RereleasePathRequest {
        RereleasePathRequest {
            flags: self.flags,
            ignore_node_flags: self.ignore_node_flags,
            drop_height: self.drop_height,
            jump_height: self.jump_height,
        }
    }
}

/// `RereleasePathInfo` in `rerelease-path.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePathInfo {
    pub code: u32,
    pub distance_squared: f64,
    pub points: Vec<Vec3>,
    pub first: Vec3,
    pub second: Vec3,
    pub link_type: u32,
}

fn zero() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

fn failure(code: u32) -> RereleasePathInfo {
    RereleasePathInfo {
        code,
        distance_squared: 0.0,
        points: Vec::new(),
        first: zero(),
        second: zero(),
        link_type: 0,
    }
}

/// Live-world seam for the advisory search: point traces
/// (`world.scene.trace` with a point shape) and the live edge
/// gate (`runtime.edgeAllowed`).
pub trait RereleasePathWorld {
    fn trace_point(&self, start: Vec3, end: Vec3) -> TraceOutcome;
    fn edge_allowed(&self, edge: &NavigationEdge) -> bool;
}

/// `rereleasePathToGoal` in `rerelease-path.ts`.
///
/// `nodes`/`edges` are the shared graph in scan order;
/// `world` supplies the point traces and the live edge gate.
pub fn rerelease_path_to_goal(
    nodes: &[NavigationNode],
    edges: &[NavigationEdge],
    world: &dyn RereleasePathWorld,
    request: &RereleasePathQuery,
) -> RereleasePathInfo {
    if nodes.is_empty() {
        return failure(8);
    }
    if request.flags & 3 == 0 {
        return failure(12);
    }
    let predicates = request.predicates();
    let by_id: HashMap<u32, usize> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id, index))
        .collect();
    let mut outgoing: HashMap<u32, Vec<usize>> = HashMap::new();
    for (index, edge) in edges.iter().enumerate() {
        outgoing.entry(edge.from).or_default().push(index);
    }
    let nearest = |point: Vec3| -> Option<NavigationNode> {
        let limit = if request.radius > 0.0 {
            request.radius
        } else {
            512.0
        };
        let min_height = if request.min_height > 0.0 {
            request.min_height
        } else {
            64.0
        };
        let max_height = if request.max_height > 0.0 {
            request.max_height
        } else {
            64.0
        };
        let mut candidates: Vec<(NavigationNode, f32, usize)> = Vec::new();
        for (order, node) in nodes.iter().enumerate() {
            if !super::rerelease_node_allowed(node, &predicates)
                || node.origin.z < point.z - min_height
                || node.origin.z > point.z + max_height
            {
                continue;
            }
            let horizontal =
                ((node.origin.x - point.x).powi(2) + (node.origin.y - point.y).powi(2)).sqrt();
            if horizontal <= limit {
                candidates.push((*node, horizontal, order));
            }
        }
        // Nearest first, so only the candidates closer than the
        // winner are traced; of equal distances the later node
        // wins, as a forward scan would.
        candidates.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.2.cmp(&a.2))
        });
        for (node, _, _) in candidates {
            let target = Vec3 {
                x: node.origin.x,
                y: node.origin.y,
                z: node.origin.z + 32.0,
            };
            let probe = world.trace_point(point, target);
            if probe.fraction < 1.0 || probe.start_solid || probe.all_solid {
                continue;
            }
            return Some(node);
        }
        None
    };
    let Some(start) = nearest(request.start) else {
        return failure(9);
    };
    let Some(goal) = nearest(request.goal) else {
        return failure(10);
    };
    if start.id == goal.id || distance(request.start, goal.origin) <= request.move_distance as f64 {
        return failure(0);
    }
    if !request.ignore_node_flags {
        if world.trace_point(request.start, request.start).start_solid {
            return failure(6);
        }
        if world.trace_point(request.goal, request.goal).start_solid {
            return failure(7);
        }
    }
    let mut costs: HashMap<u32, f64> = HashMap::new();
    costs.insert(start.id, 0.0);
    let mut previous: HashMap<u32, usize> = HashMap::new();
    let mut queue = MinHeap::new(|item: &(u32, f64)| item.1);
    queue.push((start.id, 0.0));
    let mut allowed: HashMap<u32, bool> = HashMap::new();
    while let Some((current, cost)) = queue.pop() {
        if costs.get(&current) != Some(&cost) {
            continue;
        }
        if current == goal.id {
            break;
        }
        let Some(edge_indexes) = outgoing.get(&current) else {
            continue;
        };
        for &edge_index in edge_indexes {
            let edge = &edges[edge_index];
            let Some(&node_index) = by_id.get(&edge.to) else {
                continue;
            };
            let node = nodes[node_index];
            if !super::rerelease_node_allowed(&node, &predicates)
                || !super::rerelease_link_allowed(edge, &predicates)
            {
                continue;
            }
            let usable = *allowed
                .entry(edge.id)
                .or_insert_with(|| world.edge_allowed(edge));
            if !usable {
                continue;
            }
            let from_origin = by_id
                .get(&edge.from)
                .map(|&index| nodes[index].origin)
                .unwrap_or(edge.start);
            let step = if edge.mode == TravelMode::Teleport {
                1.0
            } else {
                distance(from_origin, node.origin)
            };
            let next = cost + step;
            if next >= costs.get(&edge.to).copied().unwrap_or(f64::INFINITY) {
                continue;
            }
            costs.insert(edge.to, next);
            previous.insert(edge.to, edge_index);
            queue.push((edge.to, next));
        }
    }
    if !previous.contains_key(&goal.id) {
        return failure(11);
    }
    let mut found_edges: Vec<usize> = Vec::new();
    let mut found_nodes: Vec<NavigationNode> = vec![goal];
    let mut cursor = goal.id;
    while cursor != start.id {
        let Some(&edge_index) = previous.get(&cursor) else {
            panic!("Invalid shared navigation predecessor chain");
        };
        if found_edges.len() >= nodes.len() {
            panic!("Invalid shared navigation predecessor chain");
        }
        let edge = &edges[edge_index];
        let Some(&from_index) = by_id.get(&edge.from) else {
            panic!("Missing shared navigation predecessor");
        };
        found_edges.push(edge_index);
        found_nodes.push(nodes[from_index]);
        cursor = edge.from;
    }
    found_nodes.reverse();
    found_edges.reverse();
    let first_edge = found_edges.first().map(|&index| &edges[index]);
    let mut first = 0usize;
    if !request.ignore_node_flags
        && first_edge
            .is_some_and(|edge| edge.mode == TravelMode::Walk || edge.mode == TravelMode::Crouch)
    {
        let dx = request.start.x - start.origin.x;
        let dy = request.start.y - start.origin.y;
        let length = (dx * dx + dy * dy).sqrt() as f64;
        let next = found_nodes.get(1);
        let skip = (length <= start.radius as f64
            && (request.start.z - start.origin.z).abs() <= 64.0)
            || (length > 0.0
                && next.is_some_and(|node| {
                    dx as f64 * (node.origin.x - start.origin.x) as f64
                        + dy as f64 * (node.origin.y - start.origin.y) as f64
                        > start.radius as f64 * length
                }));
        if skip {
            first = 1;
        }
    }
    let selected = &found_nodes[first..];
    let first_node = selected
        .first()
        .copied()
        .expect("Empty shared navigation result");
    let mut walked = 0.0;
    let mut at = request.start;
    for node in selected {
        walked += distance(at, node.origin);
        at = node.origin;
    }
    walked += distance(at, request.goal);
    let mut points: Vec<Vec3> = selected.iter().map(|node| node.origin).collect();
    if distance(request.start, first_node.origin) > 64.0 {
        points.insert(0, request.start);
    }
    if distance(goal.origin, request.goal) > 64.0 {
        points.push(request.goal);
    }
    let traversal =
        !request.ignore_node_flags && first_edge.is_some_and(|edge| edge.hint.is_some());
    RereleasePathInfo {
        code: if request.ignore_node_flags {
            3
        } else if traversal {
            2
        } else {
            4
        },
        distance_squared: walked * walked,
        points,
        first: if request.ignore_node_flags {
            zero()
        } else if traversal {
            first_edge.expect("traversal edge").start
        } else {
            first_node.origin
        },
        second: if request.ignore_node_flags {
            zero()
        } else if traversal {
            first_edge.expect("traversal edge").end
        } else {
            selected
                .get(1)
                .map(|node| node.origin)
                .unwrap_or(request.goal)
        },
        link_type: first_edge.map(super::rerelease_link_type).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::{NavKind, NavigationSource};
    use quake_contracts::math::{bounds, vec3};

    fn trace_open(start: Vec3, _end: Vec3) -> TraceOutcome {
        TraceOutcome {
            start_solid: false,
            all_solid: false,
            fraction: 1.0,
            end: start,
            plane_normal_z: None,
            hit_actor: None,
        }
    }

    struct StubWorld;

    impl RereleasePathWorld for StubWorld {
        fn trace_point(&self, start: Vec3, end: Vec3) -> TraceOutcome {
            trace_open(start, end)
        }
        fn edge_allowed(&self, _edge: &NavigationEdge) -> bool {
            true
        }
    }

    fn node(id: u32, x: f32) -> NavigationNode {
        NavigationNode {
            id,
            origin: vec3(x, 0.0, 0.0),
            bounds: bounds(vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0)),
            radius: 64.0,
            contents: 0,
            flags: 16,
            presence: 0,
            source_cluster: None,
            source: NavigationSource::Nav {
                kind: NavKind::Nav3,
                node: id,
                link: None,
            },
        }
    }

    fn walk(id: u32, from: u32, to: u32, start: Vec3, end: Vec3) -> NavigationEdge {
        NavigationEdge {
            id,
            from,
            to,
            mode: TravelMode::Walk,
            start,
            end,
            travel_seconds: 1.0,
            source_travel_type: 0,
            source_flags: 0,
            hint: None,
            entity: None,
            source: NavigationSource::Nav {
                kind: NavKind::Nav3,
                node: from,
                link: None,
            },
        }
    }

    fn query() -> RereleasePathQuery {
        RereleasePathQuery {
            start: vec3(0.0, 0.0, 0.0),
            goal: vec3(100.0, 0.0, 0.0),
            flags: 1,
            move_distance: 0.0,
            ignore_node_flags: false,
            min_height: 0.0,
            max_height: 0.0,
            radius: 0.0,
            drop_height: 0.0,
            jump_height: 0.0,
        }
    }

    #[test]
    fn advisory_path_finds_two_nodes() {
        let nodes = vec![node(0, 0.0), node(1, 100.0)];
        let edges = vec![
            walk(0, 0, 1, vec3(0.0, 0.0, 0.0), vec3(100.0, 0.0, 0.0)),
            walk(1, 1, 0, vec3(100.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0)),
        ];
        let result = rerelease_path_to_goal(&nodes, &edges, &StubWorld, &query());
        assert_eq!(result.code, 4);
        assert!(result.distance_squared > 0.0);
        assert_eq!(result.points.len(), 2);
        assert_eq!(result.link_type, 0);
    }

    #[test]
    fn empty_graph_and_flag_guards() {
        assert_eq!(
            rerelease_path_to_goal(&[], &[], &StubWorld, &query()).code,
            8
        );
        let mut flagged = query();
        flagged.flags = 0;
        assert_eq!(
            rerelease_path_to_goal(&[node(0, 0.0)], &[], &StubWorld, &flagged).code,
            12
        );
    }
}
