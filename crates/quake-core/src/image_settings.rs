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
