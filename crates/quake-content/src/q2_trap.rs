// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 trap projectile kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/trap.ts`: capture ranges,
//! gib spin, and fire parameters.

/// Trap capture range.
pub const CAPTURE_RANGE: i32 = 256;
/// Trap initial nearest.
pub const NEAREST_INITIAL: i32 = 8000;
/// Trap swallow range.
pub const SWALLOW_RANGE: i32 = 32;
/// Trap swallow range (rerelease).
pub const SWALLOW_RANGE_RERELEASE: i32 = 48;
/// Trap mass limit.
pub const MASS_LIMIT: i32 = 400;
/// Trap mass divisors: deathmatch 4, else 10.
pub const MASS_DIV_DM: i32 = 4;
pub const MASS_DIV: i32 = 10;
/// Trap lifetime.
pub const TRAP_LIFETIME: f64 = 30.0;
/// Trap frame thresholds.
pub const FRAME_ARMED: i32 = 4;
pub const FRAME_SWALLOWED: i32 = 5;
pub const FRAME_FINISH: i32 = 8;
/// Trap wait reset.
pub const WAIT_RESET: i32 = 64;
/// Trap wait decrement.
pub const WAIT_STEP: i32 = 2;
/// Trap wait floor for the final frame.
pub const WAIT_FLOOR: i32 = 19;
/// Trap think interval.
pub const THINK_INTERVAL: f64 = 0.1;
/// Trap suck speed (classic player).
pub const SUCK_PLAYER: f64 = 250.0;
/// Trap suck speed (monster).
pub const SUCK_MONSTER: f64 = 256.0;
/// Trap rerelease suck cap (player).
pub const SUCK_PLAYER_MAX: f64 = 290.0;
/// Trap rerelease suck cap (monster).
pub const SUCK_MONSTER_MAX: f64 = 150.0;
/// Trap suck floor.
pub const SUCK_FLOOR: f64 = 64.0;
/// Trap gib spin degrees per second.
pub const GIB_SPIN: f64 = 150.0;
/// Trap foodcube launch speed.
pub const FOODCUBE_SPEED: f64 = 400.0;
/// Trap health.
pub const TRAP_HEALTH: i32 = 20;
/// Trap angular velocity y.
pub const TRAP_ANGULAR: i32 = 300;
/// Trap effects armed bit.
pub const EFFECT_ARMED: i32 = 0x2000000;

/// Trap swallow range by edition: rerelease 48, classic 32.
pub fn swallow_range(rerelease: bool) -> i32 {
    if rerelease {
        SWALLOW_RANGE_RERELEASE
    } else {
        SWALLOW_RANGE
    }
}

/// Suck speed: classic player 250, monster 256.
pub fn suck_speed(is_player: bool) -> f64 {
    if is_player {
        SUCK_PLAYER
    } else {
        SUCK_MONSTER
    }
}

/// Rerelease suck speed: max(64, min(cap, cap - distance)).
pub fn rerelease_suck(cap: f64, distance: f64) -> f64 {
    (cap - distance).max(SUCK_FLOOR).min(cap)
}

/// Rerelease suck cap: player 290, monster 150.
pub fn rerelease_suck_cap(is_player: bool) -> f64 {
    if is_player {
        SUCK_PLAYER_MAX
    } else {
        SUCK_MONSTER_MAX
    }
}

/// Mass absorbed by the trap.
pub fn absorbed_mass(mass: i32, deathmatch: bool) -> i32 {
    let divisor = if deathmatch { MASS_DIV_DM } else { MASS_DIV };
    mass.div_euclid(divisor)
}

/// Trap girth: breaks at mass >= 400.
pub fn mass_breaks(mass: i32) -> bool {
    mass >= MASS_LIMIT
}

/// Gib spin degrees for a frame.
pub fn gib_spin(frame_seconds: f64, delay: f64) -> f64 {
    GIB_SPIN * frame_seconds + delay
}

/// Foodcube scale from absorbed mass.
pub fn foodcube_scale(accel: f64) -> f64 {
    1.0 + (accel - 100.0) / 300.0
}

/// Held spawnflags: held 3, else 1.
pub fn held_spawnflags(held: bool) -> i32 {
    if held {
        3
    } else {
        1
    }
}

// ---------------------------------------------------------------------------
// Live lifecycle (`trap.ts`): think/touch/die dispatch.
// ---------------------------------------------------------------------------

/// Trap think callbacks: classic, rerelease, gib orbit.
pub const TRAP_THINK_NAMES: &[&str] = &["Trap_Think", "rerelease/Trap_Think", "Trap_Gib_Think"];
/// Trap die (explode).
pub const TRAP_DIE_NAMES: &[&str] = &["trap_die"];
/// Trap spawn model + loop.
pub const TRAP_MODEL: &str = "models/weapons/z_trap/tris.md2";
pub const TRAP_LOOP: &str = "weapons/traploop.wav";
/// Trap mass for the foodcube count.
pub const TRAP_FOOD_OFFSET: f64 = 24.0;

/// Classic suck: static 32, speed 250/256; rerelease suck 48, caps 290/150.
pub fn trap_suck_distance(distance: f64, rerelease: bool) -> bool {
    distance < if rerelease { 48.0 } else { 32.0 }
}

/// Trap frame 5 countdown: wait 64 -> 19 then finish at 8.
pub fn trap_wait_done(wait: i32) -> bool {
    wait < WAIT_FLOOR
}

/// Trap air check: airborne traps tick but do not suck.
pub fn trap_grounded(ground_null: bool) -> bool {
    !ground_null
}

/// Trap bounds.
pub const TRAP_BOUNDS_MIN: [f64; 3] = [-4.0, -4.0, 0.0];
pub const TRAP_BOUNDS_MAX: [f64; 3] = [4.0, 4.0, 8.0];

#[cfg(test)]
mod q2_trap_tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(CAPTURE_RANGE, 256);
        assert_eq!(NEAREST_INITIAL, 8000);
        assert_eq!(swallow_range(false), 32);
        assert_eq!(swallow_range(true), 48);
        assert_eq!(suck_speed(true), 250.0);
        assert_eq!(suck_speed(false), 256.0);
        assert_eq!(rerelease_suck(290.0, 100.0), 190.0);
        assert_eq!(rerelease_suck(290.0, 500.0), 64.0);
        assert_eq!(rerelease_suck_cap(true), 290.0);
        assert_eq!(rerelease_suck_cap(false), 150.0);
        assert_eq!(absorbed_mass(400, true), 100);
        assert_eq!(absorbed_mass(400, false), 40);
        assert!(mass_breaks(400));
        assert!(!mass_breaks(399));
        assert_eq!(TRAP_LIFETIME, 30.0);
        assert_eq!(FRAME_FINISH, 8);
        assert_eq!(WAIT_RESET, 64);
    }

    #[test]
    fn spin_and_scale() {
        assert_eq!(gib_spin(0.1, 0.0), 15.0);
        assert_eq!(foodcube_scale(100.0), 1.0);
        assert_eq!(foodcube_scale(400.0), 2.0);
        assert_eq!(held_spawnflags(true), 3);
        assert_eq!(held_spawnflags(false), 1);
        assert_eq!(TRAP_BOUNDS_MIN, [-4.0, -4.0, 0.0]);
        assert_eq!(TRAP_BOUNDS_MAX, [4.0, 4.0, 8.0]);
        assert_eq!(FOODCUBE_SPEED, 400.0);
        assert_eq!(TRAP_ANGULAR, 300);
        assert_eq!(EFFECT_ARMED, 0x2000000);
    }
}
