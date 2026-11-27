// SPDX-License-Identifier: GPL-2.0-or-later
//! Native damage argument lowering.
//! Port of `src/compat/q2/native-damage.ts` (`RemovedNativeDamage`,
//! `q2NativeArmorFlags`, `q2NativeDamageArguments`) plus the
//! `attackDamageFlags` decoder from `src/world/gameplay/armor.ts`
//! and the cause tables from
//! `src/content/q2/missionpacks/damage.ts` (inlined here because
//! `quake-guest` does not depend on `quake-content`). Foreign
//! attacks keep their provenance; only the arguments entering Q2
//! are lowered.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_damage;` to `lib.rs`.

use quake_contracts::gameplay::{
    ArmorDamageFlags, AttackProvenanceCause, DamageRequest, Q2NativeCause,
};

/// `RemovedNativeDamage` in `native-damage.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RemovedNativeDamage {
    pub request: DamageRequest,
    pub message: String,
}

impl RemovedNativeDamage {
    pub fn new(request: DamageRequest) -> Self {
        Self {
            request,
            message: "Native damage target was removed during armor protection".to_string(),
        }
    }
}

impl std::fmt::Display for RemovedNativeDamage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RemovedNativeDamage {}

/// Flags decoded from a request's cause (subset of
/// `attackDamageFlags` in `world/gameplay/armor.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackFlags {
    pub no_armor: bool,
    pub no_power_armor: bool,
    pub no_regular_armor: bool,
    pub energy: bool,
    pub no_knockback: bool,
    pub no_protection: bool,
}

/// `attackDamageFlags` in `world/gameplay/armor.ts`.
pub fn attack_damage_flags(request: &DamageRequest) -> AttackFlags {
    let (q2, q3) = match &request.attack.cause {
        AttackProvenanceCause::Q2 { damage_flags, .. } => (*damage_flags, 0),
        AttackProvenanceCause::Q3 { damage_flags, .. } => (0, *damage_flags),
        _ => (0, 0),
    };
    let q1_bypass = matches!(
        &request.attack.cause,
        AttackProvenanceCause::Q1 { armor_effect: Some(effect), .. } if effect == "bypass"
    );
    AttackFlags {
        no_armor: ((q2 | q3) & 2) != 0 || q1_bypass,
        no_power_armor: (q2 & 0x100) != 0,
        no_regular_armor: (q2 & 0x80) != 0,
        energy: (q2 & 4) != 0,
        no_knockback: (q2 & 8) != 0 || (q3 & 4) != 0,
        no_protection: (q2 & 0x20) != 0 || (q3 & 8) != 0,
    }
}

/// `q2NativeArmorFlags` in `native-damage.ts`.
pub fn q2_native_armor_flags(flags: i64) -> ArmorDamageFlags {
    ArmorDamageFlags {
        stage: None,
        no_armor: (flags & 2) != 0,
        no_power_armor: (flags & 0x100) != 0,
        no_regular_armor: (flags & 0x80) != 0,
        energy: (flags & 4) != 0,
        regular_protection_scale: None,
    }
}

/// `Q2NativeCauseProfile` in `content/q2/missionpacks/damage.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum CauseProfile {
    Classic { game: String },
    Rerelease { no_point_loss: bool },
}

pub const CANONICAL_GRAPPLE: i64 = 56;
pub const CANONICAL_TELEFRAG_SPAWN: i64 = 57;
pub const CANONICAL_BLUE_BLASTER: i64 = 58;
pub const FRIENDLY_FIRE: i64 = 0x8000000;

fn valid_classic(game: &str, id: i64) -> bool {
    id <= 33
        || (game == "xatrix" && id <= 39)
        || (game == "rogue" && (40..=55).contains(&id))
        || (game == "ctf" && id == 34)
}

/// `canonicalCauseFromNative` in `content/q2/missionpacks/damage.ts`.
pub fn canonical_cause_from_native(native: &Q2NativeCause) -> Option<i64> {
    match native {
        Q2NativeCause::Classic { game, value } => {
            let raw = *value as i64;
            if (*value as i64) as f64 != *value || !(0..=FRIENDLY_FIRE + 55).contains(&raw) {
                return None;
            }
            let friendly = (raw & FRIENDLY_FIRE) != 0;
            let id = raw & !FRIENDLY_FIRE;
            if !valid_classic(game, id) {
                return None;
            }
            let base = if game == "ctf" && id == 34 {
                CANONICAL_GRAPPLE
            } else {
                id
            };
            Some(base + if friendly { FRIENDLY_FIRE } else { 0 })
        }
        Q2NativeCause::Rerelease {
            id, friendly_fire, ..
        } => {
            if *id < 0 || *id > 58 {
                return None;
            }
            let base = if *id < 22 {
                *id
            } else if *id == 22 {
                CANONICAL_TELEFRAG_SPAWN
            } else if *id <= 56 {
                *id - 1
            } else if *id == 57 {
                CANONICAL_GRAPPLE
            } else {
                CANONICAL_BLUE_BLASTER
            };
            Some(base + if *friendly_fire { FRIENDLY_FIRE } else { 0 })
        }
    }
}

/// `nativeCauseFromCanonical` in `content/q2/missionpacks/damage.ts`.
pub fn native_cause_from_canonical(
    profile: &CauseProfile,
    canonical: i64,
) -> Option<Q2NativeCause> {
    if !(0..=FRIENDLY_FIRE + 58).contains(&canonical) {
        return None;
    }
    let friendly = (canonical & FRIENDLY_FIRE) != 0;
    let id = canonical & !FRIENDLY_FIRE;
    match profile {
        CauseProfile::Classic { game } => {
            let raw = if game == "ctf" && id == CANONICAL_GRAPPLE {
                34
            } else {
                id
            };
            if (game == "ctf" && id == 34) || !valid_classic(game, raw) {
                return None;
            }
            Some(Q2NativeCause::Classic {
                game: game.clone(),
                value: (raw + if friendly { FRIENDLY_FIRE } else { 0 }) as f64,
            })
        }
        CauseProfile::Rerelease { no_point_loss } => {
            if id > 58 {
                return None;
            }
            let raw = if id < 22 {
                id
            } else if id <= 55 {
                id + 1
            } else if id == CANONICAL_GRAPPLE {
                57
            } else if id == CANONICAL_TELEFRAG_SPAWN {
                22
            } else {
                58
            };
            Some(Q2NativeCause::Rerelease {
                id: raw,
                friendly_fire: friendly,
                no_point_loss: *no_point_loss,
            })
        }
    }
}

/// Lowered arguments entering Q2 (`q2NativeDamageArguments`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeDamageArguments {
    pub damage_flags: i64,
    pub native: Q2NativeCause,
}

/// `q2NativeDamageArguments` in `native-damage.ts`.
pub fn q2_native_damage_arguments(
    request: &DamageRequest,
    profile: &CauseProfile,
) -> NativeDamageArguments {
    let flags = attack_damage_flags(request);
    let is_radius = request.delivery == "radius";
    let damage_flags = match &request.attack.cause {
        AttackProvenanceCause::Q2 { damage_flags, .. } => *damage_flags as i64,
        _ => {
            (if is_radius { 1 } else { 0 })
                | (if flags.no_armor { 2 } else { 0 })
                | (if flags.energy { 4 } else { 0 })
                | (if flags.no_knockback { 8 } else { 0 })
                | (if flags.no_protection { 32 } else { 0 })
        }
    };
    let (captured, means_of_death) = match &request.attack.cause {
        AttackProvenanceCause::Q2 {
            means_of_death,
            native,
            ..
        } => (native.clone(), *means_of_death as i64),
        _ => (None, 0),
    };
    let same_source = captured
        .as_ref()
        .is_some_and(|native| match (native, profile) {
            (
                Q2NativeCause::Classic {
                    game: captured_game,
                    ..
                },
                CauseProfile::Classic { game: profile_game },
            ) => captured_game == profile_game,
            (Q2NativeCause::Rerelease { .. }, CauseProfile::Rerelease { .. }) => true,
            _ => false,
        });
    let native = match captured {
        Some(captured)
            if same_source && canonical_cause_from_native(&captured) == Some(means_of_death) =>
        {
            captured
        }
        Some(_) => native_cause_from_canonical(profile, means_of_death).unwrap_or_else(|| {
            native_cause_from_canonical(profile, 0).expect("MOD_UNKNOWN is the authored fallback")
        }),
        None => native_cause_from_canonical(profile, means_of_death).unwrap_or_else(|| {
            native_cause_from_canonical(profile, 0).expect("MOD_UNKNOWN is the authored fallback")
        }),
    };
    NativeDamageArguments {
        damage_flags,
        native,
    }
}

/// Host seams for the live damage execute path (`invoke` closes
/// over `GuestCallRunner::invoke` with a `native_mod_provider`
/// request; `is_live` answers `services.actors.isLive`).
pub struct DamageHost<'a, F>
where
    F: Fn(
        u64,
        &crate::abi_plan::GuestCallSignature,
        &[quake_contracts::execution::GuestCallValue],
    ) -> Result<quake_contracts::execution::GuestCallResult, String>,
{
    pub is_live: &'a dyn Fn(&quake_contracts::identity::ActorId) -> bool,
    pub invoke: &'a F,
}

/// Live damage execute path: lower the request through
/// `q2_native_damage_arguments` (foreign provenance keeps its cause,
/// only Q2 arguments are lowered), build the source call over the
/// provider dispatch (`native_call_request` + `cdecl_signature`),
/// and invoke the original damage entry. A target removed during
/// armor protection surfaces as `RemovedNativeDamage`, matching TS
/// `RemovedNativeDamage` thrown when the armor stage finds the
/// target gone.
pub fn execute_native_damage<F>(
    request: &DamageRequest,
    profile: &CauseProfile,
    target: u64,
    module: &str,
    instruction_budget: u64,
    host: &DamageHost<'_, F>,
) -> Result<quake_contracts::execution::GuestCallResult, RemovedNativeDamage>
where
    F: Fn(
        u64,
        &crate::abi_plan::GuestCallSignature,
        &[quake_contracts::execution::GuestCallValue],
    ) -> Result<quake_contracts::execution::GuestCallResult, String>,
{
    if !(host.is_live)(&request.target) {
        return Err(RemovedNativeDamage::new(request.clone()));
    }
    let lowered = q2_native_damage_arguments(request, profile);
    let signature = crate::native_mod_provider::cdecl_signature(
        vec![
            quake_contracts::execution::GuestStorage::Pointer,
            quake_contracts::execution::GuestStorage::Pointer,
            quake_contracts::execution::GuestStorage::Pointer,
            quake_contracts::execution::GuestStorage::Float32,
            quake_contracts::execution::GuestStorage::Int32,
            quake_contracts::execution::GuestStorage::Int32,
        ],
        Some(quake_contracts::execution::GuestStorage::Int32),
    );
    let arguments = vec![
        quake_contracts::execution::GuestCallValue::Pointer(None),
        quake_contracts::execution::GuestCallValue::Pointer(None),
        quake_contracts::execution::GuestCallValue::Pointer(None),
        quake_contracts::execution::GuestCallValue::Float32(request.amount as f32),
        crate::native_mod_provider::scalar(
            lowered.damage_flags as f64,
            crate::native_mod_provider::NativeScalar::Int32,
        )
        .map_err(|_| RemovedNativeDamage::new(request.clone()))?,
        quake_contracts::execution::GuestCallValue::Int32(0),
    ];
    let call = crate::native_mod_provider::NativeSourceCall {
        entry: crate::native_mod_provider::NativeEntry::Rva(target),
        signature: signature.clone(),
        arguments: arguments.clone(),
    };
    let _request =
        crate::native_mod_provider::native_call_request(module, target, &call, instruction_budget);
    (host.invoke)(target, &signature, &arguments)
        .map_err(|_| RemovedNativeDamage::new(request.clone()))
}
