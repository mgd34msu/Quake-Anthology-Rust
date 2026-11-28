// SPDX-License-Identifier: GPL-2.0-or-later
//! Source damage modifier application.
//! Pure core of `applySourceDamageModifier` from `src/world/gameplay/damage-modifier.ts`:
//! expired actor lifetimes resolve against the original world context
//! while the source kick stays independent.

/// Damage request subset the modifier consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageRequest {
    pub attacker: Option<u64>,
    pub inflictor: Option<u64>,
    pub amount: f64,
    pub damage_powerup_owner: Option<u64>,
}

/// `applySourceDamageModifier`.
pub fn apply_source_damage_modifier(
    request: &DamageRequest,
    modifier_owner: Option<u64>,
    transform: impl Fn(Option<u64>, f64) -> f64,
    is_live: impl Fn(u64) -> bool,
) -> DamageRequest {
    let Some(owner) = modifier_owner else {
        return request.clone();
    };
    let current = |actor: Option<u64>| actor.filter(|actor| is_live(*actor));
    let attacker = current(request.attacker);
    let inflictor = current(request.inflictor);
    let amount = if request.damage_powerup_owner == Some(owner) {
        request.amount
    } else {
        transform(attacker, request.amount)
    };
    DamageRequest {
        attacker,
        inflictor,
        amount,
        damage_powerup_owner: Some(owner),
    }
}
