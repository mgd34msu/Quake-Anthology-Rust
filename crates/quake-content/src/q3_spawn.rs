// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 spawn kernels. Pure core of
//! `src/content/q3/base/game/spawn.ts` (g_spawn.c): spawn-var limits,
//! token whitespace, string escapes, and field dispatch.

pub const MAX_SPAWN_VARS: usize = 64;
pub const MAX_SPAWN_VARS_CHARS: i32 = 4096;
pub const TOKEN_MAX: usize = 1024;
pub const MAX_ENTITY_CHARS: usize = 4096;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Spawn token whitespace: code <= 32 or >= 128 (signed char promotion).
pub fn token_whitespace(code: u32) -> bool {
    code <= 32 || code >= 128
}

/// G_NewString escapes: backslash-n becomes newline, any other escape
/// keeps the backslash and consumes the next byte.
pub fn new_spawn_string(value: &str) -> String {
    let mut result = Vec::new();
    let chars: Vec<char> = value.chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] == '\\' && index + 1 < chars.len() {
            index += 1;
            result.push(if chars[index] == 'n' { '\n' } else { '\\' });
            index += 1;
        } else {
            result.push(chars[index]);
            index += 1;
        }
    }
    result.into_iter().collect()
}

/// Character count contribution of a spawn variable pair.
pub fn spawn_chars(key: &str, value: &str) -> i32 {
    (key.len() + value.len() + 2) as i32
}

/// Spawn variable budget: at most 64 pairs and 4096 chars.
pub fn spawn_vars_valid(entries: usize, chars: i32) -> bool {
    entries <= MAX_SPAWN_VARS && chars <= MAX_SPAWN_VARS_CHARS
}

/// Spawn field kinds: 0 unknown/light, 1 string, 2 shader, 3 int, 4 float,
/// 5 vector, 6 angle.
pub fn spawn_field_kind(key: &str) -> u8 {
    match key.to_ascii_lowercase().as_str() {
        "classname" | "model" | "model2" | "target" | "targetname" | "message" | "team" => 1,
        "targetshadername" | "targetshadernewname" => 2,
        "spawnflags" | "count" | "health" => 3,
        "dmg" => 3,
        "speed" | "wait" | "random" => 4,
        "origin" | "angles" => 5,
        "angle" => 6,
        "light" => 0,
        _ => 0,
    }
}

/// Whether a field is a recognized spawn field (light counts as ignored).
pub fn spawn_field_known(key: &str) -> bool {
    spawn_field_kind(key) != 0 || key.eq_ignore_ascii_case("light")
}

#[cfg(test)]
mod q3_spawn_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_SPAWN_VARS, 64);
        assert_eq!(MAX_SPAWN_VARS_CHARS, 4096);
        assert_eq!(TOKEN_MAX, 1024);
        assert!(token_whitespace(32));
        assert!(token_whitespace(10));
        assert!(token_whitespace(128));
        assert!(!token_whitespace(33));
        assert!(!token_whitespace(127));
    }

    #[test]
    fn strings() {
        assert_eq!(new_spawn_string("plain"), "plain");
        assert_eq!(new_spawn_string("a\\nb"), "a\nb");
        assert_eq!(new_spawn_string("a\\xb"), "a\\b");
        assert_eq!(new_spawn_string("a\\\\nb"), "a\\nb");
        assert_eq!(spawn_chars("key", "value"), 10);
        assert!(spawn_vars_valid(64, 4096));
        assert!(!spawn_vars_valid(65, 0));
        assert!(!spawn_vars_valid(0, 4097));
        assert_eq!(spawn_field_kind("classname"), 1);
        assert_eq!(spawn_field_kind("SPEED"), 4);
        assert_eq!(spawn_field_kind("origin"), 5);
        assert_eq!(spawn_field_kind("angle"), 6);
        assert_eq!(spawn_field_kind("light"), 0);
        assert!(spawn_field_known("light"));
        assert!(!spawn_field_known("bogus"));
    }
}
