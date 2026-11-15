// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native damage argument lowering.
//! Pure core of `src/compat/q2/native-damage.ts` plus the flag
//! decoder from `src/world/gameplay/armor.ts`: foreign attacks keep
//! their provenance; only the arguments entering Q2 are lowered.

use crate::q2_damage_causes::{
    canonical_cause_from_native, native_cause_from_canonical, CauseProfile, NativeCause,
};

/// Armor damage flags decoded from a damage request's cause.
///
/// Mirrors `attackDamageFlags` on the flag subset the Q2 lowering
/// consumes: `noArmor`, `noPowerArmor`, `noRegularArmor`, `energy`,
/// `noKnockback`, and `noProtection`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackFlags {
    pub no_armor: bool,
    pub no_power_armor: bool,
    pub no_regular_armor: bool,
    pub energy: bool,
    pub no_knockback: bool,
    pub no_protection: bool,
}

/// Damage cause: Q1, Q2 (with captured native cause), Q3, or environment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageCause {
    Q1 { armor_effect: Option<&'static str> },
    Q2 { damage_flags: i64, native: Option<NativeCause> },
    Q3 { damage_flags: i64 },
    Environment,
}

/// Decodes native flags according to their origin.
pub fn attack_damage_flags(cause: &DamageCause) -> AttackFlags {
    let (q2, q3) = match cause {
        DamageCause::Q2 { damage_flags, .. } => (*damage_flags, 0),
        DamageCause::Q3 { damage_flags } => (0, *damage_flags),
        _ => (0, 0),
    };
    let q1_bypass = match cause {
        DamageCause::Q1 { armor_effect: Some("bypass"), .. } => true,
        _ => false,
    };
    AttackFlags {
        no_armor: ((q2 | q3) & 2) != 0 || q1_bypass,
        no_power_armor: (q2 & 0x100) != 0,
        no_regular_armor: (q2 & 0x80) != 0,
        energy: (q2 & 4) != 0,
        no_knockback: (q2 & 8) != 0 || (q3 & 4) != 0,
        no_protection: (q2 & 0x20) != 0 || (q3 & 8) != 0,
    }
}

/// `q2NativeArmorFlags`: flags at the original armor callsite.
pub fn q2_native_armor_flags(flags: i64) -> AttackFlags {
    AttackFlags {
        no_armor: (flags & 2) != 0,
        no_power_armor: (flags & 0x100) != 0,
        no_regular_armor: (flags & 0x80) != 0,
        energy: (flags & 4) != 0,
        no_knockback: false,
        no_protection: false,
    }
}

/// Damage request shape the lowering consumes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageRequest {
    pub cause: DamageCause,
    /// Canonical means of death (Q2 causes).
    pub means_of_death: i64,
    /// Delivery: "direct" or "radius".
    pub delivery_radius: bool,
}

/// Lowered arguments entering Q2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeDamageArguments {
    pub damage_flags: i64,
    pub native: NativeCause,
}

/// `q2NativeDamageArguments`: lowers a request's arguments into Q2.
pub fn q2_native_damage_arguments(
    request: &DamageRequest,
    profile: &CauseProfile,
) -> NativeDamageArguments {
    let flags = attack_damage_flags(&request.cause);
    let damage_flags = match request.cause {
        DamageCause::Q2 { damage_flags, .. } => damage_flags,
        _ => {
            (if request.delivery_radius { 1 } else { 0 })
                | (if flags.no_armor { 2 } else { 0 })
                | (if flags.energy { 4 } else { 0 })
                | (if flags.no_knockback { 8 } else { 0 })
                | (if flags.no_protection { 32 } else { 0 })
        }
    };
    let captured = match request.cause {
        DamageCause::Q2 { native: Some(native), .. } => Some(native),
        _ => None,
    };
    let same_source = captured.is_some_and(|native| {
        let same_edition = match (native, profile) {
            (NativeCause::Classic { .. }, CauseProfile::Classic { .. }) => true,
            (NativeCause::Rerelease { .. }, CauseProfile::Rerelease { .. }) => true,
            _ => false,
        };
        same_edition
            && match (native, profile) {
                (NativeCause::Classic { game: captured_game, .. }, CauseProfile::Classic { game: profile_game }) => {
                    captured_game == *profile_game
                }
                _ => true,
            }
    });
    let native = match captured {
        Some(captured)
            if same_source && canonical_cause_from_native(&captured) == Some(request.means_of_death) =>
        {
            captured
        }
        _ => native_cause_from_canonical(profile, request.means_of_death)
            .unwrap_or_else(|| native_cause_from_canonical(profile, 0).expect("MOD_UNKNOWN is the authored fallback")),
    };
    NativeDamageArguments { damage_flags, native }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_damage_causes::{CauseProfile, NativeCause};

    #[test]
    fn armor_flags_decode_by_origin() {
        let q2 = q2_native_armor_flags(2 | 0x100 | 0x80 | 4);
        assert!(q2.no_armor && q2.no_power_armor && q2.no_regular_armor && q2.energy);
        assert!(!q2.no_knockback && !q2.no_protection);
        let q3 = attack_damage_flags(&DamageCause::Q3 { damage_flags: 2 | 4 | 8 | 0x10 });
        assert!(q3.no_armor && q3.no_knockback && q3.no_protection);
        let q1 = attack_damage_flags(&DamageCause::Q1 { armor_effect: Some("bypass") });
        assert!(q1.no_armor);
        let env = attack_damage_flags(&DamageCause::Environment);
        assert_eq!(env, q2_native_armor_flags(0));
    }

    #[test]
    fn q2_cause_keeps_flags_and_roundtrips_native() {
        let request = DamageRequest {
            cause: DamageCause::Q2 { damage_flags: 5, native: Some(NativeCause::Rerelease { id: 10, friendly_fire: false, no_point_loss: false }) },
            means_of_death: 10,
            delivery_radius: false,
        };
        let profile = CauseProfile::Rerelease { no_point_loss: false };
        let lowered = q2_native_damage_arguments(&request, &profile);
        assert_eq!(lowered.damage_flags, 5);
        assert_eq!(lowered.native, NativeCause::Rerelease { id: 10, friendly_fire: false, no_point_loss: false });
    }

    #[test]
    fn foreign_cause_lowers_flags() {
        let request = DamageRequest {
            cause: DamageCause::Q1 { armor_effect: Some("bypass") },
            means_of_death: 7,
            delivery_radius: true,
        };
        let profile = CauseProfile::Classic { game: "base" };
        let lowered = q2_native_damage_arguments(&request, &profile);
        assert_eq!(lowered.damage_flags, 1 | 2);
        assert_eq!(lowered.native, NativeCause::Classic { game: "base", value: 7 });
    }

    #[test]
    fn stale_native_falls_back_to_source_cause() {
        let request = DamageRequest {
            cause: DamageCause::Q2 { damage_flags: 0, native: Some(NativeCause::Classic { game: "base", value: 3 }) },
            means_of_death: 9,
            delivery_radius: false,
        };
        let profile = CauseProfile::Classic { game: "base" };
        let lowered = q2_native_damage_arguments(&request, &profile);
        assert_eq!(lowered.native, NativeCause::Classic { game: "base", value: 9 });
        // unknown cause falls back to MOD_UNKNOWN (0)
        let unknown = DamageRequest { means_of_death: 9999, ..request };
        let lowered = q2_native_damage_arguments(&unknown, &profile);
        assert_eq!(lowered.native, NativeCause::Classic { game: "base", value: 0 });
    }
}
