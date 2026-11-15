// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-reader kernels. Pure core of
//! `src/content/q3/base/game/save-reader.ts`: graph slot limits and
//! pool minimums.

pub const ENTITY_SLOTS: usize = 1024;
pub const CLIENT_SLOTS: usize = 64;
pub const MIN_NUM_ENTITIES: i32 = 64;
pub const MIN_MAX_CLIENTS: i32 = 1;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Entity slot validity: below 1024 and nonnegative.
pub fn valid_entity_slot(value: i32) -> bool {
    (0..1024).contains(&value)
}

/// Client slot validity: below 64 and nonnegative.
pub fn valid_client_slot(value: i32) -> bool {
    (0..64).contains(&value)
}

/// Pool minimums: numEntities >= 64, maxClients >= 1.
pub fn valid_pool_minimums(num_entities: i32, max_clients: i32) -> bool {
    num_entities >= MIN_NUM_ENTITIES && max_clients >= MIN_MAX_CLIENTS
}

#[cfg(test)]
mod q3_save_reader_tests {
    use super::*;

    #[test]
    fn limits() {
        assert_eq!(ENTITY_SLOTS, 1024);
        assert_eq!(CLIENT_SLOTS, 64);
        assert_eq!(MIN_NUM_ENTITIES, 64);
        assert_eq!(MIN_MAX_CLIENTS, 1);
        assert!(valid_entity_slot(0));
        assert!(valid_entity_slot(1023));
        assert!(!valid_entity_slot(1024));
        assert!(!valid_entity_slot(-1));
        assert!(valid_client_slot(63));
        assert!(!valid_client_slot(64));
        assert!(valid_pool_minimums(64, 1));
        assert!(!valid_pool_minimums(63, 1));
        assert!(!valid_pool_minimums(64, 0));
    }
}
