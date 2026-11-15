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

pub const GT_TEAM: i32 = 3;
pub const MOD_PROXIMITY_MINE: i32 = 25;
pub const MOD_KAMIKAZE: i32 = 26;
pub const KNOCKBACK_CAP: i32 = 200;
pub const PM_TIME_MIN: i32 = 50;
pub const PM_TIME_MAX: i32 = 200;
pub const PM_FLAG: i32 = 64;
pub const GUARD_DIVISOR: i32 = 2;

/// `onSameTeam` in `combat.ts`: both have clients, gametype is team-based
/// (`>= GT_TEAM`), and session teams match.
pub fn same_team(game_type: i32, has_client_a: bool, has_client_b: bool, team_a: i32, team_b: i32) -> bool {
    has_client_a && has_client_b && game_type >= GT_TEAM && team_a == team_b
}

/// `q3DamageFeedback` incoming scaling: `trunc(imul(incoming, maxHealth) / 100)`.
/// The Guard persistent powerup halves the maximum first.
pub fn scaled_incoming(amount: i32, max_health: i32, guard: bool) -> i32 {
    let maximum = if guard { max_health / GUARD_DIVISOR } else { max_health };
    amount.wrapping_mul(maximum) / 100
}

/// `q3DamageFeedback` knockback: gated by either flag, capped at 200.
pub fn knockback_amount(flags: i32, target_no_knockback: bool, incoming: i32) -> i32 {
    if (flags & DFLAG_NO_KNOCKBACK) != 0 || target_no_knockback {
        0
    } else {
        incoming.min(KNOCKBACK_CAP)
    }
}

/// `q3DamageFeedback` pain time: `min(200, max(50, imul(knockback, 2)))`.
pub fn pm_time(knockback: i32) -> i32 {
    knockback.wrapping_mul(2).clamp(PM_TIME_MIN, PM_TIME_MAX)
}

/// Team-protection gate in `q3DamageFeedback`: baseq3 always checks;
/// missionpack skips Juiced (MOD 27) and `NO_TEAM_PROTECTION` hits. The
/// same-team and friendly-fire terms are supplied by the caller.
pub fn team_protection_blocks(missionpack: bool, method: i32, flags: i32, same_team: bool, friendly_fire: bool) -> bool {
    let check_team = !missionpack || (method != MOD_JUICED && (flags & DFLAG_NO_TEAM_PROTECTION) == 0);
    check_team && same_team && !friendly_fire
}

/// Godmode / invulnerability gate: either blocks committed damage feedback.
pub fn protection_blocks(godmode: bool, invulnerable: bool) -> bool {
    godmode || invulnerable
}

/// Null-direction handling in `damage()`: no impulse, no knockback.
pub fn null_direction_flags(flags: i32) -> i32 {
    flags | DFLAG_NO_KNOCKBACK
}

/// Delivery kind gate in `damage()`: `RADIUS` flag selects radius delivery.
pub fn delivery_is_radius(flags: i32) -> bool {
    (flags & DFLAG_RADIUS) != 0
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

    #[test]
    fn damage_feedback_kernels() {
        assert!(same_team(GT_TEAM, true, true, 1, 1));
        assert!(same_team(GT_TEAM + 4, true, true, 2, 2));
        assert!(!same_team(GT_TEAM - 1, true, true, 1, 1));
        assert!(!same_team(GT_TEAM, false, true, 1, 1));
        assert!(!same_team(GT_TEAM, true, true, 1, 2));
        assert_eq!(scaled_incoming(50, 100, false), 50);
        assert_eq!(scaled_incoming(50, 100, true), 25);
        assert_eq!(scaled_incoming(10, 95, false), 9);
        assert_eq!(scaled_incoming(0, 100, false), 0);
        assert_eq!(knockback_amount(0, false, 250), 200);
        assert_eq!(knockback_amount(0, false, 40), 40);
        assert_eq!(knockback_amount(DFLAG_NO_KNOCKBACK, false, 40), 0);
        assert_eq!(knockback_amount(0, true, 40), 0);
        assert_eq!(pm_time(200), 200);
        assert_eq!(pm_time(100), 200);
        assert_eq!(pm_time(30), 60);
        assert_eq!(pm_time(25), 50);
        assert_eq!(pm_time(10), 50);
        assert_eq!(pm_time(0), 50);
        assert!(team_protection_blocks(false, 0, 0, true, false));
        assert!(!team_protection_blocks(false, 0, 0, true, true));
        assert!(!team_protection_blocks(false, 0, 0, false, false));
        assert!(team_protection_blocks(true, MOD_PROXIMITY_MINE, 0, true, false));
        assert!(!team_protection_blocks(true, MOD_JUICED, 0, true, false));
        assert!(!team_protection_blocks(true, 0, DFLAG_NO_TEAM_PROTECTION, true, false));
        assert!(protection_blocks(true, false));
        assert!(protection_blocks(false, true));
        assert!(!protection_blocks(false, false));
        assert_eq!(null_direction_flags(0), DFLAG_NO_KNOCKBACK);
        assert_eq!(null_direction_flags(DFLAG_RADIUS), DFLAG_RADIUS | DFLAG_NO_KNOCKBACK);
        assert!(delivery_is_radius(DFLAG_RADIUS));
        assert!(!delivery_is_radius(0));
    }
}
