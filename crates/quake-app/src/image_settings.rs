// SPDX-License-Identifier: GPL-2.0-or-later
//! Image settings choices.
//! Port of the choice tables in
//! `src/ui/settings/images.ts` (`bindImageSettings`).

/// Image replacement modes.
pub const REPLACEMENT_CHOICES: &[(&str, &str)] = &[
    ("0", "Disabled"),
    ("1", "Replace classic formats"),
    ("2", "Replace all formats"),
];

/// Image type usages with ImagetypeT bits.
pub const IMAGE_USAGES: &[(&str, &str, u32)] = &[
    ("skin", "Replace model skins", 1),
    ("sprite", "Replace sprites", 2),
    ("wall", "Replace wall textures", 4),
    ("picture", "Replace pictures", 8),
    ("sky", "Replace sky images", 16),
];

/// Replacement label.
pub fn replacement_label(id: &str) -> Option<&'static str> {
    REPLACEMENT_CHOICES
        .iter()
        .find(|(entry, _)| *entry == id)
        .map(|(_, label)| *label)
}

/// Usage bit set.
pub fn usage_enabled(mask: u32, usage_bit: u32) -> bool {
    (mask & usage_bit) != 0
}

/// Usage bit toggle.
pub fn usage_toggled(mask: u32, usage_bit: u32, enabled: bool) -> u32 {
    if enabled {
        mask | usage_bit
    } else {
        mask & !usage_bit
    }
}
