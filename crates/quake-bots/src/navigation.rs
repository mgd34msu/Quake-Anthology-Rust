// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation core: travel-mode vocabulary, min-heap search queue,
//! pure vector helpers, profile validation, and directed
//! reachability clusters.
//!
//! Port of `bots/navigation/heap.ts`, `helpers.ts` (pure subset),
//! `graph.ts` (pure subset), and the value types of
//! `bots/navigation/types.ts`.
//!
//! Staged out (needs world providers / asset readers): `contents`,
//! `trace`, `clear` (world scene queries), `navigationFromAsset`
//! (AAS/Kex asset readers), and the runtime/admission layer.

use quake_contracts::math::{bounds, vec3, Bounds, Vec3};

use crate::navigation::nav::TraversalHint;
use std::collections::HashSet;

// ------------------------------------------------------------------
// Travel-mode vocabulary (types.ts)
// ------------------------------------------------------------------

/// How a navigation edge is traversed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TravelMode {
    Walk,
    Crouch,
    Jump,
    Drop,
    Swim,
    WaterJump,
    Ladder,
    Teleport,
    Mover,
    JumpPad,
    RocketJump,
    BfgJump,
    Grapple,
    DoubleJump,
    RampJump,
    StrafeJump,
    Unknown,
}

impl TravelMode {
    /// Source token, for tests and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            TravelMode::Walk => "walk",
            TravelMode::Crouch => "crouch",
            TravelMode::Jump => "jump",
            TravelMode::Drop => "drop",
            TravelMode::Swim => "swim",
            TravelMode::WaterJump => "water-jump",
            TravelMode::Ladder => "ladder",
            TravelMode::Teleport => "teleport",
            TravelMode::Mover => "mover",
            TravelMode::JumpPad => "jump-pad",
            TravelMode::RocketJump => "rocket-jump",
            TravelMode::BfgJump => "bfg-jump",
            TravelMode::Grapple => "grapple",
            TravelMode::DoubleJump => "double-jump",
            TravelMode::RampJump => "ramp-jump",
            TravelMode::StrafeJump => "strafe-jump",
            TravelMode::Unknown => "unknown",
        }
    }
}

/// Which navigation graph a node/edge came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKind {
    Nav2,
    Nav3,
}

/// Origin of a navigation node or edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationSource {
    Aas {
        area: u32,
        reachability: Option<u32>,
    },
    Nav {
        kind: NavKind,
        node: u32,
        link: Option<u32>,
    },
    Constructed {
        surface: Option<u32>,
        leaf: Option<u32>,
    },
}

impl NavigationSource {
    pub fn is_constructed(&self) -> bool {
        matches!(self, NavigationSource::Constructed { .. })
    }

    pub fn is_aas(&self) -> bool {
        matches!(self, NavigationSource::Aas { .. })
    }
}

/// The value subset of `NavigationNode` (types.ts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationNode {
    pub id: u32,
    pub origin: Vec3,
    pub bounds: Bounds,
    pub radius: f32,
    pub contents: u32,
    pub flags: u32,
    pub presence: u32,
    pub source_cluster: Option<u32>,
    pub source: NavigationSource,
}

/// Edge-bound entity control data (`NavigationEntityBinding`).
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationEntityBinding {
    pub model: Option<i32>,
    pub bounds: Bounds,
    pub raw: Vec<i32>,
}

/// Elevator platform phase (entity state subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevatorPhase {
    Bottom,
    Up,
    Top,
    Down,
}

/// Elevator platform state (entity state subset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElevatorState {
    pub origin: Vec3,
    pub bottom: Vec3,
    pub top: Vec3,
    pub phase: ElevatorPhase,
}

/// One train stop (entity state subset).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainStop {
    pub id: u32,
    pub origin: Vec3,
    pub next: Option<u32>,
    pub wait: i32,
    pub teleport: bool,
}

/// Train mover state (entity state subset).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainState {
    pub origin: Vec3,
    pub running: bool,
    pub stops: Vec<TrainStop>,
}

/// Live mover state for an entity binding (types.ts subset;
/// velocity/destination are staged out with the movement layer).
#[derive(Clone, Debug, PartialEq)]
pub struct NavEntityState {
    pub actor: u32,
    pub enabled: bool,
    pub locked: bool,
    pub bounds: Bounds,
    pub elevator: Option<ElevatorState>,
    pub train: Option<TrainState>,
}

/// The value subset of `NavigationEdge` (types.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationEdge {
    pub id: u32,
    pub from: u32,
    pub to: u32,
    pub mode: TravelMode,
    pub start: Vec3,
    pub end: Vec3,
    pub travel_seconds: f64,
    pub source_travel_type: u32,
    pub source_flags: u32,
    pub hint: Option<TraversalHint>,
    pub entity: Option<NavigationEntityBinding>,
    pub source: NavigationSource,
}

/// Movement/collision family, as `validateProfile` derives it from
/// `profile.movement.kind`: q1/q2 prefixes select that family,
/// anything else is q3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementFamily {
    Q1,
    Q2,
    Q3,
}

/// Team roster selection (`profile.team`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavTeam {
    Red,
    Blue,
}

/// The subset of `NavigationProfile` the pure planners read.
#[derive(Clone, Debug)]
pub struct NavigationProfile {
    pub shape_bounds: Bounds,
    pub crouched_shape_bounds: Option<Bounds>,
    /// `profile.capabilities.has("crouch")`
    pub has_crouch: bool,
    /// `profile.capabilities` (travel modes the mover supports).
    pub capabilities: std::collections::HashSet<TravelMode>,
    /// `profile.team`
    pub team: Option<NavTeam>,
    /// `profile.monster`
    pub monster: bool,
    pub maximum_step: f64,
    pub maximum_drop: f64,
    pub minimum_floor_normal: f64,
    pub movement_family: MovementFamily,
    pub policy_family: MovementFamily,
    /// `profile.movement.kind` (selected provider family).
    pub movement_kind: movement::MovementKind,
    /// `profile.movement.id` (selected provider id).
    pub movement_id: u32,
}

// ------------------------------------------------------------------
// Min-heap (heap.ts)
// ------------------------------------------------------------------

/// Binary min-heap shared by every shortest-path search in
/// navigation; ties pop in heap order.
pub struct MinHeap<T, F: FnMut(&T) -> f64> {
    values: Vec<T>,
    key: F,
}

impl<T, F: FnMut(&T) -> f64> MinHeap<T, F> {
    pub fn new(key: F) -> Self {
        MinHeap {
            values: Vec::new(),
            key,
        }
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn push(&mut self, value: T) {
        let cost = (self.key)(&value);
        self.values.push(value);
        let mut index = self.values.len() - 1;
        while index > 0 {
            let parent_index = (index - 1) / 2;
            let parent_cost = (self.key)(&self.values[parent_index]);
            if parent_cost <= cost {
                break;
            }
            self.values.swap(index, parent_index);
            index = parent_index;
        }
    }

    pub fn pop(&mut self) -> Option<T> {
        let tail = self.values.pop()?;
        if self.values.is_empty() {
            return Some(tail);
        }
        let result = std::mem::replace(&mut self.values[0], tail);
        let tail_cost = (self.key)(&self.values[0]);
        let mut index = 0;
        loop {
            let left_index = index * 2 + 1;
            if left_index >= self.values.len() {
                break;
            }
            let mut child_index = left_index;
            if let Some(right) = self.values.get(left_index + 1) {
                if (self.key)(right) < (self.key)(&self.values[left_index]) {
                    child_index += 1;
                }
            }
            let child_cost = (self.key)(&self.values[child_index]);
            if tail_cost <= child_cost {
                break;
            }
            self.values.swap(index, child_index);
            index = child_index;
        }
        Some(result)
    }
}

// ------------------------------------------------------------------
// Pure helpers (helpers.ts)
// ------------------------------------------------------------------

/// Bounds-checked record access; errors match the TS RangeError.
pub fn at<T>(values: &[T], index: usize) -> Result<&T, String> {
    values
        .get(index)
        .ok_or_else(|| format!("Navigation record {} exceeds {}", index, values.len()))
}

/// Euclidean distance (f64 math over f32 vectors).
pub fn distance(a: Vec3, b: Vec3) -> f64 {
    let dx = a.x as f64 - b.x as f64;
    let dy = a.y as f64 - b.y as f64;
    let dz = a.z as f64 - b.z as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn midpoint(a: Vec3, b: Vec3) -> Vec3 {
    vec3((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0)
}

pub fn translated(point: Vec3, b: Bounds) -> Bounds {
    bounds(
        vec3(point.x + b.min.x, point.y + b.min.y, point.z + b.min.z),
        vec3(point.x + b.max.x, point.y + b.max.y, point.z + b.max.z),
    )
}

/// Frozen `NavigationContents` water/slime/lava/ladder bits.
pub const NAVIGATION_WATER: u32 = 1;
pub const NAVIGATION_SLIME: u32 = 2;
pub const NAVIGATION_LAVA: u32 = 4;
pub const NAVIGATION_LADDER: u32 = 8;

/// Crouched variant of a profile, or `None` when the profile has no
/// crouched shape or lacks the crouch capability.
pub fn crouched_profile(profile: &NavigationProfile) -> Option<NavigationProfile> {
    let crouched = profile.crouched_shape_bounds?;
    if !profile.has_crouch {
        return None;
    }
    let mut crouched_profile = profile.clone();
    crouched_profile.shape_bounds = crouched;
    Some(crouched_profile)
}

/// Profile a node is traversed with; crouch-only nodes (AAS
/// presence 4 without 2, nav3 flag 512, constructed presence 4)
/// fall back to the crouched profile when one exists.
pub fn node_profile(
    profile: &NavigationProfile,
    node: &NavigationNode,
) -> Option<NavigationProfile> {
    let crouched = match node.source {
        NavigationSource::Aas { .. } => (node.presence & 2) == 0 && (node.presence & 4) != 0,
        NavigationSource::Nav {
            kind: NavKind::Nav3,
            ..
        } => (node.flags & 512) != 0,
        NavigationSource::Nav {
            kind: NavKind::Nav2,
            ..
        } => false,
        NavigationSource::Constructed { .. } => node.presence == 4,
    };
    if crouched {
        crouched_profile(profile)
    } else {
        Some(profile.clone())
    }
}

/// `validateProfile`: finiteness, body/traversal envelope, and
/// movement/policy family agreement (error texts verbatim).
pub fn validate_profile(profile: &NavigationProfile) -> Result<(), String> {
    let mut shape_bounds = vec![profile.shape_bounds];
    if let Some(crouched) = profile.crouched_shape_bounds {
        shape_bounds.push(crouched);
    }
    for b in &shape_bounds {
        for value in [
            b.min.x as f64,
            b.min.y as f64,
            b.min.z as f64,
            b.max.x as f64,
            b.max.y as f64,
            b.max.z as f64,
        ] {
            if !value.is_finite() {
                return Err("Navigation profile must be finite".to_string());
            }
        }
        if !(profile.maximum_step.is_finite()
            && profile.maximum_drop.is_finite()
            && profile.minimum_floor_normal.is_finite())
        {
            return Err("Navigation profile must be finite".to_string());
        }
        if b.min.x >= b.max.x
            || b.min.y >= b.max.y
            || b.min.z >= b.max.z
            || profile.maximum_step < 0.0
            || profile.maximum_drop < 0.0
            || profile.minimum_floor_normal <= 0.0
            || profile.minimum_floor_normal > 1.0
        {
            return Err("Invalid navigation body/traversal envelope".to_string());
        }
    }
    if profile.policy_family != profile.movement_family {
        return Err(
            "TypeError: Navigation collision policy must follow selected movement, independently of BSP format"
                .to_string(),
        );
    }
    Ok(())
}

// ------------------------------------------------------------------
// Travel tables + flags (graph.ts)
// ------------------------------------------------------------------

const AAS_MODES: [TravelMode; 20] = [
    TravelMode::Unknown,
    TravelMode::Unknown,
    TravelMode::Walk,
    TravelMode::Crouch,
    TravelMode::Jump,
    TravelMode::Jump,
    TravelMode::Ladder,
    TravelMode::Drop,
    TravelMode::Swim,
    TravelMode::WaterJump,
    TravelMode::Teleport,
    TravelMode::Mover,
    TravelMode::RocketJump,
    TravelMode::BfgJump,
    TravelMode::Grapple,
    TravelMode::DoubleJump,
    TravelMode::RampJump,
    TravelMode::StrafeJump,
    TravelMode::JumpPad,
    TravelMode::Mover,
];

const KEX_MODES: [TravelMode; 15] = [
    TravelMode::Walk,
    TravelMode::Jump,
    TravelMode::Teleport,
    TravelMode::Drop,
    TravelMode::JumpPad,
    TravelMode::Jump,
    TravelMode::Mover,
    TravelMode::Mover,
    TravelMode::Jump,
    TravelMode::Crouch,
    TravelMode::Ladder,
    TravelMode::Jump,
    TravelMode::Jump,
    TravelMode::RocketJump,
    TravelMode::Unknown,
];

pub fn aas_travel_mode(travel_type: u32) -> TravelMode {
    AAS_MODES
        .get((travel_type & 0x00ff_ffff) as usize)
        .copied()
        .unwrap_or(TravelMode::Unknown)
}

pub fn kex_travel_mode(travel_type: u32) -> TravelMode {
    KEX_MODES
        .get(travel_type as usize)
        .copied()
        .unwrap_or(TravelMode::Unknown)
}

/// Source travel type numbers outside the mode tables have to name.
pub const AAS_TRAVEL_BARRIERJUMP: u32 = 4;
pub const KEX_TRAVEL_BARRIER_JUMP: u32 = 5;
pub const KEX_TRAVEL_ELEVATOR: u32 = 6;
pub const KEX_TRAVEL_TRAIN: u32 = 7;

/// AAS numbers barrier jumps 4 and jumps 5; the Kex NAV tables
/// number them the other way round.
pub fn navigation_edge_is_barrier_jump(edge: &NavigationEdge) -> bool {
    edge.source_travel_type
        == if matches!(edge.source, NavigationSource::Aas { .. }) {
            AAS_TRAVEL_BARRIERJUMP
        } else {
            KEX_TRAVEL_BARRIER_JUMP
        }
}

/// Source travel flags preserve the unused bit between LADDER and
/// WALKOFFLEDGE.
pub fn aas_travel_flag(travel_type: u32) -> u32 {
    let index = travel_type & 0x00ff_ffff;
    if index < 2 || index > 19 {
        1
    } else if index == 19 {
        0x0100_0000
    } else {
        1u32 << if index >= 7 { index } else { index - 1 }
    }
}

pub fn aas_area_travel_flags(contents: u32, flags: u32) -> u32 {
    (if contents & 1 != 0 {
        0x0010_0000
    } else if contents & 4 != 0 {
        0x0020_0000
    } else if contents & 2 != 0 {
        0x0040_0000
    } else {
        0x0008_0000
    }) | (if contents & 256 != 0 { 0x0080_0000 } else { 0 })
        | (if contents & 2048 != 0 { 0x0800_0000 } else { 0 })
        | (if contents & 4096 != 0 { 0x1000_0000 } else { 0 })
        | (if flags & 16 != 0 { 0x0400_0000 } else { 0 })
}

pub fn navigation_edge_travel_flag(edge: &NavigationEdge) -> u32 {
    if matches!(edge.source, NavigationSource::Aas { .. }) {
        return aas_travel_flag(edge.source_travel_type);
    }
    match edge.mode {
        TravelMode::Walk => 2,
        TravelMode::Crouch => 4,
        TravelMode::Jump => 16,
        TravelMode::Drop => 128,
        TravelMode::Swim => 256,
        TravelMode::WaterJump => 512,
        TravelMode::Ladder => 32,
        TravelMode::Teleport => 1024,
        TravelMode::Mover => 16779264,
        TravelMode::JumpPad => 262144,
        TravelMode::RocketJump => 4096,
        TravelMode::BfgJump => 8192,
        TravelMode::Grapple => 16384,
        TravelMode::DoubleJump => 32768,
        TravelMode::RampJump => 65536,
        TravelMode::StrafeJump => 131072,
        TravelMode::Unknown => 1,
    }
}

// ------------------------------------------------------------------
// Directed clusters (graph.ts, Kosaraju)
// ------------------------------------------------------------------

/// Directed components support drops/teleports without falsely
/// declaring reverse reachability.
pub fn navigation_clusters(nodes: &[NavigationNode], edges: &[NavigationEdge]) -> Vec<Vec<u32>> {
    let mut outgoing: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    let mut incoming: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for node in nodes {
        outgoing.entry(node.id).or_default();
        incoming.entry(node.id).or_default();
    }
    for edge in edges {
        if let Some(v) = outgoing.get_mut(&edge.from) {
            v.push(edge.to);
        }
        if let Some(v) = incoming.get_mut(&edge.to) {
            v.push(edge.from);
        }
    }
    let mut seen: HashSet<u32> = HashSet::new();
    let mut order: Vec<u32> = Vec::new();
    for node in nodes {
        let mut stack: Vec<(u32, bool)> = vec![(node.id, false)];
        while let Some((id, exit)) = stack.pop() {
            if exit {
                order.push(id);
                continue;
            }
            if !seen.insert(id) {
                continue;
            }
            stack.push((id, true));
            if let Some(nexts) = outgoing.get(&id) {
                for &next in nexts {
                    if !seen.contains(&next) {
                        stack.push((next, false));
                    }
                }
            }
        }
    }
    order.reverse();
    seen.clear();
    let mut clusters: Vec<Vec<u32>> = Vec::new();
    for start in order {
        if seen.contains(&start) {
            continue;
        }
        let mut cluster: Vec<u32> = Vec::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            cluster.push(id);
            if let Some(nexts) = incoming.get(&id) {
                for &next in nexts {
                    if !seen.contains(&next) {
                        stack.push(next);
                    }
                }
            }
        }
        clusters.push(cluster);
    }
    clusters
}

pub mod travel_type {
    //! `TravelType` in `bots/behavior/q3/navigation-types.ts`.
    #![allow(non_upper_case_globals)]
    pub const INVALID: i32 = 1;
    pub const WALK: i32 = 2;
    pub const CROUCH: i32 = 3;
    pub const BARRIERJUMP: i32 = 4;
    pub const JUMP: i32 = 5;
    pub const LADDER: i32 = 6;
    pub const WALKOFFLEDGE: i32 = 7;
    pub const SWIM: i32 = 8;
    pub const WATERJUMP: i32 = 9;
    pub const TELEPORT: i32 = 10;
    pub const ELEVATOR: i32 = 11;
    pub const ROCKETJUMP: i32 = 12;
    pub const BFGJUMP: i32 = 13;
    pub const GRAPPLEHOOK: i32 = 14;
    pub const DOUBLEJUMP: i32 = 15;
    pub const RAMPJUMP: i32 = 16;
    pub const STRAFEJUMP: i32 = 17;
    pub const JUMPPAD: i32 = 18;
    pub const FUNCBOB: i32 = 19;
    pub const MASK: i32 = 0xffffff;
    pub const NOTTEAM1: i32 = 1 << 24;
    pub const NOTTEAM2: i32 = 2 << 24;
}

pub mod aas;
pub mod aas_cluster;
pub mod aas_optimize;
pub mod aas_prediction_stop;
pub mod aas_write;
pub mod estimate_aas;
pub mod estimates;
pub mod graph_build;
pub mod load;
pub mod movement;
pub mod nav;
pub mod reach_driver;
pub mod reach_geometry;
pub mod reach_settings;
pub mod reach_spatial;
pub mod reach_special;
pub mod rerelease_path;
pub mod runtime;
pub mod train;

#[cfg(test)]
mod tests;

/// NAV2 names the source linked box, including link padding, at
/// an authored mover endpoint.
pub fn source_mover_bounds_match(
    authored: Bounds,
    linked: Bounds,
    origin: Vec3,
    endpoint: Vec3,
) -> bool {
    authored.min.x == linked.min.x + endpoint.x - origin.x
        && authored.max.x == linked.max.x + endpoint.x - origin.x
        && authored.min.y == linked.min.y + endpoint.y - origin.y
        && authored.max.y == linked.max.y + endpoint.y - origin.y
        && authored.min.z == linked.min.z + endpoint.z - origin.z
        && authored.max.z == linked.max.z + endpoint.z - origin.z
}

#[cfg(test)]
mod source_mover_tests {
    use super::*;

    #[test]
    fn matches_translated_bounds() {
        let bounds = Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
        };
        let origin = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let endpoint = Vec3 { x: 11.0, y: 12.0, z: 13.0 };
        let linked = Bounds {
            min: Vec3 { x: -10.0, y: -10.0, z: -10.0 },
            max: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        };
        assert!(source_mover_bounds_match(bounds, linked, origin, endpoint));
    }

    #[test]
    fn rejects_mismatched_bounds() {
        let bounds = Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
        };
        let origin = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let endpoint = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert!(!source_mover_bounds_match(bounds, bounds, origin, Vec3 { x: 1.0, y: 0.0, z: 0.0 }));
    }
}

/// Rerelease path request flags and heights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleasePathRequest {
    pub flags: u32,
    pub ignore_node_flags: bool,
    pub drop_height: f64,
    pub jump_height: f64,
}

/// `nodeAllowed` in `rerelease-path.ts`.
pub fn rerelease_node_allowed(node: &NavigationNode, request: &RereleasePathRequest) -> bool {
    let flags = node.flags;
    let is_nav3 = matches!(
        node.source,
        NavigationSource::Nav {
            kind: NavKind::Nav3,
            ..
        }
    );
    if !is_nav3 {
        return true;
    }
    if flags & 8192 != 0 {
        return false;
    }
    if request.ignore_node_flags {
        return flags & 1024 == 0;
    }
    if flags & (1 | 2 | 8 | 256 | 512) != 0 {
        return false;
    }
    let medium = request.flags & 3;
    !((medium == 2 && flags & 16 != 0)
        || (medium == 1 && flags & 16 == 0)
        || ((request.flags & 32) == 0 && flags & 4 != 0))
}

/// `linkType` in `rerelease-path.ts`.
pub fn rerelease_link_type(edge: &NavigationEdge) -> u32 {
    match edge.mode {
        TravelMode::Drop => 1,
        TravelMode::Jump => {
            if navigation_edge_is_barrier_jump(edge) {
                3
            } else {
                2
            }
        }
        TravelMode::Mover => 4,
        _ => 0,
    }
}

/// `linkAllowed` in `rerelease-path.ts`.
pub fn rerelease_link_allowed(edge: &NavigationEdge, request: &RereleasePathRequest) -> bool {
    if request.ignore_node_flags {
        return true;
    }
    if request.flags == 1 && edge.mode != TravelMode::Swim && edge.mode != TravelMode::Walk {
        return false;
    }
    match edge.mode {
        TravelMode::Walk | TravelMode::Swim => edge.entity.is_none(),
        TravelMode::Drop => {
            request.flags & 4 != 0
                && (request.drop_height <= 0.0
                    || edge.start.z as f64 - edge.end.z as f64 <= request.drop_height)
        }
        TravelMode::Jump => {
            let barrier = navigation_edge_is_barrier_jump(edge);
            request.flags & if barrier { 16 } else { 8 } != 0
                && (!barrier || request.jump_height <= 0.0
                    || edge.end.z as f64 - edge.start.z as f64 <= request.jump_height)
        }
        TravelMode::Mover => request.flags & 32 != 0,
        _ => false,
    }
}

#[cfg(test)]
mod rerelease_path_tests {
    use super::*;

    fn request(flags: u32) -> RereleasePathRequest {
        RereleasePathRequest {
            flags,
            ignore_node_flags: false,
            drop_height: 0.0,
            jump_height: 0.0,
        }
    }

    fn edge(mode: TravelMode) -> NavigationEdge {
        NavigationEdge {
            id: 1,
            from: 0,
            to: 1,
            mode,
            start: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            end: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            travel_seconds: 1.0,
            source_travel_type: 0,
            source_flags: 0,
            hint: None,
            entity: None,
            source: NavigationSource::Aas {
                area: 0,
                reachability: None,
            },
        }
    }

    fn node(flags: u32) -> NavigationNode {
        NavigationNode {
            id: 0,
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bounds: Bounds {
                min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                max: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            },
            radius: 0.0,
            contents: 0,
            flags,
            presence: 0,
            source_cluster: None,
            source: NavigationSource::Nav {
                kind: NavKind::Nav3,
                node: 0,
                link: None,
            },
        }
    }

    #[test]
    fn filters_nav3_nodes() {
        let request = request(1);
        assert!(!rerelease_node_allowed(&node(8192), &request));
        assert!(!rerelease_node_allowed(&node(0), &request));
        assert!(rerelease_node_allowed(&node(16), &request));
    }

    #[test]
    fn filters_links_by_height() {
        assert_eq!(rerelease_link_type(&edge(TravelMode::Drop)), 1);
        assert!(rerelease_link_allowed(&edge(TravelMode::Mover), &request(32)));
        assert!(!rerelease_link_allowed(&edge(TravelMode::Mover), &request(1)));
    }
}
