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
