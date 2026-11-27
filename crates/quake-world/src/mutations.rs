// SPDX-License-Identifier: GPL-2.0-or-later
//! Damage mutation validation + armor equality.
//! Port of `validateMutations` / `armorEqual` / legacy armor
//! normalization in `src/world/gameplay/authority.ts`.

use crate::gameplay::{ArmorState, CombatState, PoweredProtectionState, RegularArmorState};

/// `regularArmorEqual`.
pub fn regular_armor_equal(left: &RegularArmorState, right: &RegularArmorState) -> bool {
    match (left, right) {
        (RegularArmorState::None, RegularArmorState::None) => true,
        (
            RegularArmorState::Q1 {
                points: lp,
                absorption: la,
                item: li,
            },
            RegularArmorState::Q1 {
                points: rp,
                absorption: ra,
                item: ri,
            },
        ) => lp == rp && la == ra && li == ri,
        (
            RegularArmorState::Q2 {
                points: lp,
                normal_protection: ln,
                energy_protection: le,
                item: li,
            },
            RegularArmorState::Q2 {
                points: rp,
                normal_protection: rn,
                energy_protection: re,
                item: ri,
            },
        ) => lp == rp && ln == rn && le == re && li == ri,
        (
            RegularArmorState::Q3 {
                points: lp,
                protection: lpr,
            },
            RegularArmorState::Q3 {
                points: rp,
                protection: rpr,
            },
        ) => lp == rp && lpr == rpr,
        (
            RegularArmorState::Source {
                points: lp,
                item: li,
            },
            RegularArmorState::Source {
                points: rp,
                item: ri,
            },
        ) => lp == rp && li == ri,
        _ => false,
    }
}

/// `poweredArmorEqual`.
pub fn powered_armor_equal(left: &PoweredProtectionState, right: &PoweredProtectionState) -> bool {
    match (left, right) {
        (PoweredProtectionState::None, PoweredProtectionState::None) => true,
        (
            PoweredProtectionState::Screen { cells: l },
            PoweredProtectionState::Screen { cells: r },
        )
        | (
            PoweredProtectionState::Shield { cells: l },
            PoweredProtectionState::Shield { cells: r },
        ) => l == r,
        _ => false,
    }
}

/// `armorEqual`.
pub fn armor_equal(left: &ArmorState, right: &ArmorState) -> bool {
    regular_armor_equal(&left.regular, &right.regular)
        && powered_armor_equal(&left.powered, &right.powered)
}

/// `normalizeLegacyPowerOnlyArmor` (placeholder = source-owned item id).
/// Old power-only views fabricated regular armor; the normalizer strips
/// it back to `none` only when every fingerprint matches.
pub fn normalize_legacy_power_only_armor(
    legacy: &ArmorState,
    current: &ArmorState,
    placeholder: &str,
) -> ArmorState {
    let strip = current.regular == RegularArmorState::None
        && matches!(&legacy.regular,
            RegularArmorState::Q2 { points, normal_protection, energy_protection, item }
            if points == &0.0 && normal_protection == &0.0 && energy_protection == &0.0 && item == placeholder)
        && !matches!(legacy.powered, PoweredProtectionState::None)
        && powered_armor_equal(&legacy.powered, &current.powered)
        && !matches!(current.powered, PoweredProtectionState::None);
    if strip {
        ArmorState {
            regular: RegularArmorState::None,
            powered: legacy.powered.clone(),
        }
    } else {
        legacy.clone()
    }
}

/// `CombatState` capture-time validation (finite amount/knockback on
/// request capture is covered by [`validate_damage_request`]).
pub fn validate_damage_request(amount: f32, knockback: f32) -> Result<(), String> {
    if !(amount.is_finite() && knockback.is_finite()) {
        return Err("Damage and knockback must be finite".to_string());
    }
    Ok(())
}

/// A single expected store mutation (health/armor halves of TS
/// `DamageMutation`; velocity/impulse replay is rejected outright).
#[derive(Clone, Debug)]
pub enum StoreMutation {
    Health {
        before: f32,
        after: f32,
    },
    Armor {
        before: ArmorState,
        after: ArmorState,
    },
    /// Observed velocity stores can never be replayed by a policy.
    SourceVelocity,
}

/// `validateMutations`: ordered chain check against the initial state.
/// `before` of each mutation must match the state left by the previous
/// one; health `after` must be finite.
pub fn validate_mutations(
    initial: &CombatState,
    mutations: &[StoreMutation],
) -> Result<(), String> {
    let mut health = initial.health;
    let mut armor = initial.armor.clone();
    for mutation in mutations {
        match mutation {
            StoreMutation::SourceVelocity => {
                return Err(
                    "Observed source velocity cannot be replayed by a combat policy".to_string(),
                );
            }
            StoreMutation::Health { before, after } => {
                if before != &health || !after.is_finite() {
                    return Err("Invalid ordered health mutation".to_string());
                }
                health = *after;
            }
            StoreMutation::Armor { before, after } => {
                if !armor_equal(before, &armor) {
                    return Err("Invalid ordered armor mutation".to_string());
                }
                armor = after.clone();
            }
        }
    }
    Ok(())
}
