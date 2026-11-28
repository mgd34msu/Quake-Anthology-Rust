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
use quake_network::endpoint::NetworkAddress;

use quake_core::cvar_info::{set_info_value, InfoDialect, InfoOptions, InfoTarget};

use crate::network_family_hosts::{
    Q1ApplicationPlayer, Q1BoardRow, Q1BoardUpdate, Q1EntityState, Q1Host, Q1SimulationSeam,
    Q2ApplicationPlayer, Q2Host, Q3AdmissionInputs, Q3ApplicationPlayer, Q3Host,
    QwApplicationPlayer, QwHost, QwRole,
};
use crate::q3_server_game::{q3_admission_denied, Q3ApplicationAdmission};
use crate::sim_authoritative::{frame_from_snapshot, PresentationClientRow, PresentationEntity};
use crate::sim_guest_services::{
    q3_flood_protect, q3_pure_enabled, q3_source_round_preflight, q3_source_round_rebind,
    Q3HostKind,
};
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
        let _ = self.host.config_entries();
        let mode = "new";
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
// Q3 application server binding (`network-q3.ts`)
// ---------------------------------------------------------------------------

/// `Q3ApplicationServerBindingOptions` (`network-q3.ts`): session,
/// simulation and content binding for `createQ3ApplicationServerHost`.
/// Mirrors the TS interface (`session` + `simulation` + `content` +
/// `mode` + `administration` + `print`). The Rust port carries the
/// `SimulationOptions`/`SourceRuntime` that the TS reads through
/// `session`/`simulation`/`content`; the precache/configstring state
/// lives in `Q3Host` and the `mode` restores the same rule.
#[derive(Clone, Debug)]
pub struct Q3ApplicationServerBindingOptions {
    pub options: SimulationOptions,
    pub runtime: SourceRuntime,
    pub mode: String,
    pub administration: Option<String>,
}

impl Q3ApplicationServerBindingOptions {
    /// New binding in `new` mode (`options.mode ?? "new"`).
    pub fn new(options: SimulationOptions, runtime: SourceRuntime) -> Self {
        Self {
            options,
            runtime,
            mode: "new".to_string(),
            administration: None,
        }
    }

    /// Override the mode (`"new"` or `"restore"`).
    pub fn with_mode(mut self, mode: impl Into<String>) -> Self {
        self.mode = mode.into();
        self
    }

    /// Attach optional administration (`options.administration`).
    pub fn with_administration(mut self, value: String) -> Self {
        self.administration = Some(value);
        self
    }

    /// Whether the source is the QVM guest (`source instanceof Q3ServerGame`).
    pub fn is_guest(&self) -> bool {
        matches!(self.runtime.kind, SourceRuntimeKind::Q3Qvm)
    }

    /// Product string (`guest ? "baseq3" : source.options.product`).
    pub fn product(&self) -> String {
        if self.is_guest() {
            "baseq3".to_string()
        } else {
            self.runtime.product.clone()
        }
    }
}

/// `rate` return (`network-q3.ts`): per-client download/snapshot pacing.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Rate {
    pub rate: i64,
    pub max_rate: f64,
    pub snapshot_msec: i64,
    pub local: bool,
    pub force_lan: bool,
    pub lan: bool,
}

/// `pure` return (`network-q3.ts`): `sv_pure` checksum gate state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PureView {
    pub enabled: bool,
    pub checksum_feed: i64,
    pub checksum_feed_server_id: i64,
    pub cgame_checksum: i64,
    pub ui_checksum: i64,
    pub loaded_pure_checksums: Vec<i64>,
}

/// One `gamestate` entry (`network-q3.ts` `gameState`): a configstring
/// or a linked-entity baseline.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3GameStateEntry {
    Configstring { index: usize, value: String },
    Baseline { number: usize },
}

/// `Q3ApplicationServerAuthority` (`network-q3.ts`): the return value of
/// `createQ3ApplicationServerHost`. Extends `Q3ApplicationServerHost`
/// with `connect` (QVM vs native admission) and the optional
/// `sourceRound` fast-restart binding. The Rust port owns the
/// `Q3FamilySession` and projects the pure kernels from
/// `sim_network_families` / `Q3Host`.
pub struct Q3ApplicationServerAuthority {
    session: Q3FamilySession,
    mode: String,
    product: String,
    max_clients: usize,
    administration: Option<String>,
}

impl Q3ApplicationServerAuthority {
    pub fn session(&self) -> &Q3FamilySession {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut Q3FamilySession {
        &mut self.session
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn product(&self) -> &str {
        &self.product
    }

    pub fn max_clients(&self) -> usize {
        self.max_clients
    }

    pub fn administration(&self) -> Option<&str> {
        self.administration.as_deref()
    }

    /// `fs_game` registration (`network-q3.ts`: `cvars.register("fs_game", ...)`).
    pub fn fs_game(&self) -> String {
        let guest = matches!(
            self.session.simulation().runtime.kind,
            SourceRuntimeKind::Q3Qvm
        );
        crate::sim_network_families::q3_fs_game(guest, &self.product, 0)
    }

    /// `admission.enabled()` gate (`g_gametype != 2`).
    pub fn admission_enabled(&self, gametype: i64) -> bool {
        crate::sim_network_families::q3_admission_enabled(gametype)
    }

    /// `admission` rate clamp (`q3_rate`).
    pub fn admission_rate(requested: Option<f64>) -> i64 {
        crate::sim_network_families::q3_rate(requested)
    }

    /// Snapshot rate kernel (`1000 / snaps`).
    pub fn snapshot_msec(requested_snaps: Option<f64>, fps: f64) -> i64 {
        crate::sim_network_families::q3_snapshot_msec(requested_snaps, fps)
    }

    /// Occupied slots (`occupiedSlots` for the native source round).
    pub fn occupied_slots(&self) -> Vec<i32> {
        let slots: Vec<Option<i32>> = self
            .session
            .players()
            .iter()
            .map(|player| Some(player.source_entity))
            .collect();
        crate::sim_network_families::q3_native_occupied(&slots)
    }

    /// Configstring entries via the host (`configEntries`).
    pub fn config_entries(&self) -> Vec<(usize, String)> {
        self.session.host().config_entries()
    }

    /// `supportsSourceWire` for the native Q3 wire (movement/character
    /// must be `q3:*`).
    pub fn supports_source_wire(movement_provider: &str, character_provider: &str) -> bool {
        movement_provider.starts_with("q3:") && character_provider.starts_with("q3:")
    }

    /// Admission info lookup (`q3InfoValue`).
    pub fn info_value(info: &str, key: &str) -> Option<String> {
        crate::sim_network_families::q3_info_value(info, key)
    }

    /// Restored-server-id retention (`requireSavedServerId`).
    pub fn require_saved_server_id(mode: &str, server_id: i64, saved: i64) -> Result<(), String> {
        crate::network_family_hosts::q3_server_id_valid(mode, server_id, saved)
    }

    /// Whether the source is the QVM guest (`source instanceof Q3ServerGame`).
    pub fn is_guest(&self) -> bool {
        matches!(
            self.session.simulation().runtime.kind,
            SourceRuntimeKind::Q3Qvm
        )
    }

    /// The `sourceRound` fast-restart binding exists only in the native
    /// leg (`...(guest ? {} : { sourceRound })`).
    pub fn has_source_round(&self) -> bool {
        let kind = if self.is_guest() {
            Q3HostKind::Guest
        } else {
            Q3HostKind::Native
        };
        kind.has_source_round()
    }

    /// `admission.privateClients` (`cvars.get(...) ?? 0`).
    pub fn admission_private_clients(value: Option<i64>) -> i64 {
        value.unwrap_or(0)
    }

    /// `admission.reconnectLimitSeconds` (`?? 3`).
    pub fn admission_reconnect_limit_seconds(value: Option<i64>) -> i64 {
        value.unwrap_or(3)
    }

    /// `admission.floodProtect` (`sv_floodProtect !== 0`).
    pub fn admission_flood_protect(value: i64) -> bool {
        q3_flood_protect(value)
    }

    /// `admission.demoRestricted` (`restriction.kind === "demo"`).
    pub fn admission_demo_restricted(is_demo: bool) -> bool {
        is_demo
    }

    /// Full `admission` view as `Q3AdmissionInputs` for the
    /// `Q3SessionHost::admit` gate (password/ping). `None` cvars read
    /// the TS fallbacks (`privateClients` 0, `reconnectlimit` 3).
    #[allow(clippy::too_many_arguments)]
    pub fn admission_view(
        private_clients: Option<i64>,
        private_password: String,
        reconnect_limit: Option<i64>,
        minimum_ping: f64,
        maximum_ping: f64,
        demo_restricted: bool,
        gametype: f64,
        game_directory: String,
        strict_auth: String,
        flood_protect_value: i64,
    ) -> Q3AdmissionInputs {
        Q3AdmissionInputs {
            private_clients: Self::admission_private_clients(private_clients),
            private_password,
            reconnect_limit_seconds: Self::admission_reconnect_limit_seconds(reconnect_limit),
            minimum_ping,
            maximum_ping,
            demo_restricted,
            gametype,
            game_directory,
            strict_auth,
            flood_protect: Self::admission_flood_protect(flood_protect_value),
        }
    }

    /// `supportsSourceWire` reasons (TS keeps the string payload; the
    /// bool projection above is the `reasons.is_empty()` form).
    pub fn supports_source_wire_reasons(
        movement_provider: &str,
        character_provider: &str,
    ) -> Vec<String> {
        let mut reasons = Vec::new();
        if !movement_provider.starts_with("q3:") {
            reasons.push("Native Q3 wire requires Q3 movement".to_string());
        }
        if !character_provider.starts_with("q3:") {
            reasons.push("Native Q3 wire requires a Q3 character".to_string());
        }
        reasons
    }

    /// `rate` (`network-q3.ts`): userinfo `rate`/`snaps` clamp,
    /// `snapshotMsec` trunc, localhost check. `max_rate` is
    /// `sv_maxRate`; `sv_fps` floors at 1.
    pub fn rate(userinfo: &str, max_rate: f64, sv_fps: f64) -> Q3Rate {
        let fps = f64::max(1.0, sv_fps);
        let requested_rate = Self::parse_int_prefix(&crate::sim_network_families::q3_info_value(
            userinfo, "rate",
        ));
        let requested_snaps = Self::parse_int_prefix(&crate::sim_network_families::q3_info_value(
            userinfo, "snaps",
        ));
        Q3Rate {
            rate: crate::sim_network_families::q3_rate(requested_rate),
            max_rate,
            snapshot_msec: crate::sim_network_families::q3_snapshot_msec(requested_snaps, fps),
            local: crate::sim_network_families::q3_info_value(userinfo, "ip").as_deref()
                == Some("localhost"),
            force_lan: false,
            lan: false,
        }
    }

    /// `Number.parseInt(value, 10)` shape for userinfo integers.
    fn parse_int_prefix(value: &Option<String>) -> Option<f64> {
        let text = value.as_deref()?.trim_start();
        let mut end = 0usize;
        for (index, byte) in text.bytes().enumerate() {
            if index == 0 && (byte == b'-' || byte == b'+') {
                continue;
            }
            if byte.is_ascii_digit() {
                end = index + 1;
            } else {
                break;
            }
        }
        if end == 0 || (end == 1 && (text.starts_with('-') || text.starts_with('+'))) {
            return None;
        }
        text[..end].parse::<f64>().ok()
    }

    /// `downloadsEnabled` (`sv_allowDownload !== 0`).
    pub fn downloads_enabled(allow_download: i64) -> bool {
        allow_download != 0
    }

    /// `time`: QVM guest wall time in truncated msec, else the native
    /// round clock (`host.now()`).
    pub fn time_ms(&self, time_seconds: f64, native_now: i64) -> i64 {
        if self.is_guest() {
            (time_seconds * 1000.0).trunc() as i64
        } else {
            native_now
        }
    }

    /// `connect` (native leg): native admission through the family
    /// session, with `Q3ClientAdmissionDenied` mapped to the `rejected`
    /// verdict (`q3_admission_denied`). The guest leg delegates to the
    /// QVM game (owned by `q3_server_game`); the
    /// admission-and-cleanup `AggregateError` leg never fires here
    /// because session disconnect infallible.
    pub fn connect(&mut self, name: String) -> Q3ApplicationAdmission {
        match self.session.admit_client(name) {
            Ok(player) => Q3ApplicationAdmission::accepted(player),
            Err(error) => q3_admission_denied(Some(error)),
        }
    }

    /// `carriedPlayer` (`playerFor`): the player an admitted session
    /// client owns. Guest/native denial strings match the TS legs.
    pub fn carried_player(&self, client: &ClientId) -> Result<Q3ApplicationPlayer, String> {
        self.session.host().player_for(client).ok_or_else(|| {
            if self.is_guest() {
                "Application has not admitted the Q3 guest client".to_string()
            } else {
                "Application has not admitted the Q3 client".to_string()
            }
        })
    }

    /// `sourceRound.preflight`: the plan must be a source reset and the
    /// round must still be the bound one.
    pub fn source_round_preflight(plan_kind: &str, round_current: bool) -> Result<(), String> {
        q3_source_round_preflight(plan_kind, round_current)
    }

    /// `sourceRound.rebind`: the next round must retain the server
    /// state and product.
    pub fn source_round_rebind(
        new_round_present: bool,
        state_retained: bool,
        product_retained: bool,
    ) -> Result<(), String> {
        q3_source_round_rebind(new_round_present, state_retained, product_retained)
    }

    /// `prepare` checksum-feed gate: the stored feed must match the
    /// requested `>>> 0` feed without replacing the content host. The
    /// package open/collect and `sv_*` writes are owned by the
    /// `Q3ApplicationPackages` sibling (`net_downloads_app`).
    pub fn prepare_checksum_feed_match(
        stored_feed: u64,
        requested_feed: u32,
    ) -> Result<(), String> {
        if stored_feed != (requested_feed as u64) {
            return Err(
                "Q3 world changed checksum feed without replacing content host".to_string(),
            );
        }
        Ok(())
    }

    /// `prepare` cgame mount gate (`sv_pure !== 0 && !touchedCgame`).
    pub fn cgame_mount_required(sv_pure: i64, touched_cgame: bool) -> bool {
        sv_pure != 0 && !touched_cgame
    }

    /// `pure` return: `enabled` gate, `| 0` feed wrap, and the
    /// `checksumFeedServerId` default to `serverId`. Checksums and
    /// pack lists are supplied by the package sibling.
    #[allow(clippy::too_many_arguments)]
    pub fn pure_view(
        sv_pure: i64,
        checksum_feed: i64,
        checksum_feed_server_id: Option<i64>,
        server_id: i64,
        cgame_checksum: i64,
        ui_checksum: i64,
        loaded_pure_checksums: Vec<i64>,
    ) -> Q3PureView {
        Q3PureView {
            enabled: q3_pure_enabled(sv_pure),
            checksum_feed: (checksum_feed as i32) as i64,
            checksum_feed_server_id: checksum_feed_server_id.unwrap_or(server_id),
            cgame_checksum,
            ui_checksum,
            loaded_pure_checksums,
        }
    }

    /// `gameState` entries: `configEntries` with the mode filter
    /// (`restore` keeps 0/1, `new` drops them), then `new` prepends the
    /// server/system info at 0/1, then one baseline per linked entity
    /// in `1..entityCount`. `linked[i]` marks entity `i` (index 0
    /// unused). `commandSequence` stays 0 and `clientNumber` is the
    /// player's source entity; the caller checks `require_saved_server_id`.
    pub fn gamestate_entries(
        &self,
        server_info: &str,
        system_info: &str,
        entity_count: usize,
        linked: &[bool],
    ) -> Vec<Q3GameStateEntry> {
        let mut out = Vec::new();
        if self.mode != "restore" {
            out.push(Q3GameStateEntry::Configstring {
                index: 0,
                value: server_info.to_string(),
            });
            out.push(Q3GameStateEntry::Configstring {
                index: 1,
                value: system_info.to_string(),
            });
        }
        for (index, value) in self.config_entries() {
            if self.mode != "restore" && (index == 0 || index == 1) {
                continue;
            }
            out.push(Q3GameStateEntry::Configstring { index, value });
        }
        for number in 1..entity_count {
            if linked.get(number).copied() == Some(true) {
                out.push(Q3GameStateEntry::Baseline { number });
            }
        }
        out
    }

    /// `status` (`network-q3.ts`): connectionless server listing.
    /// `None` in team-arena gametype or in the non-detailed
    /// single-player gate. `base_info` is the detailed server-info
    /// string (empty for `infoResponse`). `players` carries
    /// (score, ping, name) rows for both guest and native legs and is
    /// truncated at 16384 chars.
    #[allow(clippy::too_many_arguments)]
    pub fn status(
        &self,
        challenge: &str,
        detailed: bool,
        base_info: &str,
        gametype: i64,
        single_player_active: i64,
        private_clients: i64,
        hostname: &str,
        mapname: &str,
        pure: i64,
        game: &str,
        min_ping: i64,
        max_ping: i64,
        is_demo: bool,
        players: &[(i64, i64, String)],
    ) -> Option<String> {
        if gametype == 2 {
            return None;
        }
        if !detailed && single_player_active != 0 {
            return None;
        }
        let options = InfoOptions {
            dialect: InfoDialect::Q3,
            maximum_length: 1024,
            target: InfoTarget::ServerInfo,
            server_high_characters: false,
            print: String::new(),
        };
        let put = |info: &str, key: &str, value: &str| -> String {
            set_info_value(info, key, value, &options).unwrap_or_else(|_| info.to_string())
        };
        if !detailed {
            let occupied = self
                .occupied_slots()
                .into_iter()
                .filter(|slot| {
                    *slot >= private_clients as i32 && (*slot as i64) < self.max_clients as i64
                })
                .count();
            let mut info = put("", "challenge", challenge);
            let fields: Vec<(&str, String)> = vec![
                (
                    "protocol",
                    quake_network::q3_discovery::Q3_PROTOCOL.to_string(),
                ),
                ("hostname", hostname.to_string()),
                ("mapname", mapname.to_string()),
                ("clients", occupied.to_string()),
                (
                    "sv_maxclients",
                    (self.max_clients as i64 - private_clients).to_string(),
                ),
                ("gametype", gametype.to_string()),
                ("pure", pure.to_string()),
            ];
            for (key, value) in fields {
                info = put(&info, key, &value);
            }
            if min_ping != 0 {
                info = put(&info, "minPing", &min_ping.to_string());
            }
            if max_ping != 0 {
                info = put(&info, "maxPing", &max_ping.to_string());
            }
            info = put(&info, "game", game);
            return Some(format!("infoResponse\n{info}"));
        }
        let mut info = put(base_info, "challenge", challenge);
        if is_demo {
            let keywords = crate::sim_network_families::q3_info_value(&info, "sv_keywords")
                .unwrap_or_default();
            info = put(&info, "sv_keywords", &format!("demo {keywords}"));
        }
        let mut rows = String::new();
        for (score, ping, name) in players {
            let row = format!("{score} {ping} \"{name}\"\n");
            if rows.len() + row.len() >= 16384 {
                break;
            }
            rows.push_str(&row);
        }
        Some(format!("statusResponse\n{info}\n{rows}"))
    }
}

/// `createQ3ApplicationServerHost` (`network-q3.ts`): validate the Q3
/// provider, mode/restore rule, and max-clients, then bind the family
/// session. Errors match the TS strings.
pub fn create_q3_application_server_host(
    binding: Q3ApplicationServerBindingOptions,
) -> Result<Q3ApplicationServerAuthority, String> {
    // Source gate: `simulation.q3Guest() ?? simulation.q3Source()` must exist.
    match binding.runtime.kind {
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => {}
        _ => return Err("Q3 network requires a Q3 game provider".to_string()),
    }
    let mode = if binding.mode.is_empty() {
        "new".to_string()
    } else {
        binding.mode.clone()
    };
    if mode != "new" && mode != "restore" {
        return Err(format!("Invalid Q3 mode: {mode}"));
    }
    let guest = matches!(binding.runtime.kind, SourceRuntimeKind::Q3Qvm);
    if mode == "restore" && !guest {
        return Err("Restored Q3 client authority requires a saved QVM source".to_string());
    }
    let max_clients = binding.options.max_clients;
    if max_clients == 0 || max_clients > 64 {
        return Err("Invalid Q3 max clients".to_string());
    }
    let product = binding.product();
    let session = Q3FamilySession::new(binding.options, binding.runtime, mode.clone(), guest)?;
    Ok(Q3ApplicationServerAuthority {
        session,
        mode,
        product,
        max_clients,
        administration: binding.administration,
    })
}

/// TS name alias (`createQ3ApplicationServerHost`).
#[allow(non_snake_case)]
pub fn createQ3ApplicationServerHost(
    binding: Q3ApplicationServerBindingOptions,
) -> Result<Q3ApplicationServerAuthority, String> {
    create_q3_application_server_host(binding)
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
// QW application server binding (`network-qw.ts`)
// ---------------------------------------------------------------------------

/// `QwApplicationServerBindingOptions` (`network-qw.ts`): session,
/// simulation and content binding for `createQwApplicationServerHost`.
/// Mirrors the TS interface (`session` + `simulation` + `content` +
/// `serverCount` + `administration` + `masters` + `print`). The Rust
/// port carries the `SimulationOptions`/`SourceRuntime` plus the
/// precache tables that the TS reads from `game.precacheNames`.
#[derive(Clone, Debug)]
pub struct QwApplicationServerBindingOptions {
    pub options: SimulationOptions,
    pub runtime: SourceRuntime,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub server_count: i64,
    pub administration: Option<String>,
    pub masters: Option<Vec<String>>,
}

impl QwApplicationServerBindingOptions {
    /// New binding with explicit precaches and server count.
    pub fn new(
        options: SimulationOptions,
        runtime: SourceRuntime,
        models: Vec<String>,
        sounds: Vec<String>,
        server_count: i64,
    ) -> Self {
        Self {
            options,
            runtime,
            models,
            sounds,
            server_count,
            administration: None,
            masters: None,
        }
    }

    pub fn with_administration(mut self, value: String) -> Self {
        self.administration = Some(value);
        self
    }

    pub fn with_masters(mut self, masters: Vec<String>) -> Self {
        self.masters = Some(masters);
        self
    }

    /// `qw_precache_ok` gate (`models/sounds < 256`).
    pub fn precache_ok(&self) -> Result<(), String> {
        crate::network_family_hosts::qw_precache_ok(self.models.len(), self.sounds.len())
    }

    /// `setinfo` guard (`qw_setinfo_valid`).
    pub fn setinfo_valid(key: &str, value: &str, others_len: usize) -> bool {
        crate::sim_network_families::qw_setinfo_valid(key, value, others_len)
    }

    /// Download-path guard (`qw_download_path_ok`).
    pub fn download_path_ok(path: &str) -> bool {
        crate::sim_network_families::qw_download_path_ok(path)
    }

    /// Spectator limit (`qw_spectator_limit`).
    pub fn spectator_limit(maxspectators: f64) -> usize {
        crate::sim_network_families::qw_spectator_limit(maxspectators)
    }
}

/// `createQwApplicationServerHost` (`network-qw.ts`): validate the
/// QuakeWorld source and precaches, then bind the family session.
/// Errors match the TS strings. The native QW wire requires its
/// admitted QuakeWorld source and 32 reserved players; the Rust
/// port checks the Q1/Quakec runtime that hosts QW and the
/// 8-bit precache limit.
pub fn create_qw_application_server_host(
    binding: QwApplicationServerBindingOptions,
) -> Result<QwFamilySession, String> {
    // Native QW wire requires its admitted QuakeWorld source (Q1/Quakec
    // family) and 32 reserved players.
    match binding.runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => {}
        _ => {
            return Err(
                "Native QW wire requires its admitted QuakeWorld source and 32 reserved players"
                    .to_string(),
            )
        }
    }
    crate::network_family_hosts::qw_precache_ok(binding.models.len(), binding.sounds.len())?;
    let session = QwFamilySession::new(
        binding.options,
        binding.runtime,
        binding.models,
        binding.sounds,
        binding.server_count,
    )?;
    Ok(session)
}

/// TS name alias (`createQwApplicationServerHost`).
#[allow(non_snake_case)]
pub fn createQwApplicationServerHost(
    binding: QwApplicationServerBindingOptions,
) -> Result<QwFamilySession, String> {
    create_qw_application_server_host(binding)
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
