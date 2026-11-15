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
    DamageRequest { attacker, inflictor, amount, damage_powerup_owner: Some(owner) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> DamageRequest {
        DamageRequest { attacker: Some(1), inflictor: Some(2), amount: 100.0, damage_powerup_owner: None }
    }

    #[test]
    fn missing_modifier_passes_through() {
        let request = request();
        let out = apply_source_damage_modifier(&request, None, |_, amount| amount * 2.0, |_| true);
        assert_eq!(out, request);
    }

    #[test]
    fn transform_applies_and_owner_stamps() {
        let out = apply_source_damage_modifier(&request(), Some(9), |_, amount| amount * 1.5, |_| true);
        assert_eq!(out.amount, 150.0);
        assert_eq!(out.damage_powerup_owner, Some(9));
    }

    #[test]
    fn expired_actors_clear() {
        let out = apply_source_damage_modifier(&request(), Some(9), |_, amount| amount, |actor| actor != 2);
        assert_eq!(out.attacker, Some(1));
        assert_eq!(out.inflictor, None);
    }

    #[test]
    fn already_modified_amount_survives() {
        let mut request = request();
        request.damage_powerup_owner = Some(9);
        let out = apply_source_damage_modifier(&request, Some(9), |_, _| 0.0, |_| true);
        assert_eq!(out.amount, 100.0);
    }
}
