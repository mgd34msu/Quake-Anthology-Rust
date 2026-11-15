// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game state record.
//! Port of the game-state half of
//! `src/compat/qvm/client-state-record.ts` (`writeQvmGameState`,
//! `writeSourceQvmGameState`, `QVM_GAME_STATE_BYTES`): the
//! `gameState_t` string table.

use crate::legacy_presentation::qvm_configstring;
use crate::qvm_memory::QvmMemory;
use crate::qvm_user_command::QvmAbiProfile;

/// Physical bytes of one QVM `gameState_t`.
pub const QVM_GAME_STATE_BYTES: usize = 20100;

/// Source game state: 1024 string offsets, 16000 data bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmGameState {
    pub string_offsets: [i32; 1024],
    pub string_data: Vec<u8>,
    pub data_count: i32,
}

fn profile_name(profile: QvmAbiProfile) -> &'static str {
    match profile {
        QvmAbiProfile::Modern => "q3-modern",
        QvmAbiProfile::LegacyBase => "q3-1.16n-base",
    }
}

fn write_game_state(
    memory: &mut QvmMemory,
    view_offset: usize,
    state: &QvmGameState,
    profile: Option<QvmAbiProfile>,
) -> Result<(), String> {
    if state.string_data.len() != 16000 {
        return Err("Invalid source gameState_t extent".to_string());
    }
    for index in 0..1024usize {
        let source = match profile {
            None => index as i64,
            Some(QvmAbiProfile::Modern) => index as i64,
            Some(QvmAbiProfile::LegacyBase) => {
                if (16..=26).contains(&index) {
                    -1
                } else {
                    qvm_configstring(index as i64, profile_name(QvmAbiProfile::LegacyBase))?
                }
            }
        };
        let value = if source < 0 {
            0
        } else {
            state.string_offsets.get(source as usize).copied().unwrap_or(0)
        };
        memory.write_i32_le(view_offset + index * 4, value)?;
    }
    memory.write_bytes(view_offset + 4096, &state.string_data)?;
    memory.write_i32_le(view_offset + 20096, state.data_count)?;
    Ok(())
}

/// Writes `gameState_t` with legacy configstring translation.
pub fn write_qvm_game_state(
    memory: &mut QvmMemory,
    view_offset: usize,
    state: &QvmGameState,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    write_game_state(memory, view_offset, state, Some(profile))
}

/// Original module configstring indices are already in their
/// source ABI.
pub fn write_source_qvm_game_state(
    memory: &mut QvmMemory,
    view_offset: usize,
    state: &QvmGameState,
) -> Result<(), String> {
    write_game_state(memory, view_offset, state, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> QvmGameState {
        QvmGameState {
            string_offsets: [0i32; 1024],
            string_data: vec![0u8; 16000],
            data_count: 3,
        }
    }

    #[test]
    fn writes_offsets_and_count() {
        let mut memory = QvmMemory::new(vec![0u8; 32768]).unwrap();
        let mut value = state();
        value.string_offsets[10] = 42;
        write_source_qvm_game_state(&mut memory, 0, &value).unwrap();
        let bytes = memory.bytes();
        assert_eq!(
            i32::from_le_bytes(bytes[10 * 4..10 * 4 + 4].try_into().unwrap()),
            42
        );
        assert_eq!(
            i32::from_le_bytes(bytes[20096..20100].try_into().unwrap()),
            3
        );
    }

    #[test]
    fn rejects_bad_extent() {
        let mut memory = QvmMemory::new(vec![0u8; 32768]).unwrap();
        let mut value = state();
        value.string_data = vec![0u8; 100];
        assert!(write_qvm_game_state(
            &mut memory,
            0,
            &value,
            QvmAbiProfile::Modern
        )
        .is_err());
    }
}
