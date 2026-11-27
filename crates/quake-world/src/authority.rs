// SPDX-License-Identifier: GPL-2.0-or-later
//! Damage authority commit.
//! Port of `src/world/gameplay/authority.ts` (`apply` subset).
//!
//! The authority applies each mutation once, delivers the reaction,
//! and then informs match rules. A deleted target produces
//! `stale-target`.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;

use crate::gameplay::{
    absorb_native_armor, ArmorDamageFlags, ArmorState, CombatState, Reaction, VictimArmorContext,
};

#[derive(Clone, Debug)]
pub struct DamageRequest {
    pub target: ActorId,
    pub amount: f32,
    pub knockback: f32,
    pub direction: Vec3,
    pub point: Vec3,
    pub normal: Vec3,
}

/// `captureRequest` in `world/gameplay/authority.ts`: validates finiteness
/// and snapshots the request (the reduced request shape has no nested
/// attack/cause to freeze).
pub fn capture_request(request: &DamageRequest) -> Result<DamageRequest, String> {
    if !request.amount.is_finite() || !request.knockback.is_finite() {
        return Err("Damage and knockback must be finite".to_string());
    }
    for v in [&request.direction, &request.point, &request.normal] {
        if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
            return Err("Damage and knockback must be finite".to_string());
        }
    }
    Ok(request.clone())
}

/// `copyArmor` in `world/gameplay/authority.ts`.
pub fn copy_armor_state(armor: &ArmorState) -> ArmorState {
    crate::gameplay::copy_armor(armor)
}

/// `copyCombat` in `world/gameplay/authority.ts`.
pub fn copy_combat_state(state: &CombatState) -> CombatState {
    crate::gameplay::copy_combat(state)
}

/// `normalizeLegacyPowerOnlyArmor` in `world/gameplay/authority.ts`.
pub fn normalize_legacy_power_only_armor(
    legacy: &ArmorState,
    current: &ArmorState,
    placeholder: &str,
) -> ArmorState {
    crate::mutations::normalize_legacy_power_only_armor(legacy, current, placeholder)
}

/// `armorEqual` in `world/gameplay/authority.ts`.
pub fn armor_equal(left: &ArmorState, right: &ArmorState) -> bool {
    crate::mutations::armor_equal(left, right)
}

/// Validates that a committed armor store touches only its channel
/// (`validateArmorFallback` in `world/gameplay/authority.ts`).
pub fn validate_armor_store(
    regular: bool,
    before: &ArmorState,
    after: &ArmorState,
    saved: f32,
) -> Result<(), String> {
    crate::gameplay::validate_armor_fallback(regular, before, after, saved)
}

#[derive(Clone, Debug)]
pub enum DamageOutcome {
    StaleTarget {
        target: ActorId,
        amount: f32,
    },
    Committed {
        applied_damage: f32,
        reaction: Reaction,
        new_health: f32,
        new_armor: ArmorState,
        knockback_velocity: Vec3,
        survived: bool,
    },
}

/// Combat policy registry (`register` in `authority.ts`).
/// A policy id registers once; unregistering removes only the
/// instance that registered it (token check).
#[derive(Default)]
pub struct PolicyRegistry {
    policies: std::collections::HashMap<String, u64>,
    next_token: u64,
}

impl PolicyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an id, or errors when it is already registered.
    pub fn register(&mut self, id: &str) -> Result<u64, String> {
        if self.policies.contains_key(id) {
            return Err(format!("Combat policy already registered: {id}"));
        }
        let token = self.next_token;
        self.next_token += 1;
        self.policies.insert(id.to_string(), token);
        Ok(token)
    }

    /// Removes the policy only when `token` is its instance.
    pub fn unregister(&mut self, id: &str, token: u64) -> bool {
        if self.policies.get(id) == Some(&token) {
            self.policies.remove(id);
            true
        } else {
            false
        }
    }

    pub fn is_registered(&self, id: &str) -> bool {
        self.policies.contains_key(id)
    }

    pub fn count(&self) -> usize {
        self.policies.len()
    }
}

/// The canonical path faults when no policy is registered for the
/// request's combat provider.
pub fn require_policy(registry: &PolicyRegistry, id: &str) -> Result<(), String> {
    if registry.is_registered(id) {
        Ok(())
    } else {
        Err(format!("Missing combat policy: {id}"))
    }
}

/// Same-team damage is blocked unless the request opts in.
pub fn same_team_blocked(attacker_team: &Option<String>, victim_team: &Option<String>) -> bool {
    match (attacker_team, victim_team) {
        (Some(a), Some(v)) => a == v,
        _ => false,
    }
}

/// Applies armor stages then health; a deleted target is stale.
pub fn apply_damage(
    target: Option<&CombatState>,
    target_id: &ActorId,
    request: &DamageRequest,
    flags: &ArmorDamageFlags,
    context: &VictimArmorContext,
) -> DamageOutcome {
    let Some(state) = target else {
        return DamageOutcome::StaleTarget {
            target: target_id.clone(),
            amount: request.amount,
        };
    };
    if !state.can_take_damage || state.invulnerable {
        return DamageOutcome::Committed {
            applied_damage: 0.0,
            reaction: Reaction::None,
            new_health: state.health,
            new_armor: state.armor.clone(),
            knockback_velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            survived: true,
        };
    }
    let result = absorb_native_armor(state.armor.clone(), request.amount, flags, context);
    let applied = (request.amount - result.power_saved - result.regular_saved).max(0.0);
    let new_health = state.health - applied;
    let reaction = if new_health <= 0.0 {
        Reaction::Death
    } else if applied > 0.0 {
        Reaction::Pain
    } else {
        Reaction::None
    };
    // Knockback is inverse mass (Q2/Q3); zero mass means no push.
    let knockback_velocity = if state.mass > 0.0 && request.knockback != 0.0 {
        let scale = request.knockback / state.mass;
        Vec3 {
            x: request.direction.x * scale,
            y: request.direction.y * scale,
            z: request.direction.z * scale,
        }
    } else {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    };
    DamageOutcome::Committed {
        applied_damage: applied,
        reaction,
        new_health,
        new_armor: result.armor.clone(),
        knockback_velocity,
        survived: new_health > 0.0,
    }
}
