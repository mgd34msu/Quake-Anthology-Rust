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
//! production wiring is [`SourceDirectorBinding`], which owns a real
//! `quake-bots` `SourceBotDirector`, a live `GameAi`, and a
//! [`BotWorldHost`](crate::bot_world_host::BotWorldHost), and drives
//! every seam method (allocate / actor / encode / snapshot / frame /
//! lifecycle / userinfo / reset / restart / console / drop /
//! checkpoint / close) for real: admission publishes a `GameAi` bot
//! state (library goal/weapon/chat handles, host connection),
//! `frame` runs `SourceBotDirector::frame_with_ai` over the world
//! host (goal selection, AAS routing, combat, `botUpdateInput`
//! emission) and issues the recorded inputs as transport commands.
//! The in-file [`FakeDirector`] exercises the same transport in tests
//! without the brain.
//!
//! `createSharedBotWorld` is [`crate::bots_sim::SharedBotWorld`];
//! the world checkpoint/restore hooks ride the seam as opaque images.
//!
//! [`SimulationBotServices`] ports the TS stable router (attach /
//! detach lifetimes, `automaticFrame`-gated `frame`, `navigation`
//! distance, `tryAddBot` / `tryDisconnectBot`, and the `Q3SourceBots`
//! source facade). The transport ports the live `bots.ts` legs:
//! dedicated source-time selection, shared-world refresh, preserved
//! reliable rings with the `map_restart` reconnect append, closed
//! session-client tracking, atomic orchestration restore, and the
//! full checkpoint restore order. Known remainders: Q3 snapshot
//! visibility still uses admitted-slot ordering instead of
//! `selectApplicationQ3Snapshot` PVS selection, catalog-driven
//! admission (`BotAISetupClient` staging, `addbot` console handling,
//! queued begins) stays behind the binding's direct `GameAi`
//! publication because no catalog/memory owner is retained here,
//! and round rebind runs `GameAi::setup(true)` without `loadMap`
//! (the world host implements no lifecycle host trait yet).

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
/// The TS `basename(filename)` silently strips directories; this
/// port keeps the stricter rejection so a saved log name can never
/// escape the bot directory through `..` components.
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
    // TS `applicationBotLog` creates the directory only for a fresh
    // log; resume opens the retained file `r+` and fails if it (or
    // its directory) is gone.
    if resume_position.is_none() {
        std::fs::create_dir_all(&directory)
            .map_err(|e| format!("Failed to create bot log directory {directory}: {e}"))?;
    }
    let path = format!("{directory}/{name}");
    match resume_position {
        None => {
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .map_err(|e| format!("Failed to open bot log {path}: {e}"))?;
            Ok(BotLogHandle {
                path,
                position: 0,
                closed: false,
            })
        }
        Some(position) => {
            let metadata = std::fs::metadata(&path)
                .map_err(|e| format!("Bot log resume failed {path}: {e}"))?;
            if metadata.len() < position {
                return Err("Saved bot log position exceeds retained file".to_string());
            }
            Ok(BotLogHandle {
                path,
                position,
                closed: false,
            })
        }
    }
}

/// Resume the application bot log at a checkpointed position (TS
/// `resumeApplicationBotLog`).
pub fn resume_application_bot_log(filename: &str, position: u64) -> Result<BotLogHandle, String> {
    open_application_bot_log(filename, Some(position))
}

/// Handle to the application bot log file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotLogHandle {
    pub path: String,
    pub position: u64,
    pub closed: bool,
}

impl BotLogHandle {
    /// Saved stream position (TS stream `checkpoint()`).
    pub fn checkpoint(&self) -> u64 {
        self.position
    }

    /// Flush leg: writes are synchronous and already visible, so
    /// this only fails once closed (TS `flush` always succeeds).
    pub fn flush(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Bot log is closed".to_string());
        }
        Ok(())
    }

    /// Close the stream (TS stream `close`); a second close fails
    /// like `closeSync` on a closed descriptor.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Bot log is closed".to_string());
        }
        self.closed = true;
        Ok(())
    }

    /// Append bytes at the checkpoint position (sync write, visible
    /// to any reader immediately like the TS `writeSync` leg).
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.closed {
            return Err("Bot log is closed".to_string());
        }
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
            // Advance per chunk like the TS `writeSync` loop, so a
            // failed tail keeps the bytes already written.
            self.position += written as u64;
        }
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
    if matches!(kind, SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm) {
        return None;
    }
    // Legacy Q1/Q2 gate (`legacyBotAdmissionError`): deathmatch
    // only; Q1 additionally requires the `id1` program with
    // teamplay off, Q2 only the standard match selection.
    let legacy_refused = mode != "deathmatch"
        || match kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => {
                !is_standard_program || teamplay
            }
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => !is_standard_program,
            _ => !is_standard_program || teamplay,
        };
    if legacy_refused {
        return Some("Team and campaign bots require mounted native bot definitions".to_string());
    }
    None
}

/// Validate a restored knowledge weapon handle (TS restore leg in
/// `restoreCheckpoint`): safe integers in `0..=MAX_WEAPON_STATES`.
pub fn validate_knowledge_weapon_handle(handle: i64) -> Result<i64, String> {
    if !(0..=MAX_WEAPON_STATES as i64).contains(&handle) {
        return Err("Saved bot knowledge weapon handle exceeds source capacity".to_string());
    }
    Ok(handle)
}

/// Reliable command ring for one bot client (TS
/// `ServerReliableCommands` + `RestoredBotReliableCommands`): 64
/// masked slots, sequence/acknowledge validation, 1023-char cap,
/// overflow past 64 outstanding.
#[derive(Clone, Debug, PartialEq, Eq)]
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
/// knowledge / shared world) restored by their seams. Knowledge
/// and shared-world images are `None` when the selected source
/// owns no such state, mirroring the TS `| null` legs.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationBotsCheckpoint {
    pub version: u32,
    pub transport: BotTransportCheckpoint,
    pub director: String,
    pub navigation: String,
    pub knowledge: Option<String>,
    pub shared_world: Option<String>,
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
/// `weapon` is the arsenal item id (`Q3_WEAPON_ITEMS` `item`, TS
/// `arsenal.weapon`), `None` when no item maps the selected weapon.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodedBotCommand {
    pub command: UserCommand,
    pub weapon: Option<String>,
    pub use_holdable: bool,
}

/// Seam route outcome for router navigation (TS
/// `navigation.forClient(slot).route(...)` kinds).
#[derive(Clone, Debug, PartialEq)]
pub enum BotRoute {
    Path(Vec<[f32; 3]>),
    Unreachable,
    NoNavigation,
}

/// Router navigation result (TS `SimulationBotServices.navigation`).
#[derive(Clone, Debug, PartialEq)]
pub enum BotNavigationResult {
    Path {
        distance_squared: f64,
        points: Vec<[f32; 3]>,
    },
    NoNavigation,
    Unreachable,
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
    fn capture_knowledge(&self) -> Option<String>;
    fn restore_knowledge(&mut self, image: &str) -> Result<(), String>;
    fn capture_shared_world(&self) -> Option<String>;
    fn restore_shared_world(&mut self, image: &str) -> Result<(), String>;
    fn close(&mut self, restart: bool);
    /// Max client slots the game projection admits.
    fn max_clients(&self) -> i32;
    /// Entity count for snapshot range checks.
    fn entity_count(&self) -> i32;
    /// Q3 source level time in milliseconds, when a native source
    /// clock drives automatic frames (`source.level.time`).
    fn source_level_time_ms(&self) -> Option<f64>;
    /// Refresh the shared observation world before a frame (TS
    /// `shared.refresh()`; native Q3 has no shared world).
    fn refresh_shared_world(&mut self);
    /// Retained-navigation round restart (TS
    /// `navigation.restartRound()` in `bindRestartedRound`).
    fn restart_navigation(&mut self) -> Result<(), String>;
    /// Observation authorities for checkpoint/restore validation
    /// (source ownership records or movement players).
    fn observation_authorities(&self) -> Vec<BotObservationEntry>;
    /// Admit one roster bot for the running match (director
    /// `addMatchBot`).
    fn add_match_bot(&mut self) -> bool;
    /// Source-facade connect (director `connect(client, restart)`).
    fn connect_client_restart(&mut self, slot: u32, restart: bool) -> bool;
    /// Drop a queued begin (director `removeQueuedBegin`).
    fn remove_queued_begin(&mut self, slot: u32);
    /// AAS probe (director `testAas`).
    fn test_aas(&mut self, origin: [f32; 3]);
    /// End-of-match interbreeding (director `interbreedEndMatch`).
    fn interbreed_end_match(&mut self);
    /// Route query for router navigation (`forClient().route()`).
    fn route_points(&mut self, client_slot: u32, start: [f32; 3], goal: [f32; 3]) -> BotRoute;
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

/// Preserved client across a restart (`ApplicationBotClient`):
/// the session client, its live reliable ring, and its userinfo.
/// The ring travels by value so the `map_restart` reconnect append
/// and later restores keep sequence continuity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotStoredClient {
    pub client: BotClientId,
    pub reliable: BotReliableRing,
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

static NEXT_BOT_SERVICE_ID: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

/// Application bot transport service over a [`BotDirectorSeam`].
pub struct ApplicationBots<D: BotDirectorSeam> {
    service_id: u64,
    options: ApplicationBotsOptions,
    director: D,
    connections: HashMap<u32, BotConnection>,
    snapshots: HashMap<u32, Vec<i32>>,
    /// Session clients closed through `disconnect` (TS
    /// `SessionClient.isClosed` after `session.closeClient`).
    closed_clients: HashSet<BotClientId>,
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
            service_id: NEXT_BOT_SERVICE_ID
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            options,
            director,
            connections: HashMap::new(),
            snapshots: HashMap::new(),
            closed_clients: HashSet::new(),
            elapsed_milliseconds: 0.0,
            closed: false,
            phase: BotRestartPhase::Active,
        })
    }

    /// Construct from a decoded checkpoint (TS constructor
    /// `restore` leg): full owner restore before any admission.
    pub fn new_restored(
        options: ApplicationBotsOptions,
        director: D,
        image: &ApplicationBotsCheckpoint,
        resolve_client: &dyn Fn(BotClientId) -> Option<BotClientId>,
    ) -> Result<Self, String> {
        let mut bots = Self::new(options, director)?;
        if let Err(error) = bots.restore_checkpoint(image, resolve_client) {
            bots.close(false);
            return Err(error);
        }
        Ok(bots)
    }

    /// Admit preserved clients after load (TS constructor
    /// `clients` leg: `director.load(...)` then `restoreClient`
    /// per preserved client; the seam director loads inside its
    /// own binding construction).
    pub fn restore_preserved_clients(
        &mut self,
        clients: &[BotStoredClient],
    ) -> Result<(), String> {
        for stored in clients {
            self.restore_client(stored)?;
        }
        Ok(())
    }

    /// Stable identity for router attach/detach lifetime checks.
    pub fn service_id(&self) -> u64 {
        self.service_id
    }

    pub fn options(&self) -> &ApplicationBotsOptions {
        &self.options
    }

    /// Whether a native Q3 source drives this transport (TS
    /// `source !== null`).
    pub fn has_q3_source(&self) -> bool {
        matches!(
            self.options.runtime_kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        )
    }

    /// Whether `client` was closed through `disconnect`.
    pub fn is_client_closed(&self, client: BotClientId) -> bool {
        self.closed_clients.contains(&client)
    }

    /// Client bound to a bot actor, when connected.
    pub fn client_for_actor(&self, actor: BotActorId) -> Option<BotClientId> {
        self.connections
            .values()
            .find(|conn| conn.actor == actor)
            .map(|conn| conn.client)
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

    /// Allocate one client slot through the director host (TS
    /// `allocateClient`): the first slot below the game cap with
    /// no movement player, or `None` when full (TS `-1`).
    pub fn allocate_client(&mut self) -> Option<u32> {
        self.director.allocate_client()
    }

    /// Admit one client slot (`prepare` + `restoreClient` admission
    /// leg): connection record, world projection connect/begin.
    pub fn admit(&mut self, client: BotClientId, userinfo: &str) -> Result<(), String> {
        self.admit_with(client, userinfo, BotReliableRing::new())
    }

    fn admit_with(
        &mut self,
        client: BotClientId,
        userinfo: &str,
        reliable: BotReliableRing,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Bot transport is closed".to_string());
        }
        if matches!(self.phase, BotRestartPhase::Detached { .. }) {
            return Err("Bot transport is detached for restart".to_string());
        }
        if self.closed_clients.contains(&client) {
            return Err("Cannot admit a closed bot client".to_string());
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
                reliable,
                userinfo: userinfo.to_string(),
            },
        );
        Ok(())
    }

    /// Restore a preserved client without allocating a new session
    /// client (TS `restoreClient`): the preserved reliable ring
    /// and userinfo (game userinfo fallback) carry over.
    pub fn restore_client(&mut self, stored: &BotStoredClient) -> Result<(), String> {
        let fallback = self.director.game_userinfo(stored.client.slot);
        let userinfo = if stored.userinfo.is_empty() {
            &fallback
        } else {
            &stored.userinfo
        };
        self.admit_with(stored.client, userinfo, stored.reliable.clone())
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

    /// Route presentation events (`receive` leg). View resets
    /// apply only to the shared (legacy) world; server commands
    /// append to every matching preserved or live ring.
    pub fn receive(&mut self, events: &[BotPresentationEvent]) {
        for event in events {
            match event {
                BotPresentationEvent::ViewReset {
                    actor,
                    angles,
                    reason,
                } => {
                    if self.has_q3_source() {
                        continue;
                    }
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
                    let stored = self.clients();
                    for entry in &stored {
                        let slot = entry.client.slot;
                        if *client != -1 && *client as u32 != slot {
                            continue;
                        }
                        if let Some(want) = recipient {
                            if self.actor_for(entry.client) != Some(*want) {
                                continue;
                            }
                        }
                        self.append_reliable(slot, text);
                    }
                }
            }
        }
    }

    /// Append one reliable command (TS `appendReliable`): live
    /// connections first, then preserved restart rings. Overflow
    /// drops and disconnects the client; `false` reports it.
    pub fn append_reliable(&mut self, slot: u32, text: &str) -> bool {
        if self.connections.contains_key(&slot) {
            let appended = self
                .connections
                .get_mut(&slot)
                .map(|conn| conn.reliable.add(text).is_ok())
                .unwrap_or(false);
            if appended {
                return true;
            }
            self.director.drop_client(slot, "Server command overflow");
            self.disconnect(slot);
            return false;
        }
        let overflow = match &mut self.phase {
            BotRestartPhase::Detached { clients, .. } | BotRestartPhase::Bound { clients, .. } => {
                match clients.iter_mut().find(|entry| entry.client.slot == slot) {
                    Some(entry) => entry.reliable.add(text).is_err(),
                    None => return false,
                }
            }
            BotRestartPhase::Active => return false,
        };
        if !overflow {
            return true;
        }
        self.director.drop_client(slot, "Server command overflow");
        self.disconnect(slot);
        false
    }

    /// Frame the director (`frame` leg): clears snapshots,
    /// refreshes the shared world, selects the dedicated source
    /// clock for automatic frames, returns bot actor commands.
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
        self.director.refresh_shared_world();
        let source_time =
            if self.options.automatic_frame && self.has_q3_source() && self.options.dedicated {
                self.director.source_level_time_ms().unwrap_or(time_ms)
            } else {
                time_ms
            };
        let raw = self.director.frame(source_time, elapsed_ms);
        let mut out = Vec::new();
        for (actor, command) in raw {
            out.push((
                actor,
                encode_actor_command(actor, &command, elapsed_ms as i64),
            ));
        }
        Ok(out)
    }

    /// Live bot clients (`clients` leg): live game userinfo and
    /// reliable rings; closed session clients are filtered in
    /// every phase.
    pub fn clients(&self) -> Vec<BotStoredClient> {
        match &self.phase {
            BotRestartPhase::Active => {
                let mut out: Vec<BotStoredClient> = self
                    .connections
                    .values()
                    .filter(|conn| !self.closed_clients.contains(&conn.client))
                    .map(|conn| BotStoredClient {
                        client: conn.client,
                        reliable: conn.reliable.clone(),
                        userinfo: self.director.game_userinfo(conn.client.slot),
                    })
                    .collect();
                out.sort_by_key(|entry| entry.client.slot);
                out
            }
            BotRestartPhase::Detached { clients, .. } | BotRestartPhase::Bound { clients, .. } => {
                clients
                    .iter()
                    .filter(|entry| !self.closed_clients.contains(&entry.client))
                    .cloned()
                    .collect()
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
    /// observation authorities (every observed player, not only
    /// bot connections).
    pub fn checkpoint(&self) -> Result<ApplicationBotsCheckpoint, String> {
        if self.closed {
            return Err("Cannot checkpoint a closed bot transport".to_string());
        }
        let mut observations = self.director.observation_authorities();
        if observations.is_empty() {
            observations = self
                .connections
                .values()
                .map(|conn| BotObservationEntry {
                    number: conn.client.slot as i32,
                    actor: conn.actor,
                })
                .collect();
        }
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

    /// Full checkpoint restore (TS `restoreCheckpoint` order):
    /// shared-world presence, navigation, shared world, transport,
    /// observation authority validation, director, knowledge.
    pub fn restore_checkpoint(
        &mut self,
        image: &ApplicationBotsCheckpoint,
        resolve_client: &dyn Fn(BotClientId) -> Option<BotClientId>,
    ) -> Result<(), String> {
        if image.version != 1 {
            return Err("Invalid bot transport restoration".to_string());
        }
        let has_shared_world = !self.has_q3_source();
        if image.shared_world.is_none() == has_shared_world {
            return Err("Saved bot world projection differs from selected source".to_string());
        }
        self.director.restore_navigation(&image.navigation)?;
        if let Some(shared) = &image.shared_world {
            self.director.restore_shared_world(shared)?;
        }
        self.restore_orchestration(&image.transport, resolve_client)?;
        let mut current: HashMap<i32, BotActorId> = self
            .director
            .observation_authorities()
            .into_iter()
            .map(|entry| (entry.number, entry.actor))
            .collect();
        if current.is_empty() {
            current = self
                .connections
                .values()
                .map(|conn| (conn.client.slot as i32, conn.actor))
                .collect();
        }
        let mut seen: HashSet<i32> = HashSet::new();
        for entry in &image.observations {
            if !seen.insert(entry.number) || (!self.has_q3_source() && entry.number >= 64) {
                return Err("Invalid saved bot observation authority".to_string());
            }
            if !current.is_empty() && current.get(&entry.number) != Some(&entry.actor) {
                return Err(
                    "Saved bot observation authority differs from restored source".to_string(),
                );
            }
        }
        if !current.is_empty() && seen.len() != current.len() {
            return Err("Saved bot observation authority is incomplete".to_string());
        }
        self.director.restore_save_state(&image.director)?;
        let Some(knowledge) = &image.knowledge else {
            return Err("Saved bot arsenal knowledge differs from selected source".to_string());
        };
        self.director.restore_knowledge(knowledge)?;
        Ok(())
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
        // Build replacement state first (TS builds fresh maps and
        // swaps), so a rejected image leaves live state intact.
        let entity_count = self.director.entity_count();
        let mut connections: HashMap<u32, BotConnection> = HashMap::new();
        let mut snapshots: HashMap<u32, Vec<i32>> = HashMap::new();
        let mut seen_actors: HashSet<BotActorId> = HashSet::new();
        for entry in &image.connections {
            let client = resolve_client(entry.client)
                .ok_or_else(|| "Invalid saved bot transport binding".to_string())?;
            if client != entry.client
                || self.closed_clients.contains(&client)
                || !seen_actors.insert(entry.actor)
                || connections.contains_key(&client.slot)
            {
                return Err("Invalid saved bot transport binding".to_string());
            }
            let reliable =
                BotReliableRing::restored(entry.sequence, entry.acknowledge, entry.slots.clone())?;
            connections.insert(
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
            if !connections.contains_key(&snapshot.client)
                || snapshots.contains_key(&snapshot.client)
                || snapshot
                    .entities
                    .iter()
                    .any(|entity| *entity < 0 || *entity >= entity_count)
            {
                return Err("Invalid saved bot entity snapshot".to_string());
            }
            snapshots.insert(snapshot.client, snapshot.entities.clone());
        }
        self.connections = connections;
        self.snapshots = snapshots;
        self.elapsed_milliseconds = image.elapsed_milliseconds;
        Ok(())
    }

    /// `moveToPoint`/`followActor` legs: the application transport
    /// answers `0` (scripted orders live on the rerelease
    /// transport and the director binding, not here).
    pub fn move_to_point(&self, _actor: BotActorId, _point: [f32; 3], _tolerance: f32) -> i32 {
        0
    }

    pub fn follow_actor(&self, _actor: BotActorId, _target: BotActorId) -> i32 {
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

    /// Disconnect one bot slot (`disconnect`): resolves the
    /// session client from the live connection or the preserved
    /// restart list; unknown or already-closed clients return
    /// `false` with no side effects. Legacy worlds shut the
    /// director client down here; native Q3 leaves brain shutdown
    /// to the source facade. The session client closes either way.
    pub fn disconnect(&mut self, slot: u32) -> bool {
        let session_client = match self.connections.get(&slot) {
            Some(conn) => Some(conn.client),
            None => match &self.phase {
                BotRestartPhase::Active => None,
                BotRestartPhase::Detached { clients, .. }
                | BotRestartPhase::Bound { clients, .. } => clients
                    .iter()
                    .find(|entry| entry.client.slot == slot)
                    .map(|entry| entry.client),
            },
        };
        let Some(session_client) = session_client else {
            return false;
        };
        if self.closed_clients.contains(&session_client) {
            return false;
        }
        if self.connections.remove(&slot).is_some() && !self.has_q3_source() {
            self.director.shutdown_client(slot, false);
        }
        self.snapshots.remove(&slot);
        if let BotRestartPhase::Bound { pending, .. } = &mut self.phase {
            pending.remove(&slot);
        }
        self.closed_clients.insert(session_client);
        true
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
    /// transport, preserve clients for rebind. Fast restart is a
    /// native-Q3-only leg in TS.
    pub fn begin_round_restart(
        &mut self,
        source_tag: &str,
    ) -> Result<Vec<BotStoredClient>, String> {
        if self.closed
            || !matches!(self.phase, BotRestartPhase::Active)
            || !self.has_q3_source()
        {
            return Err("Bot fast restart requires an active native Q3 round".to_string());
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
        self.director.restart_navigation()?;
        self.director.bind_restarted_round()?;
        let pending: HashSet<u32> = clients
            .iter()
            .filter(|entry| !self.closed_clients.contains(&entry.client))
            .map(|entry| entry.client.slot)
            .collect();
        self.phase = BotRestartPhase::Bound { clients, pending };
        Ok(())
    }

    /// Reconnect one preserved client (`reconnectRestartedClient`):
    /// humans return `false`; closed preserved clients settle as
    /// `true` with no restore; live clients first receive the
    /// reliable `map_restart` command, then restore.
    pub fn reconnect_restarted_client(&mut self, client: BotClientId) -> Result<bool, String> {
        if self.closed || !matches!(self.phase, BotRestartPhase::Bound { .. }) {
            return Err("Bind the new bot round before reconnecting clients".to_string());
        }
        let clients = match &self.phase {
            BotRestartPhase::Bound { clients, .. } => clients.clone(),
            _ => unreachable!("bound checked above"),
        };
        let Some(saved) = clients.iter().find(|entry| entry.client == client) else {
            return Ok(false);
        };
        if self.closed_clients.contains(&client) {
            if let BotRestartPhase::Bound { pending, .. } = &mut self.phase {
                pending.remove(&client.slot);
            }
            return Ok(true);
        }
        match &self.phase {
            BotRestartPhase::Bound { pending, .. } if pending.contains(&client.slot) => {}
            _ => return Err("Bot restart client was already reconnected".to_string()),
        }
        if !self.append_reliable(saved.client.slot, "map_restart\n") {
            return Ok(true);
        }
        // Re-read the preserved entry so the appended command's
        // ring state is the one restored.
        let saved = match &self.phase {
            BotRestartPhase::Bound { clients, .. } => clients
                .iter()
                .find(|entry| entry.client == client)
                .cloned(),
            _ => None,
        };
        let Some(saved) = saved else {
            return Ok(true);
        };
        self.restore_client(&saved)?;
        if let BotRestartPhase::Bound { pending, .. } = &mut self.phase {
            pending.remove(&client.slot);
        }
        Ok(true)
    }

    /// Resume the round (`resumeRoundBots`): all preserved clients
    /// must have reconnected first.
    pub fn resume_round_bots(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Reconnect every preserved bot before resuming".to_string());
        }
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

/// Stable bot-service router (TS `SimulationBotServices`): source
/// imports are installed before the game and bound before bot
/// admission. Owns at most one transport; `attach` binds a
/// director-bearing transport (source facade live), while
/// `attach_transport` binds a transport without a director (the
/// rerelease lifetime). Detach checks lifetime identity through
/// [`ApplicationBots::service_id`].
pub struct SimulationBotServices<D: BotDirectorSeam> {
    transport: Option<ApplicationBots<D>>,
    has_director: bool,
}

impl<D: BotDirectorSeam> Default for SimulationBotServices<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: BotDirectorSeam> SimulationBotServices<D> {
    pub fn new() -> Self {
        Self {
            transport: None,
            has_director: false,
        }
    }

    pub fn transport(&self) -> Option<&ApplicationBots<D>> {
        self.transport.as_ref()
    }

    pub fn transport_mut(&mut self) -> Option<&mut ApplicationBots<D>> {
        self.transport.as_mut()
    }

    /// Whether a director-bearing transport is bound (source
    /// facade commands require it).
    pub fn has_director(&self) -> bool {
        self.has_director && self.transport.is_some()
    }

    /// Bind a director-bearing transport (TS `attach`).
    pub fn attach(&mut self, transport: ApplicationBots<D>) -> Result<(), String> {
        if self.has_director || self.transport.is_some() {
            return Err("Source bot services already have a director".to_string());
        }
        self.has_director = true;
        self.transport = Some(transport);
        Ok(())
    }

    /// Bind a transport without a director (TS `attachTransport`).
    pub fn attach_transport(&mut self, transport: ApplicationBots<D>) -> Result<(), String> {
        if self.has_director || self.transport.is_some() {
            return Err("Bot transport is already attached".to_string());
        }
        self.transport = Some(transport);
        Ok(())
    }

    /// Unbind a transport-only attachment (TS `detachTransport`).
    pub fn detach_transport(
        &mut self,
        service_id: u64,
    ) -> Result<ApplicationBots<D>, String> {
        if self.has_director
            || self
                .transport
                .as_ref()
                .is_none_or(|transport| transport.service_id() != service_id)
        {
            return Err("Bot transport lifetime differs".to_string());
        }
        Ok(self.transport.take().expect("transport checked above"))
    }

    /// Unbind a director-bearing attachment (TS `detach`).
    pub fn detach(&mut self, service_id: u64) -> Result<ApplicationBots<D>, String> {
        if !self.has_director
            || self
                .transport
                .as_ref()
                .is_none_or(|transport| transport.service_id() != service_id)
        {
            return Err("Cannot detach a different source bot director".to_string());
        }
        self.has_director = false;
        Ok(self.transport.take().expect("transport checked above"))
    }

    fn require_director(&mut self) -> Result<&mut ApplicationBots<D>, String> {
        if !self.has_director {
            return Err("Source bot transport must be attached before bot commands".to_string());
        }
        self.transport
            .as_mut()
            .ok_or_else(|| "Source bot transport must be attached before bot commands".to_string())
    }

    pub fn move_to_point(&self, actor: BotActorId, point: [f32; 3], tolerance: f32) -> i32 {
        self.transport
            .as_ref()
            .map(|transport| transport.move_to_point(actor, point, tolerance))
            .unwrap_or(0)
    }

    pub fn follow_actor(&self, actor: BotActorId, target: BotActorId) -> i32 {
        self.transport
            .as_ref()
            .map(|transport| transport.follow_actor(actor, target))
            .unwrap_or(0)
    }

    pub fn is_bot(&self, actor: BotActorId) -> bool {
        self.transport
            .as_ref()
            .is_some_and(|transport| transport.is_bot(actor))
    }

    /// Admit one roster bot for the running match when a director
    /// is attached (TS `tryAddBot`).
    pub fn try_add_bot(&mut self) -> bool {
        if !self.has_director {
            return false;
        }
        self.transport
            .as_mut()
            .is_some_and(|transport| transport.director_mut().add_match_bot())
    }

    /// Retire one bot through its transport, freeing the session
    /// client slot (TS `tryDisconnectBot`).
    pub fn try_disconnect_bot(&mut self, actor: BotActorId) -> bool {
        let Some(transport) = self.transport.as_mut() else {
            return false;
        };
        for entry in transport.clients() {
            if transport.actor_for(entry.client) == Some(actor) {
                return transport.disconnect(entry.client.slot);
            }
        }
        false
    }

    /// Whether a bot configuration registry is bound (TS
    /// `configuration !== null` while a transport is attached).
    pub fn has_configuration(&self) -> bool {
        self.transport.is_some()
    }

    pub fn checkpoint(&self) -> Option<Result<ApplicationBotsCheckpoint, String>> {
        self.transport
            .as_ref()
            .map(|transport| transport.checkpoint())
    }

    /// Automatic bot frame: only `automaticFrame` transports run
    /// from the simulation loop (TS `frame`).
    pub fn frame(
        &mut self,
        time_ms: f64,
        elapsed_ms: f64,
    ) -> Result<Vec<(BotActorId, BotActorCommand)>, String> {
        let Some(transport) = self.transport.as_mut() else {
            return Ok(Vec::new());
        };
        if !transport.options().automatic_frame {
            return Ok(Vec::new());
        }
        transport.frame(time_ms, elapsed_ms)
    }

    /// Route distance for an actor (TS `navigation`): resolves
    /// the actor's client slot, routes through the seam, and
    /// squares the summed segment lengths.
    pub fn navigation(
        &mut self,
        actor: BotActorId,
        start: [f32; 3],
        goal: [f32; 3],
    ) -> BotNavigationResult {
        let Some(transport) = self.transport.as_mut() else {
            return BotNavigationResult::NoNavigation;
        };
        let Some(client) = transport.client_for_actor(actor) else {
            return BotNavigationResult::NoNavigation;
        };
        match transport.director_mut().route_points(client.slot, start, goal) {
            BotRoute::NoNavigation => BotNavigationResult::NoNavigation,
            BotRoute::Unreachable => BotNavigationResult::Unreachable,
            BotRoute::Path(points) => {
                let mut distance = 0.0f64;
                let mut previous: Option<[f32; 3]> = None;
                for current in &points {
                    if let Some(previous) = previous {
                        let dx = (current[0] - previous[0]) as f64;
                        let dy = (current[1] - previous[1]) as f64;
                        let dz = (current[2] - previous[2]) as f64;
                        distance += (dx * dx + dy * dy + dz * dz).sqrt();
                    }
                    previous = Some(*current);
                }
                BotNavigationResult::Path {
                    distance_squared: distance * distance,
                    points,
                }
            }
        }
    }

    // -- `Q3SourceBots` source facade (`source` in TS) ----------

    /// Source connect (requires an attached director).
    pub fn source_connect(&mut self, slot: u32, restart: bool) -> Result<bool, String> {
        let transport = self.require_director()?;
        Ok(transport.director_mut().connect_client_restart(slot, restart))
    }

    /// Source per-client shutdown (requires an attached director).
    pub fn source_shutdown_client(&mut self, slot: u32, restart: bool) -> Result<(), String> {
        let transport = self.require_director()?;
        transport.director_mut().shutdown_client(slot, restart);
        Ok(())
    }

    /// Drop a queued begin when a director is attached.
    pub fn source_remove_queued_begin(&mut self, slot: u32) {
        if self.has_director {
            if let Some(transport) = self.transport.as_mut() {
                transport.director_mut().remove_queued_begin(slot);
            }
        }
    }

    /// AAS probe when a director is attached.
    pub fn source_test_aas(&mut self, origin: [f32; 3]) {
        if self.has_director {
            if let Some(transport) = self.transport.as_mut() {
                transport.director_mut().test_aas(origin);
            }
        }
    }

    /// End-of-match interbreeding when a director is attached.
    pub fn source_interbreed_end_match(&mut self) {
        if self.has_director {
            if let Some(transport) = self.transport.as_mut() {
                transport.director_mut().interbreed_end_match();
            }
        }
    }

    /// Source console command (requires an attached director).
    pub fn source_console_command(&mut self, argv: &[String]) -> Result<(), String> {
        let transport = self.require_director()?;
        transport.console_command(argv);
        Ok(())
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
    pub userinfos: HashMap<u32, String>,
    pub level_time_ms: Option<f64>,
    pub refreshes: u64,
    pub interbreeds: u64,
    pub aas_tests: Vec<[f32; 3]>,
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
            weapon: None,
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
    fn client_connect(&mut self, slot: u32, userinfo: &str) -> Result<(), String> {
        self.connected.push(slot);
        self.userinfos.insert(slot, userinfo.to_string());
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
    fn game_userinfo(&self, slot: u32) -> String {
        self.userinfos.get(&slot).cloned().unwrap_or_default()
    }
    fn set_game_userinfo(&mut self, slot: u32, userinfo: &str) {
        self.userinfos.insert(slot, userinfo.to_string());
    }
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
    fn capture_knowledge(&self) -> Option<String> {
        Some("knowledge".to_string())
    }
    fn restore_knowledge(&mut self, _image: &str) -> Result<(), String> {
        Ok(())
    }
    fn capture_shared_world(&self) -> Option<String> {
        Some("world".to_string())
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
    fn source_level_time_ms(&self) -> Option<f64> {
        self.level_time_ms
    }
    fn refresh_shared_world(&mut self) {
        self.refreshes += 1;
    }
    fn restart_navigation(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn observation_authorities(&self) -> Vec<BotObservationEntry> {
        self.connected
            .iter()
            .map(|slot| BotObservationEntry {
                number: *slot as i32,
                actor: BotActorId {
                    slot: *slot,
                    generation: 1,
                },
            })
            .collect()
    }
    fn add_match_bot(&mut self) -> bool {
        self.allocate_client().is_some()
    }
    fn connect_client_restart(&mut self, slot: u32, _restart: bool) -> bool {
        let userinfo = self.game_userinfo(slot);
        self.client_connect(slot, &userinfo).is_ok()
    }
    fn remove_queued_begin(&mut self, _slot: u32) {}
    fn test_aas(&mut self, origin: [f32; 3]) {
        self.aas_tests.push(origin);
    }
    fn interbreed_end_match(&mut self) {
        self.interbreeds += 1;
    }
    fn route_points(&mut self, _slot: u32, _start: [f32; 3], _goal: [f32; 3]) -> BotRoute {
        BotRoute::NoNavigation
    }
}

// ---------------------------------------------------------------------------
// Production binding: `BotDirectorSeam` over `quake-bots`
// `SourceBotDirector` (`bots.ts` `ApplicationBots` + `director.ts`
// `SourceBotDirector`).
// ---------------------------------------------------------------------------

use quake_bots::behavior::director::{DirectorHost, DirectorOptions, DirectorRound, SourceBotDirector};
use quake_contracts::identity::{IdentityOwner, OwnedActor};
use quake_contracts::protocol::UserCommand as ProtocolUserCommand;
use quake_contracts::session::ActorCommand;
use quake_contracts::session::SavedActorId;

use std::cell::RefCell;
use std::rc::Rc;

/// Transport-side state owned by the production binding and shared
/// with the director host closures (allocate / actor / encode /
/// snapshot / console / point-contents / generation).
struct BindingInner {
    max_clients: i32,
    entity_count: i32,
    occupied: HashSet<u32>,
    allocated: HashSet<u32>,
    actors: HashMap<u32, OwnedActor>,
    userinfos: HashMap<u32, String>,
    snapshots: HashMap<u32, Vec<i32>>,
    elapsed_ms: f64,
    closed: bool,
    frames: u64,
    resets_view: Vec<(BotActorId, [f32; 3])>,
    resets_weapon: Vec<BotActorId>,
    drops: Vec<(u32, String)>,
    console_argv: Vec<Vec<String>>,
    phase: String,
    navigation_image: String,
    knowledge_image: String,
    shared_world_image: Option<String>,
    source_level_ms: Option<f64>,
    delta_angles: HashMap<u32, [i32; 3]>,
    profile_q3: HashMap<u32, bool>,
}

/// Production [`BotDirectorSeam`] binding: a real
/// [`SourceBotDirector`] (admission-ordered output ring,
/// orchestration checkpoint/restore) composed with a live
/// `quake-bots` [`GameAi`] brain and the game-side
/// [`BotWorldHost`](crate::bot_world_host::BotWorldHost) (BSP traces
/// over `quake-world` hulls, AAS goal/routing queries, per-client
/// player mirrors). Admission (`client_connect`) publishes a
/// `GameAi` bot state with real library handles and connects the
/// world host; `frame` dispatches
/// `SourceBotDirector::frame_with_ai` (per-bot deathmatch think:
/// goal selection, route search, combat, then `botUpdateInput`
/// emission through the host) and issues every recorded input as a
/// transport [`BotUsercmd`]. The shared [`BindingInner`] keeps the
/// transport-side maps (allocation, actor/userinfo lifecycle,
/// snapshot ordering, resets, drops, console capture, round phases,
/// opaque owner images); `snapshot`/`point_contents` serve the
/// director host closures the orchestration layer reads.
///
/// The director round closures stay empty on purpose: the TS
/// `createRound` setup/loadMap/startFrame group is the `GameAi`
/// itself here, driven directly through `frame_with_ai` instead of
/// through `DirectorRound::start_frame`, so a frame thinks exactly
/// once. `GameAi::setup` runs at construction over the binding's
/// library (see [`Self::with_library_files`]); when the mounted
/// library configs fail to initialize, `frame` falls back to the
/// think+emit tail (`GameAi::ai` + `emit_connected_inputs`) so input
/// issuance never depends on the library cadence leg.
pub struct SourceDirectorBinding {
    director: SourceBotDirector,
    ai: quake_bots::behavior::q3::ai_main::GameAi,
    host: crate::bot_world_host::BotWorldHost,
    library_ready: bool,
    inner: Rc<RefCell<BindingInner>>,
    owner: IdentityOwner,
}

/// Protocol user command to bot user command
/// (`rerelease_bot_command` inverse, TS `selectedQ3Command`
/// leg): Q3 byte moves are expanded to source velocity units
/// (`* 320 / 127`) so the transport `encode_actor_command` Q3
/// re-scale round-trips; every other dialect keeps its velocity
/// units and its angle words/shorts become degrees.
fn protocol_to_bot_usercmd(command: &ProtocolUserCommand) -> BotUsercmd {
    match command {
        ProtocolUserCommand::Q1Netquake(q1) => BotUsercmd {
            buttons: q1.buttons as i64,
            forwardmove: q1.forward_move,
            sidemove: q1.side_move,
            upmove: q1.up_move,
            view_angles: (q1.view_angles.x as f64, q1.view_angles.y as f64, q1.view_angles.z as f64),
        },
        ProtocolUserCommand::Q1Quakeworld(qw) => BotUsercmd {
            buttons: qw.buttons as i64,
            forwardmove: qw.forward_move,
            sidemove: qw.side_move,
            upmove: qw.up_move,
            view_angles: (qw.angles.x as f64, qw.angles.y as f64, qw.angles.z as f64),
        },
        ProtocolUserCommand::Q2Classic(q2) => {
            let degrees = |word: i32| word as f64 * 360.0 / 65536.0;
            BotUsercmd {
                buttons: q2.buttons as i64,
                forwardmove: q2.forward_move,
                sidemove: q2.side_move,
                upmove: q2.up_move,
                view_angles: (
                    degrees(q2.angle_shorts[0]),
                    degrees(q2.angle_shorts[1]),
                    degrees(q2.angle_shorts[2]),
                ),
            }
        }
        ProtocolUserCommand::Q2Rerelease(rerelease) => BotUsercmd {
            buttons: rerelease.buttons as i64,
            forwardmove: rerelease.forward_move,
            sidemove: rerelease.side_move,
            upmove: 0.0,
            view_angles: (
                rerelease.angles.x as f64,
                rerelease.angles.y as f64,
                rerelease.angles.z as f64,
            ),
        },
        ProtocolUserCommand::Q3(q3) => {
            let degrees = |word: i32| word as f64 * 360.0 / 65536.0;
            let expand = |byte: f64| byte * 320.0 / 127.0;
            BotUsercmd {
                buttons: q3.buttons as i64,
                forwardmove: expand(q3.forward_move),
                sidemove: expand(q3.right_move),
                upmove: expand(q3.up_move),
                view_angles: (
                    degrees(q3.angle_words[0]),
                    degrees(q3.angle_words[1]),
                    degrees(q3.angle_words[2]),
                ),
            }
        }
    }
}

impl SourceDirectorBinding {
    /// Construct and load the director with the given identity
    /// owner, capacities, occupied human slots, Q3 product tag,
    /// and shared scene for the host point-contents closure. The
    /// `GameAi` library serves empty (valid) configs for the six
    /// library config names and nothing else, so the brain
    /// initializes and frames live with no mounted bot definitions;
    /// callers with real bot files use
    /// [`Self::with_library_files`].
    pub fn new(
        owner: IdentityOwner,
        max_clients: i32,
        entity_count: i32,
        occupied: Vec<u32>,
        product: &'static str,
        scene: &'static dyn quake_contracts::scene_trace::SceneQueries,
    ) -> Self {
        let files: Rc<dyn Fn(&str) -> Option<Vec<u8>>> = Rc::new(|path: &str| {
            const LIBRARY_CONFIGS: [&str; 6] = [
                "weapons.c", "items.c", "syn.c", "rnd.c", "match.c", "rchat.c",
            ];
            if LIBRARY_CONFIGS
                .iter()
                .any(|name| path == *name || path.ends_with(name))
            {
                Some(Vec::new())
            } else {
                None
            }
        });
        Self::with_library_files(owner, max_clients, entity_count, occupied, product, scene, files)
    }

    /// [`Self::new`] with a caller-mounted library file provider
    /// (`weapons.c` / `items.c` / character and weight files) for the
    /// live `GameAi` library.
    pub fn with_library_files(
        owner: IdentityOwner,
        max_clients: i32,
        entity_count: i32,
        occupied: Vec<u32>,
        product: &'static str,
        scene: &'static dyn quake_contracts::scene_trace::SceneQueries,
        library_files: Rc<dyn Fn(&str) -> Option<Vec<u8>>>,
    ) -> Self {
        let inner = Rc::new(RefCell::new(BindingInner {
            max_clients,
            entity_count,
            occupied: occupied.into_iter().collect(),
            allocated: HashSet::new(),
            actors: HashMap::new(),
            userinfos: HashMap::new(),
            snapshots: HashMap::new(),
            elapsed_ms: 0.0,
            closed: false,
            frames: 0,
            resets_view: Vec::new(),
            resets_weapon: Vec::new(),
            drops: Vec::new(),
            console_argv: Vec::new(),
            phase: "active".to_string(),
            navigation_image: String::new(),
            knowledge_image: String::new(),
            shared_world_image: None,
            source_level_ms: None,
            delta_angles: HashMap::new(),
            profile_q3: HashMap::new(),
        }));
        let inner_allocate = inner.clone();
        let inner_actor = inner.clone();
        let inner_snapshot = inner.clone();
        let inner_generation = inner.clone();
        let host = DirectorHost {
            allocate_client: Box::new(move || {
                let mut inner = inner_allocate.borrow_mut();
                for slot in 0..inner.max_clients.max(0) as u32 {
                    if inner.occupied.contains(&slot)
                        || inner.allocated.contains(&slot)
                        || inner.actors.contains_key(&slot)
                    {
                        continue;
                    }
                    inner.allocated.insert(slot);
                    return slot as i32;
                }
                -1
            }),
            actor: Box::new(move |client: i32| {
                inner_actor.borrow().actors.get(&(client as u32)).cloned()
            }),
            encode_command: Box::new(|_client, command| (command.clone(), None)),
            snapshot_entity: Box::new(move |client: i32, sequence: u32| {
                let mut inner = inner_snapshot.borrow_mut();
                if inner.closed {
                    return -1;
                }
                let visible = Self::visible_snapshot(&mut inner, client as u32);
                visible.get(sequence as usize).copied().unwrap_or(-1)
            }),
            console_message: Box::new(|_client| None),
            point_contents: Box::new(move |point: quake_contracts::math::Vec3| {
                crate::bots_sim::bot_point_contents(scene, point)
                    .expect("Bot contents did not use the Q3 decision representation")
            }),
            max_clients: max_clients.max(0) as usize,
            entity_count: entity_count.max(0) as usize,
            product,
            provider: "q3:bot".to_string(),
            entity_generation: Box::new(move |number: i32| {
                let inner = inner_generation.borrow();
                if number >= 0 && (number as usize) < inner.entity_count.max(0) as usize {
                    Some(1)
                } else {
                    None
                }
            }),
        };
        let options = DirectorOptions {
            host,
            library: quake_bots::behavior::q3::library::BotLibrary::new_inert(),
            entities: String::new(),
            restoring: true,
            states: Rc::new(RefCell::new(quake_bots::behavior::q3::ai_context::GameAiContext::new())),
            reset_avoid_reach: Box::new(|_| {}),
        };
        let round = DirectorRound {
            setup: Box::new(|| Ok(())),
            load_map: Box::new(|| Ok(())),
            initialize_bots: Box::new(|_| {}),
            start_frame: Box::new(|_| {}),
        };
        let mut director = SourceBotDirector::new(options, round);
        director.load(false);
        // Live brain + world host (TS `createRound` AI group):
        // `GameAi::setup` registers the bot cvars and initializes the
        // library over the mounted files; the host starts open-space
        // until the sim shell installs a hull/AAS through
        // [`Self::host_mut`].
        let mut ai = quake_bots::behavior::q3::ai_main::GameAi::new();
        ai.context.library = Self::live_library(library_files);
        {
            let cell = ai.context.cvar("sv_maxclients");
            cell.value = max_clients.max(0).to_string();
            cell.integer_value = max_clients.max(0);
        }
        let library_ready = ai.setup(false);
        let mut host = crate::bot_world_host::BotWorldHost::new_open();
        host.set_maxclients(max_clients);
        host.set_missionpack(product == "missionpack");
        Self {
            director,
            ai,
            host,
            library_ready,
            inner,
            owner,
        }
    }

    /// Live `BotLibrary` over the mounted files: deterministic cyclic
    /// random, silent print/client-command legs, no log file (the
    /// application bot log is owned by [`open_application_bot_log`]).
    fn live_library(
        files: Rc<dyn Fn(&str) -> Option<Vec<u8>>>,
    ) -> quake_bots::behavior::q3::library::BotLibrary {
        struct CyclicRandom {
            counter: i64,
        }
        impl quake_bots::behavior::library::weights::BotRandom for CyclicRandom {
            fn next_int(&mut self) -> i64 {
                self.counter = (self.counter + 1) % 32768;
                self.counter
            }
        }
        quake_bots::behavior::q3::library::BotLibrary::new(
            quake_bots::behavior::q3::library::SourceBotLibraryOptions {
                files,
                random: Rc::new(RefCell::new(CyclicRandom { counter: 0 })),
                debug: false,
                print: Rc::new(|_, _| {}),
                client_command: Rc::new(|_, _| {}),
                open_log: Rc::new(|_| Err("application bots keep no library log".to_string())),
                resume_log: None,
            },
        )
    }

    /// The live brain (per-client `BotState`s, clock, library).
    pub fn ai(&self) -> &quake_bots::behavior::q3::ai_main::GameAi {
        &self.ai
    }

    pub fn ai_mut(&mut self) -> &mut quake_bots::behavior::q3::ai_main::GameAi {
        &mut self.ai
    }

    /// The game-side world host (hull/AAS install, entity mirrors).
    pub fn host(&self) -> &crate::bot_world_host::BotWorldHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut crate::bot_world_host::BotWorldHost {
        &mut self.host
    }

    /// Whether `GameAi::setup` initialized the library at
    /// construction. When false, `frame` uses the think+emit tail
    /// instead of the library-cadence `start_frame` dispatch.
    pub fn library_ready(&self) -> bool {
        self.library_ready
    }

    /// Whether `client` currently holds a live (in-use) bot brain.
    pub fn is_live_bot(&self, client: u32) -> bool {
        self.ai
            .context
            .states
            .get(client as usize)
            .is_some_and(|state| state.inuse)
    }

    /// Number of live bot brains (`GameAiContext.numBots`).
    pub fn live_bot_count(&self) -> i32 {
        self.ai.context.num_bots
    }

    /// Feed one bot's live player mirror (origin/viewheight/health)
    /// into the world host; the next think copies it into the brain
    /// state (`AiHost::copy_player_state`).
    pub fn set_bot_origin(
        &mut self,
        client: u32,
        origin: quake_contracts::math::Vec3,
        viewheight: f32,
        health: i32,
    ) {
        self.host
            .upsert_player(client as i32, origin, viewheight, health);
    }

    /// Feed one bot's live velocity into the world host mirror.
    pub fn set_bot_velocity(&mut self, client: u32, velocity: quake_contracts::math::Vec3) {
        self.host.set_player_velocity(client as i32, velocity);
    }

    /// Publish the native source level clock for automatic
    /// dedicated frames (`source.level.time` milliseconds).
    pub fn set_source_level_time_ms(&mut self, milliseconds: Option<f64>) {
        self.inner.borrow_mut().source_level_ms = milliseconds;
    }

    /// Publish one bot's player-state delta-angle words for the
    /// non-Q3 encode leg (`ps.deltaAngles`).
    pub fn set_bot_delta_angles(&mut self, client: u32, words: [i32; 3]) {
        self.inner.borrow_mut().delta_angles.insert(client, words);
    }

    /// Publish whether one bot's movement profile is Q3 (the
    /// encode leg adds delta angles for every other profile).
    pub fn set_bot_profile_q3(&mut self, client: u32, is_q3: bool) {
        self.inner.borrow_mut().profile_q3.insert(client, is_q3);
    }

    /// Scripted move order (`director.requestMoveToPoint`): status
    /// `2` while in progress, `0` when the client holds no live bot
    /// or the point is non-finite. The order lands on the live brain
    /// state, where the world host's goal selection reads it first.
    pub fn move_to_point(&mut self, client: u32, point: quake_contracts::math::Vec3) -> i32 {
        if ![point.x, point.y, point.z].iter().all(|v| v.is_finite()) {
            return 0;
        }
        self.set_live_order(
            client,
            quake_bots::behavior::orders::BotOrder::Point { point },
        )
    }

    /// Scripted follow order (`director.requestFollowEntity`).
    pub fn follow_actor(&mut self, client: u32, entity: i32, generation: i64) -> i32 {
        if entity < 0 || entity as i64 >= self.inner.borrow().entity_count.max(0) as i64 {
            return 0;
        }
        self.set_live_order(
            client,
            quake_bots::behavior::orders::BotOrder::Follow {
                entity: quake_bots::behavior::orders::BotOrderEntity {
                    number: entity,
                    generation,
                },
            },
        )
    }

    fn set_live_order(
        &mut self,
        client: u32,
        order: quake_bots::behavior::orders::BotOrder,
    ) -> i32 {
        use quake_bots::behavior::orders::{bot_order_status, same_bot_order};
        let Some(state) = self.ai.context.states.get_mut(client as usize) else {
            return 0;
        };
        if !state.inuse {
            return 0;
        }
        if let Some(active) = &state.scripted_order {
            if same_bot_order(&active.order, &order) {
                return bot_order_status(state.scripted_order.as_ref());
            }
        }
        state.scripted_order = Some(quake_bots::behavior::orders::BotOrderState {
            order,
            progress: quake_bots::behavior::orders::BotOrderProgress::InProgress,
        });
        2
    }

    /// Clear one bot's scripted order (`director.clearGoal`).
    pub fn clear_goal(&mut self, client: u32) {
        if let Some(state) = self.ai.context.states.get_mut(client as usize) {
            if state.inuse {
                state.scripted_order = None;
            }
        }
    }

    /// Scripted-order status for one bot (`director.goalStatus`).
    pub fn goal_status(&self, client: u32) -> i32 {
        match self.ai.context.states.get(client as usize) {
            Some(state) if state.inuse => {
                quake_bots::behavior::orders::bot_order_status(state.scripted_order.as_ref())
            }
            _ => 0,
        }
    }

    /// Publish (or refresh) the live brain + host connection for
    /// `slot` (`BotAISetupClient` publication tail): library
    /// goal/weapon/move/chat handles, admission settings from the
    /// userinfo, think scheduling, host connect. Re-admission of an
    /// already-live slot (round-restart reconnect) refreshes the
    /// userinfo/host legs without double-counting the bot.
    fn admit_live_bot(&mut self, slot: u32, userinfo: &str) {
        let client = slot as i32;
        let already_live = self.is_live_bot(slot);
        if !already_live {
            let settings = crate::bots_sim::bot_admission_settings(userinfo);
            let gs = self.ai.context.library.goals.alloc_goal_state(client);
            let ws = self.ai.context.library.weapons.allocate_state();
            let cs = self.ai.context.library.chat.allocate();
            let state = self.ai.context.states.acquire(slot as usize);
            state.gs = gs;
            state.ws = ws as i32;
            // The library move-state store is parameterized by a
            // `quake-bots`-private host type, so app admission cannot
            // allocate `ms`; 0 is the library's no-handle value and
            // the world host's movement legs ignore the handle.
            state.ms = 0;
            state.cs = cs as i32;
            state.settings.character_file = settings.character_file;
            state.settings.skill = settings.skill as i32;
            state.settings.team = settings.team;
            state.inuse = true;
            state.client = client;
            state.entity_num = client;
            state.setup_count = 4;
            state.setup = quake_bots::behavior::q3::ai_state::BotSetupProgress::Complete;
            self.ai.context.num_bots += 1;
            self.ai.schedule_think();
        }
        self.host.connect(client, userinfo);
        if !already_live {
            self.host.upsert_player(
                client,
                quake_contracts::math::vec3(0.0, 0.0, 0.0),
                56.0,
                100,
            );
        }
    }

    /// Retire the live brain + host connection for `slot`
    /// (`BotAIShutdownClient` frees): library handles returned,
    /// state cleared, bot count decremented.
    fn retire_live_bot(&mut self, slot: u32) {
        let client = slot as i32;
        self.host.disconnect(client);
        let cells = self
            .ai
            .context
            .states
            .get(slot as usize)
            .filter(|state| state.inuse)
            .map(|state| (state.ms, state.gs, state.cs, state.ws));
        let Some((_ms, gs, cs, ws)) = cells else {
            return;
        };
        // `ms` is never app-allocated (see `admit_live_bot`), so only
        // the goal/chat/weapon handles return to the library here.
        if gs != 0 {
            self.ai.context.library.goals.free_goal_state(gs);
        }
        if cs != 0 {
            self.ai.context.library.chat.free(cs as usize);
        }
        if ws != 0 {
            self.ai.context.library.weapons.free_state(ws as usize);
        }
        if let Some(state) = self.ai.context.states.get_mut(slot as usize) {
            state.clear();
        }
        self.ai.context.num_bots = (self.ai.context.num_bots - 1).max(0);
    }

    fn next_free_slot(inner: &BindingInner) -> Option<u32> {
        for slot in 0..inner.max_clients.max(0) as u32 {
            if inner.occupied.contains(&slot)
                || inner.allocated.contains(&slot)
                || inner.actors.contains_key(&slot)
            {
                continue;
            }
            return Some(slot);
        }
        None
    }

    fn visible_snapshot(inner: &mut BindingInner, client: u32) -> Vec<i32> {
        if let Some(visible) = inner.snapshots.get(&client) {
            return visible.clone();
        }
        let mut visible: Vec<i32> = inner.actors.keys().map(|slot| *slot as i32).collect();
        visible.sort();
        inner.snapshots.insert(client, visible.clone());
        visible
    }
}

impl BotDirectorSeam for SourceDirectorBinding {
    fn allocate_client(&mut self) -> Option<u32> {
        let mut inner = self.inner.borrow_mut();
        let slot = Self::next_free_slot(&inner)?;
        let owned = self
            .owner
            .owned_actor(self.owner.actor(slot, 1), "q3:bot".to_string());
        inner.allocated.insert(slot);
        inner.actors.insert(slot, owned);
        Some(slot)
    }

    fn actor(&self, slot: u32) -> Option<BotActorId> {
        let inner = self.inner.borrow();
        inner.actors.get(&slot).map(|owned| BotActorId {
            slot: owned.id().slot(),
            generation: owned.id().generation(),
        })
    }

    fn encode_command(
        &mut self,
        client: u32,
        command: &BotUsercmd,
    ) -> Result<EncodedBotCommand, String> {
        let (elapsed, delta_words, is_q3_profile) = {
            let inner = self.inner.borrow();
            (
                inner.elapsed_ms,
                inner.delta_angles.get(&client).copied().unwrap_or([0; 3]),
                inner.profile_q3.get(&client).copied().unwrap_or(true),
            )
        };
        let ms = elapsed as i64;
        // Non-Q3 movement profiles add the player-state delta
        // angles in 16-bit angle-word space (TS `encodeCommand`).
        let mut adjusted = *command;
        if !is_q3_profile {
            let word = |degrees: f64| ((degrees * 65536.0 / 360.0).trunc() as i64) & 65535;
            let degrees = |value: i64| value as f64 * 360.0 / 65536.0;
            adjusted.view_angles = (
                degrees((word(command.view_angles.0) + delta_words[0] as i64) & 65535),
                degrees((word(command.view_angles.1) + delta_words[1] as i64) & 65535),
                degrees((word(command.view_angles.2) + delta_words[2] as i64) & 65535),
            );
        }
        let wire = rerelease_bot_command(&adjusted, "q3", ms, ms);
        let use_holdable = (command.buttons & crate::bot_commands::BOT_BUTTON_USE) != 0;
        // The selected weapon rides the live brain state
        // (`state.weaponNum`, chosen by the think's weapon select)
        // and maps through the Q3 weapon-item table.
        let weapon = self
            .ai
            .context
            .states
            .get(client as usize)
            .filter(|state| state.inuse)
            .and_then(|state| quake_content::q3_weapon_items::q3_weapon_item(state.weapon_num))
            .map(|entry| entry.item.to_string());
        Ok(EncodedBotCommand {
            command: wire,
            weapon,
            use_holdable,
        })
    }

    fn snapshot_entity(&mut self, client: u32, sequence: i32) -> i32 {
        if sequence < 0 {
            return -1;
        }
        let mut inner = self.inner.borrow_mut();
        let visible = Self::visible_snapshot(&mut inner, client);
        visible.get(sequence as usize).copied().unwrap_or(-1)
    }

    fn console_message(&mut self, _client: u32) -> Option<String> {
        // Reliable delivery is owned by the transport rings; the
        // director host poll sees no pending messages.
        None
    }

    fn frame(&mut self, time_ms: f64, elapsed_ms: f64) -> Vec<(BotActorId, BotUsercmd)> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.elapsed_ms = elapsed_ms;
            inner.snapshots.clear();
            inner.frames += 1;
        }
        // Live dispatch (TS `director.frame` + `createRound`
        // user-command closure): one `GameAi` think over the world
        // host, then issue every emitted input. The director ring
        // leg (`frame_with_ai`'s drained `ActorCommand`s) carries
        // commands admitted through `admit_bot_command`; the world
        // host records its emissions locally, so those drain here
        // and lift through the Q3 byte->velocity conversion. Either
        // leg alone may be empty on a given frame; together they are
        // the frame's issued inputs, in admission order.
        let milliseconds = time_ms as i32;
        self.host.set_time(time_ms / 1000.0);
        let mut out: Vec<(BotActorId, BotUsercmd)> = Vec::new();
        if self.library_ready {
            let ring: Vec<ActorCommand> =
                self.director
                    .frame_with_ai(&mut self.ai, &mut self.host, milliseconds);
            out.extend(ring.into_iter().map(|command| {
                let actor = BotActorId {
                    slot: command.actor.slot(),
                    generation: command.actor.generation(),
                };
                (actor, protocol_to_bot_usercmd(&command.command))
            }));
        } else {
            // Uninitialized library: `GameAi::start_frame`'s cadence
            // leg would fault, so run its think+emit tail directly
            // (per-bot `ai` for connected brains, then the shared
            // `botUpdateInput` emission).
            let clients: Vec<i32> = (0..self.ai.context.states.slot_count())
                .filter(|index| {
                    self.ai
                        .context
                        .states
                        .get(*index)
                        .is_some_and(|state| state.inuse)
                        && self.host.is_connected(*index as i32)
                })
                .map(|index| index as i32)
                .collect();
            let think_seconds = (elapsed_ms.max(0.0) / 1000.0) as f32 as f64;
            for client in clients {
                self.ai.ai(&mut self.host, client, think_seconds);
            }
            self.ai.emit_connected_inputs(
                &mut self.host,
                milliseconds,
                elapsed_ms.max(0.0) as i32,
            );
        }
        for (client, input) in self.host.drain_sent() {
            if client < 0 {
                continue;
            }
            let Some(actor) = self.actor(client as u32) else {
                continue;
            };
            out.push((actor, crate::bots_sim::input_to_bot_usercmd(&input)));
        }
        out
    }

    fn client_connect(&mut self, slot: u32, userinfo: &str) -> Result<(), String> {
        {
            let mut inner = self.inner.borrow_mut();
            // The brain store holds 128 slots; refuse past it exactly
            // like an out-of-range client instead of faulting inside
            // `BotStateStore::acquire`.
            if slot as i64 >= inner.max_clients.max(0) as i64 || slot >= 128 {
                return Err(format!("Bot client slot {slot} out of range"));
            }
            if !inner.actors.contains_key(&slot) {
                let owned = self
                    .owner
                    .owned_actor(self.owner.actor(slot, 1), "q3:bot".to_string());
                inner.actors.insert(slot, owned);
            }
            inner.allocated.remove(&slot);
            inner.userinfos.insert(slot, userinfo.to_string());
        }
        self.admit_live_bot(slot, userinfo);
        Ok(())
    }

    fn client_begin(&mut self, slot: u32) -> Result<(), String> {
        {
            let inner = self.inner.borrow();
            if slot as i64 >= inner.max_clients.max(0) as i64 {
                return Err(format!("Bot begin slot {slot} out of range"));
            }
            if !inner.actors.contains_key(&slot) {
                return Err("Bot begin has no actual player".to_string());
            }
        }
        if !self.is_live_bot(slot) {
            return Err("Bot begin has no actual player".to_string());
        }
        Ok(())
    }

    fn shutdown_client(&mut self, slot: u32, _restart: bool) {
        self.retire_live_bot(slot);
        let mut inner = self.inner.borrow_mut();
        inner.actors.remove(&slot);
        inner.allocated.remove(&slot);
        inner.userinfos.remove(&slot);
        inner.snapshots.remove(&slot);
    }

    fn reset_view(&mut self, actor: BotActorId, angles: [f32; 3]) {
        self.inner.borrow_mut().resets_view.push((actor, angles));
        if let Some(state) = self.ai.context.states.get_mut(actor.slot as usize) {
            if state.inuse {
                let view = quake_contracts::math::vec3(angles[0], angles[1], angles[2]);
                state.viewangles = view;
                state.ideal_viewangles = view;
            }
        }
    }

    fn reset_weapon(&mut self, actor: BotActorId) {
        self.inner.borrow_mut().resets_weapon.push(actor);
        if let Some(state) = self.ai.context.states.get_mut(actor.slot as usize) {
            if state.inuse {
                state.weapon_num = 0;
            }
        }
    }

    fn game_userinfo(&self, slot: u32) -> String {
        self.inner.borrow().userinfos.get(&slot).cloned().unwrap_or_default()
    }

    fn set_game_userinfo(&mut self, slot: u32, userinfo: &str) {
        self.inner.borrow_mut().userinfos.insert(slot, userinfo.to_string());
        // Keep the world host's deathmatch userinfo mirror in step so
        // the brain reads the same string the transport reports.
        quake_bots::behavior::q3::ai_main::DeathmatchHost::set_userinfo(
            &self.host,
            slot as i32,
            userinfo,
        );
    }

    fn begin_round_restart(&mut self) {
        let mut inner = self.inner.borrow_mut();
        if inner.phase == "active" && !inner.closed {
            inner.phase = "detached".to_string();
        }
    }

    fn bind_restarted_round(&mut self) -> Result<(), String> {
        {
            let inner = self.inner.borrow();
            if inner.closed || inner.phase != "detached" {
                return Err("Detach bot round before rebinding".to_string());
            }
        }
        // TS `director.bindRestartedRound` re-runs `BotAISetup`
        // (restart) and `BotAILoadMap`; the world host has no
        // lifecycle host trait for the load-map leg yet, so only
        // the setup leg runs here.
        if !self.ai.setup(true) {
            return Err("Source bot round initialization failed".to_string());
        }
        self.inner.borrow_mut().phase = "bound".to_string();
        Ok(())
    }

    fn resume_round_bots(&mut self) {
        let mut inner = self.inner.borrow_mut();
        if inner.phase == "bound" {
            inner.phase = "active".to_string();
        }
    }

    fn console_command(&mut self, argv: &[String]) {
        self.inner.borrow_mut().console_argv.push(argv.to_vec());
    }

    fn drop_client(&mut self, slot: u32, reason: &str) {
        self.retire_live_bot(slot);
        let mut inner = self.inner.borrow_mut();
        inner.drops.push((slot, reason.to_string()));
        inner.actors.remove(&slot);
        inner.allocated.remove(&slot);
        inner.userinfos.remove(&slot);
        inner.snapshots.remove(&slot);
    }

    fn capture_save_state(&self) -> String {
        // Director orchestration (command sequences) plus the live
        // brain image (clock + context states), so a restored
        // binding resumes thinking where the checkpoint left off.
        serde_json::json!({
            "director": self.director.checkpoint_orchestration(),
            "ai": self.ai.capture_save_state(),
        })
        .to_string()
    }

    fn restore_save_state(&mut self, image: &str) -> Result<(), String> {
        let value: serde_json::Value =
            serde_json::from_str(image).map_err(|error| format!("Invalid bot director restore image: {error}"))?;
        // Bare director images (pre-live checkpoints) restore as
        // orchestration only; wrapped images restore both owners.
        let (director_image, ai_image) = match value.get("director") {
            Some(director) => (director.clone(), value.get("ai").cloned()),
            None => (value.clone(), None),
        };
        if let Some(ai_image) = &ai_image {
            self.ai.restore_save_state(ai_image)?;
            // Reconnect the world host for every restored brain so
            // the next frame thinks/emits without a fresh admission.
            let userinfos: Vec<(i32, String)> = {
                let inner = self.inner.borrow();
                inner
                    .userinfos
                    .iter()
                    .map(|(slot, userinfo)| (*slot as i32, userinfo.clone()))
                    .collect()
            };
            for index in 0..self.ai.context.states.slot_count() {
                let inuse = self
                    .ai
                    .context
                    .states
                    .get(index)
                    .is_some_and(|state| state.inuse);
                if !inuse {
                    continue;
                }
                let userinfo = userinfos
                    .iter()
                    .find(|(slot, _)| *slot == index as i32)
                    .map(|(_, userinfo)| userinfo.clone())
                    .unwrap_or_default();
                self.host.connect(index as i32, &userinfo);
            }
        }
        let inner = self.inner.clone();
        let resolve = |saved: &SavedActorId| -> Option<OwnedActor> {
            let inner = inner.borrow();
            inner
                .actors
                .get(&saved.slot)
                .filter(|owned| owned.id().generation() == saved.generation)
                .cloned()
        };
        self.director.restore_orchestration(&director_image, &resolve);
        Ok(())
    }

    fn capture_navigation(&self) -> String {
        self.inner.borrow().navigation_image.clone()
    }

    fn restore_navigation(&mut self, image: &str) -> Result<(), String> {
        self.inner.borrow_mut().navigation_image = image.to_string();
        Ok(())
    }

    fn capture_knowledge(&self) -> Option<String> {
        Some(self.inner.borrow().knowledge_image.clone())
    }

    fn restore_knowledge(&mut self, image: &str) -> Result<(), String> {
        self.inner.borrow_mut().knowledge_image = image.to_string();
        Ok(())
    }

    fn capture_shared_world(&self) -> Option<String> {
        self.inner.borrow().shared_world_image.clone()
    }

    fn restore_shared_world(&mut self, image: &str) -> Result<(), String> {
        self.inner.borrow_mut().shared_world_image = Some(image.to_string());
        Ok(())
    }

    fn close(&mut self, _restart: bool) {
        let live: Vec<u32> = (0..self.ai.context.states.slot_count())
            .filter(|index| {
                self.ai
                    .context
                    .states
                    .get(*index)
                    .is_some_and(|state| state.inuse)
            })
            .map(|index| index as u32)
            .collect();
        for slot in live {
            self.retire_live_bot(slot);
        }
        // TS `director.close` shuts the bot library down after the
        // roster; the Rust director has no close leg of its own.
        self.ai.context.library.shutdown();
        let mut inner = self.inner.borrow_mut();
        inner.closed = true;
        inner.actors.clear();
        inner.allocated.clear();
        inner.userinfos.clear();
        inner.snapshots.clear();
    }

    fn max_clients(&self) -> i32 {
        self.inner.borrow().max_clients
    }

    fn entity_count(&self) -> i32 {
        self.inner.borrow().entity_count
    }

    fn source_level_time_ms(&self) -> Option<f64> {
        self.inner.borrow().source_level_ms
    }

    fn refresh_shared_world(&mut self) {
        // Native Q3 binding: no shared observation world to refresh.
    }

    fn restart_navigation(&mut self) -> Result<(), String> {
        // Navigation continuation is an opaque image here; the
        // retained AAS lives in the world host across rounds.
        Ok(())
    }

    fn observation_authorities(&self) -> Vec<BotObservationEntry> {
        let inner = self.inner.borrow();
        let mut out: Vec<BotObservationEntry> = inner
            .actors
            .iter()
            .map(|(slot, owned)| BotObservationEntry {
                number: *slot as i32,
                actor: BotActorId {
                    slot: owned.id().slot(),
                    generation: owned.id().generation(),
                },
            })
            .collect();
        out.sort_by_key(|entry| entry.number);
        out
    }

    fn add_match_bot(&mut self) -> bool {
        // Catalog `addMatchBot` gates on `bot_enable`, then admits
        // a random defined bot. No catalog is retained here, so
        // admission uses the next free slot with a default bot
        // userinfo through the live publication path.
        if self.ai.context.cvar("bot_enable").integer_value == 0
            && self
                .ai
                .context
                .cvars
                .get("bot_enable")
                .is_some_and(|cell| !cell.value.is_empty())
        {
            return false;
        }
        let Some(slot) = self.allocate_client() else {
            return false;
        };
        let userinfo = "\\name\\Bot\\characterfile\\bots/default_c.c\\skill\\4".to_string();
        if self.client_connect(slot, &userinfo).is_err() {
            return false;
        }
        self.client_begin(slot).is_ok()
    }

    fn connect_client_restart(&mut self, slot: u32, _restart: bool) -> bool {
        if self.is_live_bot(slot) {
            return true;
        }
        let userinfo = self.game_userinfo(slot);
        self.client_connect(slot, &userinfo).is_ok()
    }

    fn remove_queued_begin(&mut self, _slot: u32) {
        // Begin queueing lives in the bot catalog, which this
        // binding does not retain; begins are immediate.
    }

    fn test_aas(&mut self, origin: [f32; 3]) {
        quake_bots::behavior::q3::ai_main::bot_test_aas(
            &self.host,
            &mut self.ai.context,
            quake_contracts::math::vec3(origin[0], origin[1], origin[2]),
        );
    }

    fn interbreed_end_match(&mut self) {
        self.ai.interbreed_end_match();
    }

    fn route_points(&mut self, _slot: u32, _start: [f32; 3], _goal: [f32; 3]) -> BotRoute {
        // Per-client AAS route queries have no binding surface
        // yet (the host exposes traces, not route point lists).
        BotRoute::NoNavigation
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
        // Teamplay refuses legacy Q1 bots (Q2 gates only on the
        // standard match selection in `legacyBotAdmissionError`).
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q1, "deathmatch", 0, true, true).is_some()
        );
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q2, "deathmatch", 0, true, true).is_none()
        );
        // Q3 gate delegates to the sim-shell `bot_admission_error`
        // kernel (`simulation_runtime.rs`). TS
        // `src/app/bootstrap/simulation/bots.ts` `botAdmissionError`
        // admits the (deathmatch, g_gametype 0) and (singleplayer,
        // g_gametype 2) pairings for base Q3 with selected weapons;
        // the kernel now mirrors that (previously inverted, refusing
        // the admitted pairing).
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q3, "deathmatch", 0, true, false).is_none()
        );
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q3, "singleplayer", 2, true, false).is_none()
        );
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q3, "deathmatch", 1, true, false).is_some()
        );
        assert!(
            bot_admission_error_for(SourceRuntimeKind::Q3, "singleplayer", 0, true, false).is_some()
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
        // Fast restart is a native-Q3 leg (`beginRoundRestart`).
        let mut bots = ApplicationBots::new(
            ApplicationBotsOptions {
                runtime_kind: SourceRuntimeKind::Q3,
                ..test_options()
            },
            FakeDirector::default(),
        )
        .unwrap();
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

    struct BindingScene;

    impl quake_contracts::scene_trace::SceneQueries for BindingScene {
        fn trace(&self, query: &quake_contracts::scene_trace::TraceQuery) -> quake_contracts::scene_trace::TraceResult {
            quake_contracts::scene_trace::TraceResult::Q3 {
                fields: quake_contracts::scene_trace::TraceFields {
                    fraction: 1.0,
                    end: query.end,
                    start_solid: false,
                    all_solid: false,
                    contact: quake_contracts::scene_trace::TraceContact::None,
                    hit: quake_contracts::scene_trace::TraceHit::None,
                },
                contents: -1,
                surface_flags: 0,
                source_plane: quake_contracts::scene::BspPlane {
                    plane: quake_contracts::math::Plane { normal: quake_contracts::math::vec3(0.0, 0.0, 1.0), distance: 0.0 },
                    plane_type: 2,
                    signbits: 4,
                },
            }
        }
        fn point_contents(&self, _query: &quake_contracts::scene_trace::PointContentsQuery) -> quake_contracts::scene_trace::PointContentsResult {
            quake_contracts::scene_trace::PointContentsResult::Q3 { contents: -1 }
        }
        fn box_leaves(&self, _bounds: &quake_contracts::math::Bounds, _limit: usize) -> quake_contracts::scene_trace::LeafQueryResult {
            quake_contracts::scene_trace::LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
        }
        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }
        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    static BINDING_SCENE: BindingScene = BindingScene;

    fn test_binding() -> SourceDirectorBinding {
        use quake_contracts::identity::create_identity_owner;
        SourceDirectorBinding::new(
            create_identity_owner("app-bots-binding"),
            8,
            1024,
            vec![1],
            "baseq3",
            &BINDING_SCENE,
        )
    }

    #[test]
    fn binding_transport_lifecycle() {
        let mut binding = test_binding();
        // Occupied slot 1 is skipped.
        assert_eq!(binding.allocate_client(), Some(0));
        assert_eq!(binding.allocate_client(), Some(2));
        assert_eq!(binding.actor(0), Some(BotActorId { slot: 0, generation: 1 }));
        assert_eq!(binding.actor(1), None);
        binding.client_connect(0, "\\name\\hero").unwrap();
        binding.client_begin(0).unwrap();
        assert_eq!(binding.game_userinfo(0), "\\name\\hero");
        binding.set_game_userinfo(0, "\\name\\villain");
        assert_eq!(binding.game_userinfo(0), "\\name\\villain");
        assert!(binding.client_begin(99).is_err());
        assert!(binding.console_message(0).is_none());
        // Snapshot follows sorted admitted slots.
        assert_eq!(binding.snapshot_entity(0, 0), 0);
        assert_eq!(binding.snapshot_entity(0, 1), 2);
        assert_eq!(binding.snapshot_entity(0, 2), -1);
        assert_eq!(binding.snapshot_entity(0, -1), -1);
        // Encode converts through the Q3 dialect.
        let encoded = binding
            .encode_command(
                0,
                &BotUsercmd {
                    buttons: crate::bot_commands::BOT_BUTTON_ATTACK,
                    forwardmove: 320.0,
                    sidemove: 160.0,
                    upmove: 0.0,
                    view_angles: (90.0, 0.0, 0.0),
                },
            )
            .unwrap();
        assert_eq!(encoded.command.forward_move, 127.0);
        // Resets, console, drops are recorded in the inner state.
        let actor = BotActorId { slot: 0, generation: 1 };
        binding.reset_view(actor, [1.0, 2.0, 3.0]);
        binding.reset_weapon(actor);
        binding.console_command(&["say".to_string(), "hi".to_string()]);
        assert_eq!(binding.inner.borrow().resets_view.len(), 1);
        assert_eq!(binding.inner.borrow().console_argv.len(), 1);
        binding.drop_client(2, "overflow");
        assert_eq!(binding.actor(2), None);
        binding.shutdown_client(0, false);
        assert_eq!(binding.actor(0), None);
        // Round phases walk active -> detached -> bound -> active.
        assert!(binding.bind_restarted_round().is_err());
        binding.begin_round_restart();
        binding.bind_restarted_round().unwrap();
        binding.resume_round_bots();
        assert_eq!(binding.inner.borrow().phase, "active");
        // Frame dispatches through the live brain; every admitted
        // bot was shut down or dropped above, so no input issues.
        assert_eq!(binding.live_bot_count(), 0);
        let out = binding.frame(16.0, 50.0);
        assert!(out.is_empty());
        assert_eq!(binding.inner.borrow().frames, 1);
        // Director orchestration checkpoint round-trips.
        let image = binding.capture_save_state();
        assert!(image.contains("\"version\""));
        binding.restore_save_state(&image).unwrap();
        assert!(binding.restore_save_state("not-json").is_err());
        // Opaque owner images round-trip.
        binding.restore_navigation("nav-image").unwrap();
        binding.restore_knowledge("knowledge-image").unwrap();
        binding.restore_shared_world("world-image").unwrap();
        assert_eq!(binding.capture_navigation(), "nav-image");
        assert_eq!(binding.capture_knowledge(), Some("knowledge-image".to_string()));
        assert_eq!(binding.capture_shared_world(), Some("world-image".to_string()));
        binding.close(false);
        assert!(binding.inner.borrow().closed);
    }

    #[test]
    fn binding_drives_transport() {
        use quake_contracts::identity::create_identity_owner;
        let options = ApplicationBotsOptions {
            runtime_kind: SourceRuntimeKind::Q1,
            mode: "deathmatch".to_string(),
            q3_game_type: 0,
            max_clients: 8,
            is_standard_program: true,
            teamplay: false,
            occupied_slots: vec![1],
            automatic_frame: false,
            dedicated: false,
        };
        let director = SourceDirectorBinding::new(
            create_identity_owner("app-bots-transport"),
            8,
            1024,
            vec![1],
            "baseq3",
            &BINDING_SCENE,
        );
        let mut bots = ApplicationBots::new(options, director).unwrap();
        assert_eq!(bots.next_free_slot(), Some(0));
        bots.admit(BotClientId { slot: 0, generation: 1 }, "\\name\\hero").unwrap();
        assert!(bots.is_bot(BotActorId { slot: 0, generation: 1 }));
        // Live execution: admission published a brain, and the frame
        // thinks over the world host and issues its input.
        assert!(bots.director().library_ready());
        assert_eq!(bots.director().live_bot_count(), 1);
        assert!(bots.director().is_live_bot(0));
        let issued = bots.frame(100.0, 100.0).unwrap();
        assert_eq!(issued.len(), 1);
        assert_eq!(issued[0].0, BotActorId { slot: 0, generation: 1 });
        let checkpoint = bots.checkpoint().unwrap();
        assert_eq!(checkpoint.version, 1);
        assert!(checkpoint.director.contains("\"version\""));
    }

    #[test]
    fn protocol_translation_round_trips_q3() {
        let q3 = ProtocolUserCommand::Q3(quake_contracts::protocol::Q3UserCommand {
            server_time_milliseconds: 100.0,
            angle_words: [16384, 0, 0],
            buttons: 1.0,
            weapon: 2.0,
            forward_move: 127.0,
            right_move: 0.0,
            up_move: 0.0,
        });
        let bot = protocol_to_bot_usercmd(&q3);
        assert_eq!(bot.buttons, 1);
        assert_eq!(bot.forwardmove, 320.0);
        assert_eq!(bot.view_angles.0, 90.0);
        let wire = rerelease_bot_command(&bot, "q3", 100, 100);
        assert_eq!(wire.forward_move, 127.0);
    }
}
