// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation state kernels. Pure core of
//! `src/content/q3/presentation/state.ts` (cg_local.h): entity/client/
//! score/reward pool sizes and center-print fields.

pub const ENTITY_POOL: usize = 1024;
pub const CLIENT_SLOTS: usize = 64;
pub const GAME_MODEL_SLOTS: usize = 256;
pub const GAME_SOUND_SLOTS: usize = 256;
pub const TEAM_CHAT_SLOTS: usize = 8;
pub const SCORE_SLOTS: usize = 64;
pub const REWARD_SLOTS: usize = 10;
pub const SKULL_TRAILS: usize = 64;
pub const SKULL_POINTS: usize = 10;
pub const SOUND_BUFFER_SLOTS: usize = 20;
pub const SORTED_TEAM_PLAYERS: usize = 32;
pub const PREDICTABLE_EVENTS: usize = 16;
pub const TEAM_SCORES: usize = 2;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Client number validation: 0..64.
pub fn valid_client_num(client: i32) -> bool {
    (0..64).contains(&client)
}

/// Score slot validation: 0..64.
pub fn valid_score_index(index: i32) -> bool {
    (0..64).contains(&index)
}

/// Entity lookup validation: 0..1024.
pub fn valid_entity_num(number: i32) -> bool {
    (0..1024).contains(&number)
}
