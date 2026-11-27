// SPDX-License-Identifier: GPL-2.0-or-later
//! Cross-game navigation graph, zero-scratch-alloc A* pathfinding, and
//! bidirectional bridge with `quake_bots` (`KexNavigationAsset` / `behavior::rerelease`
//! and Q3 `.aas` / `behavior::director`).
//!
//! Supports unbounded node graphs (zero arbitrary 256-node clamps) and full
//! multi-edge traversal (`Walk`, `Step`, `Jump`, `Drop`, `Ladder`, `Teleporter`,
//! `Elevator`, `Swim`) with monster and bot capability filtering.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use quake_bots::behavior::rerelease::nav::{
    BotNavigation, BotTransportStep, NavGraphLink, NavGraphNode, NavLinkType, NavPath,
    NavPlanOptions, NavTraverseCaps,
};
use quake_bots::navigation::aas::AasAsset;
use quake_bots::navigation::nav::{
    parse_kex_navigation, KexKind, KexLink, KexNavigationAsset, KexNode, TraversalHint,
};
use quake_bots::navigation::{
    NavKind, NavigationEdge, NavigationNode, NavigationSource, TravelMode,
};
use quake_contracts::math::{bounds, vec3};
use quake_engine::contracts::{ContentMask, SpatialQuery};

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
    Ladder,
    Teleporter,
    Elevator,
    Water,
}

/// Traversal action required to follow a directed navigation edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavEdgeKind {
    Walk,
    Step,
    Jump,
    Drop,
    Ladder,
    Teleporter,
    Elevator,
    Swim,
}

impl NavEdgeKind {
    /// Convert to KEX Rerelease [`NavLinkType`] code (`quake_bots::behavior::rerelease::nav`).
    pub fn to_kex_link_type(self) -> NavLinkType {
        match self {
            Self::Walk | Self::Step | Self::Swim => NavLinkType::Walk,
            Self::Jump => NavLinkType::LongJump,
            Self::Drop => NavLinkType::WalkOffLedge,
            Self::Ladder => NavLinkType::Ladder,
            Self::Teleporter => NavLinkType::Teleport,
            Self::Elevator => NavLinkType::Elevator,
        }
    }

    /// Convert to KEX binary `KexLink.travel_type` + `stored_flags` (`NAV3` v6).
    pub fn to_kex_wire_type(self) -> (u16, u16) {
        match self {
            Self::Walk | Self::Step => (NavLinkType::Walk as u16, 1),
            Self::Swim => (NavLinkType::Walk as u16, 2),
            Self::Jump => (NavLinkType::LongJump as u16, 1),
            Self::Drop => (NavLinkType::WalkOffLedge as u16, 1),
            Self::Ladder => (NavLinkType::Ladder as u16, 1),
            Self::Teleporter => (NavLinkType::Teleport as u16, 1),
            Self::Elevator => (NavLinkType::Elevator as u16, 1),
        }
    }

    /// Convert from KEX `.nav` `travel_type` + `flags` (`quake_bots::navigation::nav`).
    pub fn from_kex_link(travel_type: u16, flags: u16, dz: f32) -> Self {
        match i32::from(travel_type) {
            x if x == NavLinkType::LongJump as i32
                || x == NavLinkType::BarrierJump as i32
                || x == NavLinkType::ManualLongJump as i32
                || x == NavLinkType::Pusher as i32 =>
            {
                Self::Jump
            }
            x if x == NavLinkType::Teleport as i32 => Self::Teleporter,
            x if x == NavLinkType::WalkOffLedge as i32 => Self::Drop,
            x if x == NavLinkType::Elevator as i32 || x == NavLinkType::Train as i32 => {
                Self::Elevator
            }
            x if x == NavLinkType::Ladder as i32 => Self::Ladder,
            _ => {
                if (flags & 2) != 0 && (flags & 1) == 0 {
                    Self::Swim
                } else if dz > MAX_STEP_UP {
                    Self::Jump
                } else if dz < -MAX_STEP_UP {
                    Self::Drop
                } else {
                    Self::Walk
                }
            }
        }
    }

    /// Convert to unified `quake_bots::navigation::TravelMode`.
    pub fn to_travel_mode(self) -> TravelMode {
        match self {
            Self::Walk | Self::Step => TravelMode::Walk,
            Self::Jump => TravelMode::Jump,
            Self::Drop => TravelMode::Drop,
            Self::Ladder => TravelMode::Ladder,
            Self::Teleporter => TravelMode::Teleport,
            Self::Elevator => TravelMode::Mover,
            Self::Swim => TravelMode::Swim,
        }
    }
}

/// Traversal capabilities controlling which edges a monster or bot may traverse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavTraversalCaps {
    pub can_jump: bool,
    pub can_drop: bool,
    pub can_ladder: bool,
    pub can_teleport: bool,
    pub can_elevator: bool,
    pub can_swim: bool,
    pub max_drop_height: f32,
    pub max_jump_height: f32,
}

impl NavTraversalCaps {
    /// Full bot capabilities (walks, steps, jumps, drops, ladders, teleporters, elevators, swims).
    pub fn bot_default() -> Self {
        Self {
            can_jump: true,
            can_drop: true,
            can_ladder: true,
            can_teleport: true,
            can_elevator: true,
            can_swim: true,
            max_drop_height: 0.0,
            max_jump_height: 0.0,
        }
    }

    /// Ground monster capabilities (walk/step/short drop only; avoids ladders, teleporters, deep swims).
    pub fn monster_ground() -> Self {
        Self {
            can_jump: false,
            can_drop: true,
            can_ladder: false,
            can_teleport: false,
            can_elevator: false,
            can_swim: false,
            max_drop_height: 96.0,
            max_jump_height: 0.0,
        }
    }

    /// Build from `quake_bots::behavior::rerelease::nav::NavTraverseCaps`.
    pub fn from_rerelease(caps: &NavTraverseCaps<'_>) -> Self {
        Self {
            can_jump: caps.jump,
            can_drop: caps.walk_off_ledge,
            can_ladder: true,
            can_teleport: caps.entity_traversal,
            can_elevator: caps.entity_traversal,
            can_swim: caps.swim,
            max_drop_height: caps.max_drop as f32,
            max_jump_height: caps.max_jump_height as f32,
        }
    }

    fn allows(&self, edge: &NavEdge, from_pos: [f32; 3], to_pos: [f32; 3]) -> bool {
        let dz = to_pos[2] - from_pos[2];
        match edge.kind {
            NavEdgeKind::Walk | NavEdgeKind::Step => true,
            NavEdgeKind::Jump => {
                self.can_jump && (self.max_jump_height <= 0.0 || dz <= self.max_jump_height)
            }
            NavEdgeKind::Drop => {
                self.can_drop && (self.max_drop_height <= 0.0 || (-dz) <= self.max_drop_height)
            }
            NavEdgeKind::Ladder => self.can_ladder,
            NavEdgeKind::Teleporter => self.can_teleport,
            NavEdgeKind::Elevator => self.can_elevator,
            NavEdgeKind::Swim => self.can_swim,
        }
    }
}

/// One directed link from a [`NavNode`] to another node index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavEdge {
    pub to: usize,
    pub cost: f32,
    pub kind: NavEdgeKind,
}

/// One walkable waypoint in a [`NavGraph`].
#[derive(Clone, Debug)]
pub struct NavNode {
    pub pos: [f32; 3],
    pub kind: NavNodeKind,
    pub edges: Vec<NavEdge>,
}

/// One step along a planned multi-edge route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavPathStep {
    pub node: usize,
    pub pos: [f32; 3],
    /// Traversal action taken to reach `node` from the previous step (`None` for the start node).
    pub edge_kind: Option<NavEdgeKind>,
    pub cost: f32,
}

/// Complete planned navigation route with per-edge traversal metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct NavRoute {
    pub steps: Vec<NavPathStep>,
    pub total_cost: f32,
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
    came_edge: Vec<Option<(NavEdgeKind, f32)>>,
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
            self.came_edge.resize(node_count, None);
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

/// Auto-generated or asset-imported waypoint navigation graph for a decoded BSP level.
#[derive(Clone, Debug, Default)]
pub struct NavGraph {
    nodes: Vec<NavNode>,
}

const MIN_NODE_SPACING_SQ: f32 = 44.0 * 44.0;
const MAX_LINK_DIST: f32 = 340.0;
const MAX_STEP_UP: f32 = 18.0;
const MAX_JUMP_UP: f32 = 48.0;
const MAX_DROP_DOWN: f32 = 240.0;

impl NavGraph {
    pub fn empty() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Build an unbounded navigation graph from semantic entity seeds and grid-sampled
    /// floor/water/ladder points validated against `collider`.
    pub fn build(
        seeds: &[([f32; 3], NavNodeKind)],
        world_bounds: ([f32; 3], [f32; 3]),
        collider: &WorldCollider,
    ) -> Self {
        let mut graph = Self {
            nodes: Vec::with_capacity(seeds.len() + 64),
        };

        // 1. Insert ALL semantic seeds (zero arbitrary 256-node clamp!).
        for &(raw_pos, kind) in seeds {
            let snapped = snap_to_floor(raw_pos, collider);
            let liq = collider.point_liquid(snapped);
            if matches!(liq, LiquidKind::Lava | LiquidKind::Slime) {
                continue;
            }
            let effective_kind = if liq == LiquidKind::Water && kind == NavNodeKind::Floor {
                NavNodeKind::Water
            } else {
                kind
            };
            if !has_nearby_node(&graph.nodes, snapped, MIN_NODE_SPACING_SQ * 0.5) {
                graph.add_node(snapped, effective_kind);
            }
        }

        // 2. Grid-sample additional floor & water points across world bounds at distinct Z layers.
        let (bmin, bmax) = world_bounds;
        let span_x = (bmax[0] - bmin[0]).max(0.0);
        let span_y = (bmax[1] - bmin[1]).max(0.0);
        if span_x > 64.0 && span_y > 64.0 && !graph.is_empty() {
            let mut z_layers: Vec<f32> = Vec::new();
            for n in &graph.nodes {
                if !z_layers.iter().any(|&z| (z - n.pos[2]).abs() < 64.0) {
                    z_layers.push(n.pos[2]);
                }
            }

            let step = ((span_x.max(span_y)) / 16.0).clamp(128.0, 256.0);
            let mut x = bmin[0] + step * 0.5;
            while x < bmax[0] {
                let mut y = bmin[1] + step * 0.5;
                while y < bmax[1] {
                    for &layer_z in &z_layers {
                        let probe_top = [x, y, layer_z + 40.0];
                        let probe_bot = [x, y, layer_z - 128.0];
                        let tr = collider.trace_ray(probe_top, probe_bot);
                        if !tr.startsolid
                            && !tr.allsolid
                            && tr.fraction < 0.99
                            && tr.normal[2] > 0.7
                        {
                            let candidate = [tr.endpos[0], tr.endpos[1], tr.endpos[2] + 24.0];
                            let head = collider.trace_ray(
                                candidate,
                                [candidate[0], candidate[1], candidate[2] + 32.0],
                            );
                            let liq = collider.point_liquid(candidate);
                            if head.fraction >= 0.95
                                && !matches!(liq, LiquidKind::Lava | LiquidKind::Slime)
                                && !has_nearby_node(&graph.nodes, candidate, MIN_NODE_SPACING_SQ)
                            {
                                let nk = if liq == LiquidKind::Water {
                                    NavNodeKind::Water
                                } else {
                                    NavNodeKind::Floor
                                };
                                graph.add_node(candidate, nk);
                            }
                        }
                    }
                    y += step;
                }
                x += step;
            }
        }

        // 3. Connect pairs within MAX_LINK_DIST using LOS, liquid, ladder, and elevation rules.
        let count = graph.node_count();
        let max_dist_sq = MAX_LINK_DIST * MAX_LINK_DIST;
        for i in 0..count {
            let a = graph.nodes[i].pos;
            let a_water = graph.nodes[i].kind == NavNodeKind::Water
                || collider.point_liquid(a) == LiquidKind::Water;
            let a_ladder =
                graph.nodes[i].kind == NavNodeKind::Ladder || point_near_ladder(a, collider);
            for j in (i + 1)..count {
                let b = graph.nodes[j].pos;
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let dz = b[2] - a[2];
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if dist_sq > max_dist_sq || dist_sq < 1.0 {
                    continue;
                }
                let eye_a = [a[0], a[1], a[2] + 16.0];
                let eye_b = [b[0], b[1], b[2] + 16.0];
                let los = collider.trace_ray(eye_a, eye_b);
                if los.fraction < 0.99 || los.startsolid || los.allsolid {
                    continue;
                }
                let dist = dist_sq.sqrt();
                let b_water = graph.nodes[j].kind == NavNodeKind::Water
                    || collider.point_liquid(b) == LiquidKind::Water;
                let b_ladder =
                    graph.nodes[j].kind == NavNodeKind::Ladder || point_near_ladder(b, collider);
                let horiz = (dx * dx + dy * dy).sqrt();

                if a_water && b_water {
                    graph.add_directed_edge(i, j, dist * 1.15, NavEdgeKind::Swim);
                    graph.add_directed_edge(j, i, dist * 1.15, NavEdgeKind::Swim);
                    continue;
                }
                if (a_ladder || b_ladder) && horiz <= 96.0 && dz.abs() > MAX_STEP_UP {
                    graph.add_directed_edge(i, j, dist * 1.2, NavEdgeKind::Ladder);
                    graph.add_directed_edge(j, i, dist * 1.2, NavEdgeKind::Ladder);
                    continue;
                }
                if let Some((kind_ab, mult_ab)) = classify_link(dz) {
                    graph.add_directed_edge(i, j, dist * mult_ab, kind_ab);
                }
                if let Some((kind_ba, mult_ba)) = classify_link(-dz) {
                    graph.add_directed_edge(j, i, dist * mult_ba, kind_ba);
                }
            }
        }

        if graph.is_empty() && seeds.is_empty() && !collider.entities_text().is_empty() {
            return Self::from_director_entities(collider.entities_text(), world_bounds, collider);
        }

        graph
    }

    /// Build a navigation graph directly from a parsed Quake III `.aas` asset (`quake-bots`),
    /// preserving walk, jump, drop, ladder, swim, teleporter, and elevator reachabilities.
    pub fn from_aas(aas: &AasAsset) -> Self {
        let mut area_to_node: Vec<Option<usize>> = vec![None; aas.areas.len()];
        let mut graph = Self::empty();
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
            let contents = setting.map(|s| s.contents).unwrap_or(0);
            let kind = if (contents & 32) != 0 {
                NavNodeKind::Water
            } else if (contents & 64) != 0 {
                NavNodeKind::Teleporter
            } else if (contents & 128) != 0 {
                NavNodeKind::JumpPad
            } else if (contents & 256) != 0 {
                NavNodeKind::Ladder
            } else {
                NavNodeKind::Floor
            };
            let node_idx = graph.add_node(pos, kind);
            area_to_node[idx] = Some(node_idx);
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
                // Filter out lava (8), slime (16), or donotenter (1024).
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
                if matches!(travel_type, 1 | 12 | 13 | 14) {
                    continue;
                }
                let kind = match travel_type {
                    4 | 5 | 9 | 15 | 16 | 17 | 18 => NavEdgeKind::Jump,
                    6 => NavEdgeKind::Ladder,
                    7 => NavEdgeKind::Drop,
                    8 => NavEdgeKind::Swim,
                    10 => NavEdgeKind::Teleporter,
                    11 | 19 => {
                        graph.nodes[from_node].kind = NavNodeKind::Elevator;
                        NavEdgeKind::Elevator
                    }
                    _ => NavEdgeKind::Walk,
                };
                let cost = (f32::from(reach.travel_time) * 2.0).max(1.0);
                graph.add_directed_edge(from_node, to_node, cost, kind);
            }
        }
        graph
    }

    /// Build a navigation graph directly from a parsed Q1/Q2 Rerelease KEX `.nav` asset (`quake-bots`),
    /// preserving walk, jump, drop, ladder, teleporter, elevator/plat, and swim links.
    pub fn from_kex_nav(kex: &KexNavigationAsset) -> Self {
        let mut graph = Self {
            nodes: Vec::with_capacity(kex.nodes.len()),
        };
        for n in &kex.nodes {
            let kind = if (n.flags & 2) != 0 {
                NavNodeKind::Water
            } else {
                NavNodeKind::Floor
            };
            graph.add_node([n.origin.x, n.origin.y, n.origin.z], kind);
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
                if to >= graph.node_count() || to == i {
                    continue;
                }
                let from_pos = graph.nodes[i].pos;
                let to_pos = graph.nodes[to].pos;
                let dz = to_pos[2] - from_pos[2];
                let kind = NavEdgeKind::from_kex_link(link.travel_type, link.flags, dz);
                let cost = if kind == NavEdgeKind::Teleporter {
                    1.0
                } else {
                    dist_sq(from_pos, to_pos).sqrt().max(1.0)
                };
                graph.add_directed_edge(i, to, cost, kind);
            }
        }
        graph
    }

    /// Export this `NavGraph` into a `quake_bots::navigation::nav::KexNavigationAsset` (NAV3 v6).
    pub fn to_kex_nav(&self, source: &str) -> KexNavigationAsset {
        let mut nodes = Vec::with_capacity(self.nodes.len());
        let mut links = Vec::new();
        let mut traversals = Vec::new();
        for n in &self.nodes {
            let first_link = links.len().min(u16::MAX as usize) as u16;
            let mut added = 0u16;
            for e in &n.edges {
                if e.to >= self.nodes.len() || e.to > u16::MAX as usize {
                    continue;
                }
                let (travel_type, stored_flags) = e.kind.to_kex_wire_type();
                let traversal = if matches!(
                    e.kind,
                    NavEdgeKind::Jump
                        | NavEdgeKind::Drop
                        | NavEdgeKind::Ladder
                        | NavEdgeKind::Teleporter
                        | NavEdgeKind::Elevator
                ) {
                    let t_idx = traversals.len();
                    if t_idx < 0xffff {
                        let start = vec3(n.pos[0], n.pos[1], n.pos[2]);
                        let end_p = self.nodes[e.to].pos;
                        let end = vec3(end_p[0], end_p[1], end_p[2]);
                        let funnel = vec3(
                            (start.x + end.x) * 0.5,
                            (start.y + end.y) * 0.5,
                            (start.z + end.z) * 0.5,
                        );
                        traversals.push(TraversalHint {
                            funnel,
                            start,
                            end,
                            ladder_plane: if e.kind == NavEdgeKind::Ladder {
                                Some(vec3(0.0, 0.0, 1.0))
                            } else {
                                None
                            },
                        });
                        Some(t_idx as u16)
                    } else {
                        None
                    }
                } else {
                    None
                };
                links.push(KexLink {
                    target: e.to as u16,
                    travel_type,
                    flags: stored_flags,
                    stored_flags,
                    traversal,
                });
                added = added.saturating_add(1);
            }
            let node_flags: u16 = match n.kind {
                NavNodeKind::Water => 2,
                _ => 1,
            };
            nodes.push(KexNode {
                flags: node_flags,
                first_link,
                link_count: added,
                radius: 32,
                origin: vec3(n.pos[0], n.pos[1], n.pos[2]),
            });
        }
        KexNavigationAsset {
            kind: KexKind::Nav3,
            source: source.to_string(),
            version: 6,
            heuristic: 1.0,
            nodes,
            links,
            traversals,
            entities: Vec::new(),
        }
    }

    /// Serialize this graph to a binary KEX `NAV3` v6 `.nav` byte stream readable by
    /// `quake_bots::navigation::nav::parse_kex_navigation`.
    pub fn to_kex_nav_bytes(&self, source: &str) -> Vec<u8> {
        let asset = self.to_kex_nav(source);
        let mut out = Vec::with_capacity(
            24 + asset.nodes.len() * 20 + asset.links.len() * 6 + asset.traversals.len() * 48,
        );
        out.extend_from_slice(b"NAV3");
        out.extend_from_slice(&asset.version.to_le_bytes());
        out.extend_from_slice(&(asset.nodes.len() as i32).to_le_bytes());
        out.extend_from_slice(&(asset.links.len() as i32).to_le_bytes());
        out.extend_from_slice(&(asset.traversals.len() as i32).to_le_bytes());
        out.extend_from_slice(&asset.heuristic.to_le_bytes());

        for n in &asset.nodes {
            out.extend_from_slice(&n.flags.to_le_bytes());
            out.extend_from_slice(&n.link_count.to_le_bytes());
            out.extend_from_slice(&n.first_link.to_le_bytes());
            out.extend_from_slice(&n.radius.to_le_bytes());
        }
        for n in &asset.nodes {
            out.extend_from_slice(&n.origin.x.to_le_bytes());
            out.extend_from_slice(&n.origin.y.to_le_bytes());
            out.extend_from_slice(&n.origin.z.to_le_bytes());
        }
        for l in &asset.links {
            out.extend_from_slice(&l.target.to_le_bytes());
            out.push(l.travel_type as u8);
            out.push(l.stored_flags as u8);
            out.extend_from_slice(&l.traversal.unwrap_or(0xffff).to_le_bytes());
        }
        for t in &asset.traversals {
            for v in [
                t.funnel,
                t.start,
                t.end,
                t.ladder_plane.unwrap_or(vec3(0.0, 0.0, 0.0)),
            ] {
                out.extend_from_slice(&v.x.to_le_bytes());
                out.extend_from_slice(&v.y.to_le_bytes());
                out.extend_from_slice(&v.z.to_le_bytes());
            }
        }
        out.extend_from_slice(&(asset.entities.len() as i32).to_le_bytes());
        out
    }

    /// Parse a binary KEX `NAV2`/`NAV3` `.nav` byte stream directly into a [`NavGraph`].
    pub fn from_kex_nav_bytes(bytes: &[u8], source: &str) -> Result<Self, String> {
        let asset = parse_kex_navigation(bytes, source).map_err(|e| e.to_string())?;
        Ok(Self::from_kex_nav(&asset))
    }

    /// Build a Q3/director-compatible waypoint graph directly from BSP entity text
    /// (connecting `trigger_teleport` -> `misc_teleporter_dest`/`info_teleport_destination`
    /// with `NavEdgeKind::Teleporter`, `trigger_push` jumppads with `NavEdgeKind::Jump`,
    /// and `func_plat` lifts with `NavEdgeKind::Elevator`).
    pub fn from_director_entities(
        entities_text: &str,
        world_bounds: ([f32; 3], [f32; 3]),
        collider: &WorldCollider,
    ) -> Self {
        let mut seeds: Vec<([f32; 3], NavNodeKind)> = Vec::new();
        let mut targets: HashMap<String, [f32; 3]> = HashMap::new();
        let mut tele_links: Vec<([f32; 3], String)> = Vec::new();
        let mut jump_links: Vec<([f32; 3], String)> = Vec::new();
        let mut plat_links: Vec<([f32; 3], [f32; 3])> = Vec::new();

        if let Ok(entities) = quake_formats::parse_q1_entities(entities_text) {
            for ent in &entities {
                let cn = quake_formats::q1_entity_value(ent, "classname").unwrap_or("");
                let origin = quake_formats::q1_entity_value(ent, "origin").and_then(parse_vec3_str);
                if let (Some(tn), Some(org)) =
                    (quake_formats::q1_entity_value(ent, "targetname"), origin)
                {
                    targets.insert(tn.to_string(), org);
                }
                let Some(org) = origin else {
                    continue;
                };
                if cn.starts_with("info_player_") || cn.starts_with("team_CTF_") {
                    seeds.push((org, NavNodeKind::Spawn));
                } else if cn.starts_with("item_")
                    || cn.starts_with("weapon_")
                    || cn.starts_with("ammo_")
                {
                    seeds.push((org, NavNodeKind::Pickup));
                } else if cn == "trigger_teleport" || cn == "misc_teleporter" {
                    seeds.push((org, NavNodeKind::Teleporter));
                    if let Some(t) = quake_formats::q1_entity_value(ent, "target") {
                        tele_links.push((org, t.to_string()));
                    }
                } else if cn == "trigger_push" {
                    seeds.push((org, NavNodeKind::JumpPad));
                    if let Some(t) = quake_formats::q1_entity_value(ent, "target") {
                        jump_links.push((org, t.to_string()));
                    }
                } else if cn == "func_plat" {
                    let height = quake_formats::q1_entity_value(ent, "height")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(128.0);
                    let top = [org[0], org[1], org[2] + height];
                    seeds.push((org, NavNodeKind::Elevator));
                    seeds.push((top, NavNodeKind::Elevator));
                    plat_links.push((org, top));
                } else if cn == "misc_teleporter_dest" || cn == "info_teleport_destination" {
                    seeds.push((org, NavNodeKind::Floor));
                }
            }
        }

        let mut graph = Self::build(&seeds, world_bounds, collider);
        for (src, target_name) in tele_links {
            if let Some(&dst) = targets.get(&target_name) {
                if let (Some(a), Some(b)) = (graph.nearest_node(src), graph.nearest_node(dst)) {
                    graph.add_directed_edge(a, b, 1.0, NavEdgeKind::Teleporter);
                }
            }
        }
        for (src, target_name) in jump_links {
            if let Some(&dst) = targets.get(&target_name) {
                if let (Some(a), Some(b)) = (graph.nearest_node(src), graph.nearest_node(dst)) {
                    graph.add_directed_edge(a, b, 120.0, NavEdgeKind::Jump);
                }
            }
        }
        for (bot, top) in plat_links {
            if let (Some(a), Some(b)) = (graph.nearest_node(bot), graph.nearest_node(top)) {
                let c = dist(bot, top).max(1.0);
                graph.add_directed_edge(a, b, c, NavEdgeKind::Elevator);
                graph.add_directed_edge(b, a, c, NavEdgeKind::Elevator);
            }
        }
        graph
    }

    /// Export nodes and edges in `quake_bots::navigation` format for `rerelease_path_to_goal`.
    pub fn to_bot_navigation_graph(&self) -> (Vec<NavigationNode>, Vec<NavigationEdge>) {
        let mut nodes = Vec::with_capacity(self.nodes.len());
        let mut edges = Vec::new();
        let mut next_edge_id = 0u32;
        for (i, n) in self.nodes.iter().enumerate() {
            let origin = vec3(n.pos[0], n.pos[1], n.pos[2]);
            let flags = if n.kind == NavNodeKind::Water { 2 } else { 1 };
            nodes.push(NavigationNode {
                id: i as u32,
                origin,
                bounds: bounds(
                    vec3(origin.x - 16.0, origin.y - 16.0, origin.z - 24.0),
                    vec3(origin.x + 16.0, origin.y + 16.0, origin.z + 32.0),
                ),
                radius: 32.0,
                contents: if n.kind == NavNodeKind::Water { 32 } else { 0 },
                flags,
                presence: 1,
                source_cluster: None,
                source: NavigationSource::Nav {
                    kind: NavKind::Nav3,
                    node: i as u32,
                    link: None,
                },
            });
            for e in &n.edges {
                if e.to >= self.nodes.len() {
                    continue;
                }
                let end_p = self.nodes[e.to].pos;
                let (wire_ty, wire_flags) = e.kind.to_kex_wire_type();
                edges.push(NavigationEdge {
                    id: next_edge_id,
                    from: i as u32,
                    to: e.to as u32,
                    mode: e.kind.to_travel_mode(),
                    start: origin,
                    end: vec3(end_p[0], end_p[1], end_p[2]),
                    travel_seconds: (e.cost as f64 / 300.0).max(0.01),
                    source_travel_type: u32::from(wire_ty),
                    source_flags: u32::from(wire_flags),
                    hint: None,
                    entity: None,
                    source: NavigationSource::Nav {
                        kind: NavKind::Nav3,
                        node: i as u32,
                        link: Some(next_edge_id),
                    },
                });
                next_edge_id += 1;
            }
        }
        (nodes, edges)
    }

    /// Plan a `quake_bots::behavior::rerelease::nav::NavPath` over this graph.
    pub fn plan_rerelease_path(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        caps: &NavTraverseCaps<'_>,
        scratch: &mut NavScratch,
    ) -> Option<NavPath> {
        let local_caps = NavTraversalCaps::from_rerelease(caps);
        let route = self.find_route(from, to, &local_caps, scratch)?;
        if let Some(avoid) = &caps.avoid {
            let views = self.rerelease_nodes();
            if route
                .steps
                .iter()
                .any(|s| views.get(s.node).is_some_and(avoid))
            {
                return None;
            }
        }
        let mut nodes = Vec::with_capacity(route.steps.len());
        let mut points = Vec::with_capacity(route.steps.len());
        let mut links = Vec::with_capacity(route.steps.len());
        for (idx, step) in route.steps.iter().enumerate() {
            nodes.push(step.node as i32);
            points.push((step.pos[0] as f64, step.pos[1] as f64, step.pos[2] as f64));
            let link = if idx > 0 {
                step.edge_kind.map(|kind| NavGraphLink {
                    from: route.steps[idx - 1].node as i32,
                    to: step.node as i32,
                    link_type: kind.to_kex_link_type() as i32,
                    traversal: None,
                    entity_bounds: None,
                })
            } else {
                None
            };
            links.push(link);
        }
        Some(NavPath {
            nodes,
            points,
            links,
            cost: route.total_cost as f64,
            generation: 1,
            map_digest: String::new(),
        })
    }

    /// Export node views for `quake_bots::behavior::rerelease::nav::NavGraphNode`.
    pub fn rerelease_nodes(&self) -> Vec<NavGraphNode> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, n)| NavGraphNode {
                index: i as i32,
                origin: (n.pos[0] as f64, n.pos[1] as f64, n.pos[2] as f64),
                radius: 32.0,
                flags: if n.kind == NavNodeKind::Water { 2 } else { 1 },
            })
            .collect()
    }

    /// Add a node manually (useful for runtime links or tests) and return its index.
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

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn nodes(&self) -> &[NavNode] {
        &self.nodes
    }

    /// Find the closest node index to `pos`.
    pub fn nearest_node(&self, pos: [f32; 3]) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in self.nodes().iter().enumerate() {
            let d2 = dist_sq(pos, n.pos);
            if best.is_none_or(|(_, bd)| d2 < bd) {
                best = Some((i, d2));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Run capability-filtered A* pathfinding from `from` to `to` using reusable `scratch` buffers.
    pub fn find_route(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        caps: &NavTraversalCaps,
        scratch: &mut NavScratch,
    ) -> Option<NavRoute> {
        let n = self.nodes.len();
        if n == 0 {
            return None;
        }
        let start_idx = self.nearest_node(from)?;
        let goal_idx = self.nearest_node(to)?;
        if start_idx == goal_idx {
            return Some(NavRoute {
                steps: vec![NavPathStep {
                    node: goal_idx,
                    pos: self.nodes[goal_idx].pos,
                    edge_kind: None,
                    cost: 0.0,
                }],
                total_cost: 0.0,
            });
        }

        let gen_id = scratch.prepare(n);
        let goal_pos = self.nodes[goal_idx].pos;
        scratch.g_score[start_idx] = 0.0;
        scratch.seen_gen[start_idx] = gen_id;
        scratch.came_from[start_idx] = usize::MAX;
        scratch.came_edge[start_idx] = None;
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
            let pos_u = self.nodes[u].pos;

            for edge in &self.nodes[u].edges {
                let v = edge.to;
                if scratch.closed_gen[v] == gen_id {
                    continue;
                }
                if !caps.allows(edge, pos_u, self.nodes[v].pos) {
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
                    scratch.came_edge[v] = Some((edge.kind, edge.cost));
                    // Admissible heuristic: 0 when teleporters are allowed (cost 1.0 can beat Euclidean),
                    // otherwise Euclidean distance.
                    let h = if caps.can_teleport {
                        0.0
                    } else {
                        dist(self.nodes[v].pos, goal_pos)
                    };
                    scratch.open.push(OpenEntry {
                        f_score: tentative + h,
                        node: v,
                    });
                }
            }
        }

        if !found {
            return None;
        }

        let mut steps = Vec::new();
        let mut cur = goal_idx;
        let mut guard = 0usize;
        while cur != usize::MAX && guard <= n {
            let (edge_kind, cost) = match scratch.came_edge[cur] {
                Some((k, c)) => (Some(k), c),
                None => (None, 0.0),
            };
            steps.push(NavPathStep {
                node: cur,
                pos: self.nodes[cur].pos,
                edge_kind,
                cost,
            });
            if cur == start_idx {
                break;
            }
            cur = scratch.came_from[cur];
            guard += 1;
        }
        steps.reverse();
        Some(NavRoute {
            steps,
            total_cost: scratch.g_score[goal_idx],
        })
    }

    /// Run A* pathfinding from `from` to `to` using reusable `scratch` buffers.
    /// Returns a list of world-space waypoints starting at `from`'s nearest node and ending at `to`.
    pub fn find_path(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        scratch: &mut NavScratch,
    ) -> Vec<[f32; 3]> {
        let rr_caps = NavTraverseCaps::default_caps();
        let mut path: Vec<[f32; 3]> = if (from[2] - to[2]).abs() <= MAX_STEP_UP {
            if let Some(route) =
                self.find_route(from, to, &NavTraversalCaps::monster_ground(), scratch)
            {
                route.steps.into_iter().map(|s| s.pos).collect()
            } else if let Some(rr) = self.plan_rerelease_path(from, to, &rr_caps, scratch) {
                rr.points
                    .into_iter()
                    .map(|(x, y, z)| [x as f32, y as f32, z as f32])
                    .collect()
            } else {
                return Vec::new();
            }
        } else if let Some(rr) = self.plan_rerelease_path(from, to, &rr_caps, scratch) {
            rr.points
                .into_iter()
                .map(|(x, y, z)| [x as f32, y as f32, z as f32])
                .collect()
        } else if let Some(route) =
            self.find_route(from, to, &NavTraversalCaps::bot_default(), scratch)
        {
            route.steps.into_iter().map(|s| s.pos).collect()
        } else {
            return Vec::new();
        };
        if path
            .last()
            .is_none_or(|&last| dist_sq(last, to) > 16.0 * 16.0)
        {
            path.push(to);
        }
        path
    }
}

impl BotNavigation for NavGraph {
    fn node_count(&self) -> usize {
        NavGraph::node_count(self)
    }

    fn nodes(&self) -> Vec<NavGraphNode> {
        self.rerelease_nodes()
    }

    fn plan_path(
        &mut self,
        start: (f64, f64, f64),
        goal: (f64, f64, f64),
        options: &NavPlanOptions,
    ) -> Option<NavPath> {
        let default_caps = NavTraverseCaps::default_caps();
        let caps = options.caps.unwrap_or(&default_caps);
        let mut scratch = NavScratch::default();
        self.plan_rerelease_path(
            [start.0 as f32, start.1 as f32, start.2 as f32],
            [goal.0 as f32, goal.1 as f32, goal.2 as f32],
            caps,
            &mut scratch,
        )
    }

    fn path_valid(&mut self, path: &NavPath) -> bool {
        path.nodes
            .iter()
            .all(|&idx| idx >= 0 && (idx as usize) < self.nodes.len())
    }

    fn transport(
        &mut self,
        link: &NavGraphLink,
        origin: (f64, f64, f64),
    ) -> Option<BotTransportStep> {
        if link.link_type == NavLinkType::Elevator as i32
            || link.link_type == NavLinkType::Teleport as i32
        {
            let target = self
                .nodes
                .get(link.to as usize)
                .map(|n| (n.pos[0] as f64, n.pos[1] as f64, n.pos[2] as f64))
                .unwrap_or(origin);
            Some(BotTransportStep::Move {
                approach: true,
                target,
            })
        } else {
            None
        }
    }
}

impl From<&NavGraph> for KexNavigationAsset {
    fn from(graph: &NavGraph) -> Self {
        graph.to_kex_nav("nav_graph.nav")
    }
}

impl From<&NavGraph> for Vec<u8> {
    fn from(graph: &NavGraph) -> Self {
        graph.to_kex_nav_bytes("nav_graph.nav")
    }
}

impl TryFrom<(&[u8], &str)> for NavGraph {
    type Error = String;

    fn try_from((bytes, source): (&[u8], &str)) -> Result<Self, Self::Error> {
        NavGraph::from_kex_nav_bytes(bytes, source)
    }
}

impl From<&NavGraph> for (Vec<NavigationNode>, Vec<NavigationEdge>) {
    fn from(graph: &NavGraph) -> Self {
        graph.to_bot_navigation_graph()
    }
}

fn parse_vec3_str(text: &str) -> Option<[f32; 3]> {
    let parts: Vec<f32> = text
        .split_whitespace()
        .filter_map(|p| p.parse().ok())
        .collect();
    if parts.len() == 3 {
        Some([parts[0], parts[1], parts[2]])
    } else {
        None
    }
}

fn point_near_ladder(pos: [f32; 3], collider: &WorldCollider) -> bool {
    let offsets = [
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [-20.0, 0.0, 0.0],
        [0.0, 20.0, 0.0],
        [0.0, -20.0, 0.0],
    ];
    offsets.iter().any(|o| {
        collider
            .point_contents(vec3(pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]), None)
            .contains(ContentMask::LADDER)
    })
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
        assert!(path.iter().any(|p| (p[1] - 80.0).abs() < 1.0));
        assert!(!path.iter().any(|p| (p[1] + 240.0).abs() < 1.0));

        let path2 = graph.find_path([100.0, -240.0, 24.0], [200.0, 0.0, 24.0], &mut scratch);
        assert!(!path2.is_empty());
        assert!((path2.last().unwrap()[0] - 200.0).abs() < 1.0);
    }

    #[test]
    fn navgraph_build_respects_wall_blocking_direct_los() {
        let mut collider = WorldCollider::empty();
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
