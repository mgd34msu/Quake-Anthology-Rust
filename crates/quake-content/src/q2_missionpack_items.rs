// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mission-pack item kernels. Pure core of
//! `src/content/q2/missionpacks/items.ts`: ammo definitions, weapon
//! names, substitution, deathmatch removal, respawns, and pack ceilings.

/// Xatrix ammo (classname, name, icon, model, quantity, capacity, weapon-ammo).
pub const XATRIX_AMMO: [(&str, &str, &str, &str, i32, i32, bool); 3] = [
    (
        "ammo_magslug",
        "Mag Slug",
        "a_mslugs",
        "models/objects/ammo/tris.md2",
        10,
        50,
        false,
    ),
    (
        "ammo_trap",
        "Trap",
        "a_trap",
        "models/weapons/g_trap/tris.md2",
        1,
        5,
        true,
    ),
    (
        "key_green_key",
        "Green Key",
        "k_green",
        "models/items/keys/green_key/tris.md2",
        0,
        0,
        false,
    ),
];

/// Rogue ammo (classname, name, icon, model, quantity, capacity, weapon-ammo).
pub const ROGUE_AMMO: [(&str, &str, &str, &str, i32, i32, bool); 6] = [
    (
        "ammo_flechettes",
        "Flechettes",
        "a_flechettes",
        "models/ammo/am_flechette/tris.md2",
        50,
        200,
        false,
    ),
    (
        "ammo_prox",
        "Prox",
        "a_prox",
        "models/ammo/am_prox/tris.md2",
        5,
        50,
        false,
    ),
    (
        "ammo_tesla",
        "Tesla",
        "a_tesla",
        "models/ammo/am_tesl/tris.md2",
        5,
        50,
        true,
    ),
    (
        "ammo_disruptor",
        "Rounds",
        "a_disruptor",
        "models/ammo/am_disr/tris.md2",
        15,
        100,
        false,
    ),
    (
        "key_nuke_container",
        "Antimatter Pod",
        "i_contain",
        "models/weapons/g_nuke/tris.md2",
        0,
        0,
        false,
    ),
    (
        "key_nuke",
        "Antimatter Bomb",
        "i_nuke",
        "models/weapons/g_nuke/tris.md2",
        0,
        0,
        false,
    ),
];

/// Weapon display names/icons.
pub const WEAPON_NAMES: [(&str, &str, &str); 7] = [
    ("ionripper", "Ionripper", "w_ripper"),
    ("phalanx", "Phalanx", "w_phallanx"),
    ("etf_rifle", "ETF Rifle", "w_etf_rifle"),
    ("heatbeam", "Plasma Beam", "w_heatbeam"),
    ("chainfist", "Chainfist", "w_chainfist"),
    ("disintegrator", "Disruptor", "w_disintegrator"),
    ("proxlauncher", "Prox Launcher", "w_proxlaunch"),
];

/// Weapon display name lookup.
pub fn weapon_display_name(name: &str) -> Option<&'static str> {
    WEAPON_NAMES
        .iter()
        .find(|(weapon, _, _)| *weapon == name)
        .map(|(_, display, _)| *display)
}

/// Weapon icon lookup.
pub fn weapon_icon(name: &str) -> Option<&'static str> {
    WEAPON_NAMES
        .iter()
        .find(|(weapon, _, _)| *weapon == name)
        .map(|(_, _, icon)| *icon)
}

/// `rereleaseCapacity` in `missionpacks/items.ts`: ammo capacity under
/// the rerelease edition (`kind_ammo` selects ammo entries).
pub fn rerelease_capacity(classname: &str, capacity: i32, kind_ammo: bool, rerelease: bool) -> i32 {
    if rerelease && kind_ammo {
        if let Some(limits) = crate::q2_items::rerelease_ammo_limits(classname) {
            return limits.capacity;
        }
    }
    capacity
}

/// Mission pack selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionPack {
    Xatrix,
    Rogue,
}

fn mission_ammo(pack: MissionPack) -> &'static [(&'static str, &'static str, &'static str, &'static str, i32, i32, bool)] {
    match pack {
        MissionPack::Xatrix => &XATRIX_AMMO,
        MissionPack::Rogue => &ROGUE_AMMO,
    }
}

fn is_ammo_kind(classname: &str) -> bool {
    !classname.starts_with("key_")
}

/// `q2MissionWeaponInventory`.
pub fn mission_weapon_inventory(pack: MissionPack, rerelease: bool) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    for &(classname, _, _, _, _, capacity, _) in mission_ammo(pack) {
        if is_ammo_kind(classname) {
            out.push((
                format!("q2:{classname}"),
                rerelease_capacity(classname, capacity, true, rerelease),
            ));
        }
    }
    let weapons: &[crate::q2_missionpack_weapons::WeaponFrames] = match pack {
        MissionPack::Xatrix => crate::q2_missionpack_weapons::XATRIX_WEAPONS,
        MissionPack::Rogue => crate::q2_missionpack_weapons::ROGUE_WEAPONS,
    };
    for weapon in weapons {
        if weapon.ammo != Some(weapon.item) {
            out.push((weapon.item.to_string(), 1));
        }
    }
    out
}

/// `q2MissionWeaponIcons`.
pub fn mission_weapon_icons() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for pack in [MissionPack::Xatrix, MissionPack::Rogue] {
        for &(classname, _, icon, _, _, _, _) in mission_ammo(pack) {
            if is_ammo_kind(classname) {
                out.push((format!("q2:{classname}"), icon.to_string()));
            }
        }
    }
    for pack in [MissionPack::Xatrix, MissionPack::Rogue] {
        let weapons: &[crate::q2_missionpack_weapons::WeaponFrames] = match pack {
            MissionPack::Xatrix => crate::q2_missionpack_weapons::XATRIX_WEAPONS,
            MissionPack::Rogue => crate::q2_missionpack_weapons::ROGUE_WEAPONS,
        };
        for weapon in weapons {
            if let Some(icon) = weapon_icon(weapon.name) {
                out.push((weapon.item.to_string(), icon.to_string()));
            }
        }
    }
    out
}

/// Rerelease quantity override.
pub fn rerelease_quantity(classname: &str) -> Option<i32> {
    match classname {
        "ammo_tesla" | "ammo_disruptor" => Some(3),
        _ => None,
    }
}

/// Quadfire descriptor substitution: 0.2 hunter, 0.6 vengeance, else defender.
pub fn quadfire_descriptor(random: f64) -> &'static str {
    if random < 0.2 {
        "item_sphere_hunter"
    } else if random < 0.6 {
        "item_sphere_vengeance"
    } else {
        "item_sphere_defender"
    }
}

/// Rogue/rogue-classic rename table.
pub fn renamed_classname(classname: &str, rogue: bool, rerelease: bool) -> String {
    if rogue || rerelease {
        match classname {
            "weapon_nailgun" => return "weapon_etf_rifle".to_string(),
            "ammo_nails" => return "ammo_flechettes".to_string(),
            "weapon_heatbeam" => return "weapon_plasmabeam".to_string(),
            _ => {}
        }
    }
    classname.to_string()
}

/// Classic-rogue descriptor remap.
pub fn classic_rogue_descriptor(classname: &str) -> String {
    match classname {
        "ammo_magslug" => "ammo_flechettes".to_string(),
        "ammo_trap" => "weapon_proxlauncher".to_string(),
        "weapon_boomer" => "weapon_etf_rifle".to_string(),
        "weapon_phalanx" => "weapon_plasmabeam".to_string(),
        _ => classname.to_string(),
    }
}

/// Deathmatch removal: foodcube (1), power/sphere/dopple (2), rogue
/// prox/tesla (0x20000), nuke (0x80000), spheres (0x100000).
pub fn deathmatch_removed(
    flags: i32,
    classname: &str,
    power: bool,
    sphere: bool,
    rogue: bool,
) -> bool {
    if (flags & 1) != 0 && classname == "item_foodcube" {
        return true;
    }
    if (flags & 2) != 0 && (power || sphere || classname == "item_doppleganger") {
        return true;
    }
    if rogue {
        if (flags & 0x20000) != 0 && (classname == "ammo_prox" || classname == "ammo_tesla") {
            return true;
        }
        if (flags & 0x80000) != 0 && classname == "ammo_nuke" {
            return true;
        }
        if (flags & 0x100000) != 0 && sphere {
            return true;
        }
    }
    false
}

/// Classic-rogue removal: disruptor/disintegrator always; nuke, dopple,
/// and two spheres outside deathmatch.
pub fn classic_rogue_removed(classname: &str) -> bool {
    matches!(
        classname,
        "ammo_disruptor"
            | "weapon_disintegrator"
            | "ammo_nuke"
            | "item_doppleganger"
            | "item_sphere_hunter"
            | "item_sphere_vengeance"
    )
}

/// Respawn times by classname.
pub fn respawn_time(classname: &str) -> Option<i32> {
    match classname {
        "item_quadfire" => Some(30),
        "item_foodcube" => Some(0),
        "item_compass" => Some(60),
        "item_doppleganger" => Some(90),
        "ammo_nuke" => Some(300),
        "item_sphere_hunter" => Some(120),
        "item_sphere_defender" | "item_sphere_vengeance" => Some(60),
        _ => None,
    }
}

/// Ammo pack ceilings and gives: (classname, full ceiling, empty ceiling, give).
pub const PACK_AMMO: [(&str, i32, i32, i32); 3] = [
    ("ammo_magslug", 100, 75, 10),
    ("ammo_flechettes", 200, 250, 50),
    ("ammo_disruptor", 200, 150, 15),
];

/// `q2MissionAmmoPackCapacity` in `missionpacks/items.ts`: the
/// bandolier/pack ceiling under the rerelease edition, else the classic
/// value. (Nullish fallback, not a max with the classic value.)
pub fn q2_mission_ammo_pack_capacity(classname: &str, full: bool, rerelease: bool, classic: i32) -> i32 {
    if !rerelease {
        return classic;
    }
    match crate::q2_items::rerelease_ammo_limits(classname) {
        Some(limits) => (if full { limits.pack } else { limits.bandolier }).unwrap_or(classic),
        None => classic,
    }
}

/// Pack ceiling for a classname (falls back to the classic value).
pub fn pack_ceiling(
    _classname: &str,
    full: bool,
    classic: i32,
    rerelease: Option<(i32, i32)>,
) -> i32 {
    match rerelease {
        Some((pack, bandolier)) => {
            if full {
                pack.max(classic)
            } else {
                bandolier.max(classic)
            }
        }
        None => classic,
    }
}

/// Nuke multiplier: 4 with quad, 2 with unstacked double.
pub fn nuke_multiplier(quad: bool, double: bool, no_stack_double: bool) -> i32 {
    (if quad { 4 } else { 1 })
        * (if double && !(quad && no_stack_double) {
            2
        } else {
            1
        })
}

/// Skill pickup limit: skill 1 blocks at 2, skill 2+ at 1.
pub fn skill_blocked(skill: i32, count: i32) -> bool {
    (skill == 1 && count >= 2) || (skill >= 2 && count >= 1)
}

/// Power durations.
pub const POWER_DURATION: i32 = 30;
/// IR power duration.
pub const IR_DURATION: i32 = 60;
/// Quadfire dropped timeout flag.
pub const DROPPED_QUADFIRE: i32 = 0x20000;

// ---------------------------------------------------------------------------
// Live dispatch: `Q2MissionPackItems::spawn` registration order. The
// host owns shared-item definition lookup; this layer mirrors the
// fail-closed removals and descriptor remaps over the kernels above.
// ---------------------------------------------------------------------------

/// Outcome of missionpack item spawn dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemSpawn {
    /// Spawned (host calls shared `spawnItem` with the descriptor).
    Spawned,
    /// Removed in-spawn (deathmatch / classic-rogue gates).
    Removed,
    /// Unknown descriptor (host falls through, `false`).
    Unknown,
}

/// Power/sphere test for the deathmatch removal gate (TS `spawn`).
pub fn is_power_or_sphere(classname: &str, descriptor: &str, classic_rogue: bool) -> (bool, bool) {
    let sphere = descriptor.starts_with("item_sphere_");
    let power = descriptor == "item_quadfire"
        || descriptor == "item_double"
        || descriptor == "item_ir_goggles"
        || (descriptor == "item_compass" && classic_rogue);
    (power, sphere)
}

/// Missionpack item spawn dispatch (`Q2MissionPackItems::spawn`).
///
/// `pack` selects the source pack; `rerelease` selects the edition;
/// `classic_rogue` is `pack == rogue && !rerelease`. Unknown classnames
/// (not in either ammo table nor descriptor remaps) return Unknown.
pub fn mission_item_spawn(
    classname: &str,
    pack: MissionPack,
    rerelease: bool,
    deathmatch: bool,
    flags: i32,
    spawnflags: i32,
    descriptor_known: bool,
) -> ItemSpawn {
    let classic_rogue = pack == MissionPack::Rogue && !rerelease;
    let renamed = renamed_classname(classname, pack == MissionPack::Rogue, rerelease);
    let descriptor = if classic_rogue { classic_rogue_descriptor(&renamed) } else { renamed.clone() };
    if !descriptor_known {
        return ItemSpawn::Unknown;
    }
    let (power, sphere) = is_power_or_sphere(classname, &descriptor, classic_rogue);
    let deathmatch_removed_gate = deathmatch
        && (((flags & 1) != 0 && renamed == "item_foodcube")
            || ((flags & 2) != 0 && (power || sphere || renamed == "item_doppleganger"))
            || (pack == MissionPack::Rogue
                && (((flags & 0x20000) != 0 && (renamed == "ammo_prox" || renamed == "ammo_tesla"))
                    || ((flags & 0x80000) != 0 && renamed == "ammo_nuke")
                    || ((flags & 0x100000) != 0 && sphere))));
    let classic_removed = classic_rogue
        && (renamed == "ammo_disruptor"
            || renamed == "weapon_disintegrator"
            || (!deathmatch
                && (descriptor == "ammo_nuke"
                    || descriptor == "item_doppleganger"
                    || descriptor == "item_sphere_hunter"
                    || descriptor == "item_sphere_vengeance")));
    if deathmatch_removed_gate || classic_removed {
        return ItemSpawn::Removed;
    }
    // Classic-rogue spawnflag clamp (`spawnflags = 0` when > 1, except
    // `key_power_cube`) is host-owned; dispatch treats all survivors as
    // spawned (foodcube's `foodcube` rename and 0x10000 bit are host-side).
    let _ = spawnflags;
    ItemSpawn::Spawned
}

/// `key_power_cube` is exempt from the classic-rogue spawnflag clamp.
pub fn power_cube_exempt(classname: &str) -> bool {
    classname == "key_power_cube"
}

#[cfg(test)]
mod q2_missionpack_items_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(XATRIX_AMMO.len(), 3);
        assert_eq!(ROGUE_AMMO.len(), 6);
        assert_eq!(WEAPON_NAMES.len(), 7);
        assert_eq!(weapon_display_name("ionripper"), Some("Ionripper"));
        assert_eq!(weapon_display_name("chainfist"), Some("Chainfist"));
        assert_eq!(weapon_display_name("blaster"), None);
        assert_eq!(rerelease_quantity("ammo_tesla"), Some(3));
        assert_eq!(rerelease_quantity("ammo_magslug"), None);
        assert_eq!(PACK_AMMO.len(), 3);
        assert_eq!(respawn_time("ammo_nuke"), Some(300));
        assert_eq!(respawn_time("item_sphere_hunter"), Some(120));
        assert_eq!(respawn_time("item_quadfire"), Some(30));
        assert_eq!(respawn_time("unknown"), None);
    }

    #[test]
    fn logic() {
        assert_eq!(quadfire_descriptor(0.1), "item_sphere_hunter");
        assert_eq!(quadfire_descriptor(0.4), "item_sphere_vengeance");
        assert_eq!(quadfire_descriptor(0.8), "item_sphere_defender");
        assert_eq!(
            renamed_classname("weapon_nailgun", true, false),
            "weapon_etf_rifle"
        );
        assert_eq!(
            renamed_classname("ammo_nails", false, true),
            "ammo_flechettes"
        );
        assert_eq!(
            renamed_classname("weapon_blaster", true, false),
            "weapon_blaster"
        );
        assert_eq!(classic_rogue_descriptor("ammo_magslug"), "ammo_flechettes");
        assert!(deathmatch_removed(1, "item_foodcube", false, false, false));
        assert!(deathmatch_removed(2, "item_double", true, false, false));
        assert!(deathmatch_removed(0x20000, "ammo_prox", false, false, true));
        assert!(deathmatch_removed(0x80000, "ammo_nuke", false, false, true));
        assert!(!deathmatch_removed(
            0x80000,
            "ammo_nuke",
            false,
            false,
            false
        ));
        assert!(classic_rogue_removed("ammo_disruptor"));
        assert!(classic_rogue_removed("item_sphere_vengeance"));
        assert!(!classic_rogue_removed("weapon_blaster"));
        assert_eq!(pack_ceiling("ammo_magslug", true, 75, None), 75);
        assert_eq!(pack_ceiling("ammo_magslug", true, 75, Some((100, 90))), 100);
        assert_eq!(q2_mission_ammo_pack_capacity("ammo_bullets", true, true, 999), 300);
        assert_eq!(q2_mission_ammo_pack_capacity("ammo_bullets", false, true, 999), 250);
        assert_eq!(q2_mission_ammo_pack_capacity("ammo_rockets", false, true, 999), 999);
        assert_eq!(q2_mission_ammo_pack_capacity("ammo_bullets", true, false, 999), 999);
        assert_eq!(q2_mission_ammo_pack_capacity("weapon_blaster", true, true, 999), 999);
        assert_eq!(rerelease_capacity("ammo_bullets", 999, true, true), 200);
        assert_eq!(rerelease_capacity("ammo_bullets", 999, true, false), 999);
        let inventory = mission_weapon_inventory(MissionPack::Xatrix, true);
        assert!(inventory.contains(&("q2:ammo_magslug".to_string(), 50)));
        assert!(inventory.contains(&("q2:ammo_trap".to_string(), 5)));
        assert!(!inventory.iter().any(|(item, _)| item == "q2:key_green_key"));
        let rogue = mission_weapon_inventory(MissionPack::Rogue, false);
        assert!(rogue.contains(&("q2:ammo_prox".to_string(), 50)));
        let icons = mission_weapon_icons();
        assert!(icons.contains(&("q2:ammo_trap".to_string(), "a_trap".to_string())));
        assert!(!icons.iter().any(|(item, _)| item == "q2:key_nuke"));
        assert_eq!(nuke_multiplier(true, false, false), 4);
        assert_eq!(nuke_multiplier(false, true, false), 2);
        assert_eq!(nuke_multiplier(true, true, true), 4);
        assert!(!skill_blocked(0, 5));
        assert!(skill_blocked(1, 2));
        assert!(skill_blocked(3, 1));
        assert_eq!(
            mission_item_spawn("item_foodcube", MissionPack::Rogue, false, true, 1, 0, true),
            ItemSpawn::Removed
        );
        assert_eq!(
            mission_item_spawn("item_foodcube", MissionPack::Rogue, false, false, 0, 0, true),
            ItemSpawn::Spawned
        );
        assert_eq!(
            mission_item_spawn("ammo_disruptor", MissionPack::Rogue, false, false, 0, 0, true),
            ItemSpawn::Removed
        );
        assert_eq!(
            mission_item_spawn("ammo_disruptor", MissionPack::Rogue, true, false, 0, 0, true),
            ItemSpawn::Spawned
        );
        assert_eq!(
            mission_item_spawn("unknown_xyz", MissionPack::Xatrix, false, false, 0, 0, false),
            ItemSpawn::Unknown
        );
        assert_eq!(is_power_or_sphere("item_quadfire", "item_quadfire", false), (true, false));
        assert!(power_cube_exempt("key_power_cube"));
        assert!(!power_cube_exempt("other"));
    }
}
