// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 random-item substitution kernels. Pure core of
//! `src/content/q2/missionpacks/random-items.ts`: category tables and
//! rerelease-classic pick probabilities.

/// Classic weapon category (14 entries).
pub const CLASSIC_WEAPONS: [&str; 14] = [
    "weapon_blaster",
    "weapon_shotgun",
    "weapon_supershotgun",
    "weapon_machinegun",
    "weapon_chaingun",
    "weapon_etf_rifle",
    "weapon_grenadelauncher",
    "weapon_proxlauncher",
    "weapon_rocketlauncher",
    "weapon_hyperblaster",
    "weapon_plasmabeam",
    "weapon_railgun",
    "weapon_bfg",
    "weapon_chainfist",
];

/// Classic ammo category (9 entries).
pub const CLASSIC_AMMO: [&str; 9] = [
    "ammo_grenades",
    "ammo_shells",
    "ammo_bullets",
    "ammo_cells",
    "ammo_rockets",
    "ammo_slugs",
    "ammo_flechettes",
    "ammo_prox",
    "ammo_tesla",
];

/// Classic power category (13 entries).
pub const CLASSIC_POWER: [&str; 13] = [
    "ammo_nuke",
    "item_quad",
    "item_invulnerability",
    "item_silencer",
    "item_breather",
    "item_enviro",
    "item_ir_goggles",
    "item_double",
    "item_compass",
    "item_sphere_vengeance",
    "item_sphere_hunter",
    "item_sphere_defender",
    "item_doppleganger",
];

/// Classic key category (11 entries).
pub const CLASSIC_KEYS: [&str; 11] = [
    "key_data_cd",
    "key_power_cube",
    "key_pyramid",
    "key_data_spinner",
    "key_pass",
    "key_blue_key",
    "key_red_key",
    "key_commander_head",
    "key_airstrike_target",
    "key_nuke_container",
    "key_nuke",
];

/// Rerelease weapon category (16 entries).
pub const RERELEASE_WEAPONS: [&str; 16] = [
    "weapon_chainfist",
    "weapon_shotgun",
    "weapon_supershotgun",
    "weapon_machinegun",
    "weapon_etf_rifle",
    "weapon_chaingun",
    "weapon_grenadelauncher",
    "weapon_proxlauncher",
    "weapon_rocketlauncher",
    "weapon_hyperblaster",
    "weapon_boomer",
    "weapon_plasmabeam",
    "weapon_railgun",
    "weapon_phalanx",
    "weapon_bfg",
    "weapon_disintegrator",
];

/// Rerelease ammo category (12 entries).
pub const RERELEASE_AMMO: [&str; 12] = [
    "ammo_grenades",
    "ammo_trap",
    "ammo_tesla",
    "ammo_shells",
    "ammo_bullets",
    "ammo_cells",
    "ammo_rockets",
    "ammo_slugs",
    "ammo_magslug",
    "ammo_flechettes",
    "ammo_prox",
    "ammo_disruptor",
];

/// Rerelease power category (18 entries).
pub const RERELEASE_POWER: [&str; 18] = [
    "ammo_nuke",
    "item_quad",
    "item_quadfire",
    "item_invulnerability",
    "item_invisibility",
    "item_silencer",
    "item_breather",
    "item_enviro",
    "item_adrenaline",
    "item_bandolier",
    "item_pack",
    "item_ir_goggles",
    "item_double",
    "item_sphere_vengeance",
    "item_sphere_hunter",
    "item_sphere_defender",
    "item_doppleganger",
    "item_health_mega",
];

/// Rerelease key category (15 entries).
pub const RERELEASE_KEYS: [&str; 15] = [
    "key_data_cd",
    "key_power_cube",
    "key_explosive_charges",
    "key_yellow_key",
    "key_power_core",
    "key_pyramid",
    "key_data_spinner",
    "key_pass",
    "key_blue_key",
    "key_red_key",
    "key_green_key",
    "key_commander_head",
    "key_airstrike_target",
    "key_nuke_container",
    "key_nuke",
];

/// Classic ceil pick: ceil(random * len) - 1.
pub fn classic_pick(random: f64, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let pick = (random * count as f64).ceil() as i64;
    let index = pick - 1;
    if index < 0 {
        None
    } else {
        Some(index as usize)
    }
}

/// Classic health substitution: 0.6/0.9/0.99 thresholds.
pub fn classic_health(random: f64) -> &'static str {
    if random < 0.6 {
        "item_health"
    } else if random < 0.9 {
        "item_health_large"
    } else if random < 0.99 {
        "item_adrenaline"
    } else {
        "item_health_mega"
    }
}

/// Classic armor substitution: 0.6/0.9 thresholds.
pub fn classic_armor(random: f64) -> &'static str {
    if random < 0.6 {
        "item_armor_jacket"
    } else if random < 0.9 {
        "item_armor_combat"
    } else {
        "item_armor_body"
    }
}

/// Rerelease health substitution: 0.6 threshold.
pub fn rerelease_health(random: f64) -> &'static str {
    if random < 0.6 {
        "item_health"
    } else {
        "item_health_large"
    }
}

/// Rerelease armor substitution: 0.4/0.6/0.8/0.9 thresholds.
pub fn rerelease_armor(random: f64) -> &'static str {
    if random < 0.4 {
        "item_armor_jacket"
    } else if random < 0.6 {
        "item_armor_combat"
    } else if random < 0.8 {
        "item_armor_body"
    } else if random < 0.9 {
        "item_power_screen"
    } else {
        "item_power_shield"
    }
}

/// Rerelease small health/armor shard 50/50.
pub fn rerelease_shard(random: f64) -> &'static str {
    if random < 0.5 {
        "item_health_small"
    } else {
        "item_armor_shard"
    }
}

/// Settings gating for `q2RandomItem` (random-items.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2RandomItemSettings {
    pub enabled: bool,
    pub no_mines: bool,
    pub no_nukes: bool,
    pub no_spheres: bool,
}

/// Item category for a classname (weapon/ammo/power/key order), edition table.
pub fn q2_category(classname: &str, rerelease: bool) -> Option<&'static str> {
    if rerelease {
        if RERELEASE_WEAPONS.contains(&classname) {
            return Some("weapon");
        }
        if RERELEASE_AMMO.contains(&classname) {
            return Some("ammo");
        }
        if RERELEASE_POWER.contains(&classname) {
            return Some("power");
        }
        if RERELEASE_KEYS.contains(&classname) {
            return Some("key");
        }
        None
    } else {
        if CLASSIC_WEAPONS.contains(&classname) {
            return Some("weapon");
        }
        if CLASSIC_AMMO.contains(&classname) {
            return Some("ammo");
        }
        if CLASSIC_POWER.contains(&classname) {
            return Some("power");
        }
        if CLASSIC_KEYS.contains(&classname) {
            return Some("key");
        }
        None
    }
}

fn classic_table(category: &str) -> &'static [&'static str] {
    match category {
        "weapon" => &CLASSIC_WEAPONS,
        "ammo" => &CLASSIC_AMMO,
        "power" => &CLASSIC_POWER,
        "key" => &CLASSIC_KEYS,
        _ => &[],
    }
}

fn rerelease_table(category: &str) -> &'static [&'static str] {
    match category {
        "weapon" => &RERELEASE_WEAPONS,
        "ammo" => &RERELEASE_AMMO,
        "power" => &RERELEASE_POWER,
        "key" => &RERELEASE_KEYS,
        _ => &[],
    }
}

fn rerelease_pick(random: f64, len: usize, provided: Option<usize>) -> Option<usize> {
    provided.or_else(|| {
        if len == 0 {
            None
        } else {
            Some((random * len as f64).floor() as usize % len)
        }
    })
}

/// Full `q2RandomItem` orchestration (random-items.ts).
/// `rerelease_random` is `host.rereleaseRandom?.integer(n)` when present;
/// otherwise the pick falls back to `floor(random * n)`.
/// Returns the replacement classname, or None for no substitution.
#[allow(clippy::too_many_arguments)]
pub fn q2_random_item(
    entity_classname: &str,
    item_classname: &str,
    item_kind: &str,
    rerelease: bool,
    settings: &Q2RandomItemSettings,
    random: f64,
    rerelease_random: Option<usize>,
) -> Option<&'static str> {
    if !settings.enabled {
        return None;
    }
    if !rerelease {
        // classic
        if item_kind == "power-armor" {
            return None;
        }
        if item_kind == "health" || item_classname == "item_adrenaline" {
            if entity_classname == "item_health_small" {
                return None;
            }
            return Some(classic_health(random));
        }
        if item_kind == "armor" {
            return Some(classic_armor(random));
        }
        if item_kind == "shard" {
            return None;
        }
        let kind = q2_category(item_classname, false)?;
        // The original checks the old entity classname, including the
        // misspelled defender alias "item_spehre_defender".
        if (settings.no_spheres
            && ["item_sphere_vengeance", "item_sphere_hunter", "item_spehre_defender"]
                .contains(&entity_classname))
            || (settings.no_nukes && entity_classname == "ammo_nuke")
            || (settings.no_mines && ["ammo_prox", "ammo_tesla"].contains(&entity_classname))
        {
            return None;
        }
        let choices = classic_table(kind);
        let idx = classic_pick(random, choices.len())?;
        Some(choices[idx])
    } else {
        if ["item_flag_team1", "item_flag_team2", "dm_tag_token"].contains(&item_classname) {
            return None;
        }
        if ["item_health_small", "item_armor_shard"].contains(&item_classname) {
            let choice = rerelease_pick(random, 2, rerelease_random)?;
            return Some(if choice == 0 { "item_health_small" } else { "item_armor_shard" });
        }
        if ["item_health", "item_health_large"].contains(&item_classname) {
            return Some(rerelease_health(random));
        }
        if [
            "item_armor_jacket",
            "item_armor_combat",
            "item_armor_body",
            "item_power_screen",
            "item_power_shield",
        ]
        .contains(&item_classname)
        {
            return Some(rerelease_armor(random));
        }
        if ["item_ancient_head", "item_legacy_head"].contains(&item_classname) {
            let choices: [&str; 3] = ["item_health_small", "item_health", "item_health_large"];
            let idx = rerelease_pick(random, 3, rerelease_random)?;
            return Some(choices[idx]);
        }
        let kind = if item_classname == "weapon_blaster" || item_classname == "weapon_grapple" {
            "weapon"
        } else {
            q2_category(item_classname, true)?
        };
        let table = rerelease_table(kind);
        let filtered: Vec<&str> = table
            .iter()
            .copied()
            .filter(|c| {
                !((settings.no_spheres && c.starts_with("item_sphere_"))
                    || (settings.no_nukes && *c == "ammo_nuke")
                    || (settings.no_mines
                        && [
                            "ammo_prox",
                            "ammo_tesla",
                            "ammo_trap",
                            "weapon_proxlauncher",
                        ]
                        .contains(c)))
            })
            .collect();
        if filtered.is_empty() {
            return None;
        }
        let idx = rerelease_pick(random, filtered.len(), rerelease_random)?;
        Some(filtered[idx])
    }
}

#[cfg(test)]
mod q2_random_items_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(CLASSIC_WEAPONS.len(), 14);
        assert_eq!(CLASSIC_AMMO.len(), 9);
        assert_eq!(CLASSIC_POWER.len(), 13);
        assert_eq!(CLASSIC_KEYS.len(), 11);
        assert_eq!(RERELEASE_WEAPONS.len(), 16);
        assert_eq!(RERELEASE_AMMO.len(), 12);
        assert_eq!(RERELEASE_POWER.len(), 18);
        assert_eq!(RERELEASE_KEYS.len(), 15);
        assert_eq!(CLASSIC_WEAPONS[0], "weapon_blaster");
        assert_eq!(RERELEASE_WEAPONS[0], "weapon_chainfist");
        assert_eq!(RERELEASE_POWER[17], "item_health_mega");
    }

    #[test]
    fn picks() {
        assert_eq!(classic_pick(0.5, 14), Some(6));
        assert_eq!(classic_pick(0.0, 14), None);
        assert_eq!(classic_pick(1.0, 14), Some(13));
        assert_eq!(classic_pick(0.5, 0), None);
        assert_eq!(classic_health(0.5), "item_health");
        assert_eq!(classic_health(0.7), "item_health_large");
        assert_eq!(classic_health(0.95), "item_adrenaline");
        assert_eq!(classic_health(0.995), "item_health_mega");
        assert_eq!(classic_armor(0.5), "item_armor_jacket");
        assert_eq!(classic_armor(0.7), "item_armor_combat");
        assert_eq!(classic_armor(0.95), "item_armor_body");
        assert_eq!(rerelease_health(0.5), "item_health");
        assert_eq!(rerelease_health(0.7), "item_health_large");
        assert_eq!(rerelease_armor(0.3), "item_armor_jacket");
        assert_eq!(rerelease_armor(0.5), "item_armor_combat");
        assert_eq!(rerelease_armor(0.7), "item_armor_body");
        assert_eq!(rerelease_armor(0.85), "item_power_screen");
        assert_eq!(rerelease_armor(0.95), "item_power_shield");
        assert_eq!(rerelease_shard(0.3), "item_health_small");
        assert_eq!(rerelease_shard(0.7), "item_armor_shard");
    }

    fn settings() -> Q2RandomItemSettings {
        Q2RandomItemSettings { enabled: true, no_mines: false, no_nukes: false, no_spheres: false }
    }

    #[test]
    fn orchestration_classic() {
        let s = settings();
        // disabled -> null
        let off = Q2RandomItemSettings { enabled: false, ..s };
        assert_eq!(q2_random_item("weapon_blaster", "weapon_blaster", "weapon", false, &off, 0.5, None), None);
        // power-armor kind is never randomised (classic)
        assert_eq!(q2_random_item("item_quad", "item_quad", "power-armor", false, &s, 0.5, None), None);
        // health small entity is never randomised
        assert_eq!(q2_random_item("item_health_small", "item_health", "health", false, &s, 0.5, None), None);
        assert_eq!(q2_random_item("item_health", "item_health", "health", false, &s, 0.5, None), Some("item_health"));
        // adrenaline classname uses health path
        assert_eq!(q2_random_item("item_health", "item_adrenaline", "power", false, &s, 0.5, None), Some("item_health"));
        // armor
        assert_eq!(q2_random_item("item_armor_jacket", "item_armor_jacket", "armor", false, &s, 0.5, None), Some("item_armor_jacket"));
        // shard -> null
        assert_eq!(q2_random_item("item_armor_shard", "item_armor_shard", "shard", false, &s, 0.5, None), None);
        // category miss -> null
        assert_eq!(q2_random_item("weapon_blaster", "weapon_nope", "weapon", false, &s, 0.5, None), None);
        // classic settings gating checks entity classname (with typo)
        let no_spheres = Q2RandomItemSettings { no_spheres: true, ..s };
        assert_eq!(q2_random_item("item_sphere_hunter", "item_quad", "power", false, &no_spheres, 0.5, None), None);
        assert_eq!(q2_random_item("item_spehre_defender", "item_quad", "power", false, &no_spheres, 0.5, None), None);
        // azure: correct defender is NOT gated in classic (typo only) -> category pick proceeds
        assert_eq!(q2_random_item("item_sphere_defender", "item_quad", "power", false, &no_spheres, 0.5, None), Some("item_ir_goggles"));
        let no_nukes = Q2RandomItemSettings { no_nukes: true, ..s };
        assert_eq!(q2_random_item("ammo_nuke", "item_quad", "power", false, &no_nukes, 0.5, None), None);
        let no_mines = Q2RandomItemSettings { no_mines: true, ..s };
        assert_eq!(q2_random_item("ammo_prox", "ammo_prox", "ammo", false, &no_mines, 0.5, None), None);
        // classic ceil pick uses category table
        assert_eq!(q2_category("weapon_blaster", false), Some("weapon"));
        assert_eq!(q2_category("ammo_cells", false), Some("ammo"));
        assert_eq!(q2_random_item("weapon_shotgun", "weapon_shotgun", "weapon", false, &s, 0.5, None), Some("weapon_grenadelauncher"));
    }

    #[test]
    fn orchestration_rerelease() {
        let s = settings();
        // flags are never randomised
        assert_eq!(q2_random_item("item_flag_team1", "item_flag_team1", "power", true, &s, 0.5, None), None);
        // small health / shard 50/50
        assert_eq!(q2_random_item("item_health_small", "item_health_small", "health", true, &s, 0.3, None), Some("item_health_small"));
        assert_eq!(q2_random_item("item_health_small", "item_health_small", "health", true, &s, 0.7, None), Some("item_armor_shard"));
        assert_eq!(q2_random_item("item_health_small", "item_health_small", "health", true, &s, 0.3, Some(1)), Some("item_armor_shard"));
        // health / armor tables
        assert_eq!(q2_random_item("item_health", "item_health", "health", true, &s, 0.5, None), Some("item_health"));
        assert_eq!(q2_random_item("item_armor_jacket", "item_armor_jacket", "armor", true, &s, 0.85, None), Some("item_power_screen"));
        // ancient heads pick from 3
        assert_eq!(q2_random_item("item_ancient_head", "item_ancient_head", "power", true, &s, 0.5, None), Some("item_health"));
        assert_eq!(q2_random_item("item_ancient_head", "item_ancient_head", "power", true, &s, 0.5, Some(2)), Some("item_health_large"));
        // blaster maps to weapon even though not in rerelease table
        assert!(q2_random_item("weapon_blaster", "weapon_blaster", "weapon", true, &s, 0.5, None).is_some());
        // no_spheres filters sphere prefix
        let no_spheres = Q2RandomItemSettings { no_spheres: true, ..s };
        assert!(q2_random_item("item_quad", "item_quad", "power", true, &no_spheres, 0.999, None).map_or(true, |c| !c.starts_with("item_sphere_")));
        // no_mines filters weapon_proxlauncher etc (only in rerelease)
        let no_mines = Q2RandomItemSettings { no_mines: true, ..s };
        let picked = q2_random_item("ammo_prox", "ammo_prox", "ammo", true, &no_mines, 0.1, None);
        assert!(picked.map_or(true, |c| !["ammo_prox", "ammo_tesla", "ammo_trap", "weapon_proxlauncher"].contains(&c)));
        // no_nukes
        let no_nukes = Q2RandomItemSettings { no_nukes: true, ..s };
        assert!(q2_random_item("ammo_nuke", "ammo_nuke", "ammo", true, &no_nukes, 0.1, None).map_or(true, |c| c != "ammo_nuke"));
    }
}
