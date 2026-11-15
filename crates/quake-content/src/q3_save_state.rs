// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-state kernels. Pure core of
//! `src/content/q3/base/game/save-state.ts`: graph array shapes and slot
//! validation constants.

pub const MAX_GENTITIES: usize = 1024;
pub const MAX_CLIENTS: usize = 64;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Graph entity array length.
pub fn entity_graph_len() -> usize {
    MAX_GENTITIES
}

/// Graph client array length.
pub fn client_graph_len() -> usize {
    MAX_CLIENTS
}

/// Valid entity slot index.
pub fn valid_entity_slot(index: i32) -> bool {
    (0..1024).contains(&index)
}

/// Valid client slot index.
pub fn valid_client_slot(index: i32) -> bool {
    (0..64).contains(&index)
}

/// Unknown item identity is rejected.
pub fn unknown_item(index: i32) -> bool {
    index == -1
}

#[cfg(test)]
mod q3_save_state_tests {
    use super::*;

    #[test]
    fn graph() {
        assert_eq!(MAX_GENTITIES, 1024);
        assert_eq!(MAX_CLIENTS, 64);
        assert_eq!(entity_graph_len(), 1024);
        assert_eq!(client_graph_len(), 64);
        assert!(valid_entity_slot(0));
        assert!(valid_entity_slot(1023));
        assert!(!valid_entity_slot(1024));
        assert!(valid_client_slot(63));
        assert!(!valid_client_slot(64));
        assert!(unknown_item(-1));
        assert!(!unknown_item(0));
    }
}
