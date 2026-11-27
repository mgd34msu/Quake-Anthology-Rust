// SPDX-License-Identifier: GPL-2.0-or-later
//! Foreign shambler damage halving.
//! Pure core of `src/content/q1/foundation/shambler-damage.ts`
//! (`foreignShamblerDamage`): Q1's rocket impact and radius routines
//! already halve their own shambler damage, so foreign sources hitting
//! a shambler with radius delivery or a rocket cause are halved again.

/// Returns halved (amount, knockback) for a foreign shambler hit,
/// or `None` when the Q1 damage pipeline owns the hit.
pub fn foreign_shambler_damage(
    species_is_shambler: bool,
    cause_kind: &str,
    means_of_death: i32,
    delivery_radius: bool,
    amount: f32,
    knockback: f32,
) -> Option<(f32, f32)> {
    if !species_is_shambler || cause_kind == "q1" || cause_kind == "environment" {
        return None;
    }
    let rocket = if cause_kind == "q2" {
        means_of_death == 8
    } else {
        means_of_death == 6
    };
    if !delivery_radius && !rocket {
        return None;
    }
    Some((amount * 0.5, knockback * 0.5))
}
