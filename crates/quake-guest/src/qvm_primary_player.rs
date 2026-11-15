// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary player profile validation.
//! Port of the validation helpers in
//! `src/compat/qvm/primary-player-profile.ts`: ranged integers,
//! aligned words, entries, layout strides, and pointer paths.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_player_record::qvm_player_state_bytes;
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;

/// `integer`: ranged value.
pub fn ranged_integer(value: i64, minimum: i64, maximum: i64) -> Result<i64, String> {
    if value < minimum {
        return Err(format!("value below {minimum}"));
    }
    if value > maximum {
        return Err("value exceeds its source range".to_string());
    }
    Ok(value)
}

/// `aligned`: aligned word inside `bytes` with `size` extent.
pub fn aligned_word(value: i64, bytes: i64, size: i64) -> Result<i64, String> {
    ranged_integer(value, 0, bytes - size)?;
    if value % 4 != 0 {
        return Err("source word is unaligned".to_string());
    }
    Ok(value)
}

/// `entry`: original function entry.
pub fn check_entry(image: &QvmImage, value: usize) -> Result<usize, String> {
    if image
        .instructions
        .get(value)
        .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
    {
        Ok(value)
    } else {
        Err("not an original function entry".to_string())
    }
}

/// `layout`: entity/client strides bounded by shared-entity and
/// player-state minima and the allocated data length, aligned.
pub fn layout_strides(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
) -> Result<(i64, i64), String> {
    ranged_integer(
        entity_stride,
        qvm_shared_entity_bytes(abi_profile) as i64,
        allocated as i64,
    )?;
    ranged_integer(
        client_stride,
        qvm_player_state_bytes(abi_profile) as i64,
        allocated as i64,
    )?;
    if entity_stride % 4 != 0 || client_stride % 4 != 0 {
        return Err("source record strides must be aligned".to_string());
    }
    Ok((entity_stride, client_stride))
}

/// Pointer path alignment: offset and indirections use aligned words.
pub fn pointer_path(offset: i64, indirections: &[i64]) -> Result<(), String> {
    if offset % 4 != 0 || indirections.iter().any(|value| value % 4 != 0) {
        return Err("source pointer path must use aligned words".to_string());
    }
    Ok(())
}

/// Argument pointer index bound.
pub fn argument_index(index: i64) -> Result<usize, String> {
    let value = ranged_integer(index, 0, QVM_MAX_PRIVATE_ARGUMENT_WORDS as i64 - 1)?;
    Ok(value as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::QvmInstruction;

    fn fixture() -> QvmImage {
        QvmImage {
            instructions: vec![QvmInstruction {
                byte_offset: 0,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 4,
                operand: 8,
            }],
            code_offset: 0,
            code_length: 0,
            initialized_data: Vec::new(),
            data_length: 0,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: 1,
            data_mask: 0,
        }
    }

    #[test]
    fn player_profile_helpers() {
        assert_eq!(ranged_integer(5, 0, 10).unwrap(), 5);
        assert!(ranged_integer(11, 0, 10).is_err());
        assert_eq!(aligned_word(4, 512, 4).unwrap(), 4);
        assert!(aligned_word(6, 512, 4).is_err());
        assert!(check_entry(&fixture(), 0).is_ok());
        assert!(check_entry(&fixture(), 1).is_err());
        assert!(layout_strides(516, 468, 4096, QvmAbiProfile::Modern).is_ok());
        assert!(layout_strides(512, 468, 4096, QvmAbiProfile::Modern).is_err());
        assert!(layout_strides(517, 468, 4096, QvmAbiProfile::Modern).is_err());
        assert!(pointer_path(0, &[4, 8]).is_ok());
        assert!(pointer_path(2, &[]).is_err());
        assert_eq!(argument_index(61).unwrap(), 61);
        assert!(argument_index(62).is_err());
    }
}
