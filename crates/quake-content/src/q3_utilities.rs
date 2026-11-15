// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 utilities kernels. Pure core of
//! `src/content/q3/base/game/utilities.ts` (g_utils.c): temp rings,
//! configstrings, target picking, and direction conversion.

pub const TEMP_RING_SLOTS: usize = 8;
pub const TEMP_STRING_BYTES: usize = 32;
pub const MAX_CONFIGSTRINGS: i32 = 1024;
pub const MODEL_START: i32 = 32;
pub const SOUND_START: i32 = 288;
pub const CONFIG_RANGE: i32 = 256;
pub const RESERVED_INDEX: i32 = 0;
pub const PICK_TARGET_CAP: usize = 32;
pub const DEBUG_LINE_DOT: f64 = 0.99;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Temp vector ring next index.
pub fn next_temp_vector(index: usize) -> usize {
    (index + 1) & 7
}

/// Temp string ring next index.
pub fn next_temp_string(index: usize) -> usize {
    (index + 1) & 7
}

/// Configstring search: index of a stored value, or 0 when absent.
/// The first empty entry ends the search.
pub fn find_configstring(
    stored: &[String],
    start: i32,
    maximum: i32,
    wanted: &str,
) -> Option<usize> {
    let mut index = 1usize;
    while index < maximum as usize {
        let value = stored.get((start + index as i32) as usize);
        match value {
            Some(text) if !text.is_empty() => {
                let cut: String = text.chars().take(1023).collect();
                if cut == wanted {
                    return Some(index);
                }
            }
            _ => return None,
        }
        index += 1;
    }
    None
}

/// Model configstring range start.
pub fn model_range_start() -> i32 {
    MODEL_START
}

/// Sound configstring range start.
pub fn sound_range_start() -> i32 {
    SOUND_START
}

/// ASCII fold: truncate at NUL, lowercase A-Z.
pub fn ascii_fold(value: &str) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul]
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Debug-line cross axis: x-axis when the direction is near-vertical.
pub fn debug_cross(direction: [f64; 3]) -> [f64; 3] {
    let dot = direction[2];
    if f(dot) > f(DEBUG_LINE_DOT) || f(dot) < f(-DEBUG_LINE_DOT) {
        [1.0, 0.0, 0.0]
    } else {
        [direction[1] * 1.0 - 0.0, 0.0 - direction[0] * 1.0, 0.0]
    }
}

/// Move direction: vertical -1 goes up, -2 goes down, else keep zeroed.
pub fn move_direction(angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let vertical = angles[0] == 0.0 && angles[2] == 0.0;
    let direction = if vertical && angles[1] == -1.0 {
        [0.0, 0.0, 1.0]
    } else if vertical && angles[1] == -2.0 {
        [0.0, 0.0, -1.0]
    } else {
        [0.0, 0.0, 0.0]
    };
    (direction, [0.0, 0.0, 0.0])
}

/// Target choice from a random nonnegative integer.
pub fn pick_choice(random: i32, count: usize) -> usize {
    random.rem_euclid(count as i32) as usize
}

#[cfg(test)]
mod q3_utilities_tests {
    use super::*;

    #[test]
    fn rings() {
        assert_eq!(TEMP_RING_SLOTS, 8);
        assert_eq!(TEMP_STRING_BYTES, 32);
        assert_eq!(next_temp_vector(7), 0);
        assert_eq!(next_temp_vector(3), 4);
        assert_eq!(next_temp_string(7), 0);
        assert_eq!(model_range_start(), 32);
        assert_eq!(sound_range_start(), 288);
        assert_eq!(MAX_CONFIGSTRINGS, 1024);
        assert_eq!(RESERVED_INDEX, 0);
    }

    #[test]
    fn configstrings() {
        let stored = vec![
            "".to_string(),
            "model1".to_string(),
            "model2".to_string(),
            "".to_string(),
        ];
        assert_eq!(find_configstring(&stored, 0, 4, "model2"), Some(2));
        assert_eq!(find_configstring(&stored, 0, 4, "missing"), None);
        let stopped = vec![
            "".to_string(),
            "a".to_string(),
            "".to_string(),
            "b".to_string(),
        ];
        assert_eq!(find_configstring(&stopped, 0, 4, "b"), None);
        assert_eq!(ascii_fold("Hello\0World"), "hello");
        assert_eq!(ascii_fold("A B"), "a b");
        assert_eq!(move_direction([0.0, -1.0, 0.0]).0, [0.0, 0.0, 1.0]);
        assert_eq!(move_direction([0.0, -2.0, 0.0]).0, [0.0, 0.0, -1.0]);
        assert_eq!(move_direction([0.0, 90.0, 0.0]).1, [0.0, 0.0, 0.0]);
        assert_eq!(pick_choice(7, 4), 3);
        assert_eq!(pick_choice(8, 4), 0);
    }
}
