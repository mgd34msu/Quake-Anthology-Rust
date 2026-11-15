// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 movement timers and snap.
//! Pure core of `src/movement/q3/move.ts` (`dropQ3MovementTimers`,
//! `snap`) and the `MoveFlags` table in `src/movement/q3/constants.ts`.

/// MoveFlags values.
pub const MF_DUCKED: i32 = 1;
pub const MF_JUMP_HELD: i32 = 2;
pub const MF_BACKWARDS_JUMP: i32 = 8;
pub const MF_BACKWARDS_RUN: i32 = 16;
pub const MF_TIME_LAND: i32 = 32;
pub const MF_TIME_KNOCKBACK: i32 = 64;
pub const MF_TIME_WATERJUMP: i32 = 256;
pub const MF_RESPAWNED: i32 = 512;
pub const MF_USE_ITEM_HELD: i32 = 1024;
pub const MF_GRAPPLE_PULL: i32 = 2048;
pub const MF_FOLLOW: i32 = 4096;
pub const MF_SCOREBOARD: i32 = 8192;
pub const MF_INVULEXPAND: i32 = 16384;

/// Timer bits cleared when `pmTime` expires (`ALL_TIMES`).
pub const ALL_TIMES: i32 = MF_TIME_WATERJUMP | MF_TIME_LAND | MF_TIME_KNOCKBACK;

/// `dropQ3MovementTimers`: returns `(pm_time, pm_flags)` after `ms`.
pub fn drop_q3_movement_timers(pm_time: i32, pm_flags: i32, milliseconds: i32) -> (i32, i32) {
    if pm_time == 0 {
        return (pm_time, pm_flags);
    }
    if milliseconds >= pm_time {
        (0, pm_flags & !ALL_TIMES)
    } else {
        (pm_time - milliseconds, pm_flags)
    }
}

/// `snap`: Sys_SnapVector banker's rounding (ties to even).
pub fn snap(value: f64) -> f64 {
    let floored = value.floor();
    let fraction = value - floored;
    if fraction < 0.5 {
        floored
    } else if fraction > 0.5 {
        floored + 1.0
    } else if (floored as i64) % 2 == 0 {
        floored
    } else {
        floored + 1.0
    }
}

#[cfg(test)]
mod q3_timers_tests {
    use super::*;

    #[test]
    fn timers_expire_and_preserve() {
        // Zero timer: untouched.
        assert_eq!(
            drop_q3_movement_timers(0, MF_TIME_LAND | 1, 50),
            (0, MF_TIME_LAND | 1)
        );
        // Still counting: only the timer drops.
        assert_eq!(
            drop_q3_movement_timers(100, MF_TIME_LAND | 1, 40),
            (60, MF_TIME_LAND | 1)
        );
        // Expired: timer clears and only the time bits clear.
        assert_eq!(
            drop_q3_movement_timers(100, MF_TIME_LAND | MF_TIME_KNOCKBACK | MF_TIME_WATERJUMP | 1, 100),
            (0, 1)
        );
        // Over-elapsed also expires.
        assert_eq!(
            drop_q3_movement_timers(100, MF_TIME_LAND | 2, 250),
            (0, 2)
        );
        assert_eq!(ALL_TIMES, 352);
        assert_eq!((MF_DUCKED, MF_TIME_LAND, MF_FOLLOW, MF_INVULEXPAND), (1, 32, 4096, 16384));
    }

    #[test]
    fn snap_ties_to_even() {
        assert_eq!(snap(2.4), 2.0);
        assert_eq!(snap(2.6), 3.0);
        assert_eq!(snap(2.5), 2.0);
        assert_eq!(snap(3.5), 4.0);
        assert_eq!(snap(1.5), 2.0);
        assert_eq!(snap(-2.5), -2.0);
        assert_eq!(snap(-3.5), -4.0);
        assert_eq!(snap(0.5), 0.0);
    }
}
