// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon display names.
//! Port of `src/content/q1/foundation/weapon-names.ts`
//! (`q1WeaponDisplayName`).

fn display_name(weapon: &str) -> Option<&'static str> {
    match weapon {
        "axe" => Some("Axe"),
        "shotgun" => Some("Shotgun"),
        "supershotgun" => Some("Double-barrelled Shotgun"),
        "nailgun" => Some("Nailgun"),
        "supernailgun" => Some("Super Nailgun"),
        "grenadelauncher" => Some("Grenade Launcher"),
        "rocketlauncher" => Some("Rocket Launcher"),
        "lightning" => Some("Thunderbolt"),
        "hipnotic:laser" => Some("Laser Cannon"),
        "hipnotic:mjolnir" => Some("Mjolnir"),
        "hipnotic:proximity" => Some("Proximity Gun"),
        _ => None,
    }
}

/// `q1WeaponDisplayName`
pub fn q1_weapon_display_name(weapon: &str) -> String {
    if let Some(name) = display_name(weapon) {
        return name.to_string();
    }
    let name = weapon.rsplit(':').next().unwrap_or(weapon);
    let spaced = name.replace(['_', '-'], " ");
    spaced
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_base_and_hipnotic_weapons() {
        assert_eq!(q1_weapon_display_name("axe"), "Axe");
        assert_eq!(q1_weapon_display_name("supershotgun"), "Double-barrelled Shotgun");
        assert_eq!(q1_weapon_display_name("lightning"), "Thunderbolt");
        assert_eq!(q1_weapon_display_name("hipnotic:laser"), "Laser Cannon");
        assert_eq!(q1_weapon_display_name("hipnotic:proximity"), "Proximity Gun");
    }

    #[test]
    fn titles_fallback_names() {
        assert_eq!(q1_weapon_display_name("rogue:missile_launcher"), "Missile Launcher");
        assert_eq!(q1_weapon_display_name("rogue:tesla-gun"), "Tesla Gun");
    }
}
