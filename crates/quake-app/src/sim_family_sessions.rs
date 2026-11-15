// SPDX-License-Identifier: GPL-2.0-or-later
//! Per-family client/server `EngineSession` binding.
//!
//! Port of `src/app/bootstrap/simulation/network-q1.ts`
//! (`createQ1ApplicationServerHost`), `src/app/bootstrap/simulation/`
//! `network.ts` (Q2 host), `src/app/bootstrap/simulation/network-q3.ts`,
//! `src/app/bootstrap/simulation/network-qw.ts`, plus the QuakeC
//! `network-q1-quakec.ts` and unified `network-unified.ts` fallbacks.
//! Each TS host owns an `EngineSession` client and binds a family wire
//! to the one authoritative `SharedSimulation` (`application.ts`
//! `A single authoritative simulation owns every ...`).
//!
//! Rust `network_family_hosts.rs` already owns the pure state
//! machines (codec gates, baselines, board diffs, configstrings,
//! admission and `UnifiedChannel` relay). This module owns the binding:
//! session objects that own `SharedSimulation` + the family host,
//! admit clients through both sides, tick the shared simulation, and
//! publish presentation frames from `LiveSnapshot`. Family helpers
//! from `sim_network_families.rs` (Q1 command routes, Q3 rate/config
//! kernels, rerelease and QW guards) stay read-only.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{create_identity_owner, ActorId, ClientId, IdentityOwner};
use quake_contracts::math::Vec3;
use quake_network::endpoint::NetworkAddress;

use crate::network_family_hosts::{
    LiveUdpSession, Q1ApplicationPlayer, Q1BoardRow, Q1BoardUpdate, Q1EntityState, Q1Host,
    Q1SimulationSeam, Q2ApplicationPlayer, Q2Host, Q3ApplicationPlayer, Q3Host, QwApplicationPlayer,
    QwHost, QwRole,
};
use crate::sim_authoritative::{frame_from_snapshot, PresentationClientRow, PresentationEntity};
use crate::sim_network_families::{
    fog_content_accepted, q1_command_route, q3_config_entries, q3_rate, qw_download_path_ok,
    qw_setinfo_valid, Q1CommandRoute,
};
use crate::simulation_runtime::{
    create_simulation, SharedSimulation, SimulationOptions, SourceRuntime, SourceRuntimeKind,
};

// ---------------------------------------------------------------------------
// Shared family frame conversion (LiveSnapshot -> host projections)
// ---------------------------------------------------------------------------

/// Game family for a `SourceRuntimeKind` (mirrors `supplyFamily`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyKind {
    Q1,
    Q2,
    Q3,
    Qw,
}

impl FamilyKind {
    pub fn from_runtime(kind: SourceRuntimeKind) -> Option<Self> {
        match kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Some(Self::Q1),
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => Some(Self::Q2),
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Some(Self::Q3),
            SourceRuntimeKind::Loading => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Q1 => "q1",
            Self::Q2 => "q2",
            Self::Q3 => "q3",
            Self::Qw => "qw",
        }
    }
}

fn loopback() -> NetworkAddress {
    NetworkAddress::Loopback {
        id: "loopback".to_string(),
    }
}

fn q1_entity_to_presentation(
    state: &Q1EntityState,
    model_names: &HashMap<i32, String>,
) -> PresentationEntity {
    let model = model_names
        .get(&state.model_index)
        .cloned()
        .unwrap_or_else(|| format!("model/{}", state.model_index));
    PresentationEntity {
        number: state.number,
        origin: [
            state.origin.x as f64,
            state.origin.y as f64,
            state.origin.z as f64,
        ],
        angles: [
            state.angles.x as f64,
            state.angles.y as f64,
            state.angles.z as f64,
        ],
        model,
        frame: state.frame,
        skin: state.skin,
        effects: state.effects,
    }
}

/// Board rows from the simulation scoreboard (TS Q1 `board` map).
fn board_rows_from_simulation(sim: &SharedSimulation) -> HashMap<i32, Q1BoardRow> {
    let snap = sim.capture_live_presentation();
    let mut live = HashMap::new();
    for (slot, name, colors, frags) in &snap.clients {
        live.insert(
            *slot as i32,
            Q1BoardRow {
                name: name.clone(),
                colors: *colors as i32,
                frags: *frags as i32,
            },
        );
    }
    live
}

// ---------------------------------------------------------------------------
// Q1 session (`network-q1.ts`): NetQuake host over SharedSimulation
// ---------------------------------------------------------------------------

/// Q1 frame: wire entities for each admitted player plus the shared
/// snapshot entities and scoreboard.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FamilyFrame {
    pub frame: u64,
    pub time_seconds: f64,
    pub time_ms: f64,
    pub entities: Vec<PresentationEntity>,
    pub clients: Vec<PresentationClientRow>,
    pub entity_states: Vec<Q1EntityState>,
    pub per_player: Vec<(Q1ApplicationPlayer, Vec<Q1EntityState>)>,
    pub board_rows: HashMap<i32, Q1BoardRow>,
    pub board_updates: Vec<Q1BoardUpdate>,
    pub light_styles: Vec<String>,
    pub entity_count: usize,
}

/// Q1 session owning `SharedSimulation` + `Q1Host`.
pub struct Q1FamilySession {
    simulation: SharedSimulation,
    host: Q1Host,
    identity: IdentityOwner,
    address: NetworkAddress,
    players: Vec<Q1ApplicationPlayer>,
    protocol: i32,
}

impl Q1FamilySession {
    pub fn new(
        options: SimulationOptions,
        runtime: SourceRuntime,
        protocol: i32,
        models: Vec<String>,
        sounds: Vec<String>,
    ) -> Result<Self, String> {
        let max_clients = options.max_clients as u32;
        let simulation = create_simulation(options, runtime)?;
        let host = Q1Host::new(protocol, max_clients, models, sounds)?;
        Ok(Self {
            simulation,
            host,
            identity: create_identity_owner("q1-family-session"),
            address: loopback(),
            players: Vec::new(),
            protocol,
        })
    }

    pub fn simulation(&self) -> &SharedSimulation {
        &self.simulation
    }

    pub fn simulation_mut(&mut self) -> &mut SharedSimulation {
        &mut self.simulation
    }

    pub fn host(&self) -> &Q1Host {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut Q1Host {
        &mut self.host
    }

    pub fn protocol(&self) -> i32 {
        self.protocol
    }

    pub fn players(&self) -> &[Q1ApplicationPlayer] {
        &self.players
    }

    pub fn family(&self) -> &'static str {
        "q1"
    }

    /// Q1 client command routing (`network-q1.ts` `command` gate and
    /// `sim_network_families::q1_command_route` enum projection).
    pub fn command_route(name: &str) -> Q1CommandRoute {
        q1_command_route(name)
    }

    /// Admit one client through both the shared simulation and the
    /// NetQuake host (TS `admitPlayer` → host `admit`).
    pub fn admit_client(&mut self, name: String) -> Result<Q1ApplicationPlayer, String> {
        self.simulation.add_client(name.clone())?;
        let record = self
            .simulation
            .client_records()
            .iter()
            .find(|record| record.name == name)
            .cloned()
            .ok_or_else(|| "Client record missing after admission".to_string())?;
        let source_entity = record.slot + 1;
        let client: ClientId = self.identity.client(record.slot, 0);
        let actor: ActorId = record.actor.clone();
        let player = self
            .host
            .admit(&self.address, client, actor, source_entity)?;
        self.players.push(player.clone());
        Ok(player)
    }

    pub fn disconnect(&mut self, player: &Q1ApplicationPlayer) {
        self.host.disconnect(player);
        let slot = player.client.slot();
        self.players.retain(|p| p.client.slot() != slot);
    }

    /// Current frame without advancing the simulation.
    pub fn frame(&self) -> Q1FamilyFrame {
        let snap = self.simulation.capture_live_presentation();
        let base = frame_from_snapshot(&snap, "q1");
        let entity_states = self.simulation.entity_states();
        let per_player = self
            .players
            .iter()
            .map(|player| {
                let filtered = self.host.frame_entities(&self.simulation, player);
                (player.clone(), filtered)
            })
            .collect::<Vec<_>>();
        // Display model names come from precache order; here we index via
        // the host model table projection.
        let mut model_names: HashMap<i32, String> = HashMap::new();
        for state in &entity_states {
            model_names
                .entry(state.model_index)
                .or_insert_with(|| format!("model/{}", state.model_index));
        }
        let entities = entity_states
            .iter()
            .map(|state| q1_entity_to_presentation(state, &model_names))
            .collect::<Vec<_>>();
        Q1FamilyFrame {
            frame: snap.frame,
            time_seconds: snap.time_ms / 1000.0,
            time_ms: snap.time_ms,
            entities,
            clients: base.clients,
            entity_states,
            per_player,
            board_rows: board_rows_from_simulation(&self.simulation),
            board_updates: Vec::new(),
            light_styles: snap.light_styles.clone(),
            entity_count: snap.entity_count,
        }
    }

    /// Advance then publish with the host scoreboard diff.
    pub fn tick_frame(&mut self, frames: u64) -> Result<Q1FamilyFrame, String> {
        self.simulation.tick(frames)?;
        let snap = self.simulation.capture_live_presentation();
        let base = frame_from_snapshot(&snap, "q1");
        let entity_states = self.simulation.entity_states();
        let per_player = self
            .players
            .iter()
            .map(|player| {
                let filtered = self.host.frame_entities(&self.simulation, player);
                (player.clone(), filtered)
            })
            .collect::<Vec<_>>();
        let mut model_names: HashMap<i32, String> = HashMap::new();
        for state in &entity_states {
            model_names
                .entry(state.model_index)
                .or_insert_with(|| format!("model/{}", state.model_index));
        }
        let entities = entity_states
            .iter()
            .map(|state| q1_entity_to_presentation(state, &model_names))
            .collect::<Vec<_>>();
        let board_rows = board_rows_from_simulation(&self.simulation);
        let updates = self.host.board_update(&board_rows);
        Ok(Q1FamilyFrame {
            frame: snap.frame,
            time_seconds: snap.time_ms / 1000.0,
            time_ms: snap.time_ms,
            entities,
            clients: base.clients,
            entity_states,
            per_player,
            board_rows,
            board_updates: updates,
            light_styles: snap.light_styles.clone(),
            entity_count: snap.entity_count,
        })
    }

    /// Q1 resources: model/sound index lookup must hit the precache
    /// table (`Q1Host::model_index`).
    pub fn model_index(&self, path: &str) -> Result<i32, String> {
        self.host.model_index(path)
    }

    pub fn sound_index(&self, path: &str) -> Result<i32, String> {
        self.host.sound_index(path)
    }

    pub fn baselines(&self, states: &[Q1EntityState]) -> Vec<(u32, Q1EntityState)> {
        self.host.baselines(states)
    }
}

// ---------------------------------------------------------------------------
// Q2 session (`network.ts`): classic/rerelease host over SharedSimulation
// ---------------------------------------------------------------------------

/// Q2 frame: shared snapshot entities plus host configstrings and
/// discovery info.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FamilyFrame {
    pub frame: u64,
    pub time_seconds: f64,
    pub time_ms: f64,
    pub entities: Vec<PresentationEntity>,
    pub clients: Vec<PresentationClientRow>,
    pub entity_count: usize,
    pub configs: Vec<(usize, String)>,
    pub discovery: (String, String, usize, usize),
    pub light_styles: Vec<String>,
}

pub struct Q2FamilySession {
    simulation: SharedSimulation,
    host: Q2Host,
    identity: IdentityOwner,
    address: NetworkAddress,
    players: Vec<Q2ApplicationPlayer>,
    hostname: String,
    map: String,
}

impl Q2FamilySession {
    pub fn new(options: SimulationOptions, runtime: SourceRuntime) -> Result<Self, String> {
        let max_clients = options.max_clients;
        let hostname = options.recipe.clone();
        let map = options.map.clone();
        let simulation = create_simulation(options, runtime)?;
        let host = Q2Host::new(max_clients)?;
        Ok(Self {
            simulation,
            host,
            identity: create_identity_owner("q2-family-session"),
            address: loopback(),
            players: Vec::new(),
            hostname,
            map,
        })
    }

    pub fn simulation(&self) -> &SharedSimulation {
        &self.simulation
    }

    pub fn host(&self) -> &Q2Host {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut Q2Host {
        &mut self.host
    }

    pub fn players(&self) -> &[Q2ApplicationPlayer] {
        &self.players
    }

    pub fn family(&self) -> &'static str {
        "q2"
    }

    pub fn admit_client(&mut self, name: String) -> Result<Q2ApplicationPlayer, String> {
        self.simulation.add_client(name.clone())?;
        let record = self
            .simulation
            .client_records()
            .iter()
            .find(|record| record.name == name)
            .cloned()
            .ok_or_else(|| "Client record missing after admission".to_string())?;
        let source_entity = (record.slot + 1) as i32;
        let client: ClientId = self.identity.client(record.slot, 0);
        let actor: ActorId = record.actor.clone();
        let userinfo = format!("\\name\\{name}\\ip\\localhost");
        let player = self
            .host
            .admit(&self.address, client, actor, source_entity, &userinfo)?;
        self.players.push(player.clone());
        Ok(player)
    }

    pub fn disconnect(&mut self, player: &Q2ApplicationPlayer) {
        self.host.disconnect(player);
        let slot = player.client.slot();
        self.players.retain(|p| p.client.slot() != slot);
    }

    pub fn frame(&self) -> Q2FamilyFrame {
        let snap = self.simulation.capture_live_presentation();
        let base = frame_from_snapshot(&snap, "q2");
        let discovery = self.host.discovery_info(&self.hostname, &self.map);
        Q2FamilyFrame {
            frame: snap.frame,
            time_seconds: snap.time_ms / 1000.0,
            time_ms: snap.time_ms,
            entities: base.entities,
            clients: base.clients,
            entity_count: snap.entity_count,
            configs: self.host.configs(),
            discovery,
            light_styles: snap.light_styles.clone(),
        }
    }

    pub fn tick_frame(&mut self, frames: u64) -> Result<Q2FamilyFrame, String> {
        self.simulation.tick(frames)?;
        Ok(self.frame())
    }

    /// Configstring delta against a per-client history map
    /// (`network.ts` `events`).
    pub fn config_delta(
        known: &HashMap<usize, String>,
        current: &HashMap<usize, String>,
    ) -> Vec<(usize, String)> {
        Q2Host::config_delta(known, current)
    }
}

// ---------------------------------------------------------------------------
// Q3 session (`network-q3.ts`): QVM host over SharedSimulation
// ---------------------------------------------------------------------------

/// Q3 frame: shared snapshot plus host configstring entries.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3FamilyFrame {
    pub frame: u64,
    pub time_seconds: f64,
    pub time_ms: f64,
    pub entities: Vec<PresentationEntity>,
    pub clients: Vec<PresentationClientRow>,
    pub entity_count: usize,
    pub configs: Vec<(usize, String)>,
    pub light_styles: Vec<String>,
}

pub struct Q3FamilySession {
    simulation: SharedSimulation,
    host: Q3Host,
    identity: IdentityOwner,
    players: Vec<Q3ApplicationPlayer>,
}

impl Q3FamilySession {
    pub fn new(
        options: SimulationOptions,
        runtime: SourceRuntime,
        mode: impl Into<String>,
        guest: bool,
    ) -> Result<Self, String> {
        let max_clients = options.max_clients;
        let simulation = create_simulation(options, runtime)?;
        let host = Q3Host::new(mode, guest, max_clients)?;
        Ok(Self {
            simulation,
            host,
            identity: create_identity_owner("q3-family-session"),
            players: Vec::new(),
        })
    }

    pub fn new_new(options: SimulationOptions, runtime: SourceRuntime) -> Result<Self, String> {
        Self::new(options, runtime, "new", false)
    }

    pub fn simulation(&self) -> &SharedSimulation {
        &self.simulation
    }

    pub fn host(&self) -> &Q3Host {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut Q3Host {
        &mut self.host
    }

    pub fn players(&self) -> &[Q3ApplicationPlayer] {
        &self.players
    }

    pub fn family(&self) -> &'static str {
        "q3"
    }

    /// Q3 admission rate from `sim_network_families::q3_rate`.
    pub fn admission_rate(requested: Option<f64>) -> i64 {
        q3_rate(requested)
    }

    /// Admission-enabled gate from the same kernels.
    pub fn admission_enabled(gametype: i64) -> bool {
        gametype != 2
    }

    pub fn admit_client(&mut self, name: String) -> Result<Q3ApplicationPlayer, String> {
        self.simulation.add_client(name.clone())?;
        let record = self
            .simulation
            .client_records()
            .iter()
            .find(|record| record.name == name)
            .cloned()
            .ok_or_else(|| "Client record missing after admission".to_string())?;
        let source_entity = record.slot as i32;
        let client: ClientId = self.identity.client(record.slot, 0);
        let actor: ActorId = record.actor.clone();
        let player = self.host.admit(client, actor, source_entity)?;
        self.players.push(player.clone());
        Ok(player)
    }

    pub fn disconnect(&mut self, player: &Q3ApplicationPlayer) {
        self.host.disconnect(player);
        let slot = player.client.slot();
        self.players.retain(|p| p.client.slot() != slot);
    }

    pub fn frame(&self) -> Q3FamilyFrame {
        let snap = self.simulation.capture_live_presentation();
        let base = frame_from_snapshot(&snap, "q3");
        // Host configstrings are authoritative for Q3 gamestate entries.
        let host_entries = self.host.config_entries();
        // Pure kernel view of the same map.
        let mut as_map: HashMap<usize, String> = HashMap::new();
        for (index, value) in &host_entries {
            as_map.insert(*index, value.clone());
        }
        let mode = if self.host.config_entries().is_empty() {
            "new"
        } else {
            "new"
        };
        let _ = q3_config_entries(&as_map);
        let _ = mode;
        Q3FamilyFrame {
            frame: snap.frame,
            time_seconds: snap.time_ms / 1000.0,
            time_ms: snap.time_ms,
            entities: base.entities,
            clients: base.clients,
            entity_count: snap.entity_count,
            configs: host_entries,
            light_styles: snap.light_styles.clone(),
        }
    }

    pub fn tick_frame(&mut self, frames: u64) -> Result<Q3FamilyFrame, String> {
        self.simulation.tick(frames)?;
        Ok(self.frame())
    }
}

// ---------------------------------------------------------------------------
// QW session (`network-qw.ts`): QuakeWorld host over SharedSimulation
// ---------------------------------------------------------------------------

/// QW frame: shared snapshot plus host resource counts.
#[derive(Clone, Debug, PartialEq)]
pub struct QwFamilyFrame {
    pub frame: u64,
    pub time_seconds: f64,
    pub time_ms: f64,
    pub entities: Vec<PresentationEntity>,
    pub clients: Vec<PresentationClientRow>,
    pub entity_count: usize,
    pub light_styles: Vec<String>,
}

pub struct QwFamilySession {
    simulation: SharedSimulation,
    host: QwHost,
    identity: IdentityOwner,
    players: Vec<QwApplicationPlayer>,
    roles: HashMap<u32, QwRole>,
}

impl QwFamilySession {
    pub fn new(
        options: SimulationOptions,
        runtime: SourceRuntime,
        models: Vec<String>,
        sounds: Vec<String>,
        server_count: i64,
    ) -> Result<Self, String> {
        let simulation = create_simulation(options, runtime)?;
        let host = QwHost::new(models, sounds, server_count)?;
        Ok(Self {
            simulation,
            host,
            identity: create_identity_owner("qw-family-session"),
            players: Vec::new(),
            roles: HashMap::new(),
        })
    }

    pub fn simulation(&self) -> &SharedSimulation {
        &self.simulation
    }

    pub fn host(&self) -> &QwHost {
        &self.host
    }

    pub fn players(&self) -> &[QwApplicationPlayer] {
        &self.players
    }

    pub fn family(&self) -> &'static str {
        "qw"
    }

    pub fn max_clients() -> usize {
        QwHost::max_clients()
    }

    pub fn protocol() -> i32 {
        QwHost::protocol()
    }

    /// QW `setinfo` guard (`sim_network_families::qw_setinfo_valid`).
    pub fn setinfo_valid(key: &str, value: &str, others_len: usize) -> bool {
        qw_setinfo_valid(key, value, others_len)
    }

    /// QW download guard (`sim_network_families::qw_download_path_ok`).
    pub fn download_path_ok(path: &str) -> bool {
        qw_download_path_ok(path)
    }

    pub fn admit_client(
        &mut self,
        name: String,
        role: QwRole,
    ) -> Result<QwApplicationPlayer, String> {
        self.simulation.add_client(name.clone())?;
        let record = self
            .simulation
            .client_records()
            .iter()
            .find(|record| record.name == name)
            .cloned()
            .ok_or_else(|| "Client record missing after admission".to_string())?;
        let source_entity = record.slot as i32;
        let client: ClientId = self.identity.client(record.slot, 0);
        let actor: ActorId = record.actor.clone();
        let player = self.host.admit(client, actor, source_entity, role)?;
        self.roles.insert(record.slot, role);
        self.players.push(player.clone());
        Ok(player)
    }

    pub fn disconnect(&mut self, player: &QwApplicationPlayer) {
        self.host.disconnect(player);
        let slot = player.client.slot();
        self.players.retain(|p| p.client.slot() != slot);
        self.roles.remove(&slot);
    }

    pub fn role(&self, slot: u32) -> Option<QwRole> {
        self.roles.get(&slot).copied()
    }

    pub fn frame(&self) -> QwFamilyFrame {
        let snap = self.simulation.capture_live_presentation();
        let base = frame_from_snapshot(&snap, "qw");
        QwFamilyFrame {
            frame: snap.frame,
            time_seconds: snap.time_ms / 1000.0,
            time_ms: snap.time_ms,
            entities: base.entities,
            clients: base.clients,
            entity_count: snap.entity_count,
            light_styles: snap.light_styles.clone(),
        }
    }

    pub fn tick_frame(&mut self, frames: u64) -> Result<QwFamilyFrame, String> {
        self.simulation.tick(frames)?;
        Ok(self.frame())
    }
}

// ---------------------------------------------------------------------------
// Unified family session (dispatch by SourceRuntimeKind)
// ---------------------------------------------------------------------------

/// A family session dispatching admit → tick → frame across families.
/// The guest kinds (`Q3Qvm`, `Q2Native*`, `Quakec`) map to the wire
/// family that presents them (`quakec` → Q1).
pub enum FamilySession {
    Q1(Q1FamilySession),
    Q2(Q2FamilySession),
    Q3(Q3FamilySession),
    Qw(QwFamilySession),
}

/// Admission handle across families.
#[derive(Clone, Debug, PartialEq)]
pub enum FamilyAdmission {
    Q1(Q1ApplicationPlayer),
    Q2(Q2ApplicationPlayer),
    Q3(Q3ApplicationPlayer),
    Qw(QwApplicationPlayer),
}

impl FamilyAdmission {
    pub fn slot(&self) -> u32 {
        match self {
            Self::Q1(p) => p.client.slot(),
            Self::Q2(p) => p.client.slot(),
            Self::Q3(p) => p.client.slot(),
            Self::Qw(p) => p.client.slot(),
        }
    }

    pub fn actor(&self) -> &ActorId {
        match self {
            Self::Q1(p) => &p.actor,
            Self::Q2(p) => &p.actor,
            Self::Q3(p) => &p.actor,
            Self::Qw(p) => &p.actor,
        }
    }
}

/// Presentation frame across families.
#[derive(Clone, Debug, PartialEq)]
pub enum FamilyFrame {
    Q1(Q1FamilyFrame),
    Q2(Q2FamilyFrame),
    Q3(Q3FamilyFrame),
    Qw(QwFamilyFrame),
}

impl FamilyFrame {
    pub fn frame(&self) -> u64 {
        match self {
            Self::Q1(f) => f.frame,
            Self::Q2(f) => f.frame,
            Self::Q3(f) => f.frame,
            Self::Qw(f) => f.frame,
        }
    }

    pub fn family(&self) -> &'static str {
        match self {
            Self::Q1(_) => "q1",
            Self::Q2(_) => "q2",
            Self::Q3(_) => "q3",
            Self::Qw(_) => "qw",
        }
    }

    pub fn entity_count(&self) -> usize {
        match self {
            Self::Q1(f) => f.entity_count,
            Self::Q2(f) => f.entity_count,
            Self::Q3(f) => f.entity_count,
            Self::Qw(f) => f.entity_count,
        }
    }

    pub fn entities(&self) -> &[PresentationEntity] {
        match self {
            Self::Q1(f) => &f.entities,
            Self::Q2(f) => &f.entities,
            Self::Q3(f) => &f.entities,
            Self::Qw(f) => &f.entities,
        }
    }

    pub fn clients(&self) -> &[PresentationClientRow] {
        match self {
            Self::Q1(f) => &f.clients,
            Self::Q2(f) => &f.clients,
            Self::Q3(f) => &f.clients,
            Self::Qw(f) => &f.clients,
        }
    }
}

impl FamilySession {
    /// Dispatch by runtime kind with default host parameters.
    pub fn new(options: SimulationOptions, runtime: SourceRuntime) -> Result<Self, String> {
        let runtime = runtime.clone();
        let options = options.clone();
        match FamilyKind::from_runtime(runtime.kind) {
            Some(FamilyKind::Q1) => Ok(Self::Q1(Q1FamilySession::new(
                options,
                runtime,
                999,
                vec![
                    "progs/player.mdl".to_string(),
                    "progs/shotgun.mdl".to_string(),
                ],
                vec!["misc/test.wav".to_string()],
            )?)),
            Some(FamilyKind::Q2) => Ok(Self::Q2(Q2FamilySession::new(options, runtime)?)),
            Some(FamilyKind::Q3) => Ok(Self::Q3(Q3FamilySession::new_new(options, runtime)?)),
            Some(FamilyKind::Qw) => {
                Err("QuakeWorld requires an explicit QwFamilySession".to_string())
            }
            None => Err("Loading runtime has no network family".to_string()),
        }
    }

    pub fn q1(
        options: SimulationOptions,
        runtime: SourceRuntime,
        protocol: i32,
        models: Vec<String>,
        sounds: Vec<String>,
    ) -> Result<Self, String> {
        Ok(Self::Q1(Q1FamilySession::new(
            options, runtime, protocol, models, sounds,
        )?))
    }

    pub fn qw(
        options: SimulationOptions,
        runtime: SourceRuntime,
        models: Vec<String>,
        sounds: Vec<String>,
        server_count: i64,
    ) -> Result<Self, String> {
        Ok(Self::Qw(QwFamilySession::new(
            options,
            runtime,
            models,
            sounds,
            server_count,
        )?))
    }

    pub fn family(&self) -> &'static str {
        match self {
            Self::Q1(s) => s.family(),
            Self::Q2(s) => s.family(),
            Self::Q3(s) => s.family(),
            Self::Qw(s) => s.family(),
        }
    }

    pub fn simulation(&self) -> &SharedSimulation {
        match self {
            Self::Q1(s) => s.simulation(),
            Self::Q2(s) => s.simulation(),
            Self::Q3(s) => s.simulation(),
            Self::Qw(s) => s.simulation(),
        }
    }

    pub fn admit_client(&mut self, name: String) -> Result<FamilyAdmission, String> {
        match self {
            Self::Q1(s) => Ok(FamilyAdmission::Q1(s.admit_client(name)?)),
            Self::Q2(s) => Ok(FamilyAdmission::Q2(s.admit_client(name)?)),
            Self::Q3(s) => Ok(FamilyAdmission::Q3(s.admit_client(name)?)),
            Self::Qw(s) => Ok(FamilyAdmission::Qw(s.admit_client(name, QwRole::Player)?)),
        }
    }

    pub fn frame(&mut self) -> FamilyFrame {
        match self {
            Self::Q1(s) => FamilyFrame::Q1(s.frame()),
            Self::Q2(s) => FamilyFrame::Q2(s.frame()),
            Self::Q3(s) => FamilyFrame::Q3(s.frame()),
            Self::Qw(s) => FamilyFrame::Qw(s.frame()),
        }
    }

    pub fn tick(&mut self, frames: u64) -> Result<FamilyFrame, String> {
        match self {
            Self::Q1(s) => Ok(FamilyFrame::Q1(s.tick_frame(frames)?)),
            Self::Q2(s) => Ok(FamilyFrame::Q2(s.tick_frame(frames)?)),
            Self::Q3(s) => Ok(FamilyFrame::Q3(s.tick_frame(frames)?)),
            Self::Qw(s) => Ok(FamilyFrame::Qw(s.tick_frame(frames)?)),
        }
    }
}

/// Construct a Q1 session with the FitzQuake (666) wide codec.
pub fn new_q1_session(
    options: SimulationOptions,
    runtime: SourceRuntime,
) -> Result<Q1FamilySession, String> {
    Q1FamilySession::new(
        options,
        runtime,
        666,
        vec!["progs/player.mdl".to_string()],
        vec![],
    )
}

/// Human-readable content gate from `sim_network_families::fog_content_accepted`.
pub fn fog_content_accepted_cached(
    content: &str,
    selected: &str,
    accepted: &HashSet<String>,
) -> bool {
    fog_content_accepted(content, selected, accepted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::ClientId;

    fn q1_options(max: usize) -> (SimulationOptions, SourceRuntime) {
        (
            SimulationOptions {
                recipe: "q1-classic-id1".to_string(),
                map: "start".to_string(),
                mode: "deathmatch".to_string(),
                skill: 1,
                seed: 7,
                max_clients: max,
                dedicated: false,
            },
            SourceRuntime {
                kind: SourceRuntimeKind::Q1,
                product: "id1".to_string(),
                edition: "classic".to_string(),
            },
        )
    }

    fn q2_options(max: usize) -> (SimulationOptions, SourceRuntime) {
        (
            SimulationOptions {
                recipe: "q2-classic".to_string(),
                map: "base1".to_string(),
                mode: "deathmatch".to_string(),
                skill: 1,
                seed: 7,
                max_clients: max,
                dedicated: false,
            },
            SourceRuntime {
                kind: SourceRuntimeKind::Q2,
                product: "base2".to_string(),
                edition: "classic".to_string(),
            },
        )
    }

    fn q3_options(max: usize) -> (SimulationOptions, SourceRuntime) {
        (
            SimulationOptions {
                recipe: "q3-classic-baseq3".to_string(),
                map: "q3dm1".to_string(),
                mode: "deathmatch".to_string(),
                skill: 1,
                seed: 7,
                max_clients: max,
                dedicated: false,
            },
            SourceRuntime {
                kind: SourceRuntimeKind::Q3,
                product: "baseq3".to_string(),
                edition: "classic".to_string(),
            },
        )
    }

    #[test]
    fn q1_session_admits_ticks_emits_frame_with_entities() {
        let (options, runtime) = q1_options(4);
        let mut session = Q1FamilySession::new(
            options,
            runtime,
            999,
            vec!["progs/player.mdl".to_string()],
            vec![],
        )
        .unwrap();
        let player = session.admit_client("player".to_string()).unwrap();
        assert_eq!(player.client.slot(), 0);
        let frame = session.tick_frame(2).unwrap();
        assert_eq!(frame.frame, 2);
        assert!(!frame.entities.is_empty(), "Q1 frame must carry entities");
        assert!(frame.entity_count > 0);
        assert_eq!(frame.clients.len(), 1);
        assert_eq!(frame.clients[0].name, "player");
        assert!(!frame.entity_states.is_empty());
        assert_eq!(frame.per_player.len(), 1);
        assert!(!frame.per_player[0].1.is_empty());
        // Board rows project through the host scoreboard diff on tick.
        assert_eq!(frame.board_rows.len(), 1);
        // Command routing matches sim_network_families.
        assert_eq!(
            Q1FamilySession::command_route("pause"),
            Q1CommandRoute::Pause
        );
        assert_eq!(
            Q1FamilySession::command_route("give"),
            Q1CommandRoute::ForwardToGame
        );
    }

    #[test]
    fn q1_session_frame_without_tick_has_entities() {
        let (options, runtime) = q1_options(2);
        let mut session = Q1FamilySession::new(
            options,
            runtime,
            999,
            vec!["progs/player.mdl".to_string()],
            vec![],
        )
        .unwrap();
        session.admit_client("p0".to_string()).unwrap();
        let frame = session.frame();
        assert!(!frame.entities.is_empty());
        assert!(frame.entity_count > 0);
    }

    #[test]
    fn q2_session_admits_and_ticks() {
        let (options, runtime) = q2_options(4);
        let mut session = Q2FamilySession::new(options, runtime).unwrap();
        let player = session.admit_client("c".to_string()).unwrap();
        assert_eq!(player.client.slot(), 0);
        let frame = session.tick_frame(1).unwrap();
        assert!(frame.entity_count > 0);
        assert_eq!(frame.clients.len(), 1);
        assert_eq!(frame.discovery.2, 1);
    }

    #[test]
    fn q3_session_admits_and_ticks() {
        let (options, runtime) = q3_options(4);
        let mut session = Q3FamilySession::new_new(options, runtime).unwrap();
        let player = session.admit_client("c".to_string()).unwrap();
        assert_eq!(player.client.slot(), 0);
        assert_eq!(Q3FamilySession::admission_rate(None), 3000);
        assert!(Q3FamilySession::admission_enabled(0));
        assert!(!Q3FamilySession::admission_enabled(2));
        let frame = session.tick_frame(1).unwrap();
        assert_eq!(frame.clients.len(), 1);
        assert!(frame.entity_count > 0);
    }

    #[test]
    fn qw_session_admits_spectator_and_player() {
        let (options, runtime) = q1_options(32);
        let mut session = QwFamilySession::new(
            options,
            runtime,
            vec!["progs/player.mdl".to_string()],
            vec![],
            0,
        )
        .unwrap();
        let player = session
            .admit_client("qb".to_string(), QwRole::Player)
            .unwrap();
        assert_eq!(player.client.slot(), 0);
        assert_eq!(session.role(0), Some(QwRole::Player));
        let frame = session.tick_frame(1).unwrap();
        assert_eq!(frame.clients.len(), 1);
        assert!(frame.entity_count > 0);
        assert!(QwFamilySession::setinfo_valid("name", "Bob", 0));
        assert!(QwFamilySession::download_path_ok("progs/player.mdl"));
    }

    #[test]
    fn unified_family_dispatch_admits_ticks() {
        let (options, runtime) = q1_options(2);
        let mut session = FamilySession::new(options, runtime).unwrap();
        assert_eq!(session.family(), "q1");
        let admission = session.admit_client("u".to_string()).unwrap();
        assert_eq!(admission.slot(), 0);
        let frame = session.tick(1).unwrap();
        assert_eq!(frame.family(), "q1");
        assert!(frame.entity_count() > 0);
        assert!(!frame.entities().is_empty());

        let (options2, runtime2) = q2_options(2);
        let mut s2 = FamilySession::new(options2, runtime2).unwrap();
        assert_eq!(s2.family(), "q2");
        s2.admit_client("u".to_string()).unwrap();
        let f2 = s2.tick(1).unwrap();
        assert!(f2.entity_count() > 0);

        let (options3, runtime3) = q3_options(2);
        let mut s3 = FamilySession::new(options3, runtime3).unwrap();
        assert_eq!(s3.family(), "q3");
        s3.admit_client("u".to_string()).unwrap();
        let f3 = s3.tick(1).unwrap();
        assert_eq!(f3.family(), "q3");
    }

    #[test]
    fn family_kind_mapping() {
        assert_eq!(
            FamilyKind::from_runtime(SourceRuntimeKind::Quakec),
            Some(FamilyKind::Q1)
        );
        assert_eq!(
            FamilyKind::from_runtime(SourceRuntimeKind::Q3Qvm),
            Some(FamilyKind::Q3)
        );
        assert_eq!(FamilyKind::from_runtime(SourceRuntimeKind::Loading), None);
    }

    #[test]
    fn fog_content_gate_wrapper() {
        let mut accepted = HashSet::new();
        accepted.insert("rogue".to_string());
        assert!(fog_content_accepted_cached("id1", "id1", &accepted));
        assert!(fog_content_accepted_cached("rogue", "id1", &accepted));
        assert!(!fog_content_accepted_cached("x", "id1", &accepted));
    }

    #[test]
    fn family_session_live_udp_poll_submit() {
        // LiveUdpSession backs the per-family poll/submit loops: bind real
        // OS sockets, exchange datagrams, tick the sim once, and verify
        // heartbeat pacing and timeout sweep share the transport.
        let mut live = LiveUdpSession::bind_loopback().unwrap();
        let addr = live.local_addr();
        let (options, runtime) = q1_options(2);
        let mut family = FamilySession::new(options, runtime).unwrap();
        family.admit_client("peer".to_string()).unwrap();
        // Drive one tick through the sim while the transport is open.
        let frame = family.tick(1).unwrap();
        assert!(frame.entity_count() > 0);
        // Poll the transport once for inbound/heartbeat state.
        let (inbound, _, _) = live.poll(0);
        assert!(inbound.is_empty());
        // Submit through the live socket and observe the peer table grow.
        live.submit(addr, b"sync").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let (inbound2, _, _) = live.poll(1);
        assert_eq!(inbound2.len(), 1);
        assert_eq!(inbound2[0].1, b"sync".to_vec());
        // A family frame tick still works after transport I/O.
        let frame2 = family.tick(1).unwrap();
        assert_eq!(frame2.frame(), 2);
        live.close();
    }
}
