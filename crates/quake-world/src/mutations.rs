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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::{create_identity_owner, ActorId};
    use quake_contracts::math::{vec3, Vec3};

    fn state() -> (CombatState, ActorId) {
        let owner = create_identity_owner("test");
        let id = owner.actor(0, 0);
        (
            CombatState {
                health: 100.0,
                armor: ArmorState::none(),
                mass: 100.0,
                can_take_damage: true,
                invulnerable: false,
                team: None,
                no_knockback: false,
            },
            id,
        )
    }

    #[test]
    fn armor_equality_fieldwise() {
        let a = ArmorState {
            regular: RegularArmorState::Q2 {
                points: 100.0,
                normal_protection: 0.5,
                energy_protection: 0.5,
                item: "jacket".to_string(),
            },
            powered: PoweredProtectionState::Screen { cells: 50.0 },
        };
        let b = a.clone();
        assert!(armor_equal(&a, &b));
        let mut c = a.clone();
        c.powered = PoweredProtectionState::Screen { cells: 51.0 };
        assert!(!armor_equal(&a, &c));
        let mut d = a.clone();
        d.regular = RegularArmorState::None;
        assert!(!armor_equal(&a, &d));
    }

    #[test]
    fn legacy_normalization_only_on_fingerprint() {
        let legacy = ArmorState {
            regular: RegularArmorState::Q2 {
                points: 0.0,
                normal_protection: 0.0,
                energy_protection: 0.0,
                item: "power".to_string(),
            },
            powered: PoweredProtectionState::Shield { cells: 25.0 },
        };
        let current = ArmorState {
            regular: RegularArmorState::None,
            powered: PoweredProtectionState::Shield { cells: 25.0 },
        };
        let normalized = normalize_legacy_power_only_armor(&legacy, &current, "power");
        assert_eq!(normalized.regular, RegularArmorState::None);
        // Different placeholder: not normalized.
        let kept = normalize_legacy_power_only_armor(&legacy, &current, "other");
        assert_eq!(kept.regular, legacy.regular);
    }

    #[test]
    fn ordered_mutations_validate() {
        let (initial, _) = state();
        assert!(validate_mutations(
            &initial,
            &[
                StoreMutation::Health {
                    before: 100.0,
                    after: 80.0
                },
                StoreMutation::Health {
                    before: 80.0,
                    after: 60.0
                },
            ]
        )
        .is_ok());
        // Broken chain.
        assert!(validate_mutations(
            &initial,
            &[StoreMutation::Health {
                before: 90.0,
                after: 60.0
            }]
        )
        .is_err());
        // Non-finite after.
        assert!(validate_mutations(
            &initial,
            &[StoreMutation::Health {
                before: 100.0,
                after: f32::NAN
            }]
        )
        .is_err());
        // Velocity replay always rejected.
        assert!(validate_mutations(&initial, &[StoreMutation::SourceVelocity]).is_err());
        // Request capture finite check.
        assert!(validate_damage_request(10.0, 0.0).is_ok());
        assert!(validate_damage_request(f32::INFINITY, 0.0).is_err());
    }
}
