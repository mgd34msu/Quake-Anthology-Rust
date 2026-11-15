// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic combat profile validation.
//! Pure core of `validateClassicCombatProfile` from
//! `src/compat/q2/classic/combat-profile.ts` plus the two Xatrix
//! digest-gated profiles. Native combat call gates stay with their
//! own module; this covers the layout arithmetic.

use std::collections::HashSet;

/// Entity field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    pub health: i64,
    pub damageable: i64,
    pub flags: i64,
    pub mass: i64,
    pub velocity: i64,
    pub pain: i64,
    pub die: i64,
}

/// Client field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client {
    pub inventory: i64,
    pub inventory_count: i64,
    pub max_grenades: i64,
    pub invincible_frame: i64,
    pub userinfo: i64,
    pub userinfo_bytes: i64,
    pub view_angles: i64,
}

/// Entry RVAs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entries {
    pub damage: i64,
    pub power_armor: i64,
    pub regular_armor: i64,
    pub spawn: i64,
    pub free: i64,
}

/// Globals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Globals {
    pub level_frame: i64,
    pub item_list: i64,
    pub item_bytes: i64,
}

/// Item indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Items {
    pub jacket: i64,
    pub combat: i64,
    pub body: i64,
    pub screen: i64,
    pub shield: i64,
    pub cells: i64,
    pub grenades: i64,
}

/// Item field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemFields {
    pub class_name: i64,
    pub armor_info: i64,
}

/// Armor info offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmorInfo {
    pub normal_protection: i64,
    pub energy_protection: i64,
}

/// Armor tiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Armor {
    pub regular: Vec<i64>,
    pub empty: i64,
}

/// Flag masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    pub invulnerable: i64,
    pub notarget: i64,
    pub no_knockback: i64,
    pub power_armor: i64,
}

/// Team masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Teams {
    pub model: i64,
    pub skin: i64,
}

/// Classic combat profile.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicCombatProfile {
    pub digest: &'static str,
    pub game: &'static str,
    pub entity_bytes: i64,
    pub fields: Fields,
    pub client: Client,
    pub entries: Entries,
    pub globals: Globals,
    pub items: Items,
    pub item_fields: ItemFields,
    pub armor_info: ArmorInfo,
    pub armor: Armor,
    pub flags: Flags,
    pub teams: Teams,
}

fn fields() -> Fields {
    Fields { health: 480, damageable: 512, flags: 264, mass: 400, velocity: 376, pain: 452, die: 456 }
}

fn items() -> Items {
    Items { jacket: 3, combat: 2, body: 1, screen: 5, shield: 6, cells: 23, grenades: 12 }
}

fn item_fields() -> ItemFields {
    ItemFields { class_name: 0, armor_info: 60 }
}

fn armor_info() -> ArmorInfo {
    ArmorInfo { normal_protection: 8, energy_protection: 12 }
}

fn flags() -> Flags {
    Flags { invulnerable: 16, notarget: 32, no_knockback: 2048, power_armor: 4096 }
}

fn teams() -> Teams {
    Teams { model: 64, skin: 128 }
}

/// Later Xatrix DLL (8187df).
pub fn xatrix_combat_profile() -> ClassicCombatProfile {
    ClassicCombatProfile {
        digest: "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45",
        game: "xatrix",
        entity_bytes: 896,
        fields: fields(),
        client: Client { inventory: 740, inventory_count: 256, max_grenades: 1776, invincible_frame: 3728, userinfo: 188, userinfo_bytes: 512, view_angles: 3652 },
        entries: Entries { damage: 0x5050, power_armor: 0x5580, regular_armor: 0x5760, spawn: 0x19090, free: 0x19140 },
        globals: Globals { level_frame: 0x76800, item_list: 0x4b828, item_bytes: 76 },
        items: items(),
        item_fields: item_fields(),
        armor_info: armor_info(),
        armor: Armor { regular: vec![3, 2, 1], empty: 1 },
        flags: flags(),
        teams: teams(),
    }
}

/// 1998 retail Xatrix DLL (0b0d119e).
pub fn xatrix_1998_combat_profile() -> ClassicCombatProfile {
    ClassicCombatProfile {
        digest: "sha256:0b0d119ea9ed1abbce02f32fe1243bcb69457d10a34a49b775c473210bcb65a3",
        game: "xatrix",
        entity_bytes: 896,
        fields: fields(),
        client: Client { inventory: 740, inventory_count: 256, max_grenades: 1776, invincible_frame: 3716, userinfo: 188, userinfo_bytes: 512, view_angles: 3640 },
        entries: Entries { damage: 0x48b0, power_armor: 0x4de0, regular_armor: 0x4fc0, spawn: 0x186a0, free: 0x18750 },
        globals: Globals { level_frame: 0x73fe0, item_list: 0x497c8, item_bytes: 72 },
        items: items(),
        item_fields: item_fields(),
        armor_info: armor_info(),
        armor: Armor { regular: vec![3, 2, 1], empty: 1 },
        flags: flags(),
        teams: teams(),
    }
}

/// `classicCombatProfile`.
pub fn classic_combat_profile(digest: &str) -> Option<ClassicCombatProfile> {
    match digest {
        "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45" => Some(xatrix_combat_profile()),
        "sha256:0b0d119ea9ed1abbce02f32fe1243bcb69457d10a34a49b775c473210bcb65a3" => Some(xatrix_1998_combat_profile()),
        _ => None,
    }
}

/// `validateClassicCombatProfile` (layout arithmetic only).
pub fn validate_classic_combat_profile(profile: &ClassicCombatProfile) -> Result<(), String> {
    let scalar = |value: i64, length: i64| -> Result<(), String> {
        if value < 0 || value + length > 0x1_0000_0000 {
            return Err("Classic combat source field exceeds its address range".to_string());
        }
        Ok(())
    };
    scalar(profile.entity_bytes, 0)?;
    scalar(profile.globals.item_bytes, 0)?;
    if profile.entity_bytes < 260 || profile.globals.item_bytes < 4 || profile.client.inventory_count < 1 {
        return Err("Classic combat source record sizes are invalid".to_string());
    }
    let field_rows: Vec<(&str, i64, i64)> = vec![
        ("health", profile.fields.health, 4),
        ("damageable", profile.fields.damageable, 4),
        ("flags", profile.fields.flags, 4),
        ("mass", profile.fields.mass, 4),
        ("velocity", profile.fields.velocity, 12),
        ("pain", profile.fields.pain, 4),
        ("die", profile.fields.die, 4),
    ];
    for (name, offset, length) in field_rows {
        scalar(offset, 4)?;
        if offset % 4 != 0 || offset + length > profile.entity_bytes {
            let _ = name;
            return Err("Classic combat field is outside its source edict".to_string());
        }
    }
    let client_rows: Vec<(&str, i64)> = vec![
        ("inventory", profile.client.inventory),
        ("maxGrenades", profile.client.max_grenades),
        ("invincibleFrame", profile.client.invincible_frame),
        ("userinfo", profile.client.userinfo),
        ("viewAngles", profile.client.view_angles),
    ];
    for (name, offset) in client_rows {
        scalar(offset, 4)?;
        if name != "userinfo" && offset % 4 != 0 {
            return Err("Classic combat client field is unaligned".to_string());
        }
    }
    if profile.client.userinfo_bytes < 1 {
        return Err("Classic combat userinfo requires a bounded source string".to_string());
    }
    scalar(profile.client.userinfo, profile.client.userinfo_bytes)?;
    scalar(profile.client.inventory, profile.client.inventory_count * 4)?;
    for value in [
        profile.entries.damage,
        profile.entries.power_armor,
        profile.entries.regular_armor,
        profile.entries.spawn,
        profile.entries.free,
        profile.globals.level_frame,
        profile.globals.item_list,
    ] {
        scalar(value, 4)?;
    }
    for offset in [profile.item_fields.class_name, profile.item_fields.armor_info] {
        scalar(offset, 4)?;
        if offset % 4 != 0 || offset + 4 > profile.globals.item_bytes {
            return Err("Classic armor item field exceeds its original item record".to_string());
        }
    }
    for offset in [profile.armor_info.normal_protection, profile.armor_info.energy_protection] {
        scalar(offset, 4)?;
        if offset % 4 != 0 {
            return Err("Classic armor information is unaligned".to_string());
        }
    }
    if profile.armor_info.normal_protection == profile.armor_info.energy_protection
        || profile.item_fields.class_name == profile.item_fields.armor_info
    {
        return Err("Classic armor fields overlap".to_string());
    }
    if profile.armor.regular.is_empty()
        || profile.armor.regular.iter().collect::<HashSet<_>>().len() != profile.armor.regular.len()
        || !profile.armor.regular.contains(&profile.armor.empty)
    {
        return Err("Classic regular armor requires distinct source priorities and an admitted empty tier".to_string());
    }
    for index in profile.armor.regular.iter().chain([
        &profile.items.jacket,
        &profile.items.combat,
        &profile.items.body,
        &profile.items.screen,
        &profile.items.shield,
        &profile.items.cells,
        &profile.items.grenades,
    ]) {
        if *index < 1 || *index >= profile.client.inventory_count {
            return Err("Classic combat inventory index exceeds its declared source storage".to_string());
        }
    }
    for value in [
        profile.flags.invulnerable,
        profile.flags.notarget,
        profile.flags.no_knockback,
        profile.flags.power_armor,
        profile.teams.model,
        profile.teams.skin,
    ] {
        if value < 0 || value > 0xffff_ffff {
            return Err("Classic combat mask exceeds its uint32 source value".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_profiles_validate() {
        assert!(validate_classic_combat_profile(&xatrix_combat_profile()).is_ok());
        assert!(validate_classic_combat_profile(&xatrix_1998_combat_profile()).is_ok());
        assert!(classic_combat_profile("sha256:0000").is_none());
    }

    #[test]
    fn record_size_guards() {
        let mut profile = xatrix_combat_profile();
        profile.entity_bytes = 100;
        assert_eq!(validate_classic_combat_profile(&profile).unwrap_err(), "Classic combat source record sizes are invalid");
        let mut profile = xatrix_combat_profile();
        profile.fields.velocity = 900; // past the 896-byte edict
        assert_eq!(validate_classic_combat_profile(&profile).unwrap_err(), "Classic combat field is outside its source edict");
    }

    #[test]
    fn alignment_and_overlap_guards() {
        let mut profile = xatrix_combat_profile();
        profile.client.view_angles = 3651;
        assert_eq!(validate_classic_combat_profile(&profile).unwrap_err(), "Classic combat client field is unaligned");
        let mut profile = xatrix_combat_profile();
        profile.armor_info.energy_protection = 8;
        assert_eq!(validate_classic_combat_profile(&profile).unwrap_err(), "Classic armor fields overlap");
        let mut profile = xatrix_combat_profile();
        profile.armor.regular = vec![3, 3, 1];
        assert!(validate_classic_combat_profile(&profile).is_err());
    }

    #[test]
    fn inventory_index_bound() {
        let mut profile = xatrix_combat_profile();
        profile.items.cells = 256; // inventoryCount is 256, so index must be < 256
        assert_eq!(validate_classic_combat_profile(&profile).unwrap_err(), "Classic combat inventory index exceeds its declared source storage");
        let mut profile = xatrix_combat_profile();
        profile.client.userinfo_bytes = 0;
        assert_eq!(validate_classic_combat_profile(&profile).unwrap_err(), "Classic combat userinfo requires a bounded source string");
    }
}
