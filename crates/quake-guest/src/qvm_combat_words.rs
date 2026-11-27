// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM combat-call word encoding and validation.
//! Port of `src/compat/qvm/game-combat.ts` (the pure core): role-to-word
//! mapping, canonical damage-flag translation, and OP_ARG capacity checks.

use crate::qvm_image::QVM_MAX_PRIVATE_ARGUMENT_WORDS;
use std::collections::BTreeMap;

/// Extra argument kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraKind {
    Int32,
    Float32,
    Address,
}

/// One declared extra argument.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatExtra {
    pub index: usize,
    pub kind: ExtraKind,
    pub value: f64,
}

/// Combat call: role names mapped to argument positions.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatCall {
    pub roles: BTreeMap<String, usize>,
    pub extras: Vec<CombatExtra>,
}

/// `QvmDamageFlags`: source-declared masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmDamageFlags {
    pub radius: i32,
    pub no_armor: i32,
    pub no_knockback: i32,
    pub no_protection: i32,
    pub no_team_protection: i32,
}

/// `qvmCombatWords`: assemble the argument words for a combat call.
pub fn qvm_combat_words(call: &QvmCombatCall, values: &BTreeMap<String, i32>) -> Vec<i32> {
    let mut words = vec![0i32; call.roles.len() + call.extras.len()];
    for extra in &call.extras {
        words[extra.index] = match extra.kind {
            ExtraKind::Float32 => (extra.value as f32).to_bits() as i32,
            _ => extra.value as i32,
        };
    }
    for (role, value) in values {
        if let Some(&index) = call.roles.get(role) {
            words[index] = *value;
        }
    }
    words
}

/// `qvmCanonicalDamageFlags`: translate source masks to canonical bits.
pub fn qvm_canonical_damage_flags(masks: &QvmDamageFlags, flags: i32) -> i32 {
    ((flags & masks.radius) != 0) as i32
        | (((flags & masks.no_armor) != 0) as i32) << 1
        | (((flags & masks.no_knockback) != 0) as i32) << 2
        | (((flags & masks.no_protection) != 0) as i32) << 3
        | (((flags & masks.no_team_protection) != 0) as i32) << 4
}

/// `validateQvmCombatPositions`.
pub fn validate_qvm_combat_positions(positions: &[i32], words: i32) -> Result<(), String> {
    if words < positions.len() as i32 || words > QVM_MAX_PRIVATE_ARGUMENT_WORDS as i32 {
        return Err(
            "Source combat call exceeds the QVM OP_ARG capacity or omits required arguments"
                .to_string(),
        );
    }
    let mut seen = std::collections::HashSet::new();
    for &index in positions {
        if !seen.insert(index) || index < 0 || index >= words {
            return Err("Source combat argument positions must cover each declared role exactly once within the original call".to_string());
        }
    }
    Ok(())
}

/// `validateQvmCombatCall`.
pub fn validate_qvm_combat_call(call: &QvmCombatCall, data_bytes: i32) -> Result<(), String> {
    let mut positions: Vec<i32> = call.roles.values().map(|&index| index as i32).collect();
    positions.extend(call.extras.iter().map(|extra| extra.index as i32));
    validate_qvm_combat_positions(&positions, positions.len() as i32)?;
    for extra in &call.extras {
        match extra.kind {
            ExtraKind::Float32 => {
                if !extra.value.is_finite() {
                    return Err("Source combat extra requires a finite binary32 value".to_string());
                }
            }
            ExtraKind::Address => {
                let value = extra.value as i64;
                if value != extra.value as i64
                    || extra.value.fract() != 0.0
                    || value < 0
                    || value >= data_bytes as i64
                {
                    return Err(
                        "Source combat extra address is outside its artifact data".to_string()
                    );
                }
            }
            ExtraKind::Int32 => {
                if extra.value.fract() != 0.0
                    || extra.value < -2147483648.0
                    || extra.value > 2147483647.0
                {
                    return Err("Source combat extra requires a signed integer word".to_string());
                }
            }
        }
    }
    Ok(())
}
