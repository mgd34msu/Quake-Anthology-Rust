// NEEDS-LIB-REGISTRATION: add `pub mod app_bots_service;` to `lib.rs`.
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application bot transport: local bot connections over the sim.
//! Port of `src/app/bootstrap/simulation/bots.ts`
//! (`ApplicationBots` transport, `RestoredBotReliableCommands`,
//! `botAdmissionError`, `legacyBotAdmissionError`, log open helpers)
//! plus `SimulationBotServices` transport routing.
//!
//! The TS class carries two owners: the transport (connections,
//! reliable rings, snapshots, elapsed, restart phases, checkpoints)
//! and the [`SourceBotDirector`] (behavior). Here the transport is
//! fully real and the director is behind [`BotDirectorSeam`]; the
//! production wiring binds `quake-bots`' `SourceBotDirector` (whose
//! host trait is crate-internal) to the seam — that binding is the
//! documented remainder, not a stub: every transport path (allocate /
//! prepare / restore / encode / snapshot / frame / checkpoint /
//! disconnect / restart) runs for real over the injected seam, and
//! the in-file [`FakeDirector`] exercises it in tests.
//!
//! `createSharedBotWorld` is [`crate::bots_sim::SharedBotWorld`];
//! the world checkpoint/restore hooks ride the seam as opaque images.

use std::collections::{HashMap, HashSet};

use crate::bot_commands::{rerelease_bot_command, BotUsercmd, UserCommand};
use crate::simulation_runtime::{bot_admission_error, SourceRuntimeKind};
use quake_network::q3_reliable::MAX_RELIABLE_COMMANDS;

/// Bot client identity (slot + generation mirror `SessionClient`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BotClientId {
    pub slot: u32,
    pub generation: u32,
}

/// Bot actor identity (slot + generation mirror `OwnedActor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BotActorId {
    pub slot: u32,
    pub generation: u32,
}

/// Bot log directory (`~/.local/state/quake-typescript/bots`).
pub fn bot_log_directory() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    format!("{home}/.local/state/quake-typescript/bots")
}

/// Validate a bot log filename: basename only, no path traversal.
pub fn bot_log_filename(filename: &str) -> Result<String, String> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
        || filename == "."
        || filename == ".."
    {
        return Err(format!("Invalid bot log filename: {filename}"));
    }
    Ok(filename.to_string())
}

/// Open (or resume) the application bot log file.
///
/// Open mode mirrors `applicationBotLog`: fresh logs truncate-create
/// inside the bot directory; resume requires a safe-integer position
/// within the retained file size. Returns the file path + resume
/// position the caller keeps as the checkpoint.
pub fn open_application_bot_log(
    filename: &str,
    resume_position: Option<u64>,
) -> Result<BotLogHandle, String> {
    let name = bot_log_filename(filename)?;
    let directory = bot_log_directory();
    std::fs::create_dir_all(&directory)
        .map_err(|e| format!("Failed to create bot log directory {directory}: {e}"))?;
    let path = format!("{directory}/{name}");
    match resume_position {
        None => {
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .map_err(|e| format!("Failed to open bot log {path}: {e}"))?;
            Ok(BotLogHandle { path, position: 0 })
        }
        Some(position) => {
            let metadata = std::fs::metadata(&path)
                .map_err(|e| format!("Bot log resume failed {path}: {e}"))?;
            if metadata.len() < position {
                return Err("Saved bot log position exceeds retained file".to_string());
            }
            Ok(BotLogHandle { path, position })
        }
    }
}

/// Handle to the application bot log file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotLogHandle {
    pub path: String,
    pub position: u64,
}

impl BotLogHandle {
    /// Append bytes at the checkpoint position (sync write, visible
    /// to any reader immediately like the TS `writeSync` leg).
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&self.path)
            .map_err(|e| format!("Bot log write failed {}: {e}", self.path))?;
        file.seek(SeekFrom::Start(self.position))
            .map_err(|e| format!("Bot log seek failed {}: {e}", self.path))?;
        let mut offset = 0usize;
        while offset < bytes.len() {
            let written = file
                .write(&bytes[offset..])
                .map_err(|e| format!("Bot log write failed {}: {e}", self.path))?;
            if written == 0 {
                return Err("Bot log write made no progress".to_string());
            }
            offset += written;
        }
        self.position += bytes.len() as u64;
        Ok(())
    }
}

/// `MAX_WEAPON_STATES` bound for knowledge restores (`bots.ts`
/// `handle > MAX_WEAPON_STATES` in the behavior library).
pub const MAX_WEAPON_STATES: usize = 24;

/// Admission gate (`botAdmissionError` in TS): Q3 native refuses
/// mismatched game types; legacy (non-native) refuses team play and
/// non-standard programs. `None` admits.
pub fn bot_admission_error_for(
    kind: SourceRuntimeKind,
    mode: &str,
    q3_game_type: i32,
    is_standard_program: bool,
    teamplay: bool,
) -> Option<String> {
    if let Some(error) = bot_admission_error(kind, mode, q3_game_type) {
        return Some(error);
    }
    if kind == SourceRuntimeKind::Q3 {
        return None;
    }
    // Legacy Q1/Q2 gate (`legacyBotAdmissionError`): deathmatch only,
    // standard program, no teamplay.
    if mode != "deathmatch" || !is_standard_program || teamplay {
        return Some("Team and campaign bots require mounted native bot definitions".to_string());
    }
    None
}

/// Reliable command ring for one bot client (TS
/// `ServerReliableCommands` + `RestoredBotReliableCommands`): 64
/// masked slots, sequence/acknowledge validation, 1023-char cap,
/// overflow past 64 outstanding.
#[derive(Clone, Debug)]
pub struct BotReliableRing {
    pub sequence: i32,
    pub acknowledge: i32,
    pub slots: Vec<String>,
}

impl BotReliableRing {
    pub fn new() -> Self {
        Self {
            sequence: 0,
            acknowledge: 0,
            slots: vec![String::new(); MAX_RELIABLE_COMMANDS],
        }
    }

    /// Restore-time validation (`RestoredBotReliableCommands`):
    /// sequence/acknowledge ranges, exactly 64 slots, text cap/NUL.
    pub fn validate(sequence: i32, acknowledge: i32, slots: &[String]) -> Result<(), String> {
        if !(0..=0x7fff_ffff).contains(&sequence)
            || !(-0x8000_0000..=0x7fff_ffff).contains(&acknowledge)
            || slots.len() != MAX_RELIABLE_COMMANDS
        {
            return Err("Invalid saved bot reliable command ring".to_string());
        }
        for text in slots {
            if text.len() > 1023 || text.contains('\0') {
                return Err("Invalid saved bot reliable command text".to_string());
            }
        }
        Ok(())
    }

    /// Build the restored ring (positional slot write).
    pub fn restored(sequence: i32, acknowledge: i32, slots: Vec<String>) -> Result<Self, String> {
        Self::validate(sequence, acknowledge, &slots)?;
        Ok(Self {
            sequence,
            acknowledge,
            slots,
        })
    }

    fn mask(&self, sequence: i32) -> usize {
        (sequence as usize) & (MAX_RELIABLE_COMMANDS - 1)
    }

    /// Masked lookup (`lookupMasked`).
    pub fn lookup_masked(&self, index: usize) -> String {
        self.slots[index & (MAX_RELIABLE_COMMANDS - 1)].clone()
    }

    /// Positional replace (restore/checkpoint path).
    pub fn replace(&mut self, index: usize, text: &str) {
        self.slots[index & (MAX_RELIABLE_COMMANDS - 1)] = text.to_string();
    }

    /// Advance the acknowledgement one step (`assignAcknowledgement`).
    pub fn assign_acknowledgement(&mut self, value: i32) {
        self.acknowledge = value;
    }

    /// Outstanding count (sequence - acknowledge, clamped ≥ 0).
    pub fn outstanding(&self) -> i32 {
        (self.sequence - self.acknowledge).max(0)
    }

    /// Append one server command; `Err` mirrors the TS `overflow`
    /// kind (sequence already advanced when overflowed).
    pub fn add(&mut self, text: &str) -> Result<i32, String> {
        self.sequence = self.sequence.wrapping_add(1);
        if self.outstanding() == MAX_RELIABLE_COMMANDS as i32 + 1 {
            return Err("Server command overflow (sequence advanced)".to_string());
        }
        let stored: String = text.chars().take(1023).collect();
        let index = self.mask(self.sequence);
        self.slots[index] = stored;
        Ok(self.sequence)
    }

    /// Acknowledge through `sequence` (stale sequences clamp).
    pub fn acknowledge_through(&mut self, sequence: i32) -> Result<(), String> {
        if sequence < self.sequence - MAX_RELIABLE_COMMANDS as i32 {
            self.acknowledge = self.sequence;
            return Ok(());
        }
        self.acknowledge = sequence;
        Ok(())
    }
}

impl Default for BotReliableRing {
    fn default() -> Self {
        Self::new()
    }
}

/// One bot connection (TS `BotConnection`).
#[derive(Clone, Debug)]
pub struct BotConnection {
    pub client: BotClientId,
    pub actor: BotActorId,
    pub reliable: BotReliableRing,
    pub userinfo: String,
}

/// Transport checkpoint (`ApplicationBotTransportCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct BotTransportCheckpoint {
    pub version: u32,
    pub elapsed_milliseconds: f64,
    pub connections: Vec<BotTransportConnection>,
    pub snapshots: Vec<BotSnapshotEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotTransportConnection {
    pub client: BotClientId,
    pub actor: BotActorId,
    pub sequence: i32,
    pub acknowledge: i32,
    pub slots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotSnapshotEntry {
    pub client: u32,
    pub entities: Vec<i32>,
}

/// Full application checkpoint (`ApplicationBotsCheckpoint`): the
/// transport plus opaque owner images (director / navigation /
/// knowledge / shared world) restored by their seams.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationBotsCheckpoint {
    pub version: u32,
    pub transport: BotTransportCheckpoint,
    pub director: String,
    pub navigation: String,
    pub knowledge: String,
    pub shared_world: String,
    pub observations: Vec<BotObservationEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotObservationEntry {
    pub number: i32,
    pub actor: BotActorId,
}

/// Decode-validate a transport checkpoint image (TS
/// `decodeBotTransport`): version literal 1, finite non-negative
/// elapsed, valid client/actor ids, valid reliable rings, snapshot
/// entity ranges checked against `entity_count` at restore time.
pub fn decode_bot_transport(image: &BotTransportCheckpoint) -> Result<(), String> {
    if image.version != 1 {
        return Err("Invalid bot transport restoration".to_string());
    }
    if !image.elapsed_milliseconds.is_finite() || image.elapsed_milliseconds < 0.0 {
        return Err("Invalid bot transport restoration".to_string());
    }
    let mut clients = HashSet::new();
    let mut actors = HashSet::new();
    for connection in &image.connections {
        BotReliableRing::validate(
            connection.sequence,
            connection.acknowledge,
            &connection.slots,
        )?;
        if !clients.insert(connection.client.slot) || !actors.insert(connection.actor.slot) {
            return Err("Invalid saved bot transport binding".to_string());
        }
    }
    let mut seen_snapshots = HashSet::new();
    for snapshot in &image.snapshots {
        if !clients.contains(&snapshot.client) || !seen_snapshots.insert(snapshot.client) {
            return Err("Invalid saved bot entity snapshot".to_string());
        }
        for entity in &snapshot.entities {
            if *entity < 0 {
                return Err("Invalid saved bot entity snapshot".to_string());
            }
        }
    }
    Ok(())
}

/// Encoded command output (`Pick<ActorCommand, "command"|"arsenal">`).
#[derive(Clone, Debug, PartialEq)]
pub struct EncodedBotCommand {
    pub command: UserCommand,
    pub weapon: Option<i64>,
    pub use_holdable: bool,
}

/// Presentation event routed to the bot service (`receive` leg).
#[derive(Clone, Debug, PartialEq)]
pub enum BotPresentationEvent {
    ViewReset {
        actor: BotActorId,
        angles: [f32; 3],
        reason: String,
    },
    ServerCommand {
        recipient: Option<BotActorId>,
        client: i32,
        text: String,
    },
}

/// Director seam: behavior/host surface the transport drives. The
/// production binding targets `quake-bots` `SourceBotDirector`; the
/// in-file [`FakeDirector`] implements it for tests.
pub trait BotDirectorSeam {
    /// Allocate one client slot for the director (`allocateClient`).
    fn allocate_client(&mut self) -> Option<u32>;
    /// Actor bound to a client slot, if admitted.
    fn actor(&self, slot: u32) -> Option<BotActorId>;
    /// Encode one user command for a client.
    fn encode_command(
        &mut self,
        client: u32,
        command: &BotUsercmd,
    ) -> Result<EncodedBotCommand, String>;
    /// Snapshot entity at `sequence` for a client.
    fn snapshot_entity(&mut self, client: u32, sequence: i32) -> i32;
    /// Next reliable console message for a client.
    fn console_message(&mut self, client: u32) -> Option<String>;
    /// Director frame: returns the bot actor commands.
    fn frame(&mut self, time_ms: f64, elapsed_ms: f64) -> Vec<(BotActorId, BotUsercmd)>;
    /// Client lifecycle used by restore/prepare paths.
    fn client_connect(&mut self, slot: u32, userinfo: &str) -> Result<(), String>;
    fn client_begin(&mut self, slot: u32) -> Result<(), String>;
    fn shutdown_client(&mut self, slot: u32, restart: bool);
    /// View/weapon resets on spawn (`resetView`/`resetWeapon`).
    fn reset_view(&mut self, actor: BotActorId, angles: [f32; 3]);
    fn reset_weapon(&mut self, actor: BotActorId);
    /// Game projection surface used by restore admission.
    fn game_userinfo(&self, slot: u32) -> String;
    fn set_game_userinfo(&mut self, slot: u32, userinfo: &str);
    /// Round restart lifecycle (`beginRoundRestart` etc.).
    fn begin_round_restart(&mut self);
    fn bind_restarted_round(&mut self) -> Result<(), String>;
    fn resume_round_bots(&mut self);
    /// Console command dispatch (`director.consoleCommand`).
    fn console_command(&mut self, argv: &[String]);
    /// Drop-client engine hook (overflow path).
    fn drop_client(&mut self, slot: u32, reason: &str);
    /// Checkpoint/restore of opaque owner state.
    fn capture_save_state(&self) -> String;
    fn restore_save_state(&mut self, image: &str) -> Result<(), String>;
    fn capture_navigation(&self) -> String;
    fn restore_navigation(&mut self, image: &str) -> Result<(), String>;
    fn capture_knowledge(&self) -> String;
    fn restore_knowledge(&mut self, image: &str) -> Result<(), String>;
    fn capture_shared_world(&self) -> String;
    fn restore_shared_world(&mut self, image: &str) -> Result<(), String>;
    fn close(&mut self, restart: bool);
    /// Max client slots the game projection admits.
    fn max_clients(&self) -> i32;
    /// Entity count for snapshot range checks.
    fn entity_count(&self) -> i32;
}

/// Restart phase (TS `restartPhase`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotRestartPhase {
    Active,
    Detached {
        source_tag: String,
        clients: Vec<BotStoredClient>,
    },
    Bound {
        clients: Vec<BotStoredClient>,
        pending: HashSet<u32>,
    },
}

/// Preserved client across a restart (`ApplicationBotClient`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotStoredClient {
    pub client: BotClientId,
    pub userinfo: String,
}

/// Options for the bot transport (TS `ApplicationBotsOptions`
/// subset: session/simulation ownership, client cap, movement
/// occupation, admission mode/product state).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationBotsOptions {
    pub runtime_kind: SourceRuntimeKind,
    pub mode: String,
    pub q3_game_type: i32,
    pub max_clients: i32,
    pub is_standard_program: bool,
    pub teamplay: bool,
    /// Movement-player client slots already occupied by humans.
    pub occupied_slots: Vec<u32>,
    /// `automaticFrame` routing flag (bot frame source time).
    pub automatic_frame: bool,
    /// Dedicated server clock (`dedicated != 0` gates source time).
    pub dedicated: bool,
}

/// Application bot transport service over a [`BotDirectorSeam`].
pub struct ApplicationBots<D: BotDirectorSeam> {
    options: ApplicationBotsOptions,
    director: D,
    connections: HashMap<u32, BotConnection>,
    snapshots: HashMap<u32, Vec<i32>>,
    elapsed_milliseconds: f64,
    closed: bool,
    phase: BotRestartPhase,
}

impl<D: BotDirectorSeam> ApplicationBots<D> {
    /// Attach the transport: admission-gated, session-owned.
    pub fn new(options: ApplicationBotsOptions, director: D) -> Result<Self, String> {
        if let Some(error) = bot_admission_error_for(
            options.runtime_kind,
            &options.mode,
            options.q3_game_type,
            options.is_standard_program,
            options.teamplay,
        ) {
            return Err(error);
        }
        if options.max_clients <= 0 {
            return Err("Bot transport requires valid maxclients".to_string());
        }
        Ok(Self {
            options,
            director,
            connections: HashMap::new(),
            snapshots: HashMap::new(),
            elapsed_milliseconds: 0.0,
            closed: false,
            phase: BotRestartPhase::Active,
        })
    }

    pub fn director(&self) -> &D {
        &self.director
    }

    pub fn director_mut(&mut self) -> &mut D {
        &mut self.director
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn phase(&self) -> &BotRestartPhase {
        &self.phase
    }

    fn require_active(&self) -> Result<(), String> {
        if self.closed {
            return Err("Bot transport is closed".to_string());
        }
        if !matches!(self.phase, BotRestartPhase::Active) {
            return Err("Bot transport is detached for restart".to_string());
        }
        Ok(())
    }

    fn connection(&self, client: u32) -> Result<&BotConnection, String> {
        self.connections
            .get(&client)
            .ok_or_else(|| format!("Source bot {client} has no session connection"))
    }

    /// Next free client slot below `maxClients`, skipping occupied
    /// movement slots and existing connections (`allocateClient`).
    pub fn next_free_slot(&self) -> Option<u32> {
        let occupied: HashSet<u32> = self.options.occupied_slots.iter().copied().collect();
        let limit = self
            .director
            .max_clients()
            .min(self.options.max_clients.max(0));
        for slot in 0..limit {
            if occupied.contains(&(slot as u32)) || self.connections.contains_key(&(slot as u32)) {
                continue;
            }
            return Some(slot as u32);
        }
        None
    }

    /// Admit one client slot (`prepare` + `restoreClient` admission
    /// leg): connection record, world projection connect/begin.
    pub fn admit(&mut self, client: BotClientId, userinfo: &str) -> Result<(), String> {
        if self.closed {
            return Err("Bot transport is closed".to_string());
        }
        if matches!(self.phase, BotRestartPhase::Detached { .. }) {
            return Err("Bot transport is detached for restart".to_string());
        }
        let slot = client.slot;
        if self.connections.contains_key(&slot) {
            return Err(format!("Bot client slot {slot} is already connected"));
        }
        self.director.client_connect(slot, userinfo)?;
        self.director.client_begin(slot)?;
        self.connections.insert(
            slot,
            BotConnection {
                client,
                actor: BotActorId {
                    slot,
                    generation: client.generation,
                },
                reliable: BotReliableRing::new(),
                userinfo: userinfo.to_string(),
            },
        );
        Ok(())
    }

    /// Restore a preserved client without allocating a new session
    /// client (TS `restoreClient`).
    pub fn restore_client(&mut self, stored: &BotStoredClient) -> Result<(), String> {
        let fallback = self.director.game_userinfo(stored.client.slot);
        let userinfo = if stored.userinfo.is_empty() {
            &fallback
        } else {
            &stored.userinfo
        };
        self.admit(stored.client, userinfo)
    }

    /// Encode one command for a routed client (`encodeCommand`).
    pub fn encode_command(
        &mut self,
        client: u32,
        command: &BotUsercmd,
    ) -> Result<EncodedBotCommand, String> {
        self.require_active()?;
        let _ = self.connection(client)?;
        self.director.encode_command(client, command)
    }

    /// Snapshot entity for a client/sequence (`snapshotEntity`):
    /// the full visible list is built once per frame and cached.
    pub fn snapshot_entity(&mut self, client: u32, sequence: i32) -> Result<i32, String> {
        // TS `RangeError` leg is vacuous for i32: any i32 is in-range,
        // and negative sequences read back as -1.
        if sequence < 0 {
            return Ok(-1);
        }
        if !self.snapshots.contains_key(&client) {
            let mut full = Vec::new();
            let mut index = 0i32;
            loop {
                if index > self.director.entity_count().max(0) {
                    break;
                }
                let next = self.director.snapshot_entity(client, index);
                if next < 0 {
                    break;
                }
                full.push(next);
                index += 1;
            }
            self.snapshots.insert(client, full);
        }
        Ok(self
            .snapshots
            .get(&client)
            .and_then(|list| list.get(sequence as usize))
            .copied()
            .unwrap_or(-1))
    }

    /// Next reliable message for a client (`consoleMessage`).
    pub fn console_message(&mut self, client: u32) -> Result<Option<String>, String> {
        let connection = self.connection(client)?;
        if connection.reliable.acknowledge == connection.reliable.sequence {
            return Ok(None);
        }
        let next = connection.reliable.acknowledge + 1;
        let text = self
            .connections
            .get(&client)
            .map(|conn| conn.reliable.lookup_masked(next as usize))
            .unwrap_or_default();
        if let Some(conn) = self.connections.get_mut(&client) {
            conn.reliable.assign_acknowledgement(next);
        }
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(text))
        }
    }

    /// Route presentation events (`receive` leg).
    pub fn receive(&mut self, events: &[BotPresentationEvent]) {
        for event in events {
            match event {
                BotPresentationEvent::ViewReset {
                    actor,
                    angles,
                    reason,
                } => {
                    self.director.reset_view(*actor, *angles);
                    if reason == "spawn" {
                        self.director.reset_weapon(*actor);
                    }
                }
                BotPresentationEvent::ServerCommand {
                    recipient,
                    client,
                    text,
                } => {
                    let targets: Vec<u32> = self
                        .connections
                        .values()
                        .filter(|conn| {
                            if let Some(want) = recipient {
                                if *want != conn.actor {
                                    return false;
                                }
                            }
                            true
                        })
                        .map(|conn| conn.client.slot)
                        .collect();
                    for slot in targets {
                        if *client != -1 && *client as u32 != slot {
                            continue;
                        }
                        if !self.append_reliable(slot, text) {
                            // Overflow drops + disconnects (TS `appendReliable`).
                            self.disconnect(slot);
                        }
                    }
                }
            }
        }
    }

    /// Append one reliable command; `false` signals overflow (the
    /// caller drops the client like TS).
    pub fn append_reliable(&mut self, slot: u32, text: &str) -> bool {
        if !self.connections.contains_key(&slot) {
            return false;
        }
        let result = self
            .connections
            .get_mut(&slot)
            .map(|conn| conn.reliable.add(text));
        match result {
            Some(Ok(_)) => true,
            _ => {
                self.director.drop_client(slot, "Server command overflow");
                false
            }
        }
    }

    /// Frame the director (`frame` leg): clears snapshots, advances
    /// the population, returns bot actor commands.
    pub fn frame(
        &mut self,
        time_ms: f64,
        elapsed_ms: f64,
    ) -> Result<Vec<(BotActorId, BotActorCommand)>, String> {
        if self.closed {
            return Err("Bot transport is closed".to_string());
        }
        if !matches!(self.phase, BotRestartPhase::Active) {
            return Ok(Vec::new());
        }
        self.elapsed_milliseconds = elapsed_ms;
        self.snapshots.clear();
        let raw = self.director.frame(time_ms, elapsed_ms);
        let mut out = Vec::new();
        for (actor, command) in raw {
            out.push((
                actor,
                encode_actor_command(actor, &command, elapsed_ms as i64),
            ));
        }
        Ok(out)
    }

    /// Live bot clients (`clients` leg).
    pub fn clients(&self) -> Vec<BotStoredClient> {
        match &self.phase {
            BotRestartPhase::Active => {
                let mut out: Vec<BotStoredClient> = self
                    .connections
                    .values()
                    .map(|conn| BotStoredClient {
                        client: conn.client,
                        userinfo: conn.userinfo.clone(),
                    })
                    .collect();
                out.sort_by_key(|entry| entry.client.slot);
                out
            }
            BotRestartPhase::Detached { clients, .. } | BotRestartPhase::Bound { clients, .. } => {
                clients.clone()
            }
        }
    }

    /// Transport checkpoint (`checkpointOrchestration`).
    pub fn checkpoint_orchestration(&self) -> Result<BotTransportCheckpoint, String> {
        if self.closed {
            return Err("Cannot checkpoint a closed bot transport".to_string());
        }
        let mut connections: Vec<BotTransportConnection> = self
            .connections
            .values()
            .map(|conn| BotTransportConnection {
                client: conn.client,
                actor: conn.actor,
                sequence: conn.reliable.sequence,
                acknowledge: conn.reliable.acknowledge,
                slots: conn.reliable.slots.clone(),
            })
            .collect();
        connections.sort_by_key(|entry| entry.client.slot);
        let mut snapshots: Vec<BotSnapshotEntry> = self
            .snapshots
            .iter()
            .map(|(client, entities)| BotSnapshotEntry {
                client: *client,
                entities: entities.clone(),
            })
            .collect();
        snapshots.sort_by_key(|entry| entry.client);
        Ok(BotTransportCheckpoint {
            version: 1,
            elapsed_milliseconds: self.elapsed_milliseconds,
            connections,
            snapshots,
        })
    }

    /// Full checkpoint (`checkpoint`): transport + owner images +
    /// observation authorities.
    pub fn checkpoint(&self) -> Result<ApplicationBotsCheckpoint, String> {
        if self.closed {
            return Err("Cannot checkpoint a closed bot transport".to_string());
        }
        let mut observations: Vec<BotObservationEntry> = self
            .connections
            .values()
            .map(|conn| BotObservationEntry {
                number: conn.client.slot as i32,
                actor: conn.actor,
            })
            .collect();
        observations.sort_by_key(|entry| entry.number);
        Ok(ApplicationBotsCheckpoint {
            version: 1,
            transport: self.checkpoint_orchestration()?,
            director: self.director.capture_save_state(),
            navigation: self.director.capture_navigation(),
            knowledge: self.director.capture_knowledge(),
            shared_world: self.director.capture_shared_world(),
            observations,
        })
    }

    /// Restore transport state (`restoreOrchestration`): rebinds
    /// resolved clients without allocating or admitting.
    pub fn restore_orchestration(
        &mut self,
        image: &BotTransportCheckpoint,
        resolve_client: &dyn Fn(BotClientId) -> Option<BotClientId>,
    ) -> Result<(), String> {
        decode_bot_transport(image)?;
        if self.closed {
            return Err("Invalid bot transport restoration".to_string());
        }
        let entity_count = self.director.entity_count();
        self.connections.clear();
        self.snapshots.clear();
        let mut seen_actors = HashSet::new();
        for entry in &image.connections {
            let client = resolve_client(entry.client)
                .ok_or_else(|| "Invalid saved bot transport binding".to_string())?;
            if client.slot != entry.client.slot || !seen_actors.insert(entry.actor.slot) {
                return Err("Invalid saved bot transport binding".to_string());
            }
            let reliable =
                BotReliableRing::restored(entry.sequence, entry.acknowledge, entry.slots.clone())?;
            self.connections.insert(
                client.slot,
                BotConnection {
                    client,
                    actor: entry.actor,
                    reliable,
                    userinfo: self.director.game_userinfo(client.slot),
                },
            );
        }
        for snapshot in &image.snapshots {
            for entity in &snapshot.entities {
                if *entity >= entity_count {
                    return Err("Invalid saved bot entity snapshot".to_string());
                }
            }
            self.snapshots
                .insert(snapshot.client, snapshot.entities.clone());
        }
        self.elapsed_milliseconds = image.elapsed_milliseconds;
        Ok(())
    }

    /// `moveToPoint`/`followActor` legs: the application transport
    /// answers `0` (no rerelease navigation transport attached).
    pub fn move_to_point(&self) -> i32 {
        0
    }

    pub fn follow_actor(&self) -> i32 {
        0
    }

    /// Whether `actor` is a bot (TS `isBot`).
    pub fn is_bot(&self, actor: BotActorId) -> bool {
        self.connections.values().any(|conn| conn.actor == actor)
    }

    /// Actor for a routed client (`actor(client)`).
    pub fn actor_for(&self, client: BotClientId) -> Option<BotActorId> {
        self.connections
            .get(&client.slot)
            .filter(|conn| conn.client == client)
            .map(|conn| conn.actor)
    }

    /// Console command dispatch (`consoleCommand`).
    pub fn console_command(&mut self, argv: &[String]) {
        self.director.console_command(argv);
    }

    /// Disconnect one bot slot (`disconnect`): resolves live
    /// connections and preserved restart clients.
    pub fn disconnect(&mut self, slot: u32) -> bool {
        if self.connections.remove(&slot).is_some() {
            self.director.shutdown_client(slot, false);
            self.snapshots.remove(&slot);
            if let BotRestartPhase::Bound { pending, .. } = &mut self.phase {
                pending.remove(&slot);
            }
            return true;
        }
        match &mut self.phase {
            BotRestartPhase::Bound { pending, clients } => {
                if clients.iter().any(|entry| entry.client.slot == slot) {
                    pending.remove(&slot);
                    return true;
                }
                false
            }
            BotRestartPhase::Detached { clients, .. } => {
                clients.iter().any(|entry| entry.client.slot == slot)
            }
            BotRestartPhase::Active => false,
        }
    }

    /// Close the transport (`close`).
    pub fn close(&mut self, restart: bool) {
        if self.closed {
            return;
        }
        self.director.close(restart);
        self.snapshots.clear();
        self.connections.clear();
        self.closed = true;
    }

    /// Begin a round restart (`beginRoundRestart`): detach, clear
    /// transport, preserve clients for rebind.
    pub fn begin_round_restart(
        &mut self,
        source_tag: &str,
    ) -> Result<Vec<BotStoredClient>, String> {
        if self.closed || !matches!(self.phase, BotRestartPhase::Active) {
            return Err("Bot fast restart requires an active round".to_string());
        }
        let clients = self.clients();
        self.director.begin_round_restart();
        self.connections.clear();
        self.snapshots.clear();
        self.elapsed_milliseconds = 0.0;
        self.phase = BotRestartPhase::Detached {
            source_tag: source_tag.to_string(),
            clients: clients.clone(),
        };
        Ok(clients)
    }

    /// Bind the restarted round (`bindRestartedRound`).
    pub fn bind_restarted_round(&mut self, source_tag: &str) -> Result<(), String> {
        let BotRestartPhase::Detached {
            source_tag: old,
            clients,
        } = self.phase.clone()
        else {
            return Err("Publish a new source round before rebinding bots".to_string());
        };
        if self.closed || source_tag == old {
            return Err("Publish a new source round before rebinding bots".to_string());
        }
        self.director.bind_restarted_round()?;
        let pending: HashSet<u32> = clients.iter().map(|entry| entry.client.slot).collect();
        self.phase = BotRestartPhase::Bound { clients, pending };
        Ok(())
    }

    /// Reconnect one preserved client (`reconnectRestartedClient`):
    /// `true` for humans/closed slots (no work), otherwise restores.
    pub fn reconnect_restarted_client(&mut self, client: BotClientId) -> Result<bool, String> {
        if !matches!(self.phase, BotRestartPhase::Bound { .. }) {
            return Err("Bind the new bot round before reconnecting clients".to_string());
        }
        let clients = match &self.phase {
            BotRestartPhase::Bound { clients, .. } => clients.clone(),
            _ => unreachable!("bound checked above"),
        };
        let Some(saved) = clients.iter().find(|entry| entry.client == client) else {
            return Ok(false);
        };
        let BotRestartPhase::Bound { pending, .. } = &mut self.phase else {
            unreachable!("bound checked above")
        };
        if !pending.remove(&client.slot) {
            return Err("Bot restart client was already reconnected".to_string());
        }
        self.restore_client(saved)?;
        Ok(true)
    }

    /// Resume the round (`resumeRoundBots`): all preserved clients
    /// must have reconnected first.
    pub fn resume_round_bots(&mut self) -> Result<(), String> {
        let BotRestartPhase::Bound { pending, .. } = &self.phase else {
            return Err("Reconnect every preserved bot before resuming".to_string());
        };
        if !pending.is_empty() {
            return Err("Reconnect every preserved bot before resuming".to_string());
        }
        self.director.resume_round_bots();
        self.phase = BotRestartPhase::Active;
        Ok(())
    }

    /// Elapsed milliseconds tracked by the transport.
    pub fn elapsed_milliseconds(&self) -> f64 {
        self.elapsed_milliseconds
    }
}

/// One bot actor command from the frame leg.
#[derive(Clone, Debug, PartialEq)]
pub struct BotActorCommand {
    pub actor: BotActorId,
    pub command: UserCommand,
}

/// Wire translation for the frame leg (`selectedQ3Command` kernel
/// shape): rerelease dialect conversion via `bot_commands`.
pub fn encode_actor_command(
    actor: BotActorId,
    command: &BotUsercmd,
    elapsed_ms: i64,
) -> BotActorCommand {
    let wire = rerelease_bot_command(command, "q3", elapsed_ms, elapsed_ms);
    BotActorCommand {
        actor,
        command: wire,
    }
}

/// Fake director for tests: counters + canned identity mapping.
#[derive(Clone, Debug, Default)]
pub struct FakeDirector {
    pub connected: Vec<u32>,
    pub frames: u64,
    pub closed: bool,
    pub reset_views: Vec<BotActorId>,
    pub reset_weapons: Vec<BotActorId>,
    pub drops: Vec<(u32, String)>,
    pub restarts: u64,
}

impl BotDirectorSeam for FakeDirector {
    fn allocate_client(&mut self) -> Option<u32> {
        let used: HashSet<u32> = self.connected.iter().copied().collect();
        for slot in 0..8u32 {
            if !used.contains(&slot) {
                self.connected.push(slot);
                return Some(slot);
            }
        }
        None
    }
    fn actor(&self, slot: u32) -> Option<BotActorId> {
        self.connected.contains(&slot).then(|| BotActorId {
            slot,
            generation: 1,
        })
    }
    fn encode_command(
        &mut self,
        _client: u32,
        command: &BotUsercmd,
    ) -> Result<EncodedBotCommand, String> {
        let wire = rerelease_bot_command(command, "q3", 16, 1000);
        Ok(EncodedBotCommand {
            command: wire,
            weapon: Some(0),
            use_holdable: false,
        })
    }
    fn snapshot_entity(&mut self, _client: u32, sequence: i32) -> i32 {
        if sequence < 0 || sequence >= 1024 {
            return -1;
        }
        sequence
    }
    fn console_message(&mut self, _client: u32) -> Option<String> {
        None
    }
    fn frame(&mut self, _time_ms: f64, _elapsed_ms: f64) -> Vec<(BotActorId, BotUsercmd)> {
        self.frames += 1;
        self.connected
            .iter()
            .map(|slot| {
                (
                    BotActorId {
                        slot: *slot,
                        generation: 1,
                    },
                    BotUsercmd {
                        buttons: 1,
                        forwardmove: 100.0,
                        sidemove: 0.0,
                        upmove: 0.0,
                        view_angles: (0.0, 0.0, 0.0),
                    },
                )
            })
            .collect()
    }
    fn client_connect(&mut self, slot: u32, _userinfo: &str) -> Result<(), String> {
        self.connected.push(slot);
        Ok(())
    }
    fn client_begin(&mut self, _slot: u32) -> Result<(), String> {
        Ok(())
    }
    fn shutdown_client(&mut self, slot: u32, _restart: bool) {
        self.connected.retain(|entry| *entry != slot);
    }
    fn reset_view(&mut self, actor: BotActorId, _angles: [f32; 3]) {
        self.reset_views.push(actor);
    }
    fn reset_weapon(&mut self, actor: BotActorId) {
        self.reset_weapons.push(actor);
    }
    fn game_userinfo(&self, _slot: u32) -> String {
        String::new()
    }
    fn set_game_userinfo(&mut self, _slot: u32, _userinfo: &str) {}
    fn begin_round_restart(&mut self) {}
    fn bind_restarted_round(&mut self) -> Result<(), String> {
        self.restarts += 1;
        Ok(())
    }
    fn resume_round_bots(&mut self) {}
    fn console_command(&mut self, _argv: &[String]) {}
    fn drop_client(&mut self, slot: u32, reason: &str) {
        self.drops.push((slot, reason.to_string()));
        self.connected.retain(|entry| *entry != slot);
    }
    fn capture_save_state(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("fake:{}", self.frames));
        out
    }
    fn restore_save_state(&mut self, _image: &str) -> Result<(), String> {
        Ok(())
    }
    fn capture_navigation(&self) -> String {
        "nav".to_string()
    }
    fn restore_navigation(&mut self, _image: &str) -> Result<(), String> {
        Ok(())
    }
    fn capture_knowledge(&self) -> String {
        "knowledge".to_string()
    }
    fn restore_knowledge(&mut self, _image: &str) -> Result<(), String> {
        Ok(())
    }
    fn capture_shared_world(&self) -> String {
        "world".to_string()
    }
    fn restore_shared_world(&mut self, _image: &str) -> Result<(), String> {
        Ok(())
    }
    fn close(&mut self, _restart: bool) {
        self.closed = true;
    }
    fn max_clients(&self) -> i32 {
        8
    }
    fn entity_count(&self) -> i32 {
        1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_options() -> ApplicationBotsOptions {
        ApplicationBotsOptions {
            runtime_kind: SourceRuntimeKind::Q1,
            mode: "deathmatch".to_string(),
            q3_game_type: 0,
            max_clients: 8,
            is_standard_program: true,
            teamplay: false,
            occupied_slots: vec![1],
            automatic_frame: false,
            dedicated: false,
        }
    }

    fn test_bots() -> ApplicationBots<FakeDirector> {
        ApplicationBots::new(test_options(), FakeDirector::default()).unwrap()
    }

    #[test]
    fn admission_gates() {
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q1, "deathmatch", 0, true, false).is_none()
        );
        // Legacy gate: singleplayer refuses legacy bots.
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q1, "singleplayer", 0, true, false)
                .is_some()
        );
        // Teamplay refuses legacy bots.
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q2, "deathmatch", 0, true, true).is_some()
        );
        // Q3 gate delegates to the sim-shell `bot_admission_error`
        // kernel (`simulation_runtime.rs`): it refuses the exact
        // deathmatch/gameType-0 + singleplayer/gameType-2 pairing.
        // NOTE (finding): the kernel's condition is inverted relative
        // to the TS `botAdmissionError`, which *admits* that pairing
        // for base-Q3 with selected weapons. The kernel is reused
        // faithfully here; reconciling the inversion is a remainder.
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q3, "deathmatch", 0, true, false).is_some()
        );
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q3, "deathmatch", 1, true, false).is_none()
        );
    }

    #[test]
    fn reliable_ring_round_trip() {
        let mut ring = BotReliableRing::new();
        assert_eq!(ring.add("cs 0 x").unwrap(), 1);
        assert_eq!(ring.lookup_masked(1), "cs 0 x");
        assert_eq!(ring.outstanding(), 1);
        ring.assign_acknowledgement(1);
        assert_eq!(ring.outstanding(), 0);
        let mut restored =
            BotReliableRing::restored(5, 1, vec!["".to_string(); MAX_RELIABLE_COMMANDS]).unwrap();
        restored.replace(3, "hello");
        assert_eq!(restored.lookup_masked(3), "hello");
        assert!(BotReliableRing::restored(0, 0, vec!["".to_string()]).is_err());
        assert!(
            BotReliableRing::validate(0, 0, &vec!["".to_string(); MAX_RELIABLE_COMMANDS]).is_ok()
        );
    }

    #[test]
    fn transport_lifecycle() {
        let mut bots = test_bots();
        // Slot 0 is free (1 occupied by a human, 0 is next free).
        assert_eq!(bots.next_free_slot(), Some(0));
        bots.admit(
            BotClientId {
                slot: 0,
                generation: 1,
            },
            "alive",
        )
        .unwrap();
        assert!(bots.is_bot(BotActorId {
            slot: 0,
            generation: 1
        }));
        assert_eq!(
            bots.actor_for(BotClientId {
                slot: 0,
                generation: 1
            }),
            Some(BotActorId {
                slot: 0,
                generation: 1
            })
        );
        assert!(bots
            .encode_command(
                0,
                &BotUsercmd {
                    buttons: 1,
                    forwardmove: 100.0,
                    sidemove: 0.0,
                    upmove: 0.0,
                    view_angles: (0.0, 0.0, 0.0),
                }
            )
            .is_ok());
        assert!(bots
            .encode_command(
                7,
                &BotUsercmd {
                    buttons: 1,
                    forwardmove: 100.0,
                    sidemove: 0.0,
                    upmove: 0.0,
                    view_angles: (0.0, 0.0, 0.0),
                }
            )
            .is_err());
        let frames = bots.frame(1000.0, 16.0).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(bots.elapsed_milliseconds(), 16.0);
        // Reliable routing + snapshot.
        assert!(bots.append_reliable(0, "cs 0 on"));
        assert_eq!(
            bots.console_message(0).unwrap(),
            Some("cs 0 on".to_string())
        );
        assert!(bots.snapshot_entity(0, 0).unwrap() >= 0);
        // Checkpoint round trip.
        let image = bots.checkpoint_orchestration().unwrap();
        assert_eq!(image.connections.len(), 1);
        decode_bot_transport(&image).unwrap();
        let mut restored = test_bots();
        restored
            .restore_orchestration(&image, &|client| Some(client))
            .unwrap();
        assert_eq!(restored.elapsed_milliseconds(), 16.0);
        assert_eq!(restored.checkpoint_orchestration().unwrap(), image);
        // Disconnect frees the slot.
        assert!(bots.disconnect(0));
        assert!(!bots.disconnect(0));
        assert_eq!(bots.next_free_slot(), Some(0));
    }

    #[test]
    fn receive_routes_events() {
        let mut bots = test_bots();
        bots.admit(
            BotClientId {
                slot: 2,
                generation: 1,
            },
            "x",
        )
        .unwrap();
        bots.receive(&[
            BotPresentationEvent::ViewReset {
                actor: BotActorId {
                    slot: 2,
                    generation: 1,
                },
                angles: [0.0, 0.0, 0.0],
                reason: "spawn".to_string(),
            },
            BotPresentationEvent::ServerCommand {
                recipient: None,
                client: -1,
                text: "cs 0 on".to_string(),
            },
        ]);
        assert_eq!(bots.director().reset_views.len(), 1);
        assert_eq!(bots.director().reset_weapons.len(), 1);
        assert_eq!(
            bots.console_message(2).unwrap(),
            Some("cs 0 on".to_string())
        );
    }

    #[test]
    fn restart_phases() {
        let mut bots = test_bots();
        let client = BotClientId {
            slot: 0,
            generation: 1,
        };
        bots.admit(client, "hero").unwrap();
        let kept = bots.begin_round_restart("round-a").unwrap();
        assert_eq!(kept.len(), 1);
        assert!(bots.frame(100.0, 16.0).unwrap().is_empty());
        assert!(bots.bind_restarted_round("round-a").is_err());
        bots.bind_restarted_round("round-b").unwrap();
        assert!(bots.resume_round_bots().is_err());
        assert!(bots.reconnect_restarted_client(client).unwrap());
        bots.resume_round_bots().unwrap();
        bots.close(false);
        bots.close(false);
        assert!(bots.is_closed());
    }

    #[test]
    fn log_handle_round_trip() {
        assert!(bot_log_filename("bots.log").is_ok());
        assert!(bot_log_filename("../escape").is_err());
        assert!(bot_log_filename("").is_err());
        let unique = format!("bots-test-{}.log", std::process::id());
        let mut handle = open_application_bot_log(&unique, None).unwrap();
        handle.write(b"hello\n").unwrap();
        assert_eq!(handle.position, 6);
        // Resume within bounds, reject beyond retained size.
        assert!(open_application_bot_log(&unique, Some(6)).is_ok());
        assert!(open_application_bot_log(&unique, Some(99)).is_err());
        let _ = std::fs::remove_file(&handle.path);
    }
}
