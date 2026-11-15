// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 combat kernels. Pure core of
//! `src/content/q3/base/game/combat.ts` (g_combat.c): damage flags,
//! CheckArmor math, and target admission gates.

pub const DFLAG_RADIUS: i32 = 0x1;
pub const DFLAG_NO_ARMOR: i32 = 0x2;
pub const DFLAG_NO_KNOCKBACK: i32 = 0x4;
pub const DFLAG_NO_PROTECTION: i32 = 0x8;
pub const DFLAG_NO_TEAM_PROTECTION: i32 = 0x10;
pub const ARMOR_PROTECTION: f64 = 0.66;
pub const MOD_JUICED: i32 = 27;
pub const ET_MOVER: i32 = 4;
pub const MOVER_POS1: i32 = 0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Armor save for a hit: ceil(damage * 0.66) capped by available armor.
pub fn armor_save(damage: f64, flags: i32, armor: i32) -> i32 {
    if damage == 0.0 || (flags & DFLAG_NO_ARMOR) != 0 || armor == 0 {
        return 0;
    }
    let scaled = f(f(damage) * f(ARMOR_PROTECTION));
    let rounded = scaled.ceil() as i32;
    if rounded >= armor {
        armor
    } else {
        rounded
    }
}

/// Remaining armor after a save.
pub fn armor_remaining(armor: i32, save: i32) -> i32 {
    armor - save
}

/// Damage admission: continue, handled, or silently dropped.
pub fn admit_target(takedamage: bool, intermission_queued: i32, e_type: i32) -> u8 {
    if !takedamage || intermission_queued != 0 {
        return 1;
    }
    if e_type != ET_MOVER {
        return 0;
    }
    1
}

/// Mover use gate: POS1 with a use callback fires, else handled.
pub fn mover_use_gate(has_use: bool, mover_state: i32) -> bool {
    has_use && mover_state == MOVER_POS1
}

/// Invulnerability blocks: missionpack, client, not juiced, time holds.
pub fn invulnerability_blocks(
    missionpack: bool,
    has_client: bool,
    method: i32,
    invuln_time: i32,
    time: i32,
) -> bool {
    missionpack && has_client && method != MOD_JUICED && invuln_time > time
}

/// Godmode blocks damage.
pub fn godmode_blocks(godmode: bool) -> bool {
    godmode
}

/// Radius falloff points: amount * (1 - distance/radius).
pub fn radius_points(amount: f64, distance: f64, radius: f64) -> i32 {
    let radius = radius.max(1.0);
    (f(amount) * f(1.0 - f(distance / radius))) as i32
}

#[cfg(test)]
mod q3_combat_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(DFLAG_RADIUS, 0x1);
        assert_eq!(DFLAG_NO_ARMOR, 0x2);
        assert_eq!(DFLAG_NO_KNOCKBACK, 0x4);
        assert_eq!(DFLAG_NO_PROTECTION, 0x8);
        assert_eq!(DFLAG_NO_TEAM_PROTECTION, 0x10);
        assert_eq!(ARMOR_PROTECTION, 0.66);
        assert_eq!(MOD_JUICED, 27);
        assert_eq!(ET_MOVER, 4);
    }

    #[test]
    fn armor() {
        assert_eq!(armor_save(0.0, 0, 100), 0);
        assert_eq!(armor_save(10.0, DFLAG_NO_ARMOR, 100), 0);
        assert_eq!(armor_save(10.0, 0, 0), 0);
        assert_eq!(armor_save(100.0, 0, 10), 10);
        assert_eq!(armor_save(30.0, 0, 100), 20);
        assert_eq!(armor_remaining(100, 20), 80);
        assert_eq!(armor_remaining(10, 10), 0);
    }

    #[test]
    fn gates() {
        assert_eq!(admit_target(false, 0, 0), 1);
        assert_eq!(admit_target(true, 1, 0), 1);
        assert_eq!(admit_target(true, 0, 0), 0);
        assert_eq!(admit_target(true, 0, ET_MOVER), 1);
        assert!(mover_use_gate(true, MOVER_POS1));
        assert!(!mover_use_gate(true, 1));
        assert!(!mover_use_gate(false, MOVER_POS1));
        assert!(invulnerability_blocks(true, true, 0, 5000, 1000));
        assert!(!invulnerability_blocks(true, true, MOD_JUICED, 5000, 1000));
        assert!(!invulnerability_blocks(false, true, 0, 5000, 1000));
        assert!(!invulnerability_blocks(true, true, 0, 1000, 5000));
        assert!(godmode_blocks(true));
        assert!(!godmode_blocks(false));
    }
}
