// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod presentation declarations and executor.
//! Port of `src/compat/qvm/mod-presentation.ts`
//! (`validateQvmModPresentation`, body-mesh aggregation, and the
//! `QvmModPresentation` refresh/frame/weapon-presented
//! orchestration): artifact identity, the `gameState_t` / centity
//! / snapshot storage ranges, the mesh shader field, call
//! qualification for the initialize/refresh/frame lists, plus the
//! synchronous `refresh` / `advance` (frame) / `weapons`
//! (`weapon-presented`) executor legs over an injected module
//! invoke. The snapshot writes themselves go through
//! [`GameDataView`] copies during session frames.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_game_state::{write_source_qvm_game_state, QvmGameState, QVM_GAME_STATE_BYTES};
use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_player_record::qvm_player_state_bytes;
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
    for &address in storage.time_words.iter().chain(storage.frame_time_words.iter()) {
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
        return Err("Event projection state must be separate from the viewing player's snapshot".to_string());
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
        .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8);
    if !is_enter || call.arguments.len() > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err("Source presentation call has no original function entry".to_string());
    }
    for argument in &call.arguments {
        match argument {
            PresentationArgument::Int32 { value } => {
                if *value < i32::MIN || *value > i32::MAX {
                    return Err("Source presentation value exceeds int32".to_string());
                }
            }
            PresentationArgument::Float32 { value } => {
                if !value.is_finite() {
                    return Err("Source presentation float exceeds its ABI".to_string());
                }
            }
            PresentationArgument::Source { value } if initializing => {
                if ["entity-state", "centity", "origin", "event", "parameter"].contains(&value.as_str()) {
                    return Err(
                        "Source presentation initialization requires an event-independent context"
                            .to_string(),
                    );
                }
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
    crate::qvm_player_record::write_source_qvm_player_state(&mut scratch, &state, data.abi_profile)?;
    data.memory_mut().write_bytes(snapshot_word, &scratch)?;
    write_source_qvm_game_state(data.memory_mut().memory_mut(), game_state_word, game_state)
}

// -----------------------------------------------------------------
// LIVE EXECUTOR: `QvmModPresentation` refresh / frame (advance) /
// weapon-presented legs (`mod-presentation.ts`). The async TS
// class drives `QvmModule::callAsync` with `current()` phase
// checks, `view()` storage writes, and `word()` argument
// resolution. Rust has no future executor, so the legs are
// synchronous over an injected invoke wrapping
// `QvmModule::call(&mut self, words, entry)`; the caller owns the
// module and its memory. Only the event-independent refresh/frame
// legs are ported here; player-event `consume` / scene snapshot
// / body-scope legs stay with the session layer.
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

/// Synchronous refresh/frame executor over an injected invoke.
///
/// `invoke` wraps `QvmModule::call(words, entry)`; `view_memory`
/// is the module's guest bytes backing the declared storage
/// (`module.memory.bytes_mut` equivalent supplied by the
/// caller). `scene_runtime` selects the `qvm-scene` error legs
/// for event projection arguments.
pub struct ModPresentationExecutor {
    pub phase: PresentationPhase,
    pub sequence: i64,
    pub revision: i64,
    pub frame: i64,
    pub hud_frame: i64,
    pub snapshot_number: i64,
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
        }
    }

    /// Test/host seam for `phase = "initialized"`.
    pub fn mark_initialized(&mut self) {
        self.phase = PresentationPhase::Initialized;
    }

    fn current(&self) -> Result<(), String> {
        match self.phase {
            PresentationPhase::Created => Ok(()),
            PresentationPhase::Initialized => Ok(()),
            PresentationPhase::Closed => Err("Source presentation is closed".to_string()),
            PresentationPhase::Failed => Err("Source presentation is failed".to_string()),
        }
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
        if ctx.frame_time_ms < 0
            || !ctx.view_origin.iter().all(|value| value.is_finite())
        {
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
        let write_vector = |memory: &mut [u8], address: usize, value: [f32; 3]| -> Result<(), String> {
            for (index, component) in value.iter().enumerate() {
                let offset = address + index * 4;
                let end = offset.checked_add(4);
                if end.is_none_or(|end| end > memory.len()) {
                    return Err(
                        "Source presentation storage exceeds the original data image".to_string(),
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
                        return Err(
                            "Scene calls cannot borrow event projection state".to_string(),
                        );
                    }
                    Ok(storage.player_state as i32)
                }
                "snapshot" => {
                    if scene_runtime {
                        return Err(
                            "Scene snapshots are supplied by original engine traps".to_string(),
                        );
                    }
                    Ok(storage.snapshot as i32)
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
        self.current()?;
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
        let mut view_memory = view_memory;
        if let Some(memory) = view_memory.as_deref_mut() {
            Self::write_view(memory, storage, ctx)
                .map_err(|error| error)?;
        }
        let mut words = Vec::with_capacity(call.arguments.len());
        for argument in &call.arguments {
            words.push(self.word(argument, ctx, storage, scene_runtime)?);
        }
        invoke(&words, call.entry)?;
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
        if self.phase != PresentationPhase::Initialized {
            return Err(
                "Source presentation frame requires an idle initialized owner".to_string(),
            );
        }
        if frame_sequence < 0 {
            return Err("Invalid source presentation frame sequence".to_string());
        }
        if frame_sequence <= self.frame {
            return Ok(false);
        }
        self.frame = frame_sequence;
        self.check_context(ctx)?;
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
            Err(error) => return self.fail(error),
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
                Err(error) => return self.fail(error),
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> QvmImage {
        QvmImage {
            instructions: vec![crate::qvm_image::QvmInstruction {
                byte_offset: 0,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 0,
                operand: 0,
            }],
            code_offset: 0,
            code_length: 10,
            initialized_data: vec![0u8; 8192],
            data_length: 4000,
            // The storage fixture spans to 28468 (snapshot end);
            // TS `range()` requires every address within the data image.
            literal_length: 25000,
            bss_length: 0,
            allocated_data_length: 1 << 20,
            data_mask: 0,
        }
    }

    fn storage() -> PresentationStorage {
        PresentationStorage {
            game_state: 100,
            time_words: vec![20200],
            frame_time_words: vec![20204],
            view_origin: vec![20208],
            view_axis: vec![],
            centities: CentityStorage { address: 21000, stride: 600, capacity: 10, state_offset: 0, origin_offset: 300 },
            player_state: 27000,
            snapshot: 28000,
            snapshot_bytes: 468,
        }
    }

    #[test]
    fn storage_ranges_validate() {
        let image = image();
        assert!(validate_presentation_storage(&image, &storage(), QvmAbiProfile::Modern).is_ok());
        let mut bad = storage();
        bad.game_state = 60000;
        assert!(validate_presentation_storage(&image, &bad, QvmAbiProfile::Modern).is_err());
        let mut bad = storage();
        bad.centities.state_offset = 590;
        assert!(validate_presentation_storage(&image, &bad, QvmAbiProfile::Modern).is_err());
    }

    #[test]
    fn calls_qualify_and_meshes_aggregate() {
        let image = image();
        let call = PresentationCall {
            entry: 0,
            when: None,
            arguments: vec![PresentationArgument::Int32 { value: 7 }, PresentationArgument::Float32 { value: 1.5 }],
        };
        assert!(validate_presentation_call(&image, &call, true).is_ok());
        let bad = PresentationCall {
            entry: 0,
            when: None,
            arguments: vec![PresentationArgument::Source { value: "event".to_string() }],
        };
        assert!(validate_presentation_call(&image, &bad, true).is_err());
        assert!(validate_presentation_call(&image, &bad, false).is_ok());
        let passes = vec![
            MeshPass { actor: 5, part: BodyPart::Base, shader: 10 },
            MeshPass { actor: 5, part: BodyPart::Torso, shader: 11 },
            MeshPass { actor: 6, part: BodyPart::Base, shader: 12 },
        ];
        let aggregated = aggregate_meshes(&passes);
        assert_eq!(aggregated.len(), 2);
        assert_eq!(aggregated[0].1.len(), 2);
    }

    #[test]
    fn snapshot_projects_player_state_and_game_state() {
        use crate::qvm_game_memory::GameMemory;
        use crate::qvm_memory::QvmMemory;
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        let mut state = data.copy_player_state(3).unwrap();
        state.stats[2] = 123;
        data.write_player_state(3, &state).unwrap();
        let mut game_state = QvmGameState {
            string_offsets: [0i32; 1024],
            string_data: vec![0u8; 16000],
            data_count: 7,
        };
        game_state.string_offsets[10] = 42;
        project_player_snapshot(&mut data, 3, 3000, 4000, &game_state).unwrap();
        let snapshot = data.memory().copy_bytes(3000, 468).unwrap();
        let projected = crate::qvm_player_record::read_source_qvm_player_state(&snapshot, QvmAbiProfile::Modern).unwrap();
        assert_eq!(projected.stats[2], 123);
        assert_eq!(data.memory().read_i32(4000 + 20096).unwrap(), 7);
    }
}
