// SPDX-License-Identifier: GPL-2.0-or-later
//! Auto-generated cross-game navigation graph and zero-scratch-alloc A* pathfinding
//! for Quake 1, Quake 2, and Quake 3 maps (Item 20).
//!
//! Seeds nodes from BSP spawn points, pickups, doors, jump pads, and flags, adds
//! grid-sampled floor nodes validated with [`WorldCollider::trace_ray`] and
//! [`WorldCollider::point_liquid`], detects walk/step/jump/drop links, and provides
//! fast A* pathfinding using reusable [`NavScratch`] buffers.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::player_controller::{LiquidKind, WorldCollider};

/// Semantic category of a navigation waypoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavNodeKind {
    Spawn,
    Pickup,
    Door,
    JumpPad,
    Floor,
    Flag,
}

/// Traversal action required to follow a directed navigation edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavEdgeKind {
    Walk,
    Step,
    Jump,
    Drop,
}

/// One directed link from a [`NavNode`] to another node index.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub struct NavEdge {
    pub to: usize,
    pub cost: f32,
    pub kind: NavEdgeKind,
}

/// One walkable waypoint in a [`NavGraph`].
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct NavNode {
    pub pos: [f32; 3],
    pub kind: NavNodeKind,
    pub edges: Vec<NavEdge>,
}

#[derive(Clone, Copy, Debug)]
struct OpenEntry {
    f_score: f32,
    node: usize,
}

impl PartialEq for OpenEntry {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node && self.f_score.to_bits() == other.f_score.to_bits()
    }
}

impl Eq for OpenEntry {}

impl Ord for OpenEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap by f_score.
        other
            .f_score
            .total_cmp(&self.f_score)
            .then_with(|| other.node.cmp(&self.node))
    }
}

impl PartialOrd for OpenEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Reusable scratch buffers for allocation-free repeated A* queries.
#[derive(Clone, Debug, Default)]
pub struct NavScratch {
    g_score: Vec<f32>,
    came_from: Vec<usize>,
    seen_gen: Vec<u32>,
    closed_gen: Vec<u32>,
    generation: u32,
    open: BinaryHeap<OpenEntry>,
}

impl NavScratch {
    pub fn new() -> Self {
        Self::default()
    }

    fn prepare(&mut self, node_count: usize) -> u32 {
        if self.g_score.len() < node_count {
            self.g_score.resize(node_count, f32::INFINITY);
            self.came_from.resize(node_count, usize::MAX);
            self.seen_gen.resize(node_count, 0);
            self.closed_gen.resize(node_count, 0);
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.seen_gen.fill(0);
            self.closed_gen.fill(0);
            self.generation = 1;
        }
        self.open.clear();
        self.generation
    }
}

/// Auto-generated waypoint navigation graph for a decoded BSP level.
#[derive(Clone, Debug, Default)]
pub struct NavGraph {
    nodes: Vec<NavNode>,
}

const MAX_NAV_NODES: usize = 256;
const MIN_NODE_SPACING_SQ: f32 = 44.0 * 44.0;
const MAX_LINK_DIST: f32 = 340.0;
const MAX_STEP_UP: f32 = 18.0;
const MAX_JUMP_UP: f32 = 48.0;
const MAX_DROP_DOWN: f32 = 240.0;

impl NavGraph {
    pub fn empty() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Build a navigation graph from semantic entity seeds and grid-sampled floor points
    /// validated against `collider`.
    pub fn build(
        seeds: &[([f32; 3], NavNodeKind)],
        world_bounds: ([f32; 3], [f32; 3]),
        collider: &WorldCollider,
    ) -> Self {
        let mut nodes: Vec<NavNode> = Vec::with_capacity(seeds.len().min(MAX_NAV_NODES) + 32);

        // 1. Insert semantic seeds (spawns, pickups, doors, jump pads, flags), snapping to floor.
        for &(raw_pos, kind) in seeds {
            if nodes.len() >= MAX_NAV_NODES {
                break;
            }
            let snapped = snap_to_floor(raw_pos, collider);
            if matches!(
                collider.point_liquid(snapped),
                LiquidKind::Lava | LiquidKind::Slime
            ) {
                continue;
            }
            if !has_nearby_node(&nodes, snapped, MIN_NODE_SPACING_SQ * 0.5) {
                nodes.push(NavNode {
                    pos: snapped,
                    kind,
                    edges: Vec::new(),
                });
            }
        }

        // 2. Grid-sample additional floor points across the world bounds at seed elevations.
        let (bmin, bmax) = world_bounds;
        let span_x = (bmax[0] - bmin[0]).max(0.0);
        let span_y = (bmax[1] - bmin[1]).max(0.0);
        if span_x > 64.0 && span_y > 64.0 && !nodes.is_empty() && nodes.len() < MAX_NAV_NODES {
            // Collect up to 4 distinct Z layers from existing seeds.
            let mut z_layers: Vec<f32> = Vec::with_capacity(4);
            for n in &nodes {
                if !z_layers.iter().any(|&z| (z - n.pos[2]).abs() < 64.0) {
                    z_layers.push(n.pos[2]);
                    if z_layers.len() >= 4 {
                        break;
                    }
                }
            }

            let step = ((span_x.max(span_y)) / 12.0).clamp(128.0, 256.0);
            let mut x = bmin[0] + step * 0.5;
            while x < bmax[0] && nodes.len() < MAX_NAV_NODES {
                let mut y = bmin[1] + step * 0.5;
                while y < bmax[1] && nodes.len() < MAX_NAV_NODES {
                    for &layer_z in &z_layers {
                        if nodes.len() >= MAX_NAV_NODES {
                            break;
                        }
                        let probe_top = [x, y, layer_z + 40.0];
                        let probe_bot = [x, y, layer_z - 128.0];
                        let tr = collider.trace_ray(probe_top, probe_bot);
                        if !tr.startsolid
                            && !tr.allsolid
                            && tr.fraction < 0.99
                            && tr.normal[2] > 0.7
                        {
                            let candidate = [tr.endpos[0], tr.endpos[1], tr.endpos[2] + 24.0];
                            // Verify headroom above floor.
                            let head = collider.trace_ray(
                                candidate,
                                [candidate[0], candidate[1], candidate[2] + 32.0],
                            );
                            if head.fraction >= 0.95
                                && !matches!(
                                    collider.point_liquid(candidate),
                                    LiquidKind::Lava | LiquidKind::Slime
                                )
                                && !has_nearby_node(&nodes, candidate, MIN_NODE_SPACING_SQ)
                            {
                                nodes.push(NavNode {
                                    pos: candidate,
                                    kind: NavNodeKind::Floor,
                                    edges: Vec::new(),
                                });
                            }
                        }
                    }
                    y += step;
                }
                x += step;
            }
        }

        // 3. Connect pairs within MAX_LINK_DIST using LOS + elevation rules.
        let count = nodes.len();
        let max_dist_sq = MAX_LINK_DIST * MAX_LINK_DIST;
        for i in 0..count {
            let a = nodes[i].pos;
            for j in (i + 1)..count {
                let b = nodes[j].pos;
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let dz = b[2] - a[2];
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if dist_sq > max_dist_sq || dist_sq < 1.0 {
                    continue;
                }
                // Check eye/waist line-of-sight between a and b.
                let eye_a = [a[0], a[1], a[2] + 16.0];
                let eye_b = [b[0], b[1], b[2] + 16.0];
                let los = collider.trace_ray(eye_a, eye_b);
                if los.fraction < 0.99 || los.startsolid || los.allsolid {
                    continue;
                }
                let dist = dist_sq.sqrt();
                if let Some((kind_ab, mult_ab)) = classify_link(dz) {
                    nodes[i].edges.push(NavEdge {
                        to: j,
                        cost: dist * mult_ab,
                        kind: kind_ab,
                    });
                }
                if let Some((kind_ba, mult_ba)) = classify_link(-dz) {
                    nodes[j].edges.push(NavEdge {
                        to: i,
                        cost: dist * mult_ba,
                        kind: kind_ba,
                    });
                }
            }
        }

        Self { nodes }
    }

    /// Build a navigation graph directly from a parsed Quake III `.aas` asset (`quake-bots`).
    pub fn from_aas(aas: &quake_bots::navigation::aas::AasAsset) -> Self {
        let mut area_to_node: Vec<Option<usize>> = vec![None; aas.areas.len()];
        let mut nodes: Vec<NavNode> = Vec::new();
        for (idx, area) in aas.areas.iter().enumerate() {
            let setting = aas.settings.get(idx);
            let has_reach = setting.is_some_and(|s| s.reach_count > 0);
            if idx == 0 || !has_reach {
                continue;
            }
            let pos = [area.center.x, area.center.y, area.center.z];
            if !pos.iter().all(|v| v.is_finite()) {
                continue;
            }
            let node_idx = nodes.len();
            area_to_node[idx] = Some(node_idx);
            nodes.push(NavNode {
                pos,
                kind: NavNodeKind::Floor,
                edges: Vec::new(),
            });
        }
        for (area_idx, setting) in aas.settings.iter().enumerate() {
            let Some(from_node) = area_to_node.get(area_idx).copied().flatten() else {
                continue;
            };
            if setting.first_reach < 0 || setting.reach_count <= 0 {
                continue;
            }
            let start = setting.first_reach as usize;
            let end = start.saturating_add(setting.reach_count as usize);
            for reach in aas
                .reachability
                .get(start..end.min(aas.reachability.len()))
                .into_iter()
                .flatten()
            {
                if reach.area < 0 {
                    continue;
                }
                // Filter out destination areas flagged as lava (8), slime (16), or donotenter (1024).
                if let Some(dest_setting) = aas.settings.get(reach.area as usize) {
                    if (dest_setting.contents & (8 | 16 | 1024)) != 0 {
                        continue;
                    }
                }
                let Some(to_node) = area_to_node.get(reach.area as usize).copied().flatten() else {
                    continue;
                };
                if from_node == to_node {
                    continue;
                }
                let travel_type = reach.travel_type & 0x00ff_ffff;
                // Skip invalid / specialty weapon-boost links (TRAVEL_INVALID=1, TRAVEL_ROCKETJUMP=12,
                // TRAVEL_BFGJUMP=13, TRAVEL_GRAPPLEHOOK=14).
                if matches!(travel_type, 1 | 12 | 13 | 14) {
                    continue;
                }
                let kind = match travel_type {
                    // TRAVEL_BARRIERJUMP=4, TRAVEL_JUMP=5, TRAVEL_WATERJUMP=9,
                    // TRAVEL_DOUBLEJUMP=15, TRAVEL_RAMPJUMP=16, TRAVEL_STRAFEJUMP=17, TRAVEL_JUMPPAD=18
                    4 | 5 | 9 | 15 | 16 | 17 | 18 => NavEdgeKind::Jump,
                    // TRAVEL_WALKOFFLEDGE=7
                    7 => NavEdgeKind::Drop,
                    _ => NavEdgeKind::Walk,
                };
                let cost = (f32::from(reach.travel_time) * 2.0).max(1.0);
                if !nodes[from_node].edges.iter().any(|e| e.to == to_node) {
                    nodes[from_node].edges.push(NavEdge {
                        to: to_node,
                        cost,
                        kind,
                    });
                }
            }
        }
        Self { nodes }
    }

    /// Build a navigation graph directly from a parsed Q1/Q2 Rerelease KEX `.nav` asset (`quake-bots`).
    pub fn from_kex_nav(kex: &quake_bots::navigation::nav::KexNavigationAsset) -> Self {
        let mut nodes: Vec<NavNode> = Vec::with_capacity(kex.nodes.len());
        for n in &kex.nodes {
            nodes.push(NavNode {
                pos: [n.origin.x, n.origin.y, n.origin.z],
                kind: NavNodeKind::Floor,
                edges: Vec::new(),
            });
        }
        for (i, n) in kex.nodes.iter().enumerate() {
            let start = usize::from(n.first_link);
            let end = start.saturating_add(usize::from(n.link_count));
            for link in kex
                .links
                .get(start..end.min(kex.links.len()))
                .into_iter()
                .flatten()
            {
                let to = usize::from(link.target);
                if to >= nodes.len() || to == i {
                    continue;
                }
                let d = dist_sq(nodes[i].pos, nodes[to].pos).sqrt().max(1.0);
                let dz = nodes[to].pos[2] - nodes[i].pos[2];
                let kind = if dz > MAX_STEP_UP {
                    NavEdgeKind::Jump
                } else if dz < -MAX_STEP_UP {
                    NavEdgeKind::Drop
                } else {
                    NavEdgeKind::Walk
                };
                if !nodes[i].edges.iter().any(|e| e.to == to) {
                    nodes[i].edges.push(NavEdge { to, cost: d, kind });
                }
            }
        }
        Self { nodes }
    }

    /// Add a node manually (useful for runtime links or tests) and return its index.
    #[allow(dead_code)]
    pub fn add_node(&mut self, pos: [f32; 3], kind: NavNodeKind) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(NavNode {
            pos,
            kind,
            edges: Vec::new(),
        });
        idx
    }

    /// Add a directed edge between two existing node indices.
    pub fn add_directed_edge(&mut self, from: usize, to: usize, cost: f32, kind: NavEdgeKind) {
        if from < self.nodes.len()
            && to < self.nodes.len()
            && from != to
            && !self.nodes[from].edges.iter().any(|e| e.to == to)
        {
            self.nodes[from].edges.push(NavEdge {
                to,
                cost: cost.max(1.0),
                kind,
            });
        }
    }

    #[allow(dead_code)]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[allow(dead_code)]
    pub fn nodes(&self) -> &[NavNode] {
        &self.nodes
    }

    /// Find the closest node index to `pos`.
    pub fn nearest_node(&self, pos: [f32; 3]) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            let d2 = dist_sq(pos, n.pos);
            if best.is_none_or(|(_, bd)| d2 < bd) {
                best = Some((i, d2));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Run A* pathfinding from `from` to `to` using reusable `scratch` buffers.
    /// Returns a list of world-space waypoints starting after `from` and ending at `to`.
    pub fn find_path(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        scratch: &mut NavScratch,
    ) -> Vec<[f32; 3]> {
        let n = self.nodes.len();
        if n == 0 {
            return Vec::new();
        }
        let Some(start_idx) = self.nearest_node(from) else {
            return Vec::new();
        };
        let Some(goal_idx) = self.nearest_node(to) else {
            return Vec::new();
        };
        if start_idx == goal_idx {
            return vec![self.nodes[goal_idx].pos, to];
        }

        let gen_id = scratch.prepare(n);
        let goal_pos = self.nodes[goal_idx].pos;
        scratch.g_score[start_idx] = 0.0;
        scratch.seen_gen[start_idx] = gen_id;
        scratch.came_from[start_idx] = usize::MAX;
        scratch.open.push(OpenEntry {
            f_score: dist(self.nodes[start_idx].pos, goal_pos),
            node: start_idx,
        });

        let mut found = false;
        while let Some(current) = scratch.open.pop() {
            let u = current.node;
            if scratch.closed_gen[u] == gen_id {
                continue;
            }
            if u == goal_idx {
                found = true;
                break;
            }
            scratch.closed_gen[u] = gen_id;
            let g_u = scratch.g_score[u];

            for edge in &self.nodes[u].edges {
                let v = edge.to;
                if scratch.closed_gen[v] == gen_id {
                    continue;
                }
                let tentative = g_u + edge.cost;
                let prev_g = if scratch.seen_gen[v] == gen_id {
                    scratch.g_score[v]
                } else {
                    f32::INFINITY
                };
                if tentative < prev_g {
                    scratch.seen_gen[v] = gen_id;
                    scratch.g_score[v] = tentative;
                    scratch.came_from[v] = u;
                    let f = tentative + dist(self.nodes[v].pos, goal_pos);
                    scratch.open.push(OpenEntry {
                        f_score: f,
                        node: v,
                    });
                }
            }
        }

        if !found {
            return Vec::new();
        }

        let mut indices = Vec::new();
        let mut cur = goal_idx;
        let mut guard = 0usize;
        while cur != usize::MAX && guard <= n {
            indices.push(cur);
            if cur == start_idx {
                break;
            }
            cur = scratch.came_from[cur];
            guard += 1;
        }
        indices.reverse();

        let mut path: Vec<[f32; 3]> = indices.into_iter().map(|i| self.nodes[i].pos).collect();
        if path
            .last()
            .is_none_or(|&last| dist_sq(last, to) > 16.0 * 16.0)
        {
            path.push(to);
        }
        path
    }
}

fn snap_to_floor(pos: [f32; 3], collider: &WorldCollider) -> [f32; 3] {
    let start = [pos[0], pos[1], pos[2] + 16.0];
    let end = [pos[0], pos[1], pos[2] - 128.0];
    let tr = collider.trace_ray(start, end);
    if !tr.startsolid && !tr.allsolid && tr.fraction < 0.99 && tr.normal[2] > 0.7 {
        [tr.endpos[0], tr.endpos[1], tr.endpos[2] + 24.0]
    } else {
        pos
    }
}

fn classify_link(dz: f32) -> Option<(NavEdgeKind, f32)> {
    if (-MAX_STEP_UP..=4.0).contains(&dz) {
        Some((NavEdgeKind::Walk, 1.0))
    } else if dz > 4.0 && dz <= MAX_STEP_UP {
        Some((NavEdgeKind::Step, 1.05))
    } else if dz > MAX_STEP_UP && dz <= MAX_JUMP_UP {
        Some((NavEdgeKind::Jump, 1.25))
    } else if (-MAX_DROP_DOWN..-MAX_STEP_UP).contains(&dz) {
        Some((NavEdgeKind::Drop, 1.1))
    } else {
        None
    }
}

fn has_nearby_node(nodes: &[NavNode], pos: [f32; 3], min_dist_sq: f32) -> bool {
    nodes.iter().any(|n| dist_sq(n.pos, pos) < min_dist_sq)
}

fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    dist_sq(a, b).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navgraph_finds_shortest_path_around_blocked_direct_route() {
        let mut graph = NavGraph::empty();
        // Start (0,0) -> MidA (100,100) -> Goal (200,0)
        // Start (0,0) -> MidB (100,-200) -> Goal (200,0) (longer detour)
        let n_start = graph.add_node([0.0, 0.0, 24.0], NavNodeKind::Spawn);
        let n_a = graph.add_node([100.0, 80.0, 24.0], NavNodeKind::Floor);
        let n_b = graph.add_node([100.0, -240.0, 24.0], NavNodeKind::Floor);
        let n_goal = graph.add_node([200.0, 0.0, 24.0], NavNodeKind::Pickup);

        graph.add_directed_edge(n_start, n_a, 128.0, NavEdgeKind::Walk);
        graph.add_directed_edge(n_a, n_goal, 128.0, NavEdgeKind::Walk);
        graph.add_directed_edge(n_start, n_b, 260.0, NavEdgeKind::Walk);
        graph.add_directed_edge(n_b, n_goal, 260.0, NavEdgeKind::Walk);

        let mut scratch = NavScratch::new();
        let path = graph.find_path([0.0, 0.0, 24.0], [200.0, 0.0, 24.0], &mut scratch);
        assert!(path.len() >= 3);
        // Must pick shorter route through MidA (y = 80), not MidB (y = -240).
        assert!(path.iter().any(|p| (p[1] - 80.0).abs() < 1.0));
        assert!(!path.iter().any(|p| (p[1] + 240.0).abs() < 1.0));

        // Reuse scratch buffer on a second query to verify generation reset works cleanly.
        let path2 = graph.find_path([100.0, -240.0, 24.0], [200.0, 0.0, 24.0], &mut scratch);
        assert!(!path2.is_empty());
        assert!((path2.last().unwrap()[0] - 200.0).abs() < 1.0);
    }

    #[test]
    fn navgraph_build_respects_wall_blocking_direct_los() {
        let mut collider = WorldCollider::empty();
        // Place a solid wall at x in [90..110], y in [-100..100], z in [0..128].
        collider.set_dynamic_aabbs(vec![([90.0, -100.0, 0.0], [110.0, 100.0, 128.0])]);

        let seeds = vec![
            ([0.0, 0.0, 24.0], NavNodeKind::Spawn),
            ([0.0, 160.0, 24.0], NavNodeKind::Floor),
            ([200.0, 160.0, 24.0], NavNodeKind::Floor),
            ([200.0, 0.0, 24.0], NavNodeKind::Pickup),
        ];
        let graph = NavGraph::build(
            &seeds,
            ([-256.0, -256.0, 0.0], [256.0, 256.0, 128.0]),
            &collider,
        );
        assert_eq!(graph.node_count(), 4);

        // Node 0 -> Node 3 must NOT have a direct edge because the wall blocks LOS!
        assert!(
            !graph.nodes()[0].edges.iter().any(|e| e.to == 3),
            "wall must block direct nav edge"
        );
        let mut scratch = NavScratch::new();
        let path = graph.find_path([0.0, 0.0, 24.0], [200.0, 0.0, 24.0], &mut scratch);
        assert!(
            path.len() >= 4,
            "path must detour around wall via y=160 nodes, got {path:?}"
        );
        assert!(path.iter().any(|p| p[1] > 140.0));
    }

    #[test]
    fn real_q3dm0_aas_builds_routable_navgraph() {
        use quake_render::textures::SceneAssetReader;
        let root = std::path::Path::new("/home/buzzkill/Projects/qfiles");
        if !root.is_dir() {
            return;
        }
        let Ok(catalog) = quake_content::catalog_index::discover_installed_content_sync(
            root.to_str().unwrap(),
            None,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        ) else {
            return;
        };
        let Ok(reader) = quake_cli::catalog_reader::CatalogSceneAssetReader::from_catalog(
            &catalog,
            "q3-classic-baseq3",
        ) else {
            return;
        };
        let Ok(Some(aas_asset)) = reader.read("maps/q3dm0.aas") else {
            return;
        };
        let aas = quake_bots::navigation::aas::parse_aas(&aas_asset.bytes, "maps/q3dm0.aas", None)
            .expect("maps/q3dm0.aas must parse cleanly");
        let graph = NavGraph::from_aas(&aas);
        assert!(
            graph.node_count() >= 50,
            "q3dm0.aas must yield >= 50 walkable AAS areas, got {}",
            graph.node_count()
        );
        let first = graph.nodes().first().unwrap().pos;
        let mid = graph.nodes()[graph.node_count() / 2].pos;
        let mut scratch = NavScratch::new();
        let path = graph.find_path(first, mid, &mut scratch);
        assert!(
            !path.is_empty(),
            "A* path over real q3dm0.aas graph must succeed"
        );
    }
}
