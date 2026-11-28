// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod presentation declarations and executor.
//! Port of `src/compat/qvm/mod-presentation.ts`
//! (`validateQvmModPresentation`, body-mesh aggregation, and the
//! `QvmModPresentation` orchestration): artifact identity, the
//! `gameState_t` / centity / snapshot storage ranges, the mesh
//! shader field, call qualification for the initialize/refresh/
//! frame lists, the synchronous `refresh` / `advance` (frame) /
//! `weapons` (`weapon-presented`) executor legs, plus the
//! remaining orchestrator legs that fit over the injected-invoke
//! executor shape: `captureHost` / `restoreHost` for the
//! `qvm:component-client-v1` host checkpoint, `acceptScene`,
//! `initialize`, `consume`, `drawHud`, `release`, `close`, the
//! `current()` phase/`assertCurrent`/`RetiredPlayer` checks, and
//! the `context()` game-state publication feeding them. The
//! snapshot writes themselves go through [`GameDataView`] copies
//! during session frames. Actor identities are opaque `u64`
//! handles (session layer); saved references are the
//! `(slot, generation)` pairs the caller encodes/decodes.
//!
//! Caller-side (unchanged): the async `QvmModule::callAsync`
//! fan-out, module-owned memory and checkpoint bytes, the
//! `bindBody` scopes and `CG_R_ADDREFENTITYTOSCENE` trap
//! (`qvm_cgame_body` / `qvm_module` already port those), the
//! `consoleCommand` leg, the `context()` baseline merge and
//! event module-identity match, and the `assertCurrent` / actor
//! / live closures supplied per call.

use std::collections::BTreeMap;

use crate::qvm_entity_record::{qvm_entity_state_bytes, read_source_qvm_entity_state};
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_game_state::{write_source_qvm_game_state, QvmGameState, QVM_GAME_STATE_BYTES};
use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_memory::QvmMemory;
use crate::qvm_player_record::{
    qvm_player_state_bytes, read_source_qvm_player_state, write_source_qvm_player_state,
    QvmPlayerState,
};
use crate::qvm_presentation_checkpoint::{check_game_state, check_snapshot_entities};
use crate::qvm_snapshot_record::{qvm_snapshot_bytes, write_source_qvm_snapshot, SourceSnapshot};
use crate::qvm_user_command::QvmAbiProfile;

/// Centity table layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CentityStorage {
    pub address: usize,
    pub stride: usize,
    pub capacity: usize,
    pub state_offset: usize,
    pub origin_offset: usize,
}

/// Presentation storage declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationStorage {
    pub game_state: usize,
    pub time_words: Vec<usize>,
    pub frame_time_words: Vec<usize>,
    pub view_origin: Vec<usize>,
    pub view_axis: Vec<usize>,
    pub centities: CentityStorage,
    pub player_state: usize,
    pub snapshot: usize,
    pub snapshot_bytes: usize,
}

/// One declared presentation argument.
#[derive(Clone, Debug, PartialEq)]
pub enum PresentationArgument {
    Address { value: usize },
    Int32 { value: i32 },
    Float32 { value: f32 },
    Source { value: String },
}

/// One declared presentation call.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationCall {
    pub entry: usize,
    /// `when` in `contracts/qvm-mod-presentation.ts`: only
    /// `"weapon-presented"` is declared; `None` is an unconditional
    /// call.
    pub when: Option<String>,
    pub arguments: Vec<PresentationArgument>,
}

/// Body-mesh scope entry points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyScope {
    pub player_entry: usize,
    pub mesh_entry: usize,
    pub event_check_entry: usize,
}

/// `validateQvmModPresentation` storage half: every range must
/// fit inside the data image, and centity capacity must hold the
/// declared entity state.
pub fn validate_presentation_storage(
    image: &QvmImage,
    storage: &PresentationStorage,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    let end = (image.data_length + image.literal_length + image.bss_length) as usize;
    let range = |address: usize, size: usize| -> Result<(), String> {
        if size < 1 || address + size > end {
            return Err("Source presentation storage exceeds the original data image".to_string());
        }
        Ok(())
    };
    range(storage.game_state, QVM_GAME_STATE_BYTES)?;
    for &address in storage
        .time_words
        .iter()
        .chain(storage.frame_time_words.iter())
    {
        range(address, 4)?;
    }
    for &address in storage.view_origin.iter() {
        range(address, 12)?;
    }
    for &address in storage.view_axis.iter() {
        range(address, 36)?;
    }
    let entities = &storage.centities;
    range(entities.address, entities.stride * entities.capacity)?;
    let state_bytes = crate::qvm_entity_record::qvm_entity_state_bytes(profile);
    if entities.capacity < 1
        || entities.state_offset + state_bytes > entities.stride
        || entities.origin_offset + 12 > entities.stride
    {
        return Err("Source presentation centity layout is invalid".to_string());
    }
    let ps_bytes = qvm_player_state_bytes(QvmAbiProfile::Modern);
    range(storage.player_state, ps_bytes)?;
    range(storage.snapshot, storage.snapshot_bytes)?;
    if storage.player_state < storage.snapshot + storage.snapshot_bytes
        && storage.snapshot < storage.player_state + ps_bytes
    {
        return Err(
            "Event projection state must be separate from the viewing player's snapshot"
                .to_string(),
        );
    }
    Ok(())
}

/// `validateQvmModPresentation` call half: entries are source
/// functions with bounded arguments.
pub fn validate_presentation_call(
    image: &QvmImage,
    call: &PresentationCall,
    initializing: bool,
) -> Result<(), String> {
    let is_enter = image
        .instructions
        .get(call.entry)
        .is_some_and(|instruction| instruction.opcode == QvmOpcode::Enter as u8);
    if !is_enter || call.arguments.len() > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err("Source presentation call has no original function entry".to_string());
    }
    for argument in &call.arguments {
        match argument {
            PresentationArgument::Int32 { value: _ } => {}
            PresentationArgument::Float32 { value } => {
                if !value.is_finite() {
                    return Err("Source presentation float exceeds its ABI".to_string());
                }
            }
            PresentationArgument::Source { value }
                if initializing
                    && ["entity-state", "centity", "origin", "event", "parameter"]
                        .contains(&value.as_str()) =>
            {
                return Err(
                    "Source presentation initialization requires an event-independent context"
                        .to_string(),
                );
            }
            _ => {}
        }
    }
    Ok(())
}

/// Body-mesh aggregation: one pass per body part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyPart {
    Base,
    Torso,
    Legs,
    Weapon,
}

/// One mesh pass recorded through the body scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshPass {
    pub actor: u64,
    pub part: BodyPart,
    pub shader: i32,
}

/// Aggregate mesh passes per actor and part. `base` marks the
/// pass that carries the actor's base mesh.
pub fn aggregate_meshes(passes: &[MeshPass]) -> Vec<(u64, Vec<(BodyPart, i32)>)> {
    let mut out: Vec<(u64, Vec<(BodyPart, i32)>)> = Vec::new();
    for pass in passes {
        match out.iter_mut().find(|(actor, _)| *actor == pass.actor) {
            Some((_, parts)) => parts.push((pass.part, pass.shader)),
            None => out.push((pass.actor, vec![(pass.part, pass.shader)])),
        }
    }
    out
}

/// Snapshot projector: copy the player's state into the snapshot
/// storage word and publish the source game state right after it.
pub fn project_player_snapshot(
    data: &mut GameDataView,
    slot: i64,
    snapshot_word: usize,
    game_state_word: usize,
    game_state: &QvmGameState,
) -> Result<(), String> {
    let state = data.copy_player_state(slot)?;
    let bytes = qvm_player_state_bytes(data.abi_profile);
    let mut scratch = vec![0u8; bytes];
    crate::qvm_player_record::write_source_qvm_player_state(
        &mut scratch,
        &state,
        data.abi_profile,
    )?;
    data.memory_mut().write_bytes(snapshot_word, &scratch)?;
    write_source_qvm_game_state(data.memory_mut().memory_mut(), game_state_word, game_state)
}

/// `state.format` envelope for the component host checkpoint
/// (`hostState` in `mod-presentation.ts`).
pub const COMPONENT_CLIENT_FORMAT: &str = "qvm:component-client-v1";

/// `version` in the component host snapshot.
pub const COMPONENT_HOST_VERSION: i64 = 1;

/// `RetiredPlayer` message: the event actor left its client slot.
/// `consume` treats it as a benign early return, never a failure.
pub const RETIRED_PLAYER_ERROR: &str = "Source event actor no longer owns its original client slot";

/// Host-envelope check: the component-client format with no
/// random/callback payloads (`hostState` restore in TS).
pub fn check_component_client_format(
    format: &str,
    random_len: usize,
    callbacks_len: usize,
) -> Result<(), String> {
    if format != COMPONENT_CLIENT_FORMAT || random_len != 0 || callbacks_len != 0 {
        return Err("Invalid component client host checkpoint".to_string());
    }
    Ok(())
}

/// Saved actor reference (`SavedActorId` in TS): the caller maps
/// live `u64` handles to and from these pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedActor {
    pub slot: u32,
    pub generation: u32,
}

/// One scene actor row (`QvmSceneContext["actors"]` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneActorRow {
    pub slot: i32,
    pub owned: bool,
    pub actor: u64,
}

/// One saved scene actor row in the host snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSceneActor {
    pub slot: i32,
    pub owned: bool,
    pub actor: SavedActor,
}

/// One retained server command (`QvmSceneContext["commands"]` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneCommand {
    pub sequence: i32,
    pub arguments: Vec<String>,
}

/// Scene publication accepted by [`ModPresentationExecutor::accept_scene`]
/// (`QvmSceneContext` in TS). `snapshot.number` is assigned by
/// `accept_scene`; `baseline` is the nested restore scene (depth ≤ 1,
/// caller-enforced).
#[derive(Clone, Debug)]
pub struct SceneContext {
    pub revision: i64,
    pub game_state: QvmGameState,
    pub game_state_revision: i64,
    pub snapshot: SourceSnapshot,
    pub actors: Vec<SceneActorRow>,
    pub commands: Vec<SceneCommand>,
    pub baseline: Option<Box<SceneContext>>,
}

/// Player event delivered by `consume` (`Q3SourcePlayerEvent` in TS;
/// the module-identity half stays caller-side).
#[derive(Clone, Debug)]
pub struct SourcePlayerEvent {
    pub actor: u64,
    pub player_state: QvmPlayerState,
    pub event: i64,
    pub parameter: i64,
    pub origin: [f32; 3],
}

/// One retained snapshot in the host checkpoint: number plus
/// ABI-encoded bytes (`capturePresentationSnapshot` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSnapshot {
    pub number: i32,
    pub bytes: Vec<u8>,
}

/// Component host snapshot (`captureHost()` / `restoreHost()` in TS).
#[derive(Clone, Debug)]
pub struct ComponentHostSnapshot {
    pub version: i64,
    pub sequence: i64,
    pub revision: i64,
    pub frame: i64,
    pub hud_frame: i64,
    pub players: Vec<(i32, SavedActor)>,
    pub defaults: Option<Vec<u8>>,
    pub snapshots: Vec<SavedSnapshot>,
    pub snapshot_number: i64,
    pub scene_revision: i64,
    pub commands: Vec<SceneCommand>,
    pub arguments: Vec<String>,
    pub scene_actors: Vec<SavedSceneActor>,
    pub current_game_state: Option<QvmGameState>,
}

/// Bounds-checked little-endian store used by the orchestrator legs.
fn write_i32_le(memory: &mut [u8], address: usize, value: i32) -> Result<(), String> {
    let end = address.checked_add(4);
    if end.is_none_or(|end| end > memory.len()) {
        return Err("Source presentation storage exceeds the original data image".to_string());
    }
    memory[address..address + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Bounds-checked float store used by the orchestrator legs.
fn write_f32_le(memory: &mut [u8], address: usize, value: f32) -> Result<(), String> {
    let end = address.checked_add(4);
    if end.is_none_or(|end| end > memory.len()) {
        return Err("Source presentation storage exceeds the original data image".to_string());
    }
    memory[address..address + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Bounds-checked byte copy used by the orchestrator legs.
fn copy_bytes(memory: &mut [u8], address: usize, bytes: &[u8]) -> Result<(), String> {
    let end = address.checked_add(bytes.len());
    if end.is_none_or(|end| end > memory.len()) {
        return Err("Source presentation storage exceeds the original data image".to_string());
    }
    memory[address..address + bytes.len()].copy_from_slice(bytes);
    Ok(())
}

// -----------------------------------------------------------------
// LIVE EXECUTOR: `QvmModPresentation` (`mod-presentation.ts`). The
// async TS class drives `QvmModule::callAsync` with `current()`
// phase checks, `view()` storage writes, and `word()` argument
// resolution. Rust has no future executor, so the legs are
// synchronous over an injected invoke wrapping
// `QvmModule::call(&mut self, words, entry)`; the caller owns the
// module and its memory (memory arrives as an optional slice,
// like the pre-existing refresh/frame legs). `scene_runtime`
// selects the `qvm-scene` error legs for event projection
// arguments. The `assertCurrent` / actor / live hooks of
// `current()` arrive as closures with each lifecycle call.
// Scene traps (`sceneSyscall`) and body scopes (`bindBody`) are
// already ported in `qvm_module` / `qvm_cgame_body` and stay
// caller-side here.
// -----------------------------------------------------------------

/// Per-frame presentation context (`QvmPresentationContext` in
/// `mod-presentation.ts`, event-independent subset).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationContext {
    pub game_state_revision: i64,
    pub frame_time_ms: i32,
    pub time_ms: i32,
    pub client_number: i32,
    pub server_command_sequence: i32,
    pub view_origin: [f32; 3],
    pub view_axis: Option<[[f32; 3]; 3]>,
    /// `weaponPresented` in TS: `None` when the source has no
    /// current owner, which `weapon-presented` calls reject.
    pub weapon_presented: Option<bool>,
}

/// Lifecycle phase (`phase` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationPhase {
    Created,
    Initialized,
    Failed,
    Closed,
}

/// Synchronous presentation orchestrator over an injected invoke.
///
/// `invoke` wraps `QvmModule::call(words, entry)`; `view_memory`
/// is the module's guest bytes backing the declared storage
/// (`module.memory.bytes_mut` equivalent supplied by the
/// caller). `scene_runtime` selects the `qvm-scene` error legs
/// for event projection arguments. Mirrors the `QvmModPresentation`
/// field surface (`phase`, `sequence`, `revision`, `frame`,
/// `hudFrame`, `snapshotNumber`, `busy`, `players`, scene ring,
/// `commands`, `arguments_`, centity defaults, published game
/// state, active event, restore flag) over the pre-existing
/// cursor fields.
pub struct ModPresentationExecutor {
    pub phase: PresentationPhase,
    pub sequence: i64,
    pub revision: i64,
    pub frame: i64,
    pub hud_frame: i64,
    pub snapshot_number: i64,
    pub busy: bool,
    pub scene_revision: i64,
    pub players: BTreeMap<i32, u64>,
    pub scene_actors: BTreeMap<i32, SceneActorRow>,
    pub snapshots: BTreeMap<i32, SourceSnapshot>,
    pub commands: BTreeMap<i32, Vec<String>>,
    /// `arguments_` in TS: argv of the most recent server command.
    pub server_arguments: Vec<String>,
    pub defaults: Option<Vec<u8>>,
    pub current_game_state: Option<QvmGameState>,
    /// `activeEvent` in TS: set while `consume` runs.
    pub active_event: Option<SourcePlayerEvent>,
    /// `restoringScene` in TS: set while `initialize` replays
    /// snapshots; the caller mirrors it to the body submissions.
    pub restoring_scene: bool,
}

impl ModPresentationExecutor {
    pub fn new() -> Self {
        Self {
            phase: PresentationPhase::Created,
            sequence: -1,
            revision: -1,
            frame: -1,
            hud_frame: -1,
            snapshot_number: 0,
            busy: false,
            scene_revision: -1,
            players: BTreeMap::new(),
            scene_actors: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            commands: BTreeMap::new(),
            server_arguments: Vec::new(),
            defaults: None,
            current_game_state: None,
            active_event: None,
            restoring_scene: false,
        }
    }

    /// Test/host seam for `phase = "initialized"`.
    pub fn mark_initialized(&mut self) {
        self.phase = PresentationPhase::Initialized;
    }

    fn check_phase(&self) -> Result<(), String> {
        match self.phase {
            PresentationPhase::Created => Ok(()),
            PresentationPhase::Initialized => Ok(()),
            PresentationPhase::Closed => Err("Source presentation is closed".to_string()),
            PresentationPhase::Failed => Err("Source presentation is failed".to_string()),
        }
    }

    /// `current()` in `mod-presentation.ts`: `assertCurrent`
    /// first, then the phase gate, then the `RetiredPlayer`
    /// check for an event actor that left its client slot.
    /// `slot_owner` maps a client number to its current actor;
    /// `live` tests actor liveness.
    pub fn current(
        &self,
        assert_current: &dyn Fn() -> Result<(), String>,
        event: Option<&SourcePlayerEvent>,
        slot_owner: &dyn Fn(i32) -> Option<u64>,
        live: &dyn Fn(u64) -> bool,
    ) -> Result<(), String> {
        assert_current()?;
        self.check_phase()?;
        if let Some(event) = event {
            if !live(event.actor)
                || slot_owner(event.player_state.client_number) != Some(event.actor)
            {
                return Err(RETIRED_PLAYER_ERROR.to_string());
            }
        }
        Ok(())
    }

    /// `captureCheckpoint()` gate: idle initialized owner. The
    /// caller invokes [`ModPresentationExecutor::current`] first,
    /// then this gate around the module checkpoint bytes.
    pub fn check_checkpoint(&self) -> Result<(), String> {
        if self.phase != PresentationPhase::Initialized || self.busy {
            return Err("Component checkpoint requires an idle initialized cgame".to_string());
        }
        Ok(())
    }

    /// `restoreCheckpoint()` gate: uninitialized idle owner.
    pub fn check_restore(&self) -> Result<(), String> {
        if self.phase != PresentationPhase::Created || self.busy {
            return Err("Component restore requires an uninitialized cgame".to_string());
        }
        Ok(())
    }

    /// `lastSequence` in TS.
    pub fn last_sequence(&self) -> i64 {
        self.sequence
    }

    /// `arguments` getter in TS (the in-flight console
    /// `commandArguments` stays caller-side).
    pub fn arguments(&self) -> &[String] {
        &self.server_arguments
    }

    /// `context()` game-state publication: remember the source
    /// game state for the scene traps and copy it into guest
    /// storage when the revision changed (`Ok(true)` when the
    /// new revision was published, `Ok(false)` when unchanged).
    /// Without module memory the copy is caller-side.
    pub fn publish_game_state(
        &mut self,
        memory: Option<&mut [u8]>,
        storage: &PresentationStorage,
        game_state: &QvmGameState,
        game_state_revision: i64,
    ) -> Result<bool, String> {
        self.current_game_state = Some(game_state.clone());
        if game_state_revision == self.revision {
            return Ok(false);
        }
        if let Some(memory) = memory {
            if game_state.string_data.len() != 16_000 {
                return Err("Invalid source gameState_t extent".to_string());
            }
            for (index, offset) in game_state.string_offsets.iter().enumerate() {
                write_i32_le(memory, storage.game_state + index * 4, *offset)?;
            }
            copy_bytes(memory, storage.game_state + 4096, &game_state.string_data)?;
            write_i32_le(
                memory,
                storage.game_state + QVM_GAME_STATE_BYTES - 4,
                game_state.data_count,
            )?;
        }
        Ok(true)
    }

    /// `captureHost()` in TS: must run while idle; the body
    /// scopes and in-flight console arguments stay caller-side
    /// (the caller must not capture mid-scope).
    pub fn capture_host(
        &self,
        profile: QvmAbiProfile,
        save_actor: &dyn Fn(u64) -> SavedActor,
    ) -> Result<ComponentHostSnapshot, String> {
        if self.phase != PresentationPhase::Initialized
            || self.busy
            || self.active_event.is_some()
            || self.restoring_scene
        {
            return Err("Cannot checkpoint an active component call".to_string());
        }
        let mut snapshots = Vec::with_capacity(self.snapshots.len());
        for (number, snapshot) in &self.snapshots {
            snapshots.push(SavedSnapshot {
                number: *number,
                bytes: Self::encode_snapshot(snapshot, profile)?,
            });
        }
        Ok(ComponentHostSnapshot {
            version: COMPONENT_HOST_VERSION,
            sequence: self.sequence,
            revision: self.revision,
            frame: self.frame,
            hud_frame: self.hud_frame,
            players: self
                .players
                .iter()
                .map(|(slot, actor)| (*slot, save_actor(*actor)))
                .collect(),
            defaults: self.defaults.clone(),
            snapshots,
            snapshot_number: self.snapshot_number,
            scene_revision: self.scene_revision,
            commands: self
                .commands
                .iter()
                .map(|(sequence, arguments)| SceneCommand {
                    sequence: *sequence,
                    arguments: arguments.clone(),
                })
                .collect(),
            arguments: self.server_arguments.clone(),
            scene_actors: self
                .scene_actors
                .values()
                .map(|row| SavedSceneActor {
                    slot: row.slot,
                    owned: row.owned,
                    actor: save_actor(row.actor),
                })
                .collect(),
            current_game_state: self.current_game_state.clone(),
        })
    }

    /// `restoreHost()` in TS: rehydrate cursors, retained
    /// snapshots/commands, centity defaults, and the published
    /// game state from a captured host snapshot.
    pub fn restore_host(
        &mut self,
        snapshot: &ComponentHostSnapshot,
        storage: &PresentationStorage,
        profile: QvmAbiProfile,
        resolve: &dyn Fn(SavedActor) -> u64,
    ) -> Result<(), String> {
        if snapshot.version != COMPONENT_HOST_VERSION {
            return Err("Invalid component host checkpoint version".to_string());
        }
        let entities = &storage.centities;
        if snapshot.sequence < -1
            || snapshot.revision < -1
            || snapshot.frame < -1
            || snapshot.hud_frame < -1
        {
            return Err("Invalid component host checkpoint".to_string());
        }
        self.sequence = snapshot.sequence;
        self.revision = snapshot.revision;
        self.frame = snapshot.frame;
        self.hud_frame = snapshot.hud_frame;
        let defaults = snapshot
            .defaults
            .as_ref()
            .filter(|bytes| bytes.len() == entities.stride * entities.capacity)
            .cloned();
        if defaults.is_none() {
            return Err("invalid default centity bytes".to_string());
        }
        self.defaults = defaults;
        if snapshot.snapshot_number < 0 {
            return Err("invalid snapshot ring".to_string());
        }
        self.snapshot_number = snapshot.snapshot_number;
        if snapshot.scene_revision < -1 {
            return Err("invalid snapshot ring".to_string());
        }
        self.scene_revision = snapshot.scene_revision;
        self.players.clear();
        self.scene_actors.clear();
        self.snapshots.clear();
        self.commands.clear();
        for (slot, actor) in &snapshot.players {
            if *slot < 0 || (*slot as usize) >= entities.capacity || self.players.contains_key(slot)
            {
                return Err("invalid saved centity owner".to_string());
            }
            self.players.insert(*slot, resolve(*actor));
        }
        for saved in &snapshot.snapshots {
            let number = saved.number as i64;
            if self.snapshots.contains_key(&saved.number)
                || number > snapshot.snapshot_number
                || number <= snapshot.snapshot_number - 32
            {
                return Err("invalid snapshot ring".to_string());
            }
            let decoded = Self::decode_snapshot(saved.number, &saved.bytes, profile)?;
            self.snapshots.insert(saved.number, decoded);
        }
        for command in &snapshot.commands {
            if self.commands.contains_key(&command.sequence) {
                return Err("duplicate saved server command".to_string());
            }
            self.commands
                .insert(command.sequence, command.arguments.clone());
        }
        self.server_arguments = snapshot.arguments.clone();
        for row in &snapshot.scene_actors {
            if row.slot < 0
                || (row.slot as usize) >= entities.capacity
                || self.scene_actors.contains_key(&row.slot)
            {
                return Err("invalid saved scene owner".to_string());
            }
            self.scene_actors.insert(
                row.slot,
                SceneActorRow {
                    slot: row.slot,
                    owned: row.owned,
                    actor: resolve(row.actor),
                },
            );
        }
        if let Some(state) = &snapshot.current_game_state {
            let offsets: Vec<i64> = state
                .string_offsets
                .iter()
                .map(|value| *value as i64)
                .collect();
            check_game_state(
                1024,
                state.string_data.len(),
                state.data_count as i64,
                &offsets,
            )?;
        }
        self.current_game_state = snapshot.current_game_state.clone();
        Ok(())
    }

    /// `acceptScene()` in TS: publish a new scene revision, or
    /// `Ok(false)` when already current. Replaced owners restore
    /// their centity defaults from the captured copy; the
    /// snapshot ring retains the newest 32 numbers and server
    /// commands older than 64 sequences are pruned. Baseline
    /// seeding of the one-shot event cursors uses the declared
    /// `previous_event` / `snapshot_time` offsets.
    #[allow(clippy::too_many_arguments)]
    pub fn accept_scene(
        &mut self,
        scene: &SceneContext,
        baseline: bool,
        scene_runtime: bool,
        storage: &PresentationStorage,
        event_entity_type: i32,
        previous_event: usize,
        snapshot_time: usize,
        memory: Option<&mut [u8]>,
    ) -> Result<bool, String> {
        if scene.revision < self.scene_revision {
            return Err("Component scene publication moved backward".to_string());
        }
        if scene.revision == self.scene_revision {
            return Ok(false);
        }
        if !scene_runtime || self.defaults.is_none() {
            return Err("Component scene has no initialized caller storage".to_string());
        }
        let entities = &storage.centities;
        let mut memory = memory;
        self.scene_actors.clear();
        for row in &scene.actors {
            if row.slot < 0 || (row.slot as usize) >= entities.capacity {
                return Err("Component source actor exceeds cgame centities".to_string());
            }
            if let Some(previous) = self.players.get(&row.slot).copied() {
                if previous != row.actor {
                    if let Some(memory_slice) = memory.as_deref_mut() {
                        let defaults = self.defaults.as_ref().expect("defaults checked above");
                        let start = row.slot as usize * entities.stride;
                        let end = start.checked_add(entities.stride);
                        if end.is_none_or(|end| end > defaults.len()) {
                            return Err("Source centity defaults are unavailable".to_string());
                        }
                        copy_bytes(
                            memory_slice,
                            entities.address + start,
                            &defaults[start..start + entities.stride],
                        )?;
                    }
                }
            }
            self.players.insert(row.slot, row.actor);
            self.scene_actors.insert(row.slot, row.clone());
        }
        if baseline {
            if previous_event
                .checked_add(4)
                .is_none_or(|end| end > entities.stride)
                || snapshot_time
                    .checked_add(4)
                    .is_none_or(|end| end > entities.stride)
            {
                return Err("Source centity event cursor exceeds its record".to_string());
            }
            for state in &scene.snapshot.entities {
                if state.number < 0 || (state.number as usize) >= entities.capacity {
                    return Err("Component snapshot entity exceeds cgame centities".to_string());
                }
                if let Some(memory_slice) = memory.as_deref_mut() {
                    let base = entities.address + state.number as usize * entities.stride;
                    let value = if state.e_type > event_entity_type {
                        1
                    } else {
                        state.event
                    };
                    write_i32_le(memory_slice, base + previous_event, value)?;
                    write_i32_le(
                        memory_slice,
                        base + snapshot_time,
                        scene.snapshot.server_time,
                    )?;
                }
            }
        }
        self.scene_revision = scene.revision;
        for command in &scene.commands {
            self.commands
                .insert(command.sequence, command.arguments.clone());
        }
        let cutoff = scene.snapshot.server_command_sequence as i64 - 64;
        let expired: Vec<i32> = self
            .commands
            .keys()
            .copied()
            .filter(|sequence| (*sequence as i64) <= cutoff)
            .collect();
        for sequence in expired {
            self.commands.remove(&sequence);
        }
        if self.snapshot_number >= i32::MAX as i64 {
            return Err("Component snapshot number overflow".to_string());
        }
        self.snapshot_number += 1;
        let number = self.snapshot_number as i32;
        let mut stored = scene.snapshot.clone();
        stored.number = number;
        self.snapshots.insert(number, stored);
        self.snapshots.remove(&(number - 32));
        Ok(true)
    }

    fn encode_snapshot(
        snapshot: &SourceSnapshot,
        profile: QvmAbiProfile,
    ) -> Result<Vec<u8>, String> {
        let size = qvm_snapshot_bytes(profile);
        let mut memory = QvmMemory::new(vec![0u8; size.next_power_of_two()])?;
        write_source_qvm_snapshot(&mut memory, 0, snapshot, profile)?;
        Ok(memory.bytes()[..size].to_vec())
    }

    fn decode_snapshot(
        number: i32,
        bytes: &[u8],
        profile: QvmAbiProfile,
    ) -> Result<SourceSnapshot, String> {
        let size = qvm_snapshot_bytes(profile);
        if bytes.len() != size {
            return Err("invalid source snapshot extent".to_string());
        }
        let ps_bytes = qvm_player_state_bytes(profile);
        let entity_bytes = qvm_entity_state_bytes(profile);
        let read_i32 = |offset: usize| -> i32 {
            i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
        };
        let count = read_i32(44 + ps_bytes);
        check_snapshot_entities(count)?;
        let player_state = read_source_qvm_player_state(&bytes[44..44 + ps_bytes], profile)?;
        let mut area_mask = [0u8; 32];
        area_mask.copy_from_slice(&bytes[12..44]);
        let mut entities = Vec::with_capacity(count as usize);
        for index in 0..count as usize {
            let start = 48 + ps_bytes + index * entity_bytes;
            entities.push(read_source_qvm_entity_state(
                &bytes[start..start + entity_bytes],
                profile,
            )?);
        }
        Ok(SourceSnapshot {
            number,
            server_time: read_i32(8),
            flags: read_i32(0),
            area_mask,
            player_state,
            entities,
            server_command_sequence: read_i32(size - 4),
        })
    }

    fn fail<T>(&mut self, error: String) -> Result<T, String> {
        if self.phase != PresentationPhase::Closed {
            self.phase = PresentationPhase::Failed;
        }
        Err(error)
    }

    /// `context()` frame-context validation in
    /// `mod-presentation.ts`: revision monotonicity plus frame
    /// time / view origin finiteness.
    fn check_context(&self, ctx: &PresentationContext) -> Result<(), String> {
        if ctx.game_state_revision < 0 || ctx.game_state_revision < self.revision {
            return Err("Source gameState revision is invalid or stale".to_string());
        }
        if ctx.frame_time_ms < 0 || !ctx.view_origin.iter().all(|value| value.is_finite()) {
            return Err("Source presentation frame context is invalid".to_string());
        }
        Ok(())
    }

    /// `view()` storage writes: time/frameTime words, view
    /// origins, and the viewing camera axis when declared.
    pub fn write_view(
        memory: &mut [u8],
        storage: &PresentationStorage,
        ctx: &PresentationContext,
    ) -> Result<(), String> {
        let write_i32 = |memory: &mut [u8], address: usize, value: i32| -> Result<(), String> {
            let end = address.checked_add(4);
            if end.is_none_or(|end| end > memory.len()) {
                return Err(
                    "Source presentation storage exceeds the original data image".to_string(),
                );
            }
            memory[address..address + 4].copy_from_slice(&value.to_le_bytes());
            Ok(())
        };
        let write_vector =
            |memory: &mut [u8], address: usize, value: [f32; 3]| -> Result<(), String> {
                for (index, component) in value.iter().enumerate() {
                    let offset = address + index * 4;
                    let end = offset.checked_add(4);
                    if end.is_none_or(|end| end > memory.len()) {
                        return Err(
                            "Source presentation storage exceeds the original data image"
                                .to_string(),
                        );
                    }
                    memory[offset..offset + 4].copy_from_slice(&component.to_le_bytes());
                }
                Ok(())
            };
        for &address in storage.time_words.iter() {
            write_i32(memory, address, ctx.time_ms)?;
        }
        for &address in storage.frame_time_words.iter() {
            write_i32(memory, address, ctx.frame_time_ms)?;
        }
        for &address in storage.view_origin.iter() {
            write_vector(memory, address, ctx.view_origin)?;
        }
        if !storage.view_axis.is_empty() {
            let Some(axis) = ctx.view_axis else {
                return Err(
                    "Declared original view storage requires the actual viewing camera axis"
                        .to_string(),
                );
            };
            for &address in storage.view_axis.iter() {
                for (index, vector) in axis.iter().enumerate() {
                    write_vector(memory, address + index * 12, *vector)?;
                }
            }
        }
        Ok(())
    }

    /// `word()` argument resolution in `mod-presentation.ts`
    /// (event-independent sources; player-event sources require
    /// a source player event and are rejected here).
    pub fn word(
        &self,
        argument: &PresentationArgument,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        scene_runtime: bool,
    ) -> Result<i32, String> {
        self.word_inner(argument, ctx, storage, scene_runtime, None)
    }

    /// `word()` with a source player event (`consume` leg).
    pub fn word_with_event(
        &self,
        argument: &PresentationArgument,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        scene_runtime: bool,
        event: &SourcePlayerEvent,
    ) -> Result<i32, String> {
        self.word_inner(argument, ctx, storage, scene_runtime, Some(event))
    }

    fn word_inner(
        &self,
        argument: &PresentationArgument,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        scene_runtime: bool,
        event: Option<&SourcePlayerEvent>,
    ) -> Result<i32, String> {
        match argument {
            PresentationArgument::Int32 { value } => Ok(*value),
            PresentationArgument::Float32 { value } => Ok(value.to_bits() as i32),
            PresentationArgument::Address { value } => Ok(*value as i32),
            PresentationArgument::Source { value } => match value.as_str() {
                "snapshot-number" => Ok((self.snapshot_number - 1).max(0) as i32),
                "server-command-sequence" => Ok(ctx.server_command_sequence),
                "client-number" => Ok(ctx.client_number),
                "time" => Ok(ctx.time_ms),
                "player-state" => {
                    if scene_runtime {
                        return Err("Scene calls cannot borrow event projection state".to_string());
                    }
                    Ok(storage.player_state as i32)
                }
                "snapshot" => {
                    if scene_runtime {
                        return Err(
                            "Scene snapshots are supplied by original engine traps".to_string()
                        );
                    }
                    Ok(storage.snapshot as i32)
                }
                "entity-state" | "centity" | "origin" | "event" | "parameter" => {
                    let Some(event) = event else {
                        return Err("Original call requires a source player event".to_string());
                    };
                    if scene_runtime {
                        return Err("Original call requires a source player event".to_string());
                    }
                    let entity = (storage.centities.address as i64
                        + event.player_state.client_number as i64 * storage.centities.stride as i64)
                        as i32;
                    match value.as_str() {
                        "entity-state" => Ok(entity + storage.centities.state_offset as i32),
                        "centity" => Ok(entity),
                        "origin" => Ok(entity + storage.centities.origin_offset as i32),
                        "event" => Ok(event.event as i32),
                        _ => Ok(event.parameter as i32),
                    }
                }
                _ => Err("Original call requires a source player event".to_string()),
            },
        }
    }

    /// `call()` in `mod-presentation.ts` with the
    /// `weapon-presented` gate. Returns `Ok(true)` when the call
    /// executed and `Ok(false)` when skipped.
    pub fn call(
        &mut self,
        call: &PresentationCall,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
    ) -> Result<bool, String> {
        self.check_phase()?;
        if call.when.as_deref() == Some("weapon-presented") {
            let Some(selected) = ctx.weapon_presented else {
                return Err(
                    "Original weapon presentation requires a current source owner".to_string(),
                );
            };
            if !selected {
                return Ok(false);
            }
        }
        if let Some(memory) = view_memory {
            Self::write_view(memory, storage, ctx)?;
        }
        let mut words = Vec::with_capacity(call.arguments.len());
        for argument in &call.arguments {
            words.push(self.word(argument, ctx, storage, scene_runtime)?);
        }
        invoke(&words, call.entry)?;
        Ok(true)
    }

    /// `call()` with a source player event (`consume` project /
    /// event legs): `current()` with the event before and after
    /// the invoke, `word()` event sources resolved.
    #[allow(clippy::too_many_arguments)]
    pub fn call_with_event(
        &mut self,
        call: &PresentationCall,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        event: &SourcePlayerEvent,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
        slot_owner: &dyn Fn(i32) -> Option<u64>,
        live: &dyn Fn(u64) -> bool,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<bool, String> {
        self.current(assert_current, Some(event), slot_owner, live)?;
        if call.when.as_deref() == Some("weapon-presented") {
            let Some(selected) = ctx.weapon_presented else {
                return Err(
                    "Original weapon presentation requires a current source owner".to_string(),
                );
            };
            if !selected {
                return Ok(false);
            }
        }
        if let Some(memory) = view_memory {
            Self::write_view(memory, storage, ctx)?;
        }
        let mut words = Vec::with_capacity(call.arguments.len());
        for argument in &call.arguments {
            words.push(self.word_with_event(argument, ctx, storage, scene_runtime, event)?);
        }
        invoke(&words, call.entry)?;
        self.current(assert_current, Some(event), slot_owner, live)?;
        Ok(true)
    }

    /// `refresh()` in `mod-presentation.ts`: no-op when the
    /// source gameState revision is unchanged.
    pub fn refresh(
        &mut self,
        calls: &[PresentationCall],
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
    ) -> Result<bool, String> {
        if ctx.game_state_revision == self.revision {
            return Ok(false);
        }
        self.check_context(ctx)?;
        let mut view_memory = view_memory;
        for call in calls {
            let executed = self.call(
                call,
                ctx,
                storage,
                view_memory.as_deref_mut(),
                scene_runtime,
                invoke,
            )?;
            let _ = executed;
        }
        self.revision = ctx.game_state_revision;
        Ok(true)
    }

    /// `advance()` in `mod-presentation.ts`: one caller frame —
    /// refresh, then every declared frame call. Returns `Ok(true)`
    /// when a new frame sequence ran.
    pub fn advance(
        &mut self,
        frame_sequence: i64,
        frame_calls: &[PresentationCall],
        refresh_calls: &[PresentationCall],
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
    ) -> Result<bool, String> {
        if self.busy || self.phase != PresentationPhase::Initialized {
            return Err("Source presentation frame requires an idle initialized owner".to_string());
        }
        if frame_sequence < 0 {
            return Err("Invalid source presentation frame sequence".to_string());
        }
        if frame_sequence <= self.frame {
            return Ok(false);
        }
        self.frame = frame_sequence;
        self.busy = true;
        if let Err(error) = self.check_context(ctx) {
            self.busy = false;
            return Err(error);
        }
        let mut view_memory = view_memory;
        match self.refresh(
            refresh_calls,
            ctx,
            storage,
            view_memory.as_deref_mut(),
            scene_runtime,
            invoke,
        ) {
            Ok(_) => {}
            Err(error) => {
                self.busy = false;
                return self.fail(error);
            }
        }
        for call in frame_calls {
            match self.call(
                call,
                ctx,
                storage,
                view_memory.as_deref_mut(),
                scene_runtime,
                invoke,
            ) {
                Ok(_) => {}
                Err(error) => {
                    self.busy = false;
                    return self.fail(error);
                }
            }
        }
        self.busy = false;
        Ok(true)
    }

    /// `initialize()` in `mod-presentation.ts`: run the declared
    /// initialize calls, capture the centity defaults, flip to
    /// initialized, and (for `qvm-scene`) publish the baseline
    /// scene with a snapshot replay. The caller merges the frame
    /// context with the baseline when a baseline scene is
    /// present. `server_command_sequence` / `previous_event` /
    /// `snapshot_time` are the declared storage words caller
    /// passes for the scene legs.
    #[allow(clippy::too_many_arguments)]
    pub fn initialize(
        &mut self,
        baseline_sequence: i64,
        initialize_calls: &[PresentationCall],
        ctx: &PresentationContext,
        scene: Option<&SceneContext>,
        snapshot_calls: &[PresentationCall],
        server_command_sequence: usize,
        storage: &PresentationStorage,
        event_entity_type: i32,
        previous_event: usize,
        snapshot_time: usize,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        self.current(assert_current, None, &|_| None, &|_| false)?;
        if self.busy || self.phase != PresentationPhase::Created || baseline_sequence < -1 {
            return Err("Invalid source presentation initialization".to_string());
        }
        self.busy = true;
        self.sequence = baseline_sequence;
        let outcome = self.initialize_steps(
            initialize_calls,
            ctx,
            scene,
            snapshot_calls,
            server_command_sequence,
            storage,
            event_entity_type,
            previous_event,
            snapshot_time,
            view_memory,
            scene_runtime,
            invoke,
        );
        self.busy = false;
        match outcome {
            Ok(()) => Ok(()),
            Err(error) => self.fail(error),
        }
    }

    fn initialize_steps(
        &mut self,
        initialize_calls: &[PresentationCall],
        ctx: &PresentationContext,
        scene: Option<&SceneContext>,
        snapshot_calls: &[PresentationCall],
        server_command_sequence: usize,
        storage: &PresentationStorage,
        event_entity_type: i32,
        previous_event: usize,
        snapshot_time: usize,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
    ) -> Result<(), String> {
        self.check_context(ctx)?;
        let mut view_memory = view_memory;
        for call in initialize_calls {
            self.call(
                call,
                ctx,
                storage,
                view_memory.as_deref_mut(),
                scene_runtime,
                invoke,
            )?;
        }
        self.revision = ctx.game_state_revision;
        let entities = &storage.centities;
        let Some(memory) = view_memory.as_deref_mut() else {
            return Err("Source presentation initialization requires module memory".to_string());
        };
        let length = entities.stride * entities.capacity;
        let end = entities.address.checked_add(length);
        if end.is_none_or(|end| end > memory.len()) {
            return Err("Source presentation storage exceeds the original data image".to_string());
        }
        self.defaults = Some(memory[entities.address..entities.address + length].to_vec());
        self.phase = PresentationPhase::Initialized;
        if let Some(scene) = scene {
            self.current_game_state = Some(scene.game_state.clone());
        }
        if scene_runtime {
            let Some(scene) = scene else {
                return Err("Scene declaration requires real source snapshots".to_string());
            };
            if let Some(memory_slice) = view_memory.as_deref_mut() {
                write_i32_le(
                    memory_slice,
                    server_command_sequence,
                    scene.snapshot.server_command_sequence,
                )?;
            } else {
                return Err("Source presentation initialization requires module memory".to_string());
            }
            if let Some(baseline) = &scene.baseline {
                self.accept_scene(
                    baseline,
                    true,
                    scene_runtime,
                    storage,
                    event_entity_type,
                    previous_event,
                    snapshot_time,
                    view_memory.as_deref_mut(),
                )?;
                self.restoring_scene = true;
                let mut snapshots_result = Ok(());
                for call in snapshot_calls {
                    if let Err(error) = self.call(
                        call,
                        ctx,
                        storage,
                        view_memory.as_deref_mut(),
                        scene_runtime,
                        invoke,
                    ) {
                        snapshots_result = Err(error);
                        break;
                    }
                }
                self.restoring_scene = false;
                snapshots_result?;
            }
        }
        Ok(())
    }

    /// `consume()` in `mod-presentation.ts`: deliver one player
    /// event — refresh, player-state projection, entity event
    /// seeding, and the event call. A retired actor is a benign
    /// early return; other errors fail the executor. The event
    /// module-identity match stays caller-side.
    #[allow(clippy::too_many_arguments)]
    pub fn consume(
        &mut self,
        event: &SourcePlayerEvent,
        sequence: i64,
        refresh_calls: &[PresentationCall],
        project_calls: &[PresentationCall],
        event_call: &PresentationCall,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        profile: QvmAbiProfile,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
        slot_owner: &dyn Fn(i32) -> Option<u64>,
        live: &dyn Fn(u64) -> bool,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        self.current(assert_current, None, slot_owner, live)?;
        if self.busy || self.phase != PresentationPhase::Initialized {
            return Err("Source presentation event requires an idle initialized owner".to_string());
        }
        if sequence < 0 {
            return Err("Invalid source event delivery sequence".to_string());
        }
        if sequence <= self.sequence {
            return Ok(());
        }
        if scene_runtime {
            return Err("Scene presentation owns events through original snapshots".to_string());
        }
        let entities = &storage.centities;
        let slot = event.player_state.client_number;
        if slot < 0 || (slot as usize) >= entities.capacity {
            return Err("Source player event exceeds the declared centity array".to_string());
        }
        if event.event < i32::MIN as i64
            || event.event > i32::MAX as i64
            || event.parameter < i32::MIN as i64
            || event.parameter > i32::MAX as i64
        {
            return Err("Source presentation value exceeds int32".to_string());
        }
        if !event.origin.iter().all(|value| value.is_finite()) {
            return Err("Source player event has a nonfinite origin".to_string());
        }
        self.sequence = sequence;
        self.busy = true;
        self.active_event = Some(event.clone());
        let outcome = self.consume_steps(
            event,
            refresh_calls,
            project_calls,
            event_call,
            ctx,
            storage,
            profile,
            view_memory,
            scene_runtime,
            invoke,
            slot_owner,
            live,
            assert_current,
        );
        self.busy = false;
        self.active_event = None;
        match outcome {
            Ok(()) => Ok(()),
            Err(error) if error == RETIRED_PLAYER_ERROR => Ok(()),
            Err(error) => self.fail(error),
        }
    }

    fn consume_steps(
        &mut self,
        event: &SourcePlayerEvent,
        refresh_calls: &[PresentationCall],
        project_calls: &[PresentationCall],
        event_call: &PresentationCall,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        profile: QvmAbiProfile,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
        slot_owner: &dyn Fn(i32) -> Option<u64>,
        live: &dyn Fn(u64) -> bool,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        self.current(assert_current, Some(event), slot_owner, live)?;
        let entities = &storage.centities;
        let slot = event.player_state.client_number;
        let entity = entities.address + slot as usize * entities.stride;
        let mut view_memory = view_memory;
        if self.players.get(&slot).copied() != Some(event.actor) {
            let Some(defaults) = self.defaults.as_ref() else {
                return Err("Source centity defaults are unavailable".to_string());
            };
            let Some(memory) = view_memory.as_deref_mut() else {
                return Err("Source presentation event requires module memory".to_string());
            };
            let start = slot as usize * entities.stride;
            let end = start.checked_add(entities.stride);
            if end.is_none_or(|end| end > defaults.len()) {
                return Err("Source centity defaults are unavailable".to_string());
            }
            copy_bytes(memory, entity, &defaults[start..start + entities.stride])?;
            self.players.insert(slot, event.actor);
        }
        self.refresh(
            refresh_calls,
            ctx,
            storage,
            view_memory.as_deref_mut(),
            scene_runtime,
            invoke,
        )?;
        {
            let ps_bytes = qvm_player_state_bytes(profile);
            let mut scratch = vec![0u8; ps_bytes];
            write_source_qvm_player_state(&mut scratch, &event.player_state, profile)?;
            let Some(memory) = view_memory.as_deref_mut() else {
                return Err("Source presentation event requires module memory".to_string());
            };
            copy_bytes(memory, storage.player_state, &scratch)?;
        }
        for call in project_calls {
            self.call_with_event(
                call,
                ctx,
                storage,
                view_memory.as_deref_mut(),
                scene_runtime,
                event,
                invoke,
                slot_owner,
                live,
                assert_current,
            )?;
        }
        {
            let Some(memory) = view_memory.as_deref_mut() else {
                return Err("Source presentation event requires module memory".to_string());
            };
            write_i32_le(
                memory,
                entity + entities.state_offset + 180,
                event.event as i32,
            )?;
            write_i32_le(
                memory,
                entity + entities.state_offset + 184,
                event.parameter as i32,
            )?;
            write_f32_le(memory, entity + entities.origin_offset, event.origin[0])?;
            write_f32_le(memory, entity + entities.origin_offset + 4, event.origin[1])?;
            write_f32_le(memory, entity + entities.origin_offset + 8, event.origin[2])?;
        }
        self.call_with_event(
            event_call,
            ctx,
            storage,
            view_memory,
            scene_runtime,
            event,
            invoke,
            slot_owner,
            live,
            assert_current,
        )?;
        Ok(())
    }

    /// `advance()` with the `qvm-scene` leg: refresh, publish the
    /// scene (accept + snapshot replay), then frame calls. The
    /// body-frame reset stays caller-side
    /// (`QvmSceneBodySubmissions::begin_frame` / `set_scene_actors`).
    #[allow(clippy::too_many_arguments)]
    pub fn advance_with_scene(
        &mut self,
        frame_sequence: i64,
        frame_calls: &[PresentationCall],
        refresh_calls: &[PresentationCall],
        snapshot_calls: &[PresentationCall],
        ctx: &PresentationContext,
        scene: Option<&SceneContext>,
        storage: &PresentationStorage,
        event_entity_type: i32,
        previous_event: usize,
        snapshot_time: usize,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<bool, String> {
        self.current(assert_current, None, &|_| None, &|_| false)?;
        if self.busy || self.phase != PresentationPhase::Initialized {
            return Err("Source presentation frame requires an idle initialized owner".to_string());
        }
        if frame_sequence < 0 {
            return Err("Invalid source presentation frame sequence".to_string());
        }
        if frame_sequence <= self.frame {
            return Ok(false);
        }
        self.frame = frame_sequence;
        self.busy = true;
        let outcome = self.advance_scene_steps(
            frame_calls,
            refresh_calls,
            snapshot_calls,
            ctx,
            scene,
            storage,
            event_entity_type,
            previous_event,
            snapshot_time,
            view_memory,
            scene_runtime,
            invoke,
        );
        self.busy = false;
        match outcome {
            Ok(()) => Ok(true),
            Err(error) => self.fail(error),
        }
    }

    fn advance_scene_steps(
        &mut self,
        frame_calls: &[PresentationCall],
        refresh_calls: &[PresentationCall],
        snapshot_calls: &[PresentationCall],
        ctx: &PresentationContext,
        scene: Option<&SceneContext>,
        storage: &PresentationStorage,
        event_entity_type: i32,
        previous_event: usize,
        snapshot_time: usize,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
    ) -> Result<(), String> {
        self.check_context(ctx)?;
        let mut view_memory = view_memory;
        self.refresh(
            refresh_calls,
            ctx,
            storage,
            view_memory.as_deref_mut(),
            scene_runtime,
            invoke,
        )?;
        if let Some(scene) = scene {
            self.current_game_state = Some(scene.game_state.clone());
        }
        if scene_runtime {
            let Some(scene) = scene else {
                return Err("Scene declaration requires real source snapshots".to_string());
            };
            if self.accept_scene(
                scene,
                false,
                scene_runtime,
                storage,
                event_entity_type,
                previous_event,
                snapshot_time,
                view_memory.as_deref_mut(),
            )? {
                for call in snapshot_calls {
                    self.call(
                        call,
                        ctx,
                        storage,
                        view_memory.as_deref_mut(),
                        scene_runtime,
                        invoke,
                    )?;
                }
            }
        }
        for call in frame_calls {
            self.call(
                call,
                ctx,
                storage,
                view_memory.as_deref_mut(),
                scene_runtime,
                invoke,
            )?;
        }
        Ok(())
    }

    /// `drawHud()` in `mod-presentation.ts`: run the declared
    /// HUD frame calls once per completed scene frame.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_hud(
        &mut self,
        frame_sequence: i64,
        hud_calls: Option<&[PresentationCall]>,
        ctx: &PresentationContext,
        storage: &PresentationStorage,
        view_memory: Option<&mut [u8]>,
        scene_runtime: bool,
        invoke: &mut dyn FnMut(&[i32], usize) -> Result<i32, String>,
        assert_current: &dyn Fn() -> Result<(), String>,
    ) -> Result<bool, String> {
        self.current(assert_current, None, &|_| None, &|_| false)?;
        if self.busy || self.phase != PresentationPhase::Initialized || self.frame != frame_sequence
        {
            return Err("Source HUD requires its completed scene frame".to_string());
        }
        if frame_sequence <= self.hud_frame {
            return Ok(false);
        }
        let Some(hud_calls) = hud_calls else {
            return Err("Source presentation has no HUD admission".to_string());
        };
        self.hud_frame = frame_sequence;
        self.busy = true;
        let mut view_memory = view_memory;
        let mut outcome = Ok(());
        for call in hud_calls {
            if let Err(error) = self.call(
                call,
                ctx,
                storage,
                view_memory.as_deref_mut(),
                scene_runtime,
                invoke,
            ) {
                outcome = Err(error);
                break;
            }
        }
        self.busy = false;
        match outcome {
            Ok(()) => Ok(true),
            Err(error) => self.fail(error),
        }
    }

    /// `release()` in `mod-presentation.ts`: forget every slot
    /// owned by the actor.
    pub fn release(&mut self, actor: u64) {
        self.players.retain(|_, current| *current != actor);
    }

    /// `close()` in `mod-presentation.ts`: retire the executor
    /// state. Body-binding removal and module retirement stay
    /// caller-side.
    pub fn close(&mut self) {
        if self.phase == PresentationPhase::Closed {
            return;
        }
        self.phase = PresentationPhase::Closed;
        self.players.clear();
        self.scene_actors.clear();
        self.snapshots.clear();
        self.commands.clear();
        self.server_arguments.clear();
        self.defaults = None;
        self.current_game_state = None;
        self.active_event = None;
        self.restoring_scene = false;
        self.busy = false;
    }
}
