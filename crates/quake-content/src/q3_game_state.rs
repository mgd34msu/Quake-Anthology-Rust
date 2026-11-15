// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game state kernels. Pure core of
//! `src/content/q3/base/game/state.ts` (g_local.h): entity/client caps,
//! connection, spectator, team, mover, and game flag enums.

pub const MAX_CLIENTS: usize = 64;
pub const MAX_GENTITIES: usize = 1024;

pub const CONN_DISCONNECTED: i32 = 0;
pub const CONN_CONNECTING: i32 = 1;
pub const CONN_CONNECTED: i32 = 2;

pub const SPEC_NOT: i32 = 0;
pub const SPEC_FREE: i32 = 1;
pub const SPEC_FOLLOW: i32 = 2;
pub const SPEC_SCOREBOARD: i32 = 3;

pub const TEAM_BEGIN: i32 = 0;
pub const TEAM_ACTIVE: i32 = 1;

pub const MOVER_POS1: i32 = 0;
pub const MOVER_POS2: i32 = 1;
pub const MOVER_ONE_TO_TWO: i32 = 2;
pub const MOVER_TWO_TO_ONE: i32 = 3;

pub const GF_GODMODE: i32 = 0x10;
pub const GF_NOTARGET: i32 = 0x20;
pub const GF_TEAMSLAVE: i32 = 0x400;
pub const GF_NO_KNOCKBACK: i32 = 0x800;
pub const GF_DROPPED_ITEM: i32 = 0x1000;
pub const GF_NO_BOTS: i32 = 0x2000;
pub const GF_NO_HUMANS: i32 = 0x4000;
pub const GF_FORCE_GESTURE: i32 = 0x8000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Valid client index.
pub fn valid_client(client: i32) -> bool {
    (0..64).contains(&client)
}

/// Valid entity index.
pub fn valid_entity(index: i32) -> bool {
    (0..1024).contains(&index)
}

/// Any game flag set.
pub fn has_flag(flags: i32, flag: i32) -> bool {
    (flags & flag) != 0
}

/// God/nottarget combo check.
pub fn protected_flags(flags: i32) -> bool {
    has_flag(flags, GF_GODMODE) || has_flag(flags, GF_NOTARGET)
}

#[cfg(test)]
mod q3_game_state_tests {
    use super::*;

    #[test]
    fn caps() {
        assert_eq!(MAX_CLIENTS, 64);
        assert_eq!(MAX_GENTITIES, 1024);
        assert!(valid_client(0));
        assert!(valid_client(63));
        assert!(!valid_client(64));
        assert!(valid_entity(1023));
        assert!(!valid_entity(1024));
    }

    #[test]
    fn enums() {
        assert_eq!(CONN_DISCONNECTED, 0);
        assert_eq!(CONN_CONNECTING, 1);
        assert_eq!(CONN_CONNECTED, 2);
        assert_eq!(SPEC_NOT, 0);
        assert_eq!(SPEC_FREE, 1);
        assert_eq!(SPEC_FOLLOW, 2);
        assert_eq!(SPEC_SCOREBOARD, 3);
        assert_eq!(TEAM_BEGIN, 0);
        assert_eq!(TEAM_ACTIVE, 1);
        assert_eq!(MOVER_POS1, 0);
        assert_eq!(MOVER_TWO_TO_ONE, 3);
        assert_eq!(GF_GODMODE, 0x10);
        assert_eq!(GF_NOTARGET, 0x20);
        assert_eq!(GF_TEAMSLAVE, 0x400);
        assert_eq!(GF_NO_KNOCKBACK, 0x800);
        assert_eq!(GF_DROPPED_ITEM, 0x1000);
        assert_eq!(GF_NO_BOTS, 0x2000);
        assert_eq!(GF_NO_HUMANS, 0x4000);
        assert_eq!(GF_FORCE_GESTURE, 0x8000);
        assert!(has_flag(0x10, GF_GODMODE));
        assert!(!has_flag(0, GF_GODMODE));
        assert!(protected_flags(GF_NOTARGET));
        assert!(!protected_flags(0));
    }
}
