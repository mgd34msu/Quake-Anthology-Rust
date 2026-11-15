// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 shader remaps. Pure core of
//! `src/content/q3/base/game/shader-remaps.ts`,
//! `save-callbacks.ts`.

/// Max qpath.
pub const MAX_QPATH: usize = 64;
/// Max shader remaps.
pub const MAX_SHADER_REMAPS: usize = 128;
/// Entry buffer bytes.
pub const ENTRY_BUFFER_BYTES: usize = MAX_QPATH * 2 + 5;
/// State buffer bytes.
pub const STATE_BUFFER_BYTES: usize = 1024 * 4;
/// Callback families: think, reached, blocked, touch, use, pain, die.
pub const CALLBACK_FAMILIES: [&str; 7] =
    ["think", "reached", "blocked", "touch", "use", "pain", "die"];

/// Quake path: cut at NUL, byte range, truncate to 63.
pub fn quake_path(value: &str) -> String {
    let trimmed = value.split('\0').next().unwrap_or("");
    let trimmed = trimmed
        .chars()
        .take_while(|c| (*c as u32) <= 255)
        .collect::<String>();
    if trimmed.len() >= MAX_QPATH {
        trimmed.chars().take(MAX_QPATH - 1).collect()
    } else {
        trimmed
    }
}
/// Fold ASCII lowercase to uppercase.
pub fn fold_byte(value: u8) -> u8 {
    if value.is_ascii_lowercase() {
        value - 32
    } else {
        value
    }
}
/// Case-fold path equality.
pub fn quake_path_equal(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .all(|(a, b)| fold_byte(a) == fold_byte(b))
}
/// Stored time offset valid: finite within i32.
pub fn time_offset_valid(value: f64) -> bool {
    value.is_finite() && value.abs() <= 2_147_483_647.0
}
/// Remap table valid: <= 128 and no duplicate old names.
pub fn remap_table_valid(entries: &[String]) -> bool {
    entries.len() <= MAX_SHADER_REMAPS
        && entries.iter().enumerate().all(|(index, entry)| {
            !entries[..index]
                .iter()
                .any(|previous| quake_path_equal(previous, entry))
        })
}
/// Callback identity valid: non-empty.
pub fn callback_id_valid(id: &str) -> bool {
    !id.is_empty()
}

#[cfg(test)]
mod q3_shader_remaps_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_QPATH, 64);
        assert_eq!(MAX_SHADER_REMAPS, 128);
        assert_eq!(ENTRY_BUFFER_BYTES, 133);
        assert_eq!(STATE_BUFFER_BYTES, 4096);
        assert_eq!(CALLBACK_FAMILIES.len(), 7);
    }

    #[test]
    fn paths() {
        assert_eq!(quake_path("a/b"), "a/b");
        assert_eq!(quake_path("a\0b"), "a");
        assert_eq!(quake_path(&"x".repeat(100)).len(), 63);
        assert_eq!(fold_byte(b'a'), b'A');
        assert_eq!(fold_byte(b'A'), b'A');
        assert!(quake_path_equal("Abc", "aBC"));
        assert!(!quake_path_equal("abc", "abd"));
        assert!(!quake_path_equal("ab", "abc"));
        assert!(time_offset_valid(3.5));
        assert!(!time_offset_valid(f64::NAN));
        assert!(!time_offset_valid(3e10));
    }

    #[test]
    fn tables() {
        assert!(remap_table_valid(&["a".to_string(), "b".to_string()]));
        assert!(!remap_table_valid(&["a".to_string(), "A".to_string()]));
        assert!(callback_id_valid("think1"));
        assert!(!callback_id_valid(""));
    }
}
