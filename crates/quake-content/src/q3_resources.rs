// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 resources kernels. Pure core of
//! `src/content/q3/presentation/resources.ts`: failed-lookup caps and
//! handle allocation rules.

pub const MAX_FAILED_LOOKUPS: i32 = 256;
pub const DEFAULT_MODEL_HANDLE: i32 = 0;
pub const NULL_SKIN_HANDLE: i32 = 0;
pub const FIRST_SHADER_HANDLE: i32 = 1;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Whether a failed lookup should still be cached (first 256).
pub fn cache_failed_lookup(failed_so_far: i32) -> bool {
    failed_so_far < MAX_FAILED_LOOKUPS
}

/// First free handle after a list of length n.
pub fn next_handle(count: usize) -> i32 {
    count as i32
}

/// Model handle for the default model.
pub fn default_model_handle() -> i32 {
    DEFAULT_MODEL_HANDLE
}

#[cfg(test)]
mod q3_resources_tests {
    use super::*;

    #[test]
    fn caps() {
        assert_eq!(MAX_FAILED_LOOKUPS, 256);
        assert!(cache_failed_lookup(0));
        assert!(cache_failed_lookup(255));
        assert!(!cache_failed_lookup(256));
        assert_eq!(next_handle(0), 0);
        assert_eq!(next_handle(1), 1);
        assert_eq!(next_handle(42), 42);
        assert_eq!(default_model_handle(), 0);
        assert_eq!(NULL_SKIN_HANDLE, 0);
        assert_eq!(FIRST_SHADER_HANDLE, 1);
    }
}
