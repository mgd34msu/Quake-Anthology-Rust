// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation runtime: node/edge validation, mover boarding,
//! area queries, eligibility gates, checkpoints, and estimate
//! delegation.
//! Port of `bots/navigation/runtime.ts` (core).
//!
//! Directed source reachabilities, NAV conditional-node checks,
//! and movement-backed route admission.
//!
//! Route search + traversal execution (`candidate`,
//! `traverse_edge`, `admit_edge`, `route`) over the
//! movement-backed admission loop.
//!
//! Note: the TS runtime keeps a memoizing `NavigationEstimates`
//! with WeakMap-shared caches. Those caches are pure functions of
//! the graph and eligibility, so the Rust `estimate` builds a
//! fresh instance per call (identical results, no sharing).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::math::{bounds, Bounds, Vec3};
use quake_persistence::save_value::SaveReader;

use super::aas::{aas_bbox_areas, aas_point_area, aas_trace_areas, AasAsset};
use super::estimates::{
    GraphEstimateIndex, NavigationEstimateQuery, NavigationEstimateResult, NavigationEstimates,
};
use super::movement::{TraversalAdmission, TraversalRequest};
use super::train::navigation_train_ride;
use super::{
    aas_area_travel_flags, aas_travel_flag, distance, navigation_edge_travel_flag, node_profile,
    translated, ElevatorPhase, NavEntityState, NavKind, NavigationEdge, NavigationEntityBinding,
    NavigationNode, NavigationProfile, NavigationSource, TravelMode,
};

/// One route query (`NavigationRouteQuery` value subset).
#[derive(Clone)]
pub struct NavRouteQuery {
    pub start: Vec3,
    pub goal: Vec3,
    pub start_node: Option<u32>,
    pub goal_node: Option<u32>,
    pub travel_flags: Option<f64>,
    pub disabled_areas: HashSet<u32>,
    pub edge_filter: Option<Rc<dyn Fn(&NavigationEdge) -> bool>>,
    pub maximum_searches: usize,
}

impl NavRouteQuery {
    pub fn new(start: Vec3, goal: Vec3) -> Self {
        NavRouteQuery {
            start,
            goal,
            start_node: None,
            goal_node: None,
            travel_flags: None,
            disabled_areas: HashSet::new(),
            edge_filter: None,
            maximum_searches: 64,
        }
    }
}

/// Route-result summary for checkpoints (`NavigationRuntimeCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct NavRuntimeCheckpoint {
    pub map_name: String,
    pub map_format: String,
    pub map_digest: String,
    pub enabled: Vec<(u32, bool)>,
    pub blocked: Vec<(u32, String)>,
    pub admission_seconds: Vec<(u32, f64)>,
    pub world_revision: f64,
    pub generation: i64,
}

/// Detached movement-prediction session (`NavigationRoutePrediction`).
pub trait NavigationRoutePrediction {
    fn admit(&mut self, request: &TraversalRequest) -> TraversalAdmission;
}

/// Live world the runtime reads (staging trait; providers implement
/// it over the real scene).
pub trait NavWorld: super::graph_build::NavWorld {
    /// Collision/mover/hazard revision.
    fn revision(&self) -> u32;
    fn pass_actor(&self) -> Option<u32>;
    fn entity(&self, binding: &NavigationEntityBinding) -> Option<NavEntityState>;
    fn hazard(&self, bounds: quake_contracts::math::Bounds) -> bool;
    /// One movement-probe traversal (fresh prediction per call).
    fn admit(
        &mut self,
        request: &TraversalRequest,
        profile: &NavigationProfile,
    ) -> TraversalAdmission;
    /// Opens a prediction session for a route.
    fn begin_route(&mut self, profile: &NavigationProfile) -> Box<dyn NavigationRoutePrediction>;
}

/// Boarding result: the edge + live mover state at its target.
pub struct ElevatorBoarding {
    pub edge: NavigationEdge,
    pub actor: u32,
    pub platform: super::ElevatorState,
}

/// Train boarding result.
pub struct TrainBoarding {
    pub edge: NavigationEdge,
    pub state: NavEntityState,
    pub ride: super::train::NavigationTrainRide,
}

/// Outcome of one `train_step` call.
pub enum TrainStep {
    Move { stage: TrainStage, target: Vec3 },
    Wait,
    Ride,
    Unavailable,
}

/// Train movement stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainStage {
    Approach,
    Exit,
}

pub const KEX_TRAVEL_ELEVATOR: u32 = 6;

/// Static (no-movement, no-live-read) node eligibility. Mirrors
/// `#staticNodeAllowed`; needs no world.
pub fn static_node_allowed(
    node: &NavigationNode,
    profile: &NavigationProfile,
    enabled: &HashMap<u32, bool>,
    disabled_areas: &HashSet<u32>,
) -> bool {
    if node_profile(profile, node).is_none() {
        return false;
    }
    if enabled.get(&node.id) == Some(&false) || disabled_areas.contains(&node.id) {
        return false;
    }
    if matches!(node.source, NavigationSource::Aas { .. })
        && node.flags & 8 != 0
        && enabled.get(&node.id) != Some(&true)
    {
        return false;
    }
    if let NavigationSource::Nav {
        kind: NavKind::Nav3,
        ..
    } = node.source
    {
        if node.flags & 8192 != 0 || (profile.monster && node.flags & 256 != 0) {
            return false;
        }
        if node.flags & 512 != 0 && !profile.capabilities.contains(&TravelMode::Crouch) {
            return false;
        }
    }
    true
}

/// JS `NumberToInt32` mask coercion (`x | 0` semantics).
fn to_i32_mask(f: f64) -> i32 {
    if !f.is_finite() {
        return 0;
    }
    let m = f.trunc().rem_euclid(4294967296.0);
    (if m >= 2147483648.0 {
        m - 4294967296.0
    } else {
        m
    }) as i32
}

/// Static edge eligibility (no movement simulation, no live world
/// reads). Mirrors `#staticEdgeAllowed`.
pub fn static_edge_allowed(
    edge: &NavigationEdge,
    nodes: &HashMap<u32, NavigationNode>,
    profile: &NavigationProfile,
    enabled: &HashMap<u32, bool>,
    blocked: &HashMap<u32, String>,
    travel_flags: Option<f64>,
    disabled_areas: &HashSet<u32>,
    edge_filter: Option<&dyn Fn(&NavigationEdge) -> bool>,
    aas_settings: Option<&dyn Fn(u32) -> Option<super::aas::AasSetting>>,
) -> bool {
    if !profile.capabilities.contains(&edge.mode)
        || edge.mode == TravelMode::Unknown
        || blocked.contains_key(&edge.id)
    {
        return false;
    }
    if let Some(filter) = edge_filter {
        if !filter(edge) {
            return false;
        }
    }
    let travel_flags = travel_flags.map(to_i32_mask);
    if let Some(flags) = travel_flags {
        if navigation_edge_travel_flag(edge) as i32 & flags == 0 {
            return false;
        }
    }
    let target = match nodes.get(&edge.to) {
        Some(t) => t,
        None => return false,
    };
    let source = match nodes.get(&edge.from) {
        Some(s) => s,
        None => return false,
    };
    if !static_node_allowed(target, profile, enabled, disabled_areas) {
        return false;
    }
    // AAS routing tests only the area entered (be_aas_route.c:1347),
    // so a bot may leave a disabled area; its falls are priced by
    // the stored travel time, not limited.
    if matches!(edge.source, NavigationSource::Aas { .. }) {
        if disabled_areas.contains(&source.id) {
            return false;
        }
    } else if !static_node_allowed(source, profile, enabled, disabled_areas) {
        return false;
    }
    if edge.mode == TravelMode::Drop
        && !matches!(edge.source, NavigationSource::Aas { .. })
        && (edge.start.z - edge.end.z) as f64 > profile.maximum_drop
    {
        return false;
    }
    if matches!(edge.source, NavigationSource::Aas { .. }) {
        if let Some(flags) = travel_flags {
            if aas_travel_flag(edge.source_travel_type) as i32 & flags == 0 {
                return false;
            }
        }
        let travel_type = edge.source_travel_type;
        if (profile.team == Some(super::NavTeam::Red) && travel_type & 0x0100_0000 != 0)
            || (profile.team == Some(super::NavTeam::Blue) && travel_type & 0x0200_0000 != 0)
        {
            return false;
        }
        if let Some(get) = aas_settings {
            if let Some(settings) = get(edge.to) {
                if let Some(flags) = travel_flags {
                    if aas_area_travel_flags(settings.contents as u32, settings.flags as u32) as i32
                        & !flags
                        != 0
                    {
                        return false;
                    }
                }
                let contents = settings.contents;
                if (profile.team == Some(super::NavTeam::Red) && contents & 2048 != 0)
                    || (profile.team == Some(super::NavTeam::Blue) && contents & 4096 != 0)
                {
                    return false;
                }
            }
        }
    } else if matches!(
        edge.source,
        NavigationSource::Nav {
            kind: NavKind::Nav3,
            ..
        }
    ) {
        if edge.source_flags & 64 != 0 {
            return false;
        }
        if let Some(team) = profile.team {
            let bit = if team == super::NavTeam::Red { 1 } else { 2 };
            if edge.source_flags & bit == 0 {
                return false;
            }
        }
    }
    true
}

enum AasAssetStorage<'a> {
    Borrowed(&'a AasAsset),
    Owned(std::sync::Arc<AasAsset>),
}

impl<'a> AasAssetStorage<'a> {
    fn as_ref(&self) -> &AasAsset {
        match self {
            AasAssetStorage::Borrowed(asset) => asset,
            AasAssetStorage::Owned(asset) => asset.as_ref(),
        }
    }
}

pub struct NavigationRuntime<'a> {
    graph: super::graph_build::NavigationGraph,
    profile: NavigationProfile,
    index: GraphEstimateIndex,
    aas_asset: Option<AasAssetStorage<'a>>,
    heuristic: f64,
    world: std::cell::RefCell<&'a mut dyn NavWorld>,
    nodes: HashMap<u32, NavigationNode>,
    outgoing: HashMap<u32, Vec<u32>>,
    edges: HashMap<u32, NavigationEdge>,
    mover_edges: HashMap<u32, u32>,
    enabled: HashMap<u32, bool>,
    blocked: HashMap<u32, String>,
    admission_seconds: std::cell::RefCell<HashMap<u32, f64>>,
    world_revision: u32,
    generation: u32,
}

impl<'a> NavigationRuntime<'a> {
    /// Mirrors the TS constructor (node/edge validation, mover
    /// edge capture, estimates wiring).
    pub fn new(
        graph: super::graph_build::NavigationGraph,
        aas_asset: Option<&'a AasAsset>,
        heuristic: f64,
        world: &'a mut dyn NavWorld,
    ) -> Result<Self, String> {
        Self::new_with_storage(
            graph,
            aas_asset.map(AasAssetStorage::Borrowed),
            heuristic,
            world,
        )
    }

    /// Constructs a runtime owning a shared [`AasAsset`] without leaking
    /// to `'static`.
    pub fn new_with_owned_aas(
        graph: super::graph_build::NavigationGraph,
        aas_asset: Option<std::sync::Arc<AasAsset>>,
        heuristic: f64,
        world: &'a mut dyn NavWorld,
    ) -> Result<Self, String> {
        Self::new_with_storage(
            graph,
            aas_asset.map(AasAssetStorage::Owned),
            heuristic,
            world,
        )
    }

    fn new_with_storage(
        graph: super::graph_build::NavigationGraph,
        aas_asset: Option<AasAssetStorage<'a>>,
        heuristic: f64,
        world: &'a mut dyn NavWorld,
    ) -> Result<Self, String> {
        let world_revision = world.revision();
        let mut nodes: HashMap<u32, NavigationNode> = HashMap::new();
        let mut outgoing: HashMap<u32, Vec<u32>> = HashMap::new();
        for node in &graph.nodes {
            if nodes.contains_key(&node.id) {
                return Err(format!("Duplicate navigation node {}", node.id));
            }
            nodes.insert(node.id, *node);
            outgoing.insert(node.id, Vec::new());
        }
        let mut edges: HashMap<u32, NavigationEdge> = HashMap::new();
        let mut mover_edges: HashMap<u32, u32> = HashMap::new();
        for edge in &graph.edges {
            let list = match outgoing.get_mut(&edge.from) {
                Some(l) if nodes.contains_key(&edge.to) && !edges.contains_key(&edge.id) => l,
                _ => return Err("Invalid navigation edge identity/reference".to_string()),
            };
            if !edge.travel_seconds.is_finite() || edge.travel_seconds < 0.0 {
                return Err("Invalid navigation edge cost".to_string());
            }
            edges.insert(edge.id, edge.clone());
            list.push(edge.id);
            if edge.mode == TravelMode::Mover {
                if let Some(NavigationEntityBinding {
                    model: Some(model), ..
                }) = &edge.entity
                {
                    mover_edges.entry(*model as u32).or_insert(edge.id);
                }
            }
        }
        let index = GraphEstimateIndex::new(
            &graph.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
            &graph.edges,
        )?;
        let profile = graph.profile.clone();
        Ok(NavigationRuntime {
            graph,
            profile,
            index,
            aas_asset,
            heuristic,
            world: std::cell::RefCell::new(world),
            nodes,
            outgoing,
            edges,
            mover_edges,
            enabled: HashMap::new(),
            blocked: HashMap::new(),
            admission_seconds: std::cell::RefCell::new(HashMap::new()),
            world_revision,
            generation: 0,
        })
    }

    fn refresh(&mut self) {
        if self.world_revision != self.world.borrow().revision() {
            self.world_revision = self.world.borrow().revision();
            self.invalidate();
        }
    }

    pub fn generation(&mut self) -> u32 {
        self.refresh();
        self.generation
    }

    pub fn node(&self, id: u32) -> Option<NavigationNode> {
        self.nodes.get(&id).copied()
    }

    pub fn edge(&self, id: u32) -> Option<NavigationEdge> {
        self.edges.get(&id).cloned()
    }

    /// The attached AAS asset when this graph is AAS-based.
    pub fn map_digest(&self) -> &str {
        &self.graph.map.digest
    }

    pub fn graph_asset(&self) -> Option<&AasAsset> {
        self.aas_asset.as_ref().map(AasAssetStorage::as_ref)
    }

    /// Returns a cloned [`std::sync::Arc<AasAsset>`] when this runtime owns
    /// its AAS asset.
    pub fn owned_aas_asset(&self) -> Option<std::sync::Arc<AasAsset>> {
        match &self.aas_asset {
            Some(AasAssetStorage::Owned(asset)) => Some(std::sync::Arc::clone(asset)),
            _ => None,
        }
    }

    /// Number of nodes in the underlying graph.
    pub fn graph_node_count(&self) -> usize {
        self.graph.nodes.len()
    }

    /// Snapshot of the graph nodes in graph order.
    pub fn graph_nodes(&self) -> Vec<NavigationNode> {
        self.graph.nodes.clone()
    }

    /// Snapshot of the graph edges in graph order.
    pub fn graph_edges(&self) -> Vec<NavigationEdge> {
        self.graph.edges.clone()
    }

    /// Movement shape bounds from the graph profile.
    pub fn graph_profile_shape_bounds(&self) -> Bounds {
        self.graph.profile.shape_bounds
    }

    /// The graph profile driving movement shape and capabilities.
    pub fn profile(&self) -> crate::navigation::NavigationProfile {
        self.graph.profile.clone()
    }

    /// Contents observation through the live world.
    pub fn world_contents_for(&self, profile: &NavigationProfile, point: Vec3) -> u32 {
        self.world.borrow().contents_for(profile, point)
    }

    /// Run the non-AAS jump admission probe used by travel barrier jumps.
    pub fn admit_jump(&mut self, from: Vec3, to: Vec3) -> bool {
        let mut session = self.world.borrow_mut().begin_route(&self.graph.profile);
        let request =
            super::movement::TraversalRequest::new(from, to, crate::navigation::TravelMode::Jump);
        matches!(session.admit(&request), TraversalAdmission::Admitted { .. })
    }

    /// The first mover edge bound to a brush model, in graph order.
    pub fn mover_edge(&self, model: u32) -> Option<NavigationEdge> {
        self.mover_edges
            .get(&model)
            .and_then(|id| self.edges.get(id))
            .cloned()
    }

    pub fn outgoing(&self, id: u32) -> Vec<NavigationEdge> {
        self.outgoing
            .get(&id)
            .map(|ids| {
                ids.iter()
                    .filter_map(|i| self.edges.get(i))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn checkpoint(&self) -> NavRuntimeCheckpoint {
        NavRuntimeCheckpoint {
            map_name: self.graph.map.name.clone(),
            map_format: self.graph.map.format.clone(),
            map_digest: self.graph.map.digest.clone(),
            enabled: self.enabled.iter().map(|(k, v)| (*k, *v)).collect(),
            blocked: self.blocked.iter().map(|(k, v)| (*k, v.clone())).collect(),
            admission_seconds: self
                .admission_seconds
                .borrow()
                .iter()
                .map(|(k, v)| (*k, *v))
                .collect(),
            world_revision: self.world_revision as f64,
            generation: self.generation as i64,
        }
    }

    pub fn restore_checkpoint(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "navigation");
        reader
            .field("version")
            .and_then(|f| f.literal_i64(1))
            .map_err(|e| e.to_string())?;
        let map = reader.field("map").map_err(|e| e.to_string())?;
        map.field("name")
            .and_then(|f| f.literal_string(&self.graph.map.name))
            .map_err(|e| e.to_string())?;
        map.field("format")
            .and_then(|f| f.literal_string(&self.graph.map.format))
            .map_err(|e| e.to_string())?;
        map.field("digest")
            .and_then(|f| f.literal_string(&self.graph.map.digest))
            .map_err(|e| e.to_string())?;
        let known_nodes: HashSet<u32> = self.nodes.keys().copied().collect();
        let known_edges: HashSet<u32> = self.edges.keys().copied().collect();
        let fail_entry = |section: &str, i: usize, message: &str| -> String {
            quake_persistence::save_value::SaveFormatError {
                path: format!("navigation.{}[{}]", section, i),
                message: message.to_string(),
            }
            .to_string()
        };
        let mut enabled: HashMap<u32, bool> = HashMap::new();
        let enabled_list = reader
            .field("enabled")
            .map_err(|e| e.to_string())?
            .list(|entry| {
                let id = entry.field("id")?.integer(0)?;
                let state = entry.field("enabled")?.boolean()?;
                Ok((id, state))
            })
            .map_err(|e| e.to_string())?;
        for (i, (id, state)) in enabled_list.into_iter().enumerate() {
            if !known_nodes.contains(&(id as u32)) || enabled.contains_key(&(id as u32)) {
                return Err(fail_entry(
                    "enabled",
                    i,
                    "unknown or duplicate navigation identity",
                ));
            }
            enabled.insert(id as u32, state);
        }
        let blocked_list = reader
            .field("blocked")
            .map_err(|e| e.to_string())?
            .list(|entry| {
                let id = entry.field("id")?.integer(0)?;
                let reason = entry.field("reason")?.string()?;
                Ok((id, reason))
            })
            .map_err(|e| e.to_string())?;
        let mut blocked: HashMap<u32, String> = HashMap::new();
        for (i, (id, reason)) in blocked_list.into_iter().enumerate() {
            if !known_edges.contains(&(id as u32)) || blocked.contains_key(&(id as u32)) {
                return Err(fail_entry(
                    "blocked",
                    i,
                    "unknown or duplicate navigation identity",
                ));
            }
            blocked.insert(id as u32, reason);
        }
        let adm_list = reader
            .field("admissionSeconds")
            .map_err(|e| e.to_string())?
            .list(|entry| {
                let id = entry.field("id")?.integer(0)?;
                let seconds = entry.field("seconds")?.finite()?;
                Ok((id, seconds))
            })
            .map_err(|e| e.to_string())?;
        let mut admission_seconds: HashMap<u32, f64> = HashMap::new();
        for (i, (id, seconds)) in adm_list.into_iter().enumerate() {
            if !known_edges.contains(&(id as u32)) || admission_seconds.contains_key(&(id as u32)) {
                return Err(fail_entry(
                    "admissionSeconds",
                    i,
                    "unknown or duplicate navigation identity",
                ));
            }
            if seconds < 0.0 {
                return Err(fail_entry(
                    "admissionSeconds",
                    i,
                    "negative admission duration",
                ));
            }
            admission_seconds.insert(id as u32, seconds);
        }
        let revision = reader
            .field("worldRevision")
            .and_then(|f| f.finite())
            .map_err(|e| e.to_string())?;
        let generation = reader
            .field("generation")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        self.enabled = enabled;
        self.blocked = blocked;
        *self.admission_seconds.borrow_mut() = admission_seconds;
        self.world_revision = revision as u32;
        self.generation = generation as u32;
        Ok(())
    }

    fn invalidate(&mut self) {
        self.generation += 1;
        self.admission_seconds.borrow_mut().clear();
    }

    pub fn enable_area(&mut self, id: u32, enabled: bool) -> Result<bool, String> {
        let node = match self.node(id) {
            Some(n) => n,
            None => return Err(format!("Unknown navigation area {}", id)),
        };
        let previous = self.enabled.get(&id).copied().unwrap_or(
            !(matches!(node.source, NavigationSource::Aas { .. }) && node.flags & 8 != 0),
        );
        if previous == enabled {
            return Ok(previous);
        }
        self.enabled.insert(id, enabled);
        self.invalidate();
        Ok(previous)
    }

    pub fn block_edge(&mut self, id: u32, reason: Option<&str>) -> Result<(), String> {
        if !self.edges.contains_key(&id) {
            return Err(format!("Unknown navigation edge {}", id));
        }
        match reason {
            None => {
                self.blocked.remove(&id);
            }
            Some(r) => {
                self.blocked.insert(id, r.to_string());
            }
        }
        self.invalidate();
        Ok(())
    }

    /// The first elevator edge at `node` whose platform rides.
    pub fn boarding_elevator(&self, node: u32) -> Option<ElevatorBoarding> {
        for edge in self.outgoing(node) {
            if !matches!(
                edge.source,
                NavigationSource::Nav {
                    kind: NavKind::Nav3,
                    ..
                } | NavigationSource::Nav {
                    kind: NavKind::Nav2,
                    ..
                }
            ) || edge.mode != TravelMode::Mover
                || edge.source_travel_type != KEX_TRAVEL_ELEVATOR
                || edge.entity.is_none()
            {
                continue;
            }
            let state = self
                .world
                .borrow()
                .entity(edge.entity.as_ref().expect("checked"));
            let state = match state {
                Some(s) => s,
                None => continue,
            };
            if let Some(elevator) = state.elevator {
                if state.enabled && !state.locked {
                    return Some(ElevatorBoarding {
                        edge,
                        actor: state.actor,
                        platform: elevator,
                    });
                }
            }
        }
        None
    }

    /// The first running train at `node` serving `edge`.
    pub fn boarding_train(&self, node: u32) -> Option<TrainBoarding> {
        for edge in self.outgoing(node) {
            if edge.mode != TravelMode::Mover || edge.entity.is_none() {
                continue;
            }
            let state = self
                .world
                .borrow()
                .entity(edge.entity.as_ref().expect("checked"));
            let state = match state {
                Some(s) => s,
                None => continue,
            };
            if state.train.as_ref().map(|t| !t.running).unwrap_or(true) {
                continue;
            }
            let ride = match navigation_train_ride(&state, &edge, &self.profile) {
                Some(ride) => ride,
                None => continue,
            };
            return Some(TrainBoarding { edge, state, ride });
        }
        None
    }

    /// One train-goal step (approach/exit/wait/ride/unavailable).
    pub fn train_step(
        &self,
        edge: &NavigationEdge,
        origin: Vec3,
        ground: Option<u32>,
    ) -> Option<TrainStep> {
        if edge.mode != TravelMode::Mover || edge.entity.is_none() {
            return None;
        }
        let state = self
            .world
            .borrow()
            .entity(edge.entity.as_ref().expect("checked"));
        let state = state?;
        state.train.as_ref()?;
        let train = state.train.as_ref().expect("checked");
        let ride = navigation_train_ride(&state, edge, &self.profile);
        let aboard = ground == Some(state.actor);
        let get_setting = |id: u32| self.aas_setting(id);
        let allowed = static_edge_allowed(
            edge,
            &self.nodes,
            &self.profile,
            &self.enabled,
            &self.blocked,
            None,
            &HashSet::new(),
            None,
            Some(&get_setting),
        );
        if ride.is_none() || !allowed || (!aboard && !train.running) {
            return Some(TrainStep::Unavailable);
        }
        let ride = ride.expect("ride checked");
        let shape = self.profile.shape_bounds;
        if self.world.borrow().hazard(translated(origin, shape)) {
            return Some(TrainStep::Unavailable);
        }
        if aboard
            && !train.running
            && distance(train.origin, ride.arrival.origin) > self.profile.maximum_step
        {
            return Some(TrainStep::Unavailable);
        }
        if aboard && distance(train.origin, ride.arrival.origin) > self.profile.maximum_step {
            return Some(TrainStep::Ride);
        }
        let staging = edge.hint.as_ref().map(|h| h.funnel).unwrap_or(edge.start);
        let target = if aboard {
            edge.end
        } else if distance(train.origin, ride.boarding.origin) <= self.profile.maximum_step {
            edge.start
        } else {
            staging
        };
        if !aboard && target == staging && distance(origin, staging) <= 8.0 {
            return Some(TrainStep::Wait);
        }
        if self.world.borrow().hazard(translated(target, shape)) {
            return Some(TrainStep::Unavailable);
        }
        let profile = self.profile.clone();
        let request = TraversalRequest::new(origin, target, TravelMode::Walk);
        let admission = self.world.borrow_mut().admit(&request, &profile);
        match admission {
            TraversalAdmission::Admitted { .. } => Some(TrainStep::Move {
                stage: if aboard {
                    TrainStage::Exit
                } else {
                    TrainStage::Approach
                },
                target,
            }),
            TraversalAdmission::Rejected(_) => Some(TrainStep::Unavailable),
        }
    }

    fn scope_key(&self) -> String {
        let mut caps: Vec<&str> = self
            .profile
            .capabilities
            .iter()
            .map(|m| m.as_str())
            .collect();
        caps.sort();
        let mut blocked_keys: Vec<u32> = self.blocked.keys().copied().collect();
        blocked_keys.sort();
        let mut enabled_keys: Vec<(u32, bool)> =
            self.enabled.iter().map(|(k, v)| (*k, *v)).collect();
        enabled_keys.sort_by_key(|(id, _)| *id);
        [
            caps.join(","),
            match self.profile.team {
                Some(super::NavTeam::Red) => "red".to_string(),
                Some(super::NavTeam::Blue) => "blue".to_string(),
                None => "-".to_string(),
            },
            if self.profile.monster {
                "1".to_string()
            } else {
                "0".to_string()
            },
            format!("{}", self.profile.maximum_drop),
            blocked_keys
                .iter()
                .map(|k| k.to_string())
                .collect::<Vec<_>>()
                .join(","),
            enabled_keys
                .iter()
                .map(|(id, on)| format!("{}{}", id, if *on { "+" } else { "-" }))
                .collect::<Vec<_>>()
                .join(","),
        ]
        .join("|")
    }

    pub fn estimate(
        &self,
        query: &NavigationEstimateQuery,
    ) -> Result<NavigationEstimateResult, String> {
        let nodes = Rc::new(self.nodes.clone());
        let enabled = Rc::new(self.enabled.clone());
        let blocked = Rc::new(self.blocked.clone());
        let profile = self.profile.clone();
        let aas_asset = self.graph_asset();
        let allowed = Rc::new(move |edge: &NavigationEdge, flags: Option<f64>| {
            let get_setting = |id: u32| {
                aas_asset
                    .and_then(|asset| asset.settings.get(id as usize))
                    .copied()
            };
            static_edge_allowed(
                edge,
                &nodes,
                &profile,
                &enabled,
                &blocked,
                flags,
                &HashSet::new(),
                None,
                Some(&get_setting),
            )
        });
        let scope_key = self.scope_key();
        let scope = Rc::new(move || scope_key.clone());
        let estimates =
            NavigationEstimates::new(&self.index, aas_asset, allowed, Some(scope), self.heuristic);
        estimates.estimate(query)
    }

    /// Source reachability validity (no movement simulation, no
    /// live world reads).
    pub fn edge_selectable(&self, edge: &NavigationEdge, travel_flags: Option<f64>) -> bool {
        let get_setting = |id: u32| self.aas_setting(id);
        static_edge_allowed(
            edge,
            &self.nodes,
            &self.profile,
            &self.enabled,
            &self.blocked,
            travel_flags,
            &HashSet::new(),
            None,
            Some(&get_setting),
        )
    }

    fn aas_setting(&self, id: u32) -> Option<super::aas::AasSetting> {
        self.graph_asset()
            .and_then(|asset| asset.settings.get(id as usize))
            .copied()
    }

    pub fn area_at(&mut self, point: Vec3) -> Result<Option<u32>, String> {
        if let Some(asset) = self.graph_asset() {
            let area = aas_point_area(asset, point)?;
            return Ok(if self.nodes.contains_key(&(area as u32)) {
                Some(area as u32)
            } else {
                None
            });
        }
        Ok(self.nearest(point))
    }

    fn nearest(&mut self, point: Vec3) -> Option<u32> {
        self.refresh();
        let mut candidates: Vec<(u32, f64)> = Vec::new();
        for node in self.graph.nodes.iter() {
            let d = distance(point, node.origin);
            // Radius gate applied by the caller variant below.
            if d > 512.0 {
                continue;
            }
            if node_profile(&self.profile, node).is_some() {
                candidates.push((node.id, d));
            }
        }
        candidates.sort_by(|a, b| a.1.partial_cmp(&b.1).expect("distances finite"));
        let empty_query = NavRouteQuery::new(point, point);
        let mut probes: Vec<(NavigationProfile, bool)> = Vec::new();
        let mut selected: Option<u32> = None;
        let mut best = 512.0;
        for (id, d) in candidates {
            if d > best {
                break;
            }
            let node = self.nodes[&id];
            let profile = node_profile(&self.profile, &node).expect("checked");
            let solid = match probes
                .iter()
                .position(|(p, _)| p.shape_bounds == profile.shape_bounds)
            {
                Some(i) => probes[i].1,
                None => {
                    let probe = self.world.borrow().trace_for(&profile, point, point);
                    let solid = probe.start_solid || probe.all_solid;
                    probes.push((profile.clone(), solid));
                    solid
                }
            };
            if solid {
                continue;
            }
            if self.evaluate_node_allowed(&node, &empty_query, false)
                && self.clear(point, &profile, node.origin)
            {
                best = d;
                selected = Some(id);
            }
        }
        selected
    }

    fn clear(&self, from: Vec3, profile: &NavigationProfile, to: Vec3) -> bool {
        let result = self.world.borrow().trace_for(profile, from, to);
        !result.start_solid && !result.all_solid && result.fraction == 1.0
    }

    pub fn bbox_areas(&self, area_bounds: quake_contracts::math::Bounds) -> Vec<u32> {
        if let Some(asset) = self.graph_asset() {
            let areas = aas_bbox_areas(asset, area_bounds, i64::MAX).unwrap_or_default();
            return areas.iter().map(|a| *a as u32).collect();
        }
        self.graph
            .nodes
            .iter()
            .filter(|node| {
                node.bounds.min.x <= area_bounds.max.x
                    && node.bounds.max.x >= area_bounds.min.x
                    && node.bounds.min.y <= area_bounds.max.y
                    && node.bounds.max.y >= area_bounds.min.y
                    && node.bounds.min.z <= area_bounds.max.z
                    && node.bounds.max.z >= area_bounds.min.z
            })
            .map(|node| node.id)
            .collect()
    }

    fn contents(&self, profile: &NavigationProfile, point: Vec3) -> u32 {
        self.world.borrow().contents_for(profile, point)
    }

    pub fn trace_areas(
        &self,
        start: Vec3,
        end: Vec3,
        maximum: i64,
    ) -> Result<Vec<(u32, Vec3)>, String> {
        if let Some(asset) = self.graph_asset() {
            let list = aas_trace_areas(asset, start, end, maximum)?;
            return Ok(list.into_iter().map(|c| (c.area as u32, c.point)).collect());
        }
        if maximum < 0 {
            return Err("Invalid navigation area limit".to_string());
        }
        let maximum = maximum as usize;
        let mut crossed: Vec<(u32, Vec3, f32)> = Vec::new();
        for node in self.graph.nodes.iter() {
            let mut enter = 0f32;
            let mut leave = 1f32;
            let axes = [
                (start.x, end.x, node.bounds.min.x, node.bounds.max.x),
                (start.y, end.y, node.bounds.min.y, node.bounds.max.y),
                (start.z, end.z, node.bounds.min.z, node.bounds.max.z),
            ];
            for (s, e, min, max) in axes {
                let delta = e - s;
                if delta == 0.0 {
                    if s < min || s > max {
                        leave = -1.0;
                    }
                    continue;
                }
                let first = (min - s) / delta;
                let second = (max - s) / delta;
                enter = enter.max(first.min(second));
                leave = leave.min(first.max(second));
            }
            if enter <= leave {
                crossed.push((
                    node.id,
                    Vec3 {
                        x: start.x + (end.x - start.x) * enter,
                        y: start.y + (end.y - start.y) * enter,
                        z: start.z + (end.z - start.z) * enter,
                    },
                    enter,
                ));
            }
        }
        crossed.sort_by(|a, b| a.2.partial_cmp(&b.2).expect("fractions finite"));
        crossed.truncate(maximum);
        Ok(crossed.into_iter().map(|(id, p, _)| (id, p)).collect())
    }
}

// Node/edge eligibility (live world reads) --------------------------

impl<'a> NavigationRuntime<'a> {
    /// Full node eligibility: static gates plus live contents,
    /// hazard, and clearance reads.
    pub fn node_allowed(
        &self,
        node: &NavigationNode,
        query: &NavRouteQuery,
        await_elevator: bool,
    ) -> bool {
        self.evaluate_node_allowed(node, query, await_elevator)
    }

    fn evaluate_node_allowed(
        &self,
        node: &NavigationNode,
        query: &NavRouteQuery,
        await_elevator: bool,
    ) -> bool {
        let profile = match node_profile(&self.profile, node) {
            Some(p) => p,
            None => return false,
        };
        if !static_node_allowed(node, &self.profile, &self.enabled, &query.disabled_areas) {
            return false;
        }
        let medium = self.contents(&profile, node.origin);
        if medium & 6 != 0 || (medium & 1 != 0 && !profile.capabilities.contains(&TravelMode::Swim))
        {
            return false;
        }
        if self
            .world
            .borrow()
            .hazard(translated(node.origin, profile.shape_bounds))
        {
            return false;
        }
        if !await_elevator && !self.clear(node.origin, &profile, node.origin) {
            return false;
        }
        if matches!(
            node.source,
            NavigationSource::Nav {
                kind: NavKind::Nav3,
                ..
            }
        ) && node.flags & 2048 != 0
            && medium & 7 == 0
        {
            return false;
        }
        if matches!(
            node.source,
            NavigationSource::Nav {
                kind: NavKind::Nav3,
                ..
            }
        ) && node.flags & 64 != 0
        {
            let mut special = profile.clone();
            special.shape_bounds = bounds(
                Vec3 {
                    x: special.shape_bounds.min.x,
                    y: special.shape_bounds.min.y,
                    z: 0.0,
                },
                Vec3 {
                    x: special.shape_bounds.max.x,
                    y: special.shape_bounds.max.y,
                    z: 0.0,
                },
            );
            let result = self.world.borrow().trace_for(
                &special,
                node.origin,
                Vec3 {
                    x: node.origin.x,
                    y: node.origin.y,
                    z: node.origin.z - 96.0,
                },
            );
            if result.fraction == 1.0 && !await_elevator {
                return false;
            }
        }
        true
    }

    fn static_allowed(&self, edge: &NavigationEdge, query: &NavRouteQuery) -> bool {
        let aas_settings = self.graph_asset();
        let get = |id: u32| {
            aas_settings
                .and_then(|asset| asset.settings.get(id as usize))
                .copied()
        };
        static_edge_allowed(
            edge,
            &self.nodes,
            &self.profile,
            &self.enabled,
            &self.blocked,
            query.travel_flags,
            &query.disabled_areas,
            query.edge_filter.as_deref(),
            Some(&get),
        )
    }

    /// Full edge eligibility (static gates plus boarding/liveness).
    pub fn edge_allowed(&self, edge: &NavigationEdge, query: &NavRouteQuery) -> bool {
        let mut f = |node: &NavigationNode, awaiting: bool| {
            self.evaluate_node_allowed(node, query, awaiting)
        };
        self.edge_allowed_inner(edge, query, &mut f)
    }

    fn edge_allowed_inner(
        &self,
        edge: &NavigationEdge,
        query: &NavRouteQuery,
        node_allowed: &mut dyn FnMut(&NavigationNode, bool) -> bool,
    ) -> bool {
        if !self.static_allowed(edge, query) {
            return false;
        }
        let target = match self.node(edge.to) {
            Some(t) => t,
            None => return false,
        };
        let elevator = self.boarding_elevator(edge.to);
        let train = self.boarding_train(edge.to);
        let source_train = if edge.mode == TravelMode::Mover {
            edge.entity
                .as_ref()
                .and_then(|entity| self.world.borrow().entity(entity))
        } else {
            None
        };
        let ride = source_train
            .as_ref()
            .and_then(|state| navigation_train_ride(state, edge, &self.profile));
        let awaiting_train = (train.as_ref().map(|t| {
            t.state
                .train
                .as_ref()
                .map(|tr| distance(tr.origin, t.ride.boarding.origin) > self.profile.maximum_step)
                .unwrap_or(false)
        }) == Some(true))
            || (source_train
                .as_ref()
                .and_then(|st| st.train.as_ref())
                .map(|tr| {
                    tr.running
                        && ride.is_some()
                        && distance(tr.origin, ride.as_ref().expect("ride").arrival.origin)
                            > self.profile.maximum_step
                })
                == Some(true));
        if awaiting_train && !self.clear(target.origin, &self.profile, target.origin) {
            return false;
        }
        let expecting_elevator = elevator
            .as_ref()
            .map(|e| e.platform.phase != ElevatorPhase::Bottom)
            == Some(true);
        if !node_allowed(&target, awaiting_train || expecting_elevator) {
            return false;
        }
        if let Some(binding) = &edge.entity {
            match self.world.borrow().entity(binding) {
                Some(state) if state.enabled && !state.locked => {}
                _ => return false,
            }
        }
        true
    }
}

// Route search (candidate / traverse / admit) ----------------------

/// Movement-backed route for publication.
#[derive(Clone, Debug)]
pub struct NavRoute {
    pub map: super::graph_build::NavMapIdentity,
    pub nodes: Vec<u32>,
    pub edges: Vec<NavigationEdge>,
    pub points: Vec<Vec3>,
    pub travel_seconds: f64,
    pub generation: u32,
}

/// Route outcome (`NavigationRouteResult`).
#[derive(Clone, Debug)]
pub enum NavRouteResult {
    Route(NavRoute),
    /// No graph path (no reason recorded, like `kind: "unreachable"`).
    Unreachable,
    /// A graph path exists but every candidate failed admission.
    NoRoute(String),
}

pub struct RouteTraversal {
    prediction: Box<dyn NavigationRoutePrediction>,
    cursor: Vec3,
    seconds: f64,
    points: Vec<Vec3>,
}

impl<'a> NavigationRuntime<'a> {
    /// Dijkstra over eligible outgoing edges; edge cost is the
    /// measured admission duration when known, else the stored
    /// travel time.
    pub fn candidate(
        &self,
        start: u32,
        goal: u32,
        query: &NavRouteQuery,
        rejected: &HashSet<u32>,
        adaptive_node_allowed: &mut dyn FnMut(&NavigationNode, bool) -> bool,
    ) -> Result<Option<Vec<NavigationEdge>>, String> {
        struct Item {
            node: u32,
            cost: f64,
        }
        let mut queue = super::MinHeap::new(|i: &Item| i.cost);
        let mut costs: HashMap<u32, f64> = HashMap::new();
        let mut parents: HashMap<u32, NavigationEdge> = HashMap::new();
        costs.insert(start, 0.0);
        queue.push(Item {
            node: start,
            cost: 0.0,
        });
        while let Some(current) = queue.pop() {
            if costs.get(&current.node) != Some(&current.cost) {
                continue;
            }
            if current.node == goal {
                let mut path: Vec<NavigationEdge> = Vec::new();
                let mut node = goal;
                while node != start {
                    let edge = match parents.get(&node) {
                        Some(e) => e.clone(),
                        None => {
                            return Err("Navigation predecessor chain is incomplete".to_string())
                        }
                    };
                    path.push(edge.clone());
                    node = edge.from;
                }
                path.reverse();
                return Ok(Some(path));
            }
            for edge in self.outgoing(current.node) {
                if rejected.contains(&edge.id)
                    || !self.edge_allowed_inner(&edge, query, adaptive_node_allowed)
                {
                    continue;
                }
                let cost = current.cost
                    + self
                        .admission_seconds
                        .borrow()
                        .get(&edge.id)
                        .copied()
                        .unwrap_or(edge.travel_seconds);
                if cost >= costs.get(&edge.to).copied().unwrap_or(f64::INFINITY) {
                    continue;
                }
                costs.insert(edge.to, cost);
                parents.insert(edge.to, edge.clone());
                queue.push(Item {
                    node: edge.to,
                    cost,
                });
            }
        }
        Ok(None)
    }

    fn traversal(&self, from: Vec3) -> RouteTraversal {
        let profile = self.profile.clone();
        RouteTraversal {
            prediction: self.world.borrow_mut().begin_route(&profile),
            cursor: from,
            seconds: 0.0,
            points: vec![from],
        }
    }

    fn admit_traversal(
        state: &mut RouteTraversal,
        request: &TraversalRequest,
    ) -> Result<TraversalAdmission, String> {
        let result = state.prediction.admit(request);
        if let TraversalAdmission::Admitted {
            seconds,
            trajectory,
        } = &result
        {
            let last = trajectory.last();
            if last.is_none() || !seconds.is_finite() || *seconds < 0.0 {
                return Err(
                    "Movement admission returned no trajectory or invalid duration".to_string(),
                );
            }
            let last = *last.expect("checked");
            state.seconds += seconds;
            state.points.extend(trajectory.iter().skip(1).copied());
            state.cursor = last;
        }
        Ok(result)
    }

    fn walk_admit(
        &self,
        state: &mut RouteTraversal,
        from: Vec3,
        to: Vec3,
        mode: TravelMode,
    ) -> bool {
        let request = TraversalRequest::new(from, to, mode);
        Self::admit_traversal(state, &request)
            .map(|r| r.is_admitted())
            .unwrap_or(false)
    }

    pub fn traverse_edge(&self, edge: &NavigationEdge, state: &mut RouteTraversal) -> bool {
        let train_state = if edge.mode == TravelMode::Mover {
            edge.entity
                .as_ref()
                .and_then(|entity| self.world.borrow().entity(entity))
        } else {
            None
        };
        if train_state
            .as_ref()
            .map(|s| s.train.is_some())
            .unwrap_or(false)
        {
            let entity_state = train_state.as_ref().expect("checked");
            let train = entity_state.train.as_ref().expect("checked");
            if !train.running || navigation_train_ride(entity_state, edge, &self.profile).is_none()
            {
                return false;
            }
            let staging = edge.hint.as_ref().map(|h| h.funnel).unwrap_or(edge.start);
            if distance(state.cursor, staging) > 1.0
                && !self.walk_admit(state, state.cursor, staging, TravelMode::Walk)
            {
                return false;
            }
            state.points.extend([edge.start, edge.end]);
            state.cursor = edge.end;
            state.seconds += edge.travel_seconds;
            let profile = self.profile.clone();
            state.prediction = self.world.borrow_mut().begin_route(&profile);
            return true;
        }
        let mover = if edge.mode == TravelMode::Mover
            && matches!(
                edge.source,
                NavigationSource::Nav {
                    kind: NavKind::Nav3,
                    ..
                } | NavigationSource::Nav {
                    kind: NavKind::Nav2,
                    ..
                }
            )
            && edge.source_travel_type == KEX_TRAVEL_ELEVATOR
        {
            edge.entity
                .as_ref()
                .and_then(|entity| self.world.borrow().entity(entity))
        } else {
            None
        };
        if let Some(mover_state) = &mover {
            if let Some(elevator) = &mover_state.elevator {
                if mover_state.enabled && !mover_state.locked {
                    if elevator.top.z <= elevator.bottom.z
                        || elevator.top.x != elevator.bottom.x
                        || elevator.top.y != elevator.bottom.y
                    {
                        return false;
                    }
                    let staging = edge.hint.as_ref().map(|h| h.funnel).unwrap_or(edge.start);
                    let max_step = self.profile.maximum_step;
                    let edge_from = self.node(edge.from).map(|n| n.radius).unwrap_or(0.0);
                    if distance(state.cursor, edge.start) > f64::max(max_step, edge_from as f64)
                        && distance(state.cursor, staging) > 1.0
                        && !self.walk_admit(state, state.cursor, staging, TravelMode::Walk)
                    {
                        return false;
                    }
                    state.points.push(edge.end);
                    state.cursor = edge.end;
                    state.seconds += edge.travel_seconds;
                    let profile = self.profile.clone();
                    state.prediction = self.world.borrow_mut().begin_route(&profile);
                    return true;
                }
            }
        }
        if distance(state.cursor, edge.start) > 1.0
            && !self.walk_admit(
                state,
                state.cursor,
                edge.start,
                if edge.mode == TravelMode::Crouch {
                    TravelMode::Crouch
                } else {
                    TravelMode::Walk
                },
            )
        {
            return false;
        }
        let mut landing = edge.end;
        let boarding = if edge.mode == TravelMode::Walk
            && matches!(
                edge.source,
                NavigationSource::Nav {
                    kind: NavKind::Nav3,
                    ..
                } | NavigationSource::Nav {
                    kind: NavKind::Nav2,
                    ..
                }
            ) {
            self.boarding_elevator(edge.to)
        } else {
            None
        };
        let train_boarding = if edge.mode == TravelMode::Walk {
            self.boarding_train(edge.to)
        } else {
            None
        };
        if let Some(tb) = &train_boarding {
            if let Some(train) = &tb.state.train {
                let train_origin = train.origin;
                if distance(train_origin, tb.ride.boarding.origin) > self.profile.maximum_step {
                    landing = tb
                        .edge
                        .hint
                        .as_ref()
                        .map(|h| h.funnel)
                        .unwrap_or(edge.start);
                }
            }
        } else if let Some(b) = &boarding {
            if b.platform.phase != ElevatorPhase::Bottom {
                landing = edge.start;
            } else {
                let floor = self.world.borrow().trace_for(
                    &self.profile,
                    edge.end,
                    Vec3 {
                        x: edge.end.x,
                        y: edge.end.y,
                        z: edge.end.z - 96.0,
                    },
                );
                if !floor.start_solid
                    && !floor.all_solid
                    && floor.hit_actor == Some(b.actor)
                    && floor
                        .plane_normal_z
                        .map(|z| z >= self.profile.minimum_floor_normal as f32)
                        .unwrap_or(false)
                {
                    landing = floor.end;
                }
            }
        }
        let request = TraversalRequest {
            from: state.cursor,
            to: landing,
            mode: edge.mode,
            hint: edge.hint,
            entity: edge.entity.clone(),
        };
        let result = Self::admit_traversal(state, &request);
        match result {
            Ok(TraversalAdmission::Admitted { seconds, .. }) => {
                self.admission_seconds.borrow_mut().insert(edge.id, seconds);
                true
            }
            _ => false,
        }
    }

    /// One edge, one detached prediction.
    pub fn admit_edge(
        &mut self,
        edge: &NavigationEdge,
        origin: Vec3,
    ) -> Result<TraversalAdmission, String> {
        self.refresh();
        if !self.edge_allowed(edge, &NavRouteQuery::new(origin, edge.end)) {
            return Ok(TraversalAdmission::Rejected(
                "Selected traversal is disabled or obstructed".to_string(),
            ));
        }
        let mut state = self.traversal(origin);
        if !self.traverse_edge(edge, &mut state) {
            return Ok(TraversalAdmission::Rejected(
                "Selected movement cannot perform this traversal".to_string(),
            ));
        }
        Ok(TraversalAdmission::Admitted {
            seconds: state.seconds,
            trajectory: state.points,
        })
    }

    pub fn route(&mut self, query: &NavRouteQuery) -> Result<NavRouteResult, String> {
        self.refresh();
        let start = match query.start_node {
            Some(n) => Some(n),
            None => self.area_at(query.start)?,
        };
        let goal = match query.goal_node {
            Some(n) => Some(n),
            None => self.area_at(query.goal)?,
        };
        let (start, goal) = match (start, goal) {
            (Some(s), Some(g)) if self.nodes.contains_key(&s) && self.nodes.contains_key(&g) => {
                (s, g)
            }
            _ => return Ok(NavRouteResult::Unreachable),
        };
        let start_node = self.node(start).expect("checked");
        if !self.evaluate_node_allowed(&start_node, query, false) {
            return Ok(NavRouteResult::NoRoute(
                "start area is disabled or occupied".to_string(),
            ));
        }
        let mut grounded_admissions: HashMap<u32, bool> = HashMap::new();
        let mut elevator_admissions: HashMap<u32, bool> = HashMap::new();
        let mut rejected: HashSet<u32> = HashSet::new();
        for _attempt in 0..query.maximum_searches {
            let candidate = {
                let mut grounded = grounded_admissions.clone();
                let mut elevator = elevator_admissions.clone();
                let node_allowed = |node: &NavigationNode, awaiting: bool| -> bool {
                    let cache = if awaiting {
                        &mut elevator
                    } else {
                        &mut grounded
                    };
                    if let Some(known) = cache.get(&node.id) {
                        return *known;
                    }
                    let admitted = self.evaluate_node_allowed(node, query, awaiting);
                    cache.insert(node.id, admitted);
                    admitted
                };
                let mut node_allowed = node_allowed;
                let edges = self.candidate(start, goal, query, &rejected, &mut node_allowed)?;
                grounded_admissions.clone_from(&grounded);
                elevator_admissions.clone_from(&elevator);
                edges
            };
            let edges = match candidate {
                Some(e) => e,
                None => {
                    return Ok(NavRouteResult::NoRoute(
                        "no route satisfies source flags, character capabilities, and current obstacles"
                            .to_string(),
                    ))
                }
            };
            let mut state = self.traversal(query.start);
            let mut failed = false;
            for edge in &edges {
                if !self.traverse_edge(edge, &mut state) {
                    rejected.insert(edge.id);
                    failed = true;
                    break;
                }
            }
            if failed {
                // Staged: admission_seconds from traverse_edge are
                // recorded into the shared map via RefCell-free
                // interior below (see traverse_edge note).
                continue;
            }
            let cursor = state.cursor;
            if distance(cursor, query.goal) > 1.0
                && !self.walk_admit(&mut state, cursor, query.goal, TravelMode::Walk)
            {
                return Ok(NavRouteResult::NoRoute(
                    "selected movement cannot reach the goal within its area".to_string(),
                ));
            }
            return Ok(NavRouteResult::Route(NavRoute {
                map: self.graph.map.clone(),
                nodes: std::iter::once(start)
                    .chain(edges.iter().map(|e| e.to))
                    .collect(),
                edges,
                points: state.points,
                travel_seconds: state.seconds,
                generation: self.generation,
            }));
        }
        Ok(NavRouteResult::NoRoute(format!(
            "movement admission exhausted {} candidate routes",
            query.maximum_searches
        )))
    }

    pub fn route_still_valid(&mut self, route: &NavRoute) -> bool {
        self.refresh();
        route.map.digest == self.graph.map.digest
            && route.generation == self.generation
            && route.edges.iter().all(|edge| {
                let query = NavRouteQuery::new(edge.start, edge.end);
                self.edge_allowed(edge, &query)
            })
    }

    pub fn debug_lines(&mut self) -> Vec<(Vec3, Vec3, u32, bool, TravelMode)> {
        self.refresh();
        self.graph
            .edges
            .iter()
            .map(|edge| {
                let query = NavRouteQuery::new(edge.start, edge.end);
                (
                    edge.start,
                    edge.end,
                    edge.id,
                    self.edge_allowed(edge, &query),
                    edge.mode,
                )
            })
            .collect()
    }
}

pub trait Admitted {
    fn is_admitted(&self) -> bool;
}

impl Admitted for TraversalAdmission {
    fn is_admitted(&self) -> bool {
        matches!(self, TraversalAdmission::Admitted { .. })
    }
}
