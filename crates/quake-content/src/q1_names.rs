// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon names + text kernels. Pure core of
//! `src/content/q1/foundation/weapon-names.ts`, `text.ts`.

/// Base weapon display names.
pub const WEAPON_DISPLAY: [(&str, &str); 8] = [
    ("axe", "Axe"),
    ("shotgun", "Shotgun"),
    ("supershotgun", "Double-barrelled Shotgun"),
    ("nailgun", "Nailgun"),
    ("supernailgun", "Super Nailgun"),
    ("grenadelauncher", "Grenade Launcher"),
    ("rocketlauncher", "Rocket Launcher"),
    ("lightning", "Thunderbolt"),
];
/// Hipnotic display names.
pub const HIPNOTIC_DISPLAY: [(&str, &str); 3] = [
    ("hipnotic:laser", "Laser Cannon"),
    ("hipnotic:mjolnir", "Mjolnir"),
    ("hipnotic:proximity", "Proximity Gun"),
];

/// Display name for a weapon.
pub fn display_name(weapon: &str) -> String {
    if let Some(name) = WEAPON_DISPLAY
        .iter()
        .find(|entry| entry.0 == weapon)
        .map(|entry| entry.1)
    {
        return name.to_string();
    }
    if let Some(name) = HIPNOTIC_DISPLAY
        .iter()
        .find(|entry| entry.0 == weapon)
        .map(|entry| entry.1)
    {
        return name.to_string();
    }
    let base = weapon.rsplit(':').next().unwrap_or(weapon);
    base.replace(['_', '-'], " ")
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
/// ED_NewString unescape: `\\n` -> newline, `\\x` -> backslash.
pub fn entity_string(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(_) => out.push('\\'),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}
/// Classic message spot: secret.
pub const SECRET_MESSAGE: &str = "You found a secret area!";
/// Flag missing.
pub const FLAG_MISSING: &str = "The flag is missing!\n";

#[cfg(test)]
mod q1_names_tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(WEAPON_DISPLAY.len(), 8);
        assert_eq!(display_name("rocketlauncher"), "Rocket Launcher");
        assert_eq!(display_name("lightning"), "Thunderbolt");
        assert_eq!(display_name("hipnotic:laser"), "Laser Cannon");
        assert_eq!(display_name("x:foo_bar"), "Foo Bar");
        assert_eq!(display_name("rogue:plasma"), "Plasma");
    }

    #[test]
    fn text() {
        assert_eq!(entity_string("a\\nb"), "a\nb");
        assert_eq!(entity_string("a\\tb"), "a\\b");
        assert_eq!(entity_string("plain"), "plain");
        assert_eq!(SECRET_MESSAGE, "You found a secret area!");
        assert_eq!(FLAG_MISSING, "The flag is missing!\n");
        assert_eq!(HIPNOTIC_DISPLAY.len(), 3);
    }
}
