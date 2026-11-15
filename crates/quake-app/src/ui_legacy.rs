// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy UI limits.
//! Port of `src/ui/common/legacy/menu.ts` (constants subset).

/// `MAX_UI_MENUS`.
pub const MAX_UI_MENUS: usize = 64;
/// `MAX_UI_MENU_ITEMS`.
pub const MAX_UI_MENU_ITEMS: usize = 96;
/// `MAX_UI_COLOR_RANGES`.
pub const MAX_UI_COLOR_RANGES: usize = 10;
/// `MAX_UI_LIST_COLUMNS`.
pub const MAX_UI_LIST_COLUMNS: usize = 16;
/// `MAX_UI_MULTI_CHOICES`.
pub const MAX_UI_MULTI_CHOICES: usize = 31;
/// `MAX_UI_SCRIPT_BYTES`.
pub const MAX_UI_SCRIPT_BYTES: usize = 1023;
/// `MAX_HUD_MENU_SET_BYTES`.
pub const MAX_HUD_MENU_SET_BYTES: usize = 4095;

/// Validate a menu count against source limits.
pub fn menu_count_valid(menus: usize, items: usize) -> bool {
    menus <= MAX_UI_MENUS && items <= MAX_UI_MENU_ITEMS
}

/// Validate a script size against source limits.
pub fn script_size_valid(bytes: usize) -> bool {
    bytes <= MAX_UI_SCRIPT_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_match_source_on_rejected() {
        assert!(!menu_count_valid(65, 0));
        assert!(!menu_count_valid(0, 97));
        assert!(menu_count_valid(64, 96));
        assert!(!script_size_valid(1024));
        assert!(script_size_valid(1023));
        assert_eq!(MAX_UI_MULTI_CHOICES, 31);
    }
}
