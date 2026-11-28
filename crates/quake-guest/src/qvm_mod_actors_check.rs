// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod actor validation.
//! Port of the validation kernels in
//! `src/compat/qvm/mod-actors.ts` (`validateQvmModActors`):
//! actor field bounds, combat mask shapes, and damage-flag
//! single-bit uniqueness. Combat invocation stays host-bound.

use crate::qvm_image::{QvmImage, QvmOpcode};

/// `field`: aligned word inside the actor record.
pub fn check_actor_field(record_stride: u64, offset: i64) -> Result<(), String> {
    if offset < 0 || offset % 4 != 0 || offset + 4 > record_stride as i64 {
        return Err("QVM actor semantic field exceeds its declared record".to_string());
    }
    Ok(())
}

/// Combat entry must be a source function (`OP_ENTER`).
pub fn check_damage_entry(image: &QvmImage, entry: usize) -> Result<(), String> {
    if image
        .instructions
        .get(entry)
        .is_some_and(|instruction| instruction.opcode == QvmOpcode::Enter as u8)
    {
        Ok(())
    } else {
        Err("QVM damage entry is not a source function".to_string())
    }
}

/// Combat flag mask shape: positive, bounded by the ABI width.
pub fn check_combat_mask(mask: i64, declared: bool) -> Result<(), String> {
    let maximum = if declared { 0xffffffffi64 } else { 0x7fffffff };
    if mask <= 0 || mask > maximum {
        return Err("Invalid QVM combat flag mask".to_string());
    }
    Ok(())
}

/// Damage flag masks: single positive bits, mutually disjoint.
pub fn check_damage_flags(masks: &[u32]) -> Result<(), String> {
    let mut used: u32 = 0;
    for mask in masks {
        if *mask == 0 || mask & (mask - 1) != 0 || used & mask != 0 {
            return Err(
                "QVM source damage flag masks overlap or are not single positive bits".to_string(),
            );
        }
        used |= mask;
    }
    Ok(())
}

/// Argument-extent check: the source caller frame must hold the
/// declared combat arguments.
pub fn require_arguments(total_words: usize, frame_words: usize) -> Result<(), String> {
    if frame_words < total_words {
        return Err("QVM combat declaration exceeds the actual source caller frame".to_string());
    }
    Ok(())
}

/// Callback reaction kinds (`touch`/`use`/`pain`/`die`).
pub const CALLBACK_KINDS: [&str; 4] = ["touch", "use", "pain", "die"];
