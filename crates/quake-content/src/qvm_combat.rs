// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM combat flag kernels.
//! Port of `qvmCanonicalDamageFlags` / `qvmSourceDamageFlags` /
//! `validateQvmCombatPositions` in `compat/qvm/game-combat.ts`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmDamageFlags {
    pub radius: i32,
    pub no_armor: i32,
    pub no_knockback: i32,
    pub no_protection: i32,
    pub no_team_protection: i32,
}

/// Source damage flag inputs (`attackDamageFlags` in
/// `world/gameplay/armor.ts`, staged).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceAttackFlags {
    pub no_armor: bool,
    pub no_knockback: bool,
    pub no_protection: bool,
    pub no_team_protection: bool,
    pub radius_delivery: bool,
}

impl QvmDamageFlags {
    pub fn declared(self) -> i32 {
        self.radius | self.no_armor | self.no_knockback | self.no_protection | self.no_team_protection
    }
}

/// `qvmCanonicalDamageFlags` in `compat/qvm/game-combat.ts`.
pub fn qvm_canonical_damage_flags(masks: &QvmDamageFlags, flags: i32) -> i32 {
    ((if flags & masks.radius != 0 { 1 } else { 0 })
        | (if flags & masks.no_armor != 0 { 2 } else { 0 })
        | (if flags & masks.no_knockback != 0 { 4 } else { 0 })
        | (if flags & masks.no_protection != 0 { 8 } else { 0 })
        | (if flags & masks.no_team_protection != 0 { 16 } else { 0 }))
}

/// `qvmSourceDamageFlags` in `compat/qvm/game-combat.ts`.
pub fn qvm_source_damage_flags(
    masks: &QvmDamageFlags,
    flags: &SourceAttackFlags,
    original: i32,
) -> i32 {
    (original & !masks.declared())
        | (if flags.radius_delivery { masks.radius } else { 0 })
        | (if flags.no_armor { masks.no_armor } else { 0 })
        | (if flags.no_knockback { masks.no_knockback } else { 0 })
        | (if flags.no_protection { masks.no_protection } else { 0 })
        | (if flags.no_team_protection { masks.no_team_protection } else { 0 })
}

/// `QVM_MAX_PRIVATE_ARGUMENT_WORDS` in `compat/qvm/image.ts`.
pub const QVM_MAX_PRIVATE_ARGUMENT_WORDS: i64 = 40;

/// `validateQvmCombatPositions` in `compat/qvm/game-combat.ts`.
pub fn validate_qvm_combat_positions(positions: &[i64], words: i64) -> Result<(), String> {
    if words < positions.len() as i64 || words > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err("Source combat call exceeds the QVM OP_ARG capacity or omits required arguments".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for position in positions {
        if !seen.insert(*position) || !(0..words).contains(position) {
            return Err("Source combat argument positions must cover each declared role exactly once within the original call".to_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masks() -> QvmDamageFlags {
        QvmDamageFlags {
            radius: 1,
            no_armor: 2,
            no_knockback: 4,
            no_protection: 8,
            no_team_protection: 16,
        }
    }

    #[test]
    fn canonical() {
        assert_eq!(qvm_canonical_damage_flags(&masks(), 1 | 4 | 16), 1 | 4 | 16);
        assert_eq!(qvm_canonical_damage_flags(&masks(), 3), 1 | 2);
    }

    #[test]
    fn source_flags() {
        let flags = SourceAttackFlags {
            no_armor: true,
            no_knockback: false,
            no_protection: false,
            no_team_protection: false,
            radius_delivery: false,
        };
        // original bits outside the declared set survive.
        assert_eq!(qvm_source_damage_flags(&masks(), &flags, 0x100), 0x100 | 2);
    }

    #[test]
    fn positions() {
        assert!(validate_qvm_combat_positions(&[0, 1, 2], 3).is_ok());
        assert!(validate_qvm_combat_positions(&[0, 0], 2).is_err());
        assert!(validate_qvm_combat_positions(&[0], 100).is_err());
    }
}
