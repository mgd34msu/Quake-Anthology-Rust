// SPDX-License-Identifier: GPL-2.0-or-later
//! QC damage call layout.
//! Pure core of `src/content/q1/quakec/damage-call.ts`
//! (`standardQcDamageCallLayout`): the exact positional ABI of the
//! two pinned original programs (entity, entity, entity, float).
//! Program-scanning and machine projection stay host-side.

/// Damage roles in positional order.
pub const DAMAGE_ROLES: &[&str] = &["self", "inflictor", "attacker", "amount"];

/// Role location: offset in the call frame or a source global word.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageLocation {
    Argument { index: usize, frame_word: i32 },
    Global { word: i32 },
}

/// Damage call layout.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageCallLayout {
    pub function_index: i32,
    pub parameters: Vec<&'static str>,
    pub roles: [(usize, DamageLocation); 4],
}

/// `standardQcDamageCallLayout`.
pub fn standard_qc_damage_call_layout(
    function_index: i32,
    parameter_start: i32,
) -> DamageCallLayout {
    let argument = |index: usize| DamageLocation::Argument {
        index,
        frame_word: parameter_start + index as i32,
    };
    DamageCallLayout {
        function_index,
        parameters: vec!["entity", "entity", "entity", "float"],
        roles: [
            (0, argument(0)),
            (1, argument(1)),
            (2, argument(2)),
            (3, argument(3)),
        ],
    }
}

/// Staging word for a location.
pub fn staging_word(location: &DamageLocation) -> i32 {
    match location {
        DamageLocation::Argument { index, .. } => 4 + *index as i32 * 3,
        DamageLocation::Global { word } => *word,
    }
}
