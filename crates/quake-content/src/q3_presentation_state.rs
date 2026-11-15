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

#[cfg(test)]
mod q3_presentation_state_tests {
    use super::*;

    #[test]
    fn pools() {
        assert_eq!(ENTITY_POOL, 1024);
        assert_eq!(CLIENT_SLOTS, 64);
        assert_eq!(GAME_MODEL_SLOTS, 256);
        assert_eq!(GAME_SOUND_SLOTS, 256);
        assert_eq!(TEAM_CHAT_SLOTS, 8);
        assert_eq!(SCORE_SLOTS, 64);
        assert_eq!(REWARD_SLOTS, 10);
        assert_eq!(SKULL_TRAILS, 64);
        assert_eq!(SKULL_POINTS, 10);
        assert_eq!(SOUND_BUFFER_SLOTS, 20);
        assert_eq!(SORTED_TEAM_PLAYERS, 32);
        assert_eq!(PREDICTABLE_EVENTS, 16);
        assert_eq!(TEAM_SCORES, 2);
    }

    #[test]
    fn validation() {
        assert!(valid_client_num(0));
        assert!(valid_client_num(63));
        assert!(!valid_client_num(64));
        assert!(!valid_client_num(-1));
        assert!(valid_score_index(63));
        assert!(!valid_score_index(64));
        assert!(valid_entity_num(0));
        assert!(valid_entity_num(1023));
        assert!(!valid_entity_num(1024));
    }
}
