// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon damage kernels. Pure core of
//! `src/content/q2/foundation/weapons/damage.ts`, `types.ts`.

/// MOD weapons: (name, id).
pub const MOD_WEAPONS: [(&str, i32); 18] = [
    ("blaster", 1),
    ("shotgun", 2),
    ("supershotgun", 3),
    ("machinegun", 4),
    ("chaingun", 5),
    ("grenade", 6),
    ("grenadeSplash", 7),
    ("rocket", 8),
    ("rocketSplash", 9),
    ("hyperblaster", 10),
    ("railgun", 11),
    ("bfgLaser", 12),
    ("bfgBlast", 13),
    ("bfgEffect", 14),
    ("handGrenade", 15),
    ("handGrenadeSplash", 16),
    ("heldGrenade", 24),
    ("hit", 32),
];
/// Shot mask.
pub const SHOT_MASK: i32 = 1 | 2 | 0x2000000 | 0x4000000;
/// Player contents.
pub const PLAYER_CONTENTS: i32 = 0x40000000;
/// Projectile mask.
pub const PROJECTILE_MASK: i32 = SHOT_MASK | PLAYER_CONTENTS | 0x4000;
/// Water mask.
pub const WATER_MASK: i32 = 8 | 16 | 32;

/// Damage multiplier: quad × double(×2, unless quad-stacked) × source.
/// `quad_multiplier` is `hooks.quadMultiplier?.(actor) ?? 4` in damage.ts:
/// when the hook is present its value replaces the default 4.
pub fn damage_multiplier(
    quad: bool,
    double: bool,
    no_stack_double: bool,
    quad_multiplier: Option<f64>,
    source: f64,
) -> f64 {
    let quad_factor = if quad {
        quad_multiplier.unwrap_or(4.0)
    } else {
        1.0
    };
    let double_factor = if double && !(quad && no_stack_double) {
        2.0
    } else {
        1.0
    };
    quad_factor * double_factor * source
}
/// MOD id lookup.
pub fn mod_id(name: &str) -> Option<i32> {
    MOD_WEAPONS
        .iter()
        .find(|entry| entry.0 == name)
        .map(|entry| entry.1)
}

// ---------------------------------------------------------------------------
// Live layer: `q2WeaponDamageMultiplier` executed as in TS — powerup
// deadlines compared against `now` and the per-actor hooks resolved at
// call time (`Pick<Q2WeaponInput, "quadUntil" | "doubleUntil" |
// "noStackDouble">` + `Pick<Q2WeaponHooks, "quadMultiplier" |
// "sourceDamageMultiplier">` in `types.ts`). This is the entry the TS
// call sites run: `Q2Weapons::multiplier(context)` in
// `foundation/weapons/player.ts` forwards
// `(self.actor.id, input, now, hooks)` here, and the hand-grenade emit
// leg in `equipment/hand-grenades.ts` scales `effect.spec.damage` by it.
// ---------------------------------------------------------------------------

use std::cell::RefCell;
use std::collections::HashMap;

/// Powerup deadline input (`quadUntil` / `doubleUntil` / `noStackDouble`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2DamageInput {
    pub quad_until: f64,
    pub double_until: f64,
    pub no_stack_double: bool,
}

impl Default for Q2DamageInput {
    fn default() -> Self {
        Self {
            quad_until: 0.0,
            double_until: 0.0,
            no_stack_double: false,
        }
    }
}

/// Per-actor damage hooks. `None` mirrors an absent optional hook:
/// quad falls back to 4, source to 1.
pub trait Q2DamageHooks {
    fn quad_multiplier(&self, _actor: u32) -> Option<f64> {
        None
    }
    fn source_damage_multiplier(&self, _actor: u32) -> Option<f64> {
        None
    }
}

/// `q2WeaponDamageMultiplier(actor, input, now, hooks)`: quad is active
/// iff `quad_until > now` (likewise double); the quad hook is consulted
/// only while quad is active, the source hook on every call.
pub fn q2_weapon_damage_multiplier(
    actor: u32,
    input: &Q2DamageInput,
    now: f64,
    hooks: &dyn Q2DamageHooks,
) -> f64 {
    let quad = input.quad_until > now;
    let quad_hook = if quad {
        hooks.quad_multiplier(actor)
    } else {
        None
    };
    damage_multiplier(
        quad,
        input.double_until > now,
        input.no_stack_double,
        quad_hook,
        hooks.source_damage_multiplier(actor).unwrap_or(1.0),
    )
}

/// Hand-grenade emit scaling: `spec.damage * q2WeaponDamageMultiplier(...)`.
pub fn scaled_weapon_damage(
    base_damage: f64,
    actor: u32,
    input: &Q2DamageInput,
    now: f64,
    hooks: &dyn Q2DamageHooks,
) -> f64 {
    base_damage * q2_weapon_damage_multiplier(actor, input, now, hooks)
}

/// In-memory hooks for executing the live layer without an engine:
/// per-actor quad/source multipliers (absent actor = absent hook),
/// with the consulted actors recorded in call order.
#[derive(Clone, Debug, Default)]
pub struct MockQ2DamageHooks {
    quad_multipliers: HashMap<u32, f64>,
    source_multipliers: HashMap<u32, f64>,
    quad_calls: RefCell<Vec<u32>>,
    source_calls: RefCell<Vec<u32>>,
}

impl MockQ2DamageHooks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_quad_multiplier(mut self, actor: u32, multiplier: f64) -> Self {
        self.quad_multipliers.insert(actor, multiplier);
        self
    }

    pub fn with_source_multiplier(mut self, actor: u32, multiplier: f64) -> Self {
        self.source_multipliers.insert(actor, multiplier);
        self
    }

    /// Actors the quad hook was consulted for, in call order.
    pub fn quad_calls(&self) -> Vec<u32> {
        self.quad_calls.borrow().clone()
    }

    /// Actors the source hook was consulted for, in call order.
    pub fn source_calls(&self) -> Vec<u32> {
        self.source_calls.borrow().clone()
    }
}

impl Q2DamageHooks for MockQ2DamageHooks {
    fn quad_multiplier(&self, actor: u32) -> Option<f64> {
        self.quad_calls.borrow_mut().push(actor);
        self.quad_multipliers.get(&actor).copied()
    }

    fn source_damage_multiplier(&self, actor: u32) -> Option<f64> {
        self.source_calls.borrow_mut().push(actor);
        self.source_multipliers.get(&actor).copied()
    }
}

#[cfg(test)]
mod q2_damage_tests {
    use super::*;

    #[test]
    fn mods() {
        assert_eq!(MOD_WEAPONS.len(), 18);
        assert_eq!(mod_id("bfgLaser"), Some(12));
        assert_eq!(mod_id("heldGrenade"), Some(24));
        assert_eq!(mod_id("handGrenadeSplash"), Some(16));
        assert_eq!(mod_id("nope"), None);
        assert_eq!(SHOT_MASK, 1 | 2 | 0x2000000 | 0x4000000);
        assert_eq!(PLAYER_CONTENTS, 0x40000000);
        assert_eq!(PROJECTILE_MASK, SHOT_MASK | PLAYER_CONTENTS | 0x4000);
        assert_eq!(WATER_MASK, 0x38);
    }

    #[test]
    fn multipliers() {
        assert_eq!(damage_multiplier(false, false, false, None, 1.0), 1.0);
        assert_eq!(damage_multiplier(true, false, false, None, 1.0), 4.0);
        assert_eq!(damage_multiplier(false, true, false, None, 1.0), 2.0);
        assert_eq!(damage_multiplier(true, true, false, None, 1.0), 8.0);
        assert_eq!(damage_multiplier(true, true, true, None, 1.0), 4.0);
        assert_eq!(damage_multiplier(true, true, true, None, 2.0), 8.0);
    }

    #[test]
    fn quad_hook_overrides_default() {
        // TS: (quad ? hooks.quadMultiplier?.(actor) ?? 4 : 1) ...
        assert_eq!(damage_multiplier(true, false, false, Some(2.0), 1.0), 2.0);
        assert_eq!(damage_multiplier(true, false, false, Some(8.0), 1.0), 8.0);
        // hook is ignored when quad is not active
        assert_eq!(damage_multiplier(false, false, false, Some(2.0), 1.0), 1.0);
        assert_eq!(damage_multiplier(false, true, false, Some(2.0), 1.0), 2.0);
        // hook composes with double and source
        assert_eq!(damage_multiplier(true, true, false, Some(2.0), 1.5), 6.0);
        assert_eq!(damage_multiplier(true, true, true, Some(2.0), 1.0), 2.0);
    }
}
