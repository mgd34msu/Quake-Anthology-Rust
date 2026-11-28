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
            && [
                "item_sphere_vengeance",
                "item_sphere_hunter",
                "item_spehre_defender",
            ]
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
            return Some(if choice == 0 {
                "item_health_small"
            } else {
                "item_armor_shard"
            });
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
