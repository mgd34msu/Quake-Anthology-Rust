// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mover kernels. Pure core of
//! `src/content/q2/foundation/movers.ts`.

/// Plat speed default: 4.
pub const PLAT_SPEED_DEFAULT: f64 = 4.0;
/// Plat speed floor: 0.1.
pub const PLAT_SPEED_FLOOR: f64 = 0.1;
/// Door speeds: button 40, water 25, else 100.
pub const DOOR_SPEED_BUTTON: i32 = 40;
pub const DOOR_SPEED_WATER: i32 = 25;
pub const DOOR_SPEED_NORMAL: i32 = 100;
/// Door wait defaults: water -1 else 3.
pub fn door_wait(water: bool, wait: f64) -> f64 {
    if wait != 0.0 {
        wait
    } else if water {
        -1.0
    } else {
        3.0
    }
}
/// Door damage default: 2.
pub const DOOR_DAMAGE: i32 = 2;
/// Oneshot flag.
pub const DOOR_ONESHOT_FLAG: i32 = 32;

/// Plat speed from spawn.
pub fn plat_speed(spawn: Option<f64>) -> f64 {
    spawn.unwrap_or(PLAT_SPEED_DEFAULT).max(PLAT_SPEED_FLOOR)
}
/// Door speed by kind.
pub fn door_speed(button: bool, water: bool) -> i32 {
    if button {
        DOOR_SPEED_BUTTON
    } else if water {
        DOOR_SPEED_WATER
    } else {
        DOOR_SPEED_NORMAL
    }
}
/// Deathmatch door speed doubling.
pub fn deathmatch_speed(speed: i32, deathmatch: bool) -> i32 {
    if deathmatch {
        speed * 2
    } else {
        speed
    }
}
/// Down schedule.
pub fn schedule_down(wait: f64) -> bool {
    wait >= 0.0
}

#[cfg(test)]
mod q2_movers_tests {
    use super::*;

    #[test]
    fn plats() {
        assert_eq!(PLAT_SPEED_DEFAULT, 4.0);
        assert_eq!(PLAT_SPEED_FLOOR, 0.1);
        assert_eq!(plat_speed(None), 4.0);
        assert_eq!(plat_speed(Some(0.05)), 0.1);
        assert_eq!(plat_speed(Some(20.0)), 20.0);
    }

    #[test]
    fn doors() {
        assert_eq!(door_speed(true, false), 40);
        assert_eq!(door_speed(false, true), 25);
        assert_eq!(door_speed(false, false), 100);
        assert_eq!(door_wait(true, 0.0), -1.0);
        assert_eq!(door_wait(false, 0.0), 3.0);
        assert_eq!(door_wait(false, 5.0), 5.0);
        assert_eq!(DOOR_DAMAGE, 2);
        assert_eq!(DOOR_ONESHOT_FLAG, 32);
        assert_eq!(deathmatch_speed(100, true), 200);
        assert_eq!(deathmatch_speed(100, false), 100);
        assert!(schedule_down(0.0));
        assert!(!schedule_down(-1.0));
    }
}
