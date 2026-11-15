// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 rogue world kernels. Pure core of
//! `src/content/q1/missionpacks/world/rogue-pendulum.ts`, `rogue-plats.ts`.

/// Pendulum attack cooldown: 1 second.
pub const PENDULUM_COOLDOWN: f64 = 1.0;
/// Plat lockout width: 2 seconds.
pub const PLAT_LOCKOUT: f64 = 2.0;
/// Plat default speed: 150.
pub const PLAT_DEFAULT_SPEED: i32 = 150;
/// Plat damage: 1.
pub const PLAT_DAMAGE: usize = 1;
/// Go-time adjustment (same level 0.5 else 0.1).
pub fn go_time_adjust(same_level: bool) -> f64 {
    if same_level {
        0.5
    } else {
        0.1
    }
}
/// Elevator wait fallback: 1.5 seconds.
pub const ELEVATOR_WAIT_FALLBACK: f64 = 1.5;

/// Locked: last move within 2 seconds.
pub fn plat_locked(last_move: f64, now: f64) -> bool {
    last_move + PLAT_LOCKOUT > now
}
/// Plat speed default.
pub fn plat_speed(speed: i32) -> i32 {
    if speed == 0 {
        PLAT_DEFAULT_SPEED
    } else {
        speed
    }
}

#[cfg(test)]
mod q1_rogue_world_tests {
    use super::*;

    #[test]
    fn plats() {
        assert_eq!(PENDULUM_COOLDOWN, 1.0);
        assert!(!plat_locked(100.0, 102.0));
        assert!(plat_locked(100.0, 101.5));
        assert_eq!(PLAT_DEFAULT_SPEED, 150);
        assert_eq!(plat_speed(0), 150);
        assert_eq!(plat_speed(200), 200);
        assert_eq!(PLAT_DAMAGE, 1);
    }

    #[test]
    fn golock() {
        assert_eq!(go_time_adjust(true), 0.5);
        assert_eq!(go_time_adjust(false), 0.1);
        assert_eq!(ELEVATOR_WAIT_FALLBACK, 1.5);
        assert_eq!(PLAT_LOCKOUT, 2.0);
    }
}
