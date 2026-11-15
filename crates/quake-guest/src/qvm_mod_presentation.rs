// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod presentation declarations.
//! Port of `src/compat/qvm/mod-presentation.ts`
//! (`validateQvmModPresentation`, body-mesh aggregation): artifact
//! identity, the `gameState_t` / centity / snapshot storage ranges,
//! the mesh shader field, and call qualification for the
//! initialize/refresh/frame lists. The snapshot writes themselves
//! go through [`GameDataView`] copies during session frames; the
//! media execution loop lives outside this file's scope.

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
            arguments: vec![PresentationArgument::Int32 { value: 7 }, PresentationArgument::Float32 { value: 1.5 }],
        };
        assert!(validate_presentation_call(&image, &call, true).is_ok());
        let bad = PresentationCall {
            entry: 0,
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
