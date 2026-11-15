// SPDX-License-Identifier: GPL-2.0-or-later
//! Image override settings.
//! Pure core of `src/ui/settings/images.ts`: replacement mode and
//! the `r_texture_overrides` usage bits.

/// Replacement modes.
pub const REPLACEMENT_DISABLED: i32 = 0;
pub const REPLACEMENT_CLASSIC: i32 = 1;
pub const REPLACEMENT_ALL: i32 = 2;

/// Validate a replacement mode (0/1/2).
pub fn validate_replacement_mode(value: i32) -> Result<i32, String> {
    if (0..=2).contains(&value) {
        Ok(value)
    } else {
        Err("Replacement images must name a mode from 0 to 2".to_string())
    }
}

/// Image usage bits (ImagetypeT).
pub const USAGE_SKIN: u32 = 1;
pub const USAGE_SPRITE: u32 = 2;
pub const USAGE_WALL: u32 = 4;
pub const USAGE_PICTURE: u32 = 8;
pub const USAGE_SKY: u32 = 16;

/// Whether a mask enables a usage bit.
pub fn usage_enabled(mask: u32, bit: u32) -> bool {
    (mask & bit) != 0
}

/// Set or clear a usage bit.
pub fn usage_write(mask: u32, bit: u32, enabled: bool) -> u32 {
    if enabled {
        mask | bit
    } else {
        mask & !bit
    }
}

/// Format list validation: max 128 chars.
pub fn valid_format_list(value: &str) -> bool {
    value.len() <= 128
}

#[cfg(test)]
mod image_settings_tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(validate_replacement_mode(0), Ok(0));
        assert_eq!(validate_replacement_mode(2), Ok(2));
        assert!(validate_replacement_mode(3).is_err());
        assert!(validate_replacement_mode(-1).is_err());
    }

    #[test]
    fn usage_bits() {
        assert_eq!((USAGE_SKIN, USAGE_SPRITE, USAGE_WALL, USAGE_PICTURE, USAGE_SKY), (1, 2, 4, 8, 16));
        assert!(usage_enabled(5, USAGE_SKIN));
        assert!(usage_enabled(5, USAGE_WALL));
        assert!(!usage_enabled(5, USAGE_SPRITE));
        assert_eq!(usage_write(0, USAGE_SKY, true), 16);
        assert_eq!(usage_write(16, USAGE_SKY, false), 0);
        assert!(valid_format_list(&"q1".repeat(64)));
        assert!(!valid_format_list(&"x".repeat(129)));
    }
}
