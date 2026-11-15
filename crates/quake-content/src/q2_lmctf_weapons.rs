// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF weapon + admin kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/weapons.ts` and `admin.ts`.

/// Plasma ammo cost.
pub const PLASMA_COST: i32 = 9;
/// Plasma double-cost flag (8192 suppresses the extra cell).
pub const DOUBLE_COST_FLAG: i32 = 8192;
/// Plasma empty sound cadence.
pub const EMPTY_CADENCE: f64 = 1.0;
/// Plasma vent frame.
pub const VENT_FRAME: i32 = 35;
/// Plasma player model.
pub const PLASMA_PLAYER_MODEL: i32 = 12;
/// Plasma kick speed.
pub const PLASMA_KICK: f64 = 2.0;
/// Plasma projection offsets.
pub const PLASMA_PROJECTION: [f64; 3] = [8.0, 8.0, -8.0];
/// Plasma quantity/warning.
pub const PLASMA_QUANTITY: i32 = 10;
pub const PLASMA_WARNING: i32 = 10;
/// Referee extra flag bits.
pub const FLAG_REFEREE: i32 = 2;
pub const FLAG_FORCED: i32 = 4;
/// Rcon flags.
pub const FLAG_RCON: i32 = 6;
/// Plasma mode message.
pub fn plasma_mode_text(bounce: bool) -> &'static str {
    if bounce {
        "bounce plasma\n"
    } else {
        "spread plasma\n"
    }
}

/// Plasma ammo cost with the double-cost flag.
pub fn plasma_cost(flags: i32) -> i32 {
    if (flags & DOUBLE_COST_FLAG) == 0 {
        PLASMA_COST + 1
    } else {
        PLASMA_COST
    }
}

/// Fires when ammo is at least 1.
pub fn can_fire(ammo: i32) -> bool {
    ammo >= 1
}

/// Vent sound: ready frame 35 with no attack.
pub fn vent_due(phase: &str, frame: i32, attack: bool, latched: bool, pending: bool) -> bool {
    phase == "ready" && frame == VENT_FRAME && !attack && !latched && !pending
}

/// Rcon grant flags.
pub fn rcon_flags(current: i32) -> i32 {
    current | FLAG_RCON
}

/// Referee grant flags: add 2, clear 4.
pub fn referee_flags(current: i32) -> i32 {
    (current | FLAG_REFEREE) & !FLAG_FORCED
}

/// Failed password clear.
pub fn failed_flags(current: i32) -> i32 {
    current & !FLAG_RCON
}

/// Referee check.
pub fn is_referee(extra: i32) -> bool {
    (extra & FLAG_REFEREE) != 0
}

/// Rcon check.
pub fn is_rcon(extra: i32) -> bool {
    (extra & FLAG_RCON) == FLAG_RCON
}

/// Pause command eligible (referee only).
pub fn pause_eligible(extra: i32) -> bool {
    is_referee(extra)
}

#[cfg(test)]
mod q2_lmctf_weapons_tests {
    use super::*;

    #[test]
    fn plasma() {
        assert_eq!(plasma_cost(0), 10);
        assert_eq!(plasma_cost(8192), 9);
        assert!(can_fire(1));
        assert!(!can_fire(0));
        assert_eq!(plasma_mode_text(true), "bounce plasma\n");
        assert_eq!(plasma_mode_text(false), "spread plasma\n");
        assert!(vent_due("ready", 35, false, false, false));
        assert!(!vent_due("ready", 35, true, false, false));
        assert!(!vent_due("firing", 35, false, false, false));
        assert_eq!(PLASMA_PLAYER_MODEL, 12);
        assert_eq!(PLASMA_PROJECTION, [8.0, 8.0, -8.0]);
    }

    #[test]
    fn admin() {
        assert_eq!(rcon_flags(0), 6);
        assert_eq!(referee_flags(6), 2);
        assert_eq!(failed_flags(6), 0);
        assert_eq!(failed_flags(5), 1);
        assert!(is_referee(2));
        assert!(!is_referee(4));
        assert!(is_rcon(6));
        assert!(!is_rcon(2));
        assert!(pause_eligible(2));
        assert!(!pause_eligible(4));
        assert_eq!(FLAG_REFEREE, 2);
        assert_eq!(FLAG_FORCED, 4);
    }
}
