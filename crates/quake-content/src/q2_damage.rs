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
