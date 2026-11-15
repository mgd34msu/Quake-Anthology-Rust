// SPDX-License-Identifier: GPL-2.0-or-later
//! QW player skins.
//! Port of the name/cache model in
//! `src/app/bootstrap/network/qw-skins.ts` (`QwPlayerSkins`):
//! `skinName` sanitization and selection keys. PCX decode stays
//! host-bound.

/// `skinName`: reject travel, require a conservative alphabet,
/// drop the extension, cap at 15 chars.
pub fn skin_name(value: &str) -> String {
    if value.contains("..")
        || value.starts_with('.')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "_+.-".contains(ch))
    {
        return "base".to_string();
    }
    let stem = match value.rfind('.') {
        Some(index) => &value[..index],
        None => value,
    };
    let name: String = stem.chars().take(15).collect();
    if name.is_empty() {
        "base".to_string()
    } else {
        name
    }
}

/// `QwPlayerSkins` name selection.
pub fn skin_selection(allskins: &str, userinfo_skin: &str, baseskin: &str) -> String {
    if !allskins.is_empty() {
        skin_name(allskins)
    } else if !userinfo_skin.is_empty() {
        skin_name(userinfo_skin)
    } else {
        skin_name(baseskin)
    }
}

/// Selection cache key: `selected\0base`.
pub fn cache_key(selected: &str, base: &str) -> String {
    format!("{selected}\0{base}")
}

/// Skin cache bound.
pub const SKIN_CACHE_SIZE: usize = 128;

/// Skin pixels: 296x194 crop of the 320x200 pad.
pub const SKIN_PAD_WIDTH: usize = 320;
pub const SKIN_PAD_HEIGHT: usize = 200;
pub const SKIN_CROP_WIDTH: usize = 296;
pub const SKIN_CROP_HEIGHT: usize = 194;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_names() {
        assert_eq!(skin_name("base"), "base");
        assert_eq!(skin_name("../etc"), "base");
        assert_eq!(skin_name(".hidden"), "base");
        assert_eq!(skin_name("skin.pcx"), "skin");
        assert_eq!(skin_name("abcdefghijklmnop"), "abcdefghijklmno");
        assert_eq!(skin_name("bad name"), "base");
        assert_eq!(skin_selection("", "x.pcx", "base"), "x");
        assert_eq!(skin_selection("all", "x", "base"), "all");
        assert_eq!(skin_selection("", "", "base"), "base");
        assert_eq!(cache_key("a", "b"), "a\0b");
        assert_eq!(SKIN_CACHE_SIZE, 128);
    }
}
