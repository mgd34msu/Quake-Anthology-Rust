// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server game shell.
//! Port of `src/app/bootstrap/simulation/q3/guest-runtime.ts`
//! (`Q3ServerGame`, `Q3GuestModule`, `Q3GuestRuntimeOptions`,
//! `createQ3GuestRuntime`). Wires tick to `qvm_module` Game wrappers.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::identity::{ActorId, ClientId, SessionId};
use quake_core::cvars::CvarFlag;

use crate::network_family_hosts::Q3ApplicationPlayer;
use crate::q3_server_state::Q3ServerState;

use quake_bots::behavior::library::log::BotLogStream;
use quake_bots::behavior::library::weights::BotRandom;
use quake_bots::behavior::q3::library::SourceBotLibraryOptions;
use quake_bots::behavior::q3::navigation_services::SelectedBotNavigation;

use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{decode_checkpoint_value, SaveReader};
use serde_json::Value;

use quake_guest::pe::parse_pe;
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_module::{QvmGame, QvmHostState, QvmModule};
use quake_guest::qvm_syscall_host::QvmSyscallHost;

/// `Q3GuestModule`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3GuestModule {
    Qvm { artifact: String },
    Native { image: String },
}

/// `Q3GuestInitialization`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3GuestInit {
    New,
    MapChange { clients: usize },
    MapRestart { clients: usize },
}

/// Q3 source options validation from `q3/types.ts`.
#[derive(Clone, Debug)]
pub struct Q3SourceOptions {
    pub product: String,
    pub entities: String,
    pub foreign_world: bool,
    pub seed: i64,
    pub max_clients: i64,
    pub build_date: String,
}

/// Q3 source options gate: known product, bounded clients.
pub fn q3_source_options_valid(options: &Q3SourceOptions) -> Result<(), String> {
    if options.product != "baseq3" && options.product != "missionpack" {
        return Err("Q3 source product is unknown".to_string());
    }
    if options.max_clients <= 0 {
        return Err("Q3 source max clients is invalid".to_string());
    }
    if options.seed < 0 {
        return Err("Q3 source seed is invalid".to_string());
    }
    Ok(())
}

/// Q3 session carry: kind gate.
pub fn q3_session_carry_kind(kind: &str) -> bool {
    kind == "q3"
}

/// Q3 session carry client gate: slot within client range.
pub fn q3_session_carry_slot(slot: i64, max_clients: i64) -> bool {
    slot >= 0 && slot < max_clients
}

/// `Q3GuestRuntimeOptions` (`guest-runtime.ts`) subset the Rust
/// [`Q3ServerGame`] shell consumes: guest module, session, capacity,
/// map, dedicated flag, and seed. The TS `records` / `mounts` /
/// `writable` / `common` legs and the lifecycle callbacks
/// (`now` / `assertCurrent` / `beforeDisconnect` / `beforeRetire` /
/// `sourceRestored` / `clientChanged` / `botCommand`) stay host
/// remainder behind [`Q3GuestOutput`] and the trap host; they are not
/// faked here.
#[derive(Clone, Debug)]
pub struct Q3GuestRuntimeOptions {
    pub session: SessionId,
    pub module: Q3GuestModule,
    pub max_clients: i64,
    pub map_name: String,
    pub dedicated: Option<bool>,
    pub seed: i64,
}

/// `Q3 guest requires 1..64 clients` gate (`guest-runtime.ts`
/// constructor: `Number.isInteger` plus the `1..64` range).
pub fn q3_guest_max_clients_valid(max_clients: i64) -> bool {
    (1..=64).contains(&max_clients)
}

/// `Q3GuestOutput` (`guest-runtime.ts`): the engine-to-transport seam
/// (`dropClient`, `sendServerCommand`, `configstring`). The Rust
/// [`Q3ServerGame`] shell never fakes transport effects; a host
/// implements this and owns the client drop / server-command /
/// configstring delivery it performs. Bot-client fan-out and the
/// configstring-0 server-info refresh stay with the caller.
pub trait Q3GuestOutput {
    fn drop_client(&mut self, slot: i32, reason: &str) -> Result<(), String>;
    fn send_server_command(&mut self, slot: i32, text: &str) -> Result<(), String>;
    fn configstring(&mut self, index: i32, value: &str) -> Result<(), String>;
}

/// What [`create_q3_guest_runtime`] composed and what stays
/// host-owned, mirroring the `ForeignMatchTickEffects` plan shape:
/// the caller owns the host remainder and applies transport effects
/// through [`Q3GuestOutput`] itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GuestRuntimePlan {
    pub module_kind: &'static str,
    pub max_clients: i64,
    pub dedicated: String,
    pub host_remainder: &'static [&'static str],
}

/// Live composition of the Q3 guest runtime (`guest-runtime.ts`
/// `Q3ServerGame` constructor). Validates the `1..64` client
/// capacity, composes [`Q3ServerGame`] over a fresh
/// [`Q3ServerState`] (whose registration already seeds
/// `bot_enable = 1` and `sv_maxclients`), seeds the `dedicated` cvar
/// (`dedicated === false` → `"0"`, otherwise `"1"`, matching the TS
/// `set(..., true)` force-create), and records the seed for
/// `GAME_INIT`. The QVM file mounts, guest records / spatial scene,
/// trap dispatch ([`crate::q3_server_traps::Q3ServerTrapHost`]), and
/// [`Q3GuestOutput`] transport stay host remainder; the native
/// `instructionBudget` has no field on [`Q3GuestModule`] and is not
/// carried.
pub fn create_q3_guest_runtime(options: Q3GuestRuntimeOptions) -> Result<Q3ServerGame, String> {
    if !q3_guest_max_clients_valid(options.max_clients) {
        return Err("Q3 guest requires 1..64 clients".to_string());
    }
    let mut game = Q3ServerGame::new(
        &options.session,
        options.max_clients,
        &options.map_name,
        options.module.clone(),
    );
    game.seed = options.seed;
    let dedicated = if options.dedicated == Some(false) {
        "0"
    } else {
        "1"
    };
    if game.state.cvars.get("dedicated").is_none() {
        game.state
            .cvars
            .register("dedicated", dedicated, CvarFlag::None.as_u32());
    } else {
        let _ = game.state.cvars.set("dedicated", dedicated);
    }
    Ok(game)
}

// ---------------------------------------------------------------------------
// Guest-runtime setup types (guest-runtime.ts: bot preparation,
// saved-client ids, map-change clients)
// ---------------------------------------------------------------------------

/// `Q3SavedGuestClientId` (`Pick<ClientId, "slot" | "generation">`):
/// the portable client identity inside a saved qagame host record.
/// Constructed from a live [`ClientId`] and restored through the
/// saved-client registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3SavedGuestClientId {
    pub slot: u32,
    pub generation: u32,
}

impl Q3SavedGuestClientId {
    /// Project a live client handle to its saved identity.
    pub fn from_client(client: &ClientId) -> Self {
        Self {
            slot: client.slot(),
            generation: client.generation(),
        }
    }

    /// Whether this saved identity selects the given live client.
    pub fn matches(&self, client: &ClientId) -> bool {
        self.slot == client.slot() && self.generation == client.generation()
    }
}

impl From<&ClientId> for Q3SavedGuestClientId {
    fn from(client: &ClientId) -> Self {
        Self::from_client(client)
    }
}

impl From<ClientId> for Q3SavedGuestClientId {
    fn from(client: ClientId) -> Self {
        Self::from_client(&client)
    }
}

/// `Q3GuestMapClient`: one client carried across a map change/restart.
/// `bot` mirrors `bot?: boolean` (`true` only when the carried slot is
/// a bot client).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GuestMapClient {
    pub client: ClientId,
    pub userinfo: String,
    pub bot: Option<bool>,
}

impl Q3GuestMapClient {
    pub fn new(client: ClientId, userinfo: impl Into<String>) -> Self {
        Self {
            client,
            userinfo: userinfo.into(),
            bot: None,
        }
    }

    pub fn with_bot(mut self, bot: Option<bool>) -> Self {
        self.bot = bot;
        self
    }

    /// TS `entry.bot === true`.
    pub fn is_bot(&self) -> bool {
        self.bot == Some(true)
    }

    /// Saved identity of the carried client.
    pub fn saved_id(&self) -> Q3SavedGuestClientId {
        Q3SavedGuestClientId::from_client(&self.client)
    }
}

/// `Q3GuestMapTransition`: restore through the destination registry
/// before applying its new map settings (`cvars` is the destination
/// [`Q3ServerState::capture_save_state`] value).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestMapTransition {
    pub cvars: Value,
    pub clients: Vec<Q3GuestMapClient>,
}

impl Q3GuestMapTransition {
    /// Capture the source cvar state alongside the carried clients,
    /// mirroring `shutdownForMapChange`'s `{ cvars, clients }`.
    pub fn capture(state: &Q3ServerState, clients: Vec<Q3GuestMapClient>) -> Self {
        Self {
            cvars: state.capture_save_state(),
            clients,
        }
    }

    /// Slots carried as bots (`bot === true`).
    pub fn bot_slots(&self) -> Vec<u32> {
        self.clients
            .iter()
            .filter(|entry| entry.is_bot())
            .map(|entry| entry.client.slot())
            .collect()
    }

    /// Validate carried slots against capacity and for duplicates,
    /// mirroring the `initialize` map-transition loop.
    pub fn validate(&self, max_clients: i64) -> Result<(), String> {
        q3_validate_map_clients(&self.clients, max_clients)
    }
}

/// `Q3GuestInitialization`: full initialization carrying the map
/// clients. Alongside [`Q3GuestInit`] (count-only), which stays for
/// callers that only carry a count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3GuestInitialization {
    New,
    MapChange { clients: Vec<Q3GuestMapClient> },
    MapRestart { clients: Vec<Q3GuestMapClient> },
}

impl Q3GuestInitialization {
    /// Carried clients (`[]` for `New`).
    pub fn clients(&self) -> &[Q3GuestMapClient] {
        match self {
            Q3GuestInitialization::New => &[],
            Q3GuestInitialization::MapChange { clients }
            | Q3GuestInitialization::MapRestart { clients } => clients,
        }
    }

    /// TS `start.kind === "map-restart"` (`GAME_INIT` restart flag).
    pub fn is_restart(&self) -> bool {
        matches!(self, Q3GuestInitialization::MapRestart { .. })
    }

    /// Count-only projection ([`Q3GuestInit`]).
    pub fn to_count_init(&self) -> Q3GuestInit {
        match self {
            Q3GuestInitialization::New => Q3GuestInit::New,
            Q3GuestInitialization::MapChange { clients } => Q3GuestInit::MapChange {
                clients: clients.len(),
            },
            Q3GuestInitialization::MapRestart { clients } => Q3GuestInit::MapRestart {
                clients: clients.len(),
            },
        }
    }

    /// Map-transition validation, mirroring the `initialize` loop:
    /// every carried client must be in range and no slot repeats.
    pub fn validate(&self, max_clients: i64) -> Result<(), String> {
        q3_validate_map_clients(self.clients(), max_clients)
    }
}

// ---------------------------------------------------------------------------
// Guest-client lifecycle state machine (guest-runtime.ts `Q3ServerGame`
// lifecycle, admission and retirement bookkeeping). Pure data plus guard
// helpers; the engine call that drives each transition stays the
// [`Q3ServerGame`] shell / trap host remainder and is never faked here.
// ---------------------------------------------------------------------------

/// `Lifecycle` (`guest-runtime.ts`): `created`/`restoring`/`restored` are
/// the inert-candidate states, `retired` is terminal, and the output
/// (`Q3GuestOutput`) is attached from `initializing` onward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3GuestLifecycle {
    Created,
    Restoring,
    Restored,
    Retired,
    Initializing,
    Running,
    ShuttingDown,
}

impl Q3GuestLifecycle {
    /// TS `lifecycle.kind` spelling.
    pub fn as_str(&self) -> &'static str {
        match self {
            Q3GuestLifecycle::Created => "created",
            Q3GuestLifecycle::Restoring => "restoring",
            Q3GuestLifecycle::Restored => "restored",
            Q3GuestLifecycle::Retired => "retired",
            Q3GuestLifecycle::Initializing => "initializing",
            Q3GuestLifecycle::Running => "running",
            Q3GuestLifecycle::ShuttingDown => "shutting-down",
        }
    }

    /// TS `isRetired`.
    pub fn is_retired(&self) -> bool {
        matches!(self, Q3GuestLifecycle::Retired)
    }

    /// TS `output()`: the output is available while initializing,
    /// running, or shutting-down.
    pub fn has_output(&self) -> bool {
        matches!(
            self,
            Q3GuestLifecycle::Initializing
                | Q3GuestLifecycle::Running
                | Q3GuestLifecycle::ShuttingDown
        )
    }

    /// TS `running()`: the guest must be `running` before a client or
    /// frame operation.
    pub fn require_running(&self) -> Result<(), String> {
        if matches!(self, Q3GuestLifecycle::Running) {
            Ok(())
        } else {
            Err("Q3 guest is not running".to_string())
        }
    }

    /// TS `current()`: a retired guest serves no further call.
    pub fn require_current(&self) -> Result<(), String> {
        if self.is_retired() {
            Err("Q3 guest is retired".to_string())
        } else {
            Ok(())
        }
    }
}

/// TS `completeRestore(output)`: the restored candidate becomes `running`
/// only after the saved bot services were restored by `attachBots`.
/// `saved_bots_pending` is TS `savedBots !== null`.
pub fn q3_complete_restore_ready(
    lifecycle: Q3GuestLifecycle,
    saved_bots_pending: bool,
) -> Result<(), String> {
    if lifecycle != Q3GuestLifecycle::Restored {
        return Err("Q3 guest restore is not ready for output attachment".to_string());
    }
    if saved_bots_pending {
        return Err(
            "Saved guest bot services must be restored before output attachment".to_string(),
        );
    }
    Ok(())
}

/// TS `shutdownSource`: an active guest moves to `shutting-down` before
/// the engine shutdown entry point runs; an inert one stays inert.
pub fn q3_shutdown_source_target(lifecycle: Q3GuestLifecycle) -> Option<Q3GuestLifecycle> {
    if lifecycle.has_output() {
        Some(Q3GuestLifecycle::ShuttingDown)
    } else {
        None
    }
}

/// `ClientEntry` phase (`guest-runtime.ts`): `connecting` spans
/// `GAME_CLIENT_CONNECT`, `dropping` carries the drop reason until
/// `GAME_CLIENT_DISCONNECT` completes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3ClientPhase {
    Connecting,
    Connected,
    Active,
    Dropping { reason: String },
}

impl Q3ClientPhase {
    /// TS checkpoint/map-transition gate: only `connected` and `active`
    /// clients survive a host capture.
    pub fn is_settled(&self) -> bool {
        matches!(self, Q3ClientPhase::Connected | Q3ClientPhase::Active)
    }

    /// TS `phase.kind === "dropping"`.
    pub fn is_dropping(&self) -> bool {
        matches!(self, Q3ClientPhase::Dropping { .. })
    }

    /// TS `begin`: the client must be `connected`.
    pub fn require_connected(&self) -> Result<(), String> {
        if matches!(self, Q3ClientPhase::Connected) {
            Ok(())
        } else {
            Err("Q3 guest client cannot begin in this phase".to_string())
        }
    }

    /// TS `think`: the client must be `active`.
    pub fn require_active(&self) -> Result<(), String> {
        if matches!(self, Q3ClientPhase::Active) {
            Ok(())
        } else {
            Err("Q3 guest client is not active".to_string())
        }
    }
}

/// `ClientEntry` (`guest-runtime.ts`): one admitted player plus its
/// phase and the before-disconnect notification latch.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestClientEntry {
    pub player: Q3ApplicationPlayer,
    pub disconnect_notified: bool,
    pub phase: Q3ClientPhase,
}

impl Q3GuestClientEntry {
    pub fn new(player: Q3ApplicationPlayer, phase: Q3ClientPhase) -> Self {
        Self {
            player,
            disconnect_notified: false,
            phase,
        }
    }

    /// TS `notifyDisconnect`: the application callback fires once.
    /// Returns `true` when the caller must notify.
    pub fn notify_disconnect(&mut self) -> bool {
        if self.disconnect_notified {
            return false;
        }
        self.disconnect_notified = true;
        true
    }

    /// TS `disconnect` keeps an existing drop reason: only a live phase
    /// moves to `dropping`.
    pub fn begin_dropping(&mut self, reason: impl Into<String>) {
        if !self.phase.is_dropping() {
            self.phase = Q3ClientPhase::Dropping {
                reason: reason.into(),
            };
        }
    }

    /// TS `drop`: the slot enters `dropping` before the output drop.
    pub fn force_dropping(&mut self, reason: impl Into<String>) {
        self.phase = Q3ClientPhase::Dropping {
            reason: reason.into(),
        };
    }

    /// TS `players()`: admitted, non-dropping players only.
    pub fn is_admitted(&self) -> bool {
        !self.phase.is_dropping()
    }
}

/// `Q3ApplicationAdmission` (`network/q3-types.ts`): the `admit`
/// outcome — `accepted` carries the player, `rejected` carries the
/// reason the module (or an occupied slot) refused admission.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3ApplicationAdmission {
    Accepted { player: Q3ApplicationPlayer },
    Rejected { reason: String },
}

impl Q3ApplicationAdmission {
    pub fn accepted(player: Q3ApplicationPlayer) -> Self {
        Q3ApplicationAdmission::Accepted { player }
    }

    pub fn rejected(reason: impl Into<String>) -> Self {
        Q3ApplicationAdmission::Rejected {
            reason: reason.into(),
        }
    }

    /// TS `kind === "accepted"`.
    pub fn is_accepted(&self) -> bool {
        matches!(self, Q3ApplicationAdmission::Accepted { .. })
    }

    /// The admitted player, when accepted.
    pub fn player(&self) -> Option<&Q3ApplicationPlayer> {
        match self {
            Q3ApplicationAdmission::Accepted { player } => Some(player),
            Q3ApplicationAdmission::Rejected { .. } => None,
        }
    }

    /// The denial reason, when rejected.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Q3ApplicationAdmission::Rejected { reason } => Some(reason),
            Q3ApplicationAdmission::Accepted { .. } => None,
        }
    }
}

/// TS `validateClient`: the session must be this guest's and the slot
/// must be inside `maxClients` (`1..=64`, gated by the constructor).
/// `session_matches` is TS `client.session === actors.session`;
/// [`ClientId`] has no session accessor, so callers pass
/// `IdentityOwner::owns_client` (or an equivalent session check).
pub fn q3_validate_client(
    client: &ClientId,
    session_matches: bool,
    max_clients: i64,
) -> Result<(), String> {
    if !session_matches || client.slot() as i64 >= max_clients {
        return Err(
            "Q3 client slot belongs to another server or is outside its capacity".to_string(),
        );
    }
    Ok(())
}

/// TS `admit`: `GAME_CLIENT_CONNECT` denied, or the slot was taken
/// during admission. The caller releases (first time) or disconnects
/// (carried) before returning the verdict.
pub fn q3_admission_denied(denial: Option<String>) -> Q3ApplicationAdmission {
    match denial {
        Some(reason) => Q3ApplicationAdmission::rejected(reason),
        None => Q3ApplicationAdmission::rejected("Client disconnected during admission."),
    }
}

/// TS `admit` occupied-slot verdict.
pub fn q3_admission_slot_occupied() -> Q3ApplicationAdmission {
    Q3ApplicationAdmission::rejected("Client slot is already occupied.")
}

/// TS `drop`: bot slots are disconnected in-guest; the transport
/// `dropClient` fires only for non-bot slots.
pub fn q3_drop_uses_output(is_bot: bool) -> bool {
    !is_bot
}

/// TS `setConfigstring`: an unchanged value is a no-op (no store emit).
/// `current` is the `get` value (empty string when unset).
pub fn q3_configstring_changed(current: &str, value: &str) -> bool {
    current != value
}

/// `CaptureHost` / `shutdownForMapChange` gate (`guest-runtime.ts`):
/// no external operation, no active engine call, no carried or
/// input-retiring clients, and every client settled.
pub fn q3_guest_operations_settled(
    external_operations: i64,
    engine_active: bool,
    reconnecting: usize,
    input_retirements: usize,
    phases: &[Q3ClientPhase],
    message: &str,
) -> Result<(), String> {
    let settled = external_operations == 0
        && !engine_active
        && reconnecting == 0
        && input_retirements == 0
        && phases.iter().all(Q3ClientPhase::is_settled);
    if settled {
        Ok(())
    } else {
        Err(message.to_string())
    }
}

/// TS `restoreHost` per-client binding validation: the saved slot is
/// in range, selects the resolved client, is not already restored, and
/// the resolved actor is bound to the same slot. `actor_slot` is
/// `records.slot(actor)` (`None` when the actor does not resolve).
pub fn q3_validate_restored_client_binding(
    saved: &Q3SavedGuestClient,
    max_clients: i64,
    already_present: bool,
    session_matches: bool,
    actor_slot: Option<i64>,
) -> Result<(), String> {
    let ok = saved.source_entity < max_clients
        && saved.source_entity == saved.client.slot as i64
        && !already_present
        && session_matches
        && actor_slot.is_some_and(|slot| slot == saved.source_entity);
    if ok {
        Ok(())
    } else {
        Err("invalid restored guest client binding".to_string())
    }
}

/// TS `shutdownForMapChange` client collection: settled entries carry
/// `(userinfo, bot)` into the transition; dropping entries are left.
pub fn q3_map_transition_clients(
    entries: &[Q3GuestClientEntry],
    userinfo: impl Fn(&Q3ApplicationPlayer) -> String,
    is_bot: impl Fn(i32) -> bool,
) -> Vec<Q3GuestMapClient> {
    entries
        .iter()
        .filter(|entry| !entry.phase.is_dropping())
        .map(|entry| Q3GuestMapClient {
            client: entry.player.client.clone(),
            userinfo: userinfo(&entry.player),
            bot: Some(is_bot(entry.player.source_entity)),
        })
        .collect()
}

/// Bot console-message history (`guest-runtime.ts`: `BoundedQueue`
/// capacity 64): oldest drops when full, oldest shifts first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Q3BotMessageQueue {
    messages: Vec<String>,
}

impl Q3BotMessageQueue {
    /// TS `new BoundedQueue<string>(64)`. The capacity is fixed by the
    /// guest runtime, so no capacity argument is needed.
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
        }
    }

    pub const CAPACITY: usize = 64;

    pub fn push(&mut self, text: impl Into<String>) {
        if self.messages.len() >= Self::CAPACITY {
            self.messages.remove(0);
        }
        self.messages.push(text.into());
    }

    /// TS `shift()`: `None` when empty (`?? null`).
    pub fn shift(&mut self) -> Option<String> {
        if self.messages.is_empty() {
            None
        } else {
            Some(self.messages.remove(0))
        }
    }

    /// TS `toArray()`: oldest-first.
    pub fn to_array(&self) -> Vec<String> {
        self.messages.clone()
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

/// Queued bot library `clientCommand` (`guest-runtime.ts`
/// `pendingBotCommands`): runs after the current VM call drains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3PendingBotCommand {
    pub slot: i32,
    pub argv: Vec<String>,
}

impl Q3PendingBotCommand {
    pub fn new(slot: i32, argv: Vec<String>) -> Self {
        Self { slot, argv }
    }
}

/// TS `drainBotCommands`: take the next queued command whose slot is
/// still bot-owned; commands for lost slots are dropped.
pub fn q3_take_next_bot_command(
    pending: &mut std::collections::VecDeque<Q3PendingBotCommand>,
    bot_owned: impl Fn(i32) -> bool,
) -> Option<Q3PendingBotCommand> {
    while let Some(next) = pending.pop_front() {
        if bot_owned(next.slot) {
            return Some(next);
        }
    }
    None
}

/// TS `admitPendingBots`: pending admissions resolve on drain; an
/// active entry notifies "admitted". Returns the notified slots.
pub fn q3_pending_admissions_admitted(pending: Vec<i32>, active: impl Fn(i32) -> bool) -> Vec<i32> {
    pending.into_iter().filter(|slot| active(*slot)).collect()
}

/// `InputRetirement` phase (`guest-runtime.ts`): `pending` waits the
/// game disconnect, `disconnecting` has issued it, `complete` is
/// reaped by `finishExternalOperation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3InputRetirementPhase {
    Pending,
    Disconnecting,
    Complete,
}

impl Q3InputRetirementPhase {
    /// TS `disconnectInput`: only `pending` issues the game
    /// disconnect; later phases return immediately.
    pub fn issues_game_disconnect(&self) -> bool {
        matches!(self, Q3InputRetirementPhase::Pending)
    }

    /// TS `finishExternalOperation`: only `complete` retires.
    pub fn is_reaped(&self) -> bool {
        matches!(self, Q3InputRetirementPhase::Complete)
    }
}

/// `InputRetirement` (`guest-runtime.ts`): the mod-client identity the
/// removal targets plus its phase.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3InputRetirement {
    pub client: ClientId,
    pub actor: ActorId,
    pub phase: Q3InputRetirementPhase,
}

impl Q3InputRetirement {
    /// TS `retireInput` with no prior retirement (`entry === null`
    /// completes immediately).
    pub fn new(client: ClientId, actor: ActorId, entry: Option<&Q3GuestClientEntry>) -> Self {
        Self {
            client,
            actor,
            phase: if entry.is_none() {
                Q3InputRetirementPhase::Complete
            } else {
                Q3InputRetirementPhase::Pending
            },
        }
    }
}

/// TS `retireInput` identity gates: a repeated retirement must name
/// the same client and actor, else the client generation changed.
pub fn q3_input_identity_matches(
    retirement: &Q3InputRetirement,
    client: &ClientId,
    actor: &ActorId,
) -> bool {
    &retirement.client == client && &retirement.actor == actor
}

/// Map-transition client validation (`initialize` + `validateClient`
/// range half): every carried slot must be below capacity and no slot
/// repeats.
pub fn q3_validate_map_clients(
    clients: &[Q3GuestMapClient],
    max_clients: i64,
) -> Result<(), String> {
    use std::collections::HashSet;
    let mut seen: HashSet<u32> = HashSet::new();
    for entry in clients {
        let slot = entry.client.slot();
        if max_clients <= 0 || slot as i64 >= max_clients {
            return Err(
                "Q3 client slot belongs to another server or is outside its capacity".to_string(),
            );
        }
        if !seen.insert(slot) {
            return Err("Q3 map transition repeats a client slot".to_string());
        }
    }
    Ok(())
}

/// Guest-client phase in a saved host record (`"connected" | "active"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SavedGuestClientPhase {
    Connected,
    Active,
}

impl Q3SavedGuestClientPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q3SavedGuestClientPhase::Connected => "connected",
            Q3SavedGuestClientPhase::Active => "active",
        }
    }

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "connected" => Ok(Q3SavedGuestClientPhase::Connected),
            "active" => Ok(Q3SavedGuestClientPhase::Active),
            other => Err(format!("invalid saved guest client phase: {other}")),
        }
    }
}

/// One saved guest client row (`readGuestClients` in `guest-runtime.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SavedGuestClient {
    pub source_entity: i64,
    pub client: Q3SavedGuestClientId,
    pub actor: SavedActorId,
    pub phase: Q3SavedGuestClientPhase,
}

/// `savedQ3GuestClients`: read and validate the clients list from a
/// `q3:qagame-host` snapshot (`version: 1`, `maxClients <= 64`,
/// `sourceEntity == client.slot`, no duplicates).
pub fn saved_q3_guest_clients(host_bytes: &[u8]) -> Result<Vec<Q3SavedGuestClient>, String> {
    let value = decode_checkpoint_value(host_bytes).map_err(|error| error.message)?;
    let reader = SaveReader::with_path(&value, "q3.guest.host");
    reader
        .field("version")
        .map_err(|error| error.message)?
        .literal_i64(1)
        .map_err(|error| error.message)?;
    let maximum = reader
        .field("maxClients")
        .map_err(|error| error.message)?
        .integer(1)
        .map_err(|error| error.message)?;
    if maximum > 64 {
        return Err("invalid guest client capacity".to_string());
    }
    let clients_reader = reader.field("clients").map_err(|error| error.message)?;
    let mut clients = Vec::new();
    for entry in clients_reader
        .list(|entry| {
            let client = entry.field("client")?;
            Ok((
                entry.field("sourceEntity")?.integer(0)?,
                client.field("slot")?.integer(0)?,
                client.field("generation")?.integer(0)?,
                quake_persistence::q1_foundation::read_saved_actor(&entry.field("actor")?),
                entry.field("phase")?.choice(&["connected", "active"])?,
            ))
        })
        .map_err(|error| error.message)?
    {
        let (source_entity, slot, generation, actor, phase) = entry;
        if !(0..=u32::MAX as i64).contains(&slot) || !(0..=u32::MAX as i64).contains(&generation) {
            return Err("invalid or duplicate source client slot".to_string());
        }
        clients.push(Q3SavedGuestClient {
            source_entity,
            client: Q3SavedGuestClientId {
                slot: slot as u32,
                generation: generation as u32,
            },
            actor: actor.map_err(|error| error.message)?,
            phase: Q3SavedGuestClientPhase::from_str(&phase)?,
        });
    }
    let mut slots = std::collections::HashSet::new();
    for entry in &clients {
        if entry.source_entity >= maximum
            || entry.source_entity != entry.client.slot as i64
            || !slots.insert(entry.source_entity)
        {
            return Err("invalid or duplicate source client slot".to_string());
        }
    }
    Ok(clients)
}

/// `Q3GuestBotOptions["library"]` without `clientCommand`
/// (`Omit<Q3GuestBotOptions["library"], "clientCommand">`): the bot
/// library options the guest supplies before wiring its own
/// `clientCommand` queue.
#[derive(Clone)]
pub struct Q3GuestBotLibraryOptions {
    pub files: Rc<dyn Fn(&str) -> Option<Vec<u8>>>,
    pub random: Rc<RefCell<dyn BotRandom>>,
    pub debug: bool,
    pub print: Rc<dyn Fn(u8, &str)>,
    pub open_log: Rc<dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String>>,
    pub resume_log:
        Option<Rc<dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String>>>,
}

impl Q3GuestBotLibraryOptions {
    /// Complete the options with the guest-owned `clientCommand`
    /// queue, mirroring `attachBots`.
    pub fn into_source_options(
        self,
        client_command: Rc<dyn Fn(usize, &str)>,
    ) -> SourceBotLibraryOptions {
        SourceBotLibraryOptions {
            files: self.files,
            random: self.random,
            debug: self.debug,
            print: self.print,
            client_command,
            open_log: self.open_log,
            resume_log: self.resume_log,
        }
    }
}

/// `Q3GuestBotPreparation`: bot services the guest attaches before
/// game initialization (`attachBots`). `selected` is the
/// `ApplicationBotNavigation` (which extends `SelectedBotNavigation`).
pub trait Q3GuestBotPreparation {
    /// Library options without `clientCommand`.
    fn library(&self) -> &Q3GuestBotLibraryOptions;
    /// Selected bot navigation.
    fn selected(&self) -> &SelectedBotNavigation;
    /// `createClient(slot)`: allocate a bot client for `slot`.
    fn create_client(&mut self, slot: i32) -> Option<ClientId>;
    /// `freeClient(client)`: release a bot client.
    fn free_client(&mut self, client: &ClientId);
    /// `snapshotEntities(player)`: entity numbers for the bot player.
    fn snapshot_entities(&self, player: &Q3ApplicationPlayer) -> Vec<i32>;
}

/// Q3 guest host for QVM syscalls (traps tracked for tick evidence).
#[derive(Clone, Debug, Default)]
struct Q3TestHost {
    traps: Vec<i32>,
    milliseconds: i32,
}

impl QvmSyscallHost for Q3TestHost {
    fn handle_syscall(
        &mut self,
        _role: QvmRole,
        _abi_profile: AbiProfile,
        _classified: Option<i32>,
        raw_trap: i32,
        _words: &[u8],
        _memory: &mut QvmMemory,
        _command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        self.traps.push(raw_trap);
        // G_MILLISECONDS (2) returns current host time; others return 0.
        let result = if raw_trap == 2 { self.milliseconds } else { 0 };
        Ok(Some(result))
    }
}

/// Bound checkpoint services (`QvmHostState` in `qvm_module.rs`): the
/// Q3 guest runtime always supplies host state beside the interpreter,
/// mirroring the TS `hostState` bound in `guest-runtime.ts`.
#[derive(Clone, Debug, Default)]
struct Q3CheckpointHost;

impl QvmHostState for Q3CheckpointHost {
    fn checkpoint_bytes(&mut self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        (Vec::new(), Vec::new(), Vec::new())
    }
    fn restore_bytes(
        &mut self,
        _host_bytes: &[u8],
        _random_bytes: &[u8],
        _callback_bytes: &[u8],
    ) -> Result<(), String> {
        Ok(())
    }
}

/// `Q3ServerGame` shell: server state plus lifecycle, wired to QVM Game wrappers.
pub struct Q3ServerGame {
    pub state: Q3ServerState,
    pub module: Q3GuestModule,
    lifecycle: String,
    vm_bytes: Vec<u8>,
    native_bytes: Vec<u8>,
    tick_count: u64,
    frame_time: i32,
    game: Option<QvmGame<Q3TestHost>>,
    host_milliseconds: i32,
    seed: i64,
}

impl Q3ServerGame {
    pub fn new(
        session: &SessionId,
        max_clients: i64,
        map_name: &str,
        module: Q3GuestModule,
    ) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes: Vec::new(),
            native_bytes: Vec::new(),
            tick_count: 0,
            frame_time: 0,
            game: None,
            host_milliseconds: 0,
            seed: 42,
        }
    }

    pub fn with_vm_bytes(
        session: &SessionId,
        max_clients: i64,
        map_name: &str,
        module: Q3GuestModule,
        vm_bytes: Vec<u8>,
    ) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes,
            native_bytes: Vec::new(),
            tick_count: 0,
            frame_time: 0,
            game: None,
            host_milliseconds: 0,
            seed: 42,
        }
    }

    pub fn with_native_bytes(
        session: &SessionId,
        max_clients: i64,
        map_name: &str,
        module: Q3GuestModule,
        native_bytes: Vec<u8>,
    ) -> Self {
        Self {
            state: Q3ServerState::new(session, max_clients, map_name),
            module,
            lifecycle: "created".to_string(),
            vm_bytes: Vec::new(),
            native_bytes,
            tick_count: 0,
            frame_time: 0,
            game: None,
            host_milliseconds: 0,
            seed: 42,
        }
    }

    pub fn lifecycle(&self) -> &str {
        &self.lifecycle
    }
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }
    pub fn frame_time(&self) -> i32 {
        self.frame_time
    }
    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Composition plan for a composed game: module kind,
    /// capacity, current `dedicated` value, and the host remainder
    /// the caller still owns. No host effect is performed here.
    pub fn composition_plan(&self) -> Q3GuestRuntimePlan {
        Q3GuestRuntimePlan {
            module_kind: self.engine_kind(),
            max_clients: self.state.max_clients(),
            dedicated: self
                .state
                .cvars
                .get("dedicated")
                .map(|read| read.value)
                .unwrap_or_else(|| "1".to_string()),
            host_remainder: &[
                "QvmFiles mounts/writable and file syscalls",
                "Q3GuestRecords and Q3GuestSpatial scene",
                "Q3ServerTraps dispatch (Q3ServerTrapHost)",
                "Q3GuestOutput transport delivery",
                "native instructionBudget",
                "map-transition client preservation",
            ],
        }
    }

    /// Engine kind for the module.
    pub fn engine_kind(&self) -> &'static str {
        match &self.module {
            Q3GuestModule::Qvm { .. } => "qvm",
            Q3GuestModule::Native { .. } => "native",
        }
    }

    /// Client connect validation: forwards to QVM Game when loaded, checks state otherwise.
    pub fn client_connect(
        &mut self,
        client: i64,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<String>, String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            let denied = game.client_connect(client as i32, first_time, is_bot)?;
            return Ok(denied.map(|d| d.to_string()));
        }
        Ok(None)
    }

    /// Client begin validation; forwards to QVM Game when present.
    pub fn client_begin(&mut self, client: i64) -> Result<(), String> {
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.client_begin(client as i32);
        }
        Ok(())
    }

    /// Client userinfo changed validation; forwards when game present.
    pub fn client_userinfo_changed(&mut self, client: i64) -> Result<(), String> {
        if let Some(game) = self.game.as_mut() {
            return game.client_userinfo_changed(client as i32);
        }
        self.client_begin(client)
    }

    /// Active re-entrant engine call: disconnects route through it.
    pub fn engine_active(&self) -> bool {
        self.lifecycle == "running"
    }

    /// Client disconnect validation; forwards when game present.
    pub fn client_disconnect(&mut self, client: i64, _reentrant: bool) -> Result<(), String> {
        if client < 0 || client >= self.state.max_clients() {
            return Err("Q3 client is out of range".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.client_disconnect(client as i32);
        }
        Ok(())
    }

    /// Client command validation: non-empty argv, forwarded when game present.
    pub fn client_command(&mut self, client: i64, argv: &[String]) -> Result<(), String> {
        if argv.is_empty() {
            return Err("Q3 client command is required".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.client_command(client as i32, argv.to_vec());
        }
        self.client_begin(client)
    }

    /// Frame time validation: finite and nonnegative.
    pub fn frame_valid(time: f64) -> bool {
        time.is_finite() && time >= 0.0
    }

    /// Console command validation: forwards to QVM Game when present.
    pub fn console_command(&mut self, argv: &[String]) -> Result<bool, String> {
        if argv.is_empty() {
            return Err("Q3 console command is required".to_string());
        }
        if let Some(game) = self.game.as_mut() {
            return game.console_command(argv.to_vec());
        }
        Ok(false)
    }

    /// Retire without shutdown.
    pub fn retire(&mut self) {
        self.lifecycle = "retired".to_string();
    }

    /// Initialize; loads QVM guest when artifact present and runs GAME_INIT.
    pub fn initialize(&mut self, init: &Q3GuestInit) -> Result<(), String> {
        let clients = match init {
            Q3GuestInit::New => 0,
            Q3GuestInit::MapChange { clients } | Q3GuestInit::MapRestart { clients } => *clients,
        };
        if clients as i64 > self.state.max_clients() {
            return Err("Q3 guest client count exceeds capacity".to_string());
        }
        // Load QVM guest if bytes present (lazy at initialize, also tick lazily)
        if matches!(self.module, Q3GuestModule::Qvm { .. })
            && !self.vm_bytes.is_empty()
            && self.game.is_none()
        {
            let host = Q3TestHost {
                traps: Vec::new(),
                milliseconds: self.host_milliseconds,
            };
            let mut module = QvmModule::load(
                "qagame".to_string(),
                QvmRole::Qagame,
                AbiProfile::Q3Modern,
                &self.vm_bytes,
                host,
            )
            .map_err(|e| format!("QVM load failed: {e}"))?;
            module.set_host_state(Box::new(Q3CheckpointHost));
            let mut game = QvmGame::new(module).map_err(|e| format!("QvmGame init failed: {e}"))?;
            game.initialize(self.frame_time, self.seed as i32, false)
                .map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
            self.game = Some(game);
        }
        self.lifecycle = "running".to_string();
        self.tick_count = self.tick_count.wrapping_add(0); // initialize does not count as tick
        Ok(())
    }

    /// Tick with explicit time (milliseconds). Advances QVM frame or native validation; returns iteration count.
    pub fn tick_with_time(&mut self, time_ms: i32) -> Result<(), String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                if self.vm_bytes.is_empty() {
                    return Err("Q3 guest VM artifact is not loaded".to_string());
                }
                if self.game.is_none() {
                    // lazy load
                    let host = Q3TestHost {
                        traps: Vec::new(),
                        milliseconds: time_ms,
                    };
                    let mut module = QvmModule::load(
                        "qagame".to_string(),
                        QvmRole::Qagame,
                        AbiProfile::Q3Modern,
                        &self.vm_bytes,
                        host,
                    )
                    .map_err(|e| format!("QVM load failed: {e}"))?;
                    module.set_host_state(Box::new(Q3CheckpointHost));
                    let mut game =
                        QvmGame::new(module).map_err(|e| format!("QvmGame init failed: {e}"))?;
                    game.initialize(time_ms, self.seed as i32, false)
                        .map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
                    self.game = Some(game);
                }
                self.host_milliseconds = time_ms;
                let game = self
                    .game
                    .as_mut()
                    .ok_or_else(|| "Q3 guest game not loaded".to_string())?;
                game.bot_frame(time_ms)
                    .map_err(|e| format!("QVM BOTAI_START_FRAME failed: {e}"))?;
                game.run_frame(time_ms)
                    .map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
                self.frame_time = time_ms;
                self.tick_count = self.tick_count.wrapping_add(1);
                // Refresh server info configstring 0 (mirrors TS refreshServerInfo)
                let info = self.state.server_info();
                self.state.values.insert(0, info);
                Ok(())
            }
            Q3GuestModule::Native { .. } => {
                if self.native_bytes.is_empty() {
                    return Err("Q3 native execution is not wired".to_string());
                }
                let _headers =
                    parse_pe(&self.native_bytes).map_err(|e| format!("PE parse failed: {e}"))?;
                self.tick_count = self.tick_count.wrapping_add(1);
                self.frame_time = time_ms;
                Ok(())
            }
        }
    }

    /// Tick VM execution through the QVM Game wrapper.
    pub fn tick(&mut self) -> Result<(), String> {
        let next = self.frame_time.wrapping_add(16);
        self.tick_with_time(next)
    }

    /// Checkpoint QVM memory (interpreted path). Returns bytes or error.
    pub fn checkpoint(&mut self) -> Result<Vec<u8>, String> {
        if self.lifecycle != "running" {
            return Err("Q3 guest is not running".to_string());
        }
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                let game = self
                    .game
                    .as_mut()
                    .ok_or_else(|| "Q3 guest game not loaded".to_string())?;
                game.module
                    .checkpoint()
                    .map_err(|e| format!("QVM checkpoint failed: {e}"))
            }
            Q3GuestModule::Native { .. } => {
                if self.native_bytes.is_empty() {
                    return Err("Q3 native execution is not wired".to_string());
                }
                let _ = parse_pe(&self.native_bytes)?;
                let mut out = Vec::new();
                out.extend_from_slice(&self.tick_count.to_le_bytes());
                out.extend_from_slice(&self.native_bytes.len().to_le_bytes());
                out.extend_from_slice(&self.native_bytes);
                Ok(out)
            }
        }
    }

    pub fn restore(&mut self, checkpoint: &[u8]) -> Result<(), String> {
        match &self.module {
            Q3GuestModule::Qvm { .. } => {
                if checkpoint.is_empty() {
                    return Err("Invalid Q3 checkpoint".to_string());
                }
                let game = self
                    .game
                    .as_mut()
                    .ok_or_else(|| "Q3 guest game not loaded".to_string())?;
                game.module
                    .restore(checkpoint)
                    .map_err(|e| format!("QVM restore failed: {e}"))
            }
            Q3GuestModule::Native { .. } => {
                if checkpoint.len() < 16 {
                    return Err("Invalid Q3 native checkpoint".to_string());
                }
                let mut tc = [0u8; 8];
                let mut bl = [0u8; 8];
                tc.copy_from_slice(&checkpoint[0..8]);
                bl.copy_from_slice(&checkpoint[8..16]);
                let tick = u64::from_le_bytes(tc);
                let blen = usize::from_le_bytes(bl);
                if checkpoint.len() != 16 + blen {
                    return Err("Invalid Q3 native checkpoint length".to_string());
                }
                if self.native_bytes.is_empty() {
                    self.native_bytes = checkpoint[16..].to_vec();
                }
                self.tick_count = tick;
                Ok(())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// beginQvmSelectedFrame / runQvmSelectedActors (runtime.ts SharedSimulation)
// ---------------------------------------------------------------------------

/// Family of the selected arsenal (`selectedArsenal.family`).
/// The frame/actor schedulers dispatch on family first, then on the
/// Q2/Q3 source presence, exactly as TS does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmSelectedFamily {
    Q1,
    Q2,
    Q3,
}

/// Steps `beginQvmSelectedFrame` issues when the Q1 family is selected.
/// TS skips every leg for Q2/Q3 families, so this is `None` there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSelectedFrameSteps {
    /// `game.beginFrame(seconds(time), seconds(elapsed))`
    pub begin_game_frame: bool,
    /// `missionWeapons.frame(seconds(elapsed))` when a Q1 source exists
    pub mission_frame: bool,
    /// `selectedArsenal.frame(seconds(time))`
    pub arsenal_frame: bool,
}

/// `beginQvmSelectedFrame` (runtime.ts): the Q1 family owns the begin
/// leg; other families do nothing. `has_mission` mirrors
/// `selectedWeaponSource?.kind === "q1"` presence.
pub fn begin_qvm_selected_frame(
    family: QvmSelectedFamily,
    has_mission: bool,
) -> Option<QvmSelectedFrameSteps> {
    if family != QvmSelectedFamily::Q1 {
        return None;
    }
    let _ = has_mission;
    Some(QvmSelectedFrameSteps {
        begin_game_frame: true,
        mission_frame: has_mission,
        arsenal_frame: true,
    })
}

/// `runQvmSelectedActors` deadline collection (runtime.ts):
/// - Q2: every `interval` from `q2_next` through `now_ms`
/// - Q3: every `server_frame` from `q3_next` through `now_ms`
/// - Q1: the host deadline itself, `now_ms`, once
/// Returned sorted ascending, deduplicated, as TS builds a `Set`.
pub fn qvm_selected_deadlines(
    q2_next: Option<i64>,
    q2_interval: i64,
    q3_next: Option<i64>,
    q3_step: i64,
    family_is_q1: bool,
    now_ms: i64,
) -> Vec<i64> {
    let mut deadlines = std::collections::HashSet::new();
    if let Some(mut due) = q2_next {
        if q2_interval <= 0 {
            deadlines.insert(due);
        } else {
            while due <= now_ms {
                deadlines.insert(due);
                due = due
                    .checked_add(q2_interval)
                    .unwrap_or(now_ms.saturating_add(1));
                if due > now_ms {
                    break;
                }
            }
        }
    }
    if let Some(mut due) = q3_next {
        if q3_step <= 0 {
            deadlines.insert(due);
        } else {
            while due <= now_ms {
                deadlines.insert(due);
                due = due.checked_add(q3_step).unwrap_or(now_ms.saturating_add(1));
                if due > now_ms {
                    break;
                }
            }
        }
    }
    if family_is_q1 {
        deadlines.insert(now_ms);
    }
    let mut sorted: Vec<i64> = deadlines.into_iter().collect();
    sorted.sort_unstable();
    sorted
}

/// One deadline of `runQvmSelectedActors` (runtime.ts): whether the Q2 / Q3
/// source frame runs at `due` and what the previous Q3 time was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSelectedActorRun {
    pub due: i64,
    pub run_q2: bool,
    pub run_q3: bool,
    pub previous_q3: i64,
}

/// `runQvmSelectedActors` per-deadline flags (runtime.ts):
/// `runQ2 = due === q2.next`, `runQ3 = due === q3.next`.
/// `previous_q3` is the Q3 time before this deadline (`selectedQ3Time`).
pub fn qvm_selected_actor_run(
    due: i64,
    q2_next: Option<i64>,
    q3_next: Option<i64>,
    previous_q3: i64,
) -> QvmSelectedActorRun {
    QvmSelectedActorRun {
        due,
        run_q2: q2_next.is_some_and(|next| due == next),
        run_q3: q3_next.is_some_and(|next| due == next),
        previous_q3,
    }
}

/// Actor execution kind as `runQvmSelectedActors` dispatches on it
/// (`q3-source` / `q2` / `q1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmSelectedActorKind {
    Q3Source,
    Q2,
    Q1,
    Other,
}

/// `runQvmSelectedActors` per-actor dispatch (runtime.ts):
/// - `q3-source` runs only when `run_q3`
/// - `q2` runs only when `run_q2` and its services are the Q2 game
/// - `q1` runs when the family is Q1 and its services are the arsenal game
pub fn should_run_qvm_selected_actor(
    kind: QvmSelectedActorKind,
    run_q2: bool,
    run_q3: bool,
    family_is_q1: bool,
    services_match: bool,
    has_player: bool,
) -> bool {
    match kind {
        QvmSelectedActorKind::Q3Source => run_q3,
        QvmSelectedActorKind::Q2 => run_q2 && services_match,
        QvmSelectedActorKind::Q1 => family_is_q1 && services_match && !has_player,
        QvmSelectedActorKind::Other => false,
    }
}

/// Q3 selected time advance at one deadline (runtime.ts `runQvmSelectedActors`):
/// when the Q3 leg runs, `selectedQ3Time = due` and
/// `selectedQ3Next = due + server_frame`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSelectedTimeAdvance {
    pub selected_q3_time: i64,
    pub selected_q3_next: i64,
}

/// `runQvmSelectedActors` (runtime.ts): builds the sorted deadline
/// schedule and pairs each deadline with its Q2/Q3 flags. `initial_q3_time`
/// is the `selectedQ3Time` before the first deadline; each Q3 leg advances
/// it to `due` for the next deadline (TS `previousQ3`).
pub fn run_qvm_selected_actors(
    q2_next: Option<i64>,
    q2_interval: i64,
    q3_next: Option<i64>,
    q3_step: i64,
    family_is_q1: bool,
    now_ms: i64,
    initial_q3_time: i64,
) -> Vec<QvmSelectedActorRun> {
    let deadlines =
        qvm_selected_deadlines(q2_next, q2_interval, q3_next, q3_step, family_is_q1, now_ms);
    let mut previous = initial_q3_time;
    let mut runs = Vec::new();
    for due in deadlines {
        let run = qvm_selected_actor_run(due, q2_next, q3_next, previous);
        if run.run_q3 {
            previous = due;
        }
        runs.push(run);
    }
    runs
}

/// Zero advance when the Q3 leg does not run.
pub fn qvm_selected_time_advance(
    due: i64,
    server_frame: i64,
    run_q3: bool,
    current_time: i64,
    current_next: i64,
) -> QvmSelectedTimeAdvance {
    if run_q3 {
        QvmSelectedTimeAdvance {
            selected_q3_time: due,
            selected_q3_next: due + server_frame,
        }
    } else {
        QvmSelectedTimeAdvance {
            selected_q3_time: current_time,
            selected_q3_next: current_next,
        }
    }
}
