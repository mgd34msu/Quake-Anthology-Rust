// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpacks shared kernels. Port of
//! `src/content/q2/missionpacks/damage.ts` and the parameter tables of
//! `random-items.ts` (Xatrix/Rogue weapons and items).

/// Missionpack damage means of death (game DLL ordinals).
pub fn missionpack_damage(name: &str) -> Option<i32> {
    Some(match name {
        "ripper" => 34,
        "phalanx" => 35,
        "brainTentacle" => 36,
        "blastoff" => 37,
        "gekk" => 38,
        "trap" => 39,
        "chainfist" => 40,
        "disintegrator" => 41,
        "flechette" => 42,
        "blaster2" => 43,
        "heatbeam" => 44,
        "tesla" => 45,
        "prox" => 46,
        "nuke" => 47,
        "vengeanceSphere" => 48,
        "hunterSphere" => 49,
        "defenderSphere" => 50,
        "tracker" => 51,
        "deathballCrush" => 52,
        "doppleExplode" => 53,
        "doppleVengeance" => 54,
        "doppleHunter" => 55,
        _ => return None,
    })
}

pub const FRIENDLY_FIRE: i32 = 0x8000000;
pub const CANONICAL_GRAPPLE: i32 = 56;
pub const CANONICAL_TELEFRAG: i32 = 57;
pub const CANONICAL_BLUE_BLASTER: i32 = 58;

/// Classic validity: base <= 33, xatrix <= 39, rogue 40..55, ctf == 34.
pub fn valid_classic(game: &str, id: i32) -> bool {
    id <= 33
        || (game == "xatrix" && id <= 39)
        || (game == "rogue" && (40..=55).contains(&id))
        || (game == "ctf" && id == 34)
}

/// Native classic cause -> canonical (or None).
pub fn canonical_from_native_classic(game: &str, value: i64) -> Option<i32> {
    if value < 0 || value > (FRIENDLY_FIRE as i64 + 55) {
        return None;
    }
    let friendly = (value as i32) & FRIENDLY_FIRE != 0;
    let id = (value as i32) & !FRIENDLY_FIRE;
    if !valid_classic(game, id) {
        return None;
    }
    let base = if game == "ctf" && id == 34 {
        CANONICAL_GRAPPLE
    } else {
        id
    };
    Some(base + if friendly { FRIENDLY_FIRE } else { 0 })
}

/// Native rerelease cause -> canonical.
pub fn canonical_from_native_rerelease(id: i32, friendly: bool) -> Option<i32> {
    if !(0..=58).contains(&id) {
        return None;
    }
    let canonical = if id < 22 {
        id
    } else if id == 22 {
        CANONICAL_TELEFRAG
    } else if id <= 56 {
        id - 1
    } else if id == 57 {
        CANONICAL_GRAPPLE
    } else {
        CANONICAL_BLUE_BLASTER
    };
    Some(canonical + if friendly { FRIENDLY_FIRE } else { 0 })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicProfile {
    pub game: &'static str,
}

/// Canonical -> native classic (or None).
pub fn native_from_canonical_classic(game: &str, canonical: i64) -> Option<i64> {
    if canonical < 0 || canonical > FRIENDLY_FIRE as i64 + 58 {
        return None;
    }
    let friendly = (canonical as i32) & FRIENDLY_FIRE != 0;
    let id = (canonical as i32) & !FRIENDLY_FIRE;
    let raw = if game == "ctf" && id == CANONICAL_GRAPPLE {
        34
    } else {
        id
    };
    if (game == "ctf" && id == 34) || !valid_classic(game, raw) {
        return None;
    }
    Some(raw as i64 + if friendly { FRIENDLY_FIRE as i64 } else { 0 })
}

/// Canonical -> native rerelease id.
pub fn native_from_canonical_rerelease(canonical: i64) -> Option<(i32, bool)> {
    if canonical < 0 || canonical > FRIENDLY_FIRE as i64 + 58 {
        return None;
    }
    let friendly = (canonical as i32) & FRIENDLY_FIRE != 0;
    let id = (canonical as i32) & !FRIENDLY_FIRE;
    if id > 58 {
        return None;
    }
    let raw = if id < 22 {
        id
    } else if id <= 55 {
        id + 1
    } else if id == CANONICAL_GRAPPLE {
        57
    } else if id == CANONICAL_TELEFRAG {
        22
    } else {
        58
    };
    Some((raw, friendly))
}

/// Random-item category tables (original itemlist order), classic.
pub const RANDOM_CLASSIC: [(&str, &[&str]); 4] = [
    (
        "weapon",
        &[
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
        ],
    ),
    (
        "ammo",
        &[
            "ammo_grenades",
            "ammo_shells",
            "ammo_bullets",
            "ammo_cells",
            "ammo_rockets",
            "ammo_slugs",
            "ammo_flechettes",
            "ammo_prox",
            "ammo_tesla",
        ],
    ),
    (
        "power",
        &[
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
        ],
    ),
    (
        "key",
        &[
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
        ],
    ),
];

/// Random-item category tables, rerelease.
pub const RANDOM_RERELEASE: [(&str, &[&str]); 4] = [
    (
        "weapon",
        &[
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
        ],
    ),
    (
        "ammo",
        &[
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
        ],
    ),
    (
        "power",
        &[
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
        ],
    ),
    (
        "key",
        &[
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
        ],
    ),
];

/// Category of a classname in a table (weapon first), or None.
pub fn random_category(
    classname: &str,
    table: &[(&'static str, &'static [&'static str])],
) -> Option<&'static str> {
    for &(name, entries) in table {
        if entries.contains(&classname) {
            return Some(name);
        }
    }
    None
}

/// Classic random pick: ceil(r * len) - 1 (may be None for r == 0).
pub fn random_pick_classic(choices: &[&'static str], random: f64) -> Option<&'static str> {
    let pick = (random * choices.len() as f64).ceil() as i64;
    choices.get((pick - 1) as usize).copied()
}

/// Classic health substitution: <0.6 health, <0.9 large, <0.99 adrenaline, else mega.
pub fn classic_health_substitute(chance: f64) -> &'static str {
    if chance < 0.6 {
        "item_health"
    } else if chance < 0.9 {
        "item_health_large"
    } else if chance < 0.99 {
        "item_adrenaline"
    } else {
        "item_health_mega"
    }
}

/// Classic armor substitution: <0.6 jacket, <0.9 combat, else body.
pub fn classic_armor_substitute(chance: f64) -> &'static str {
    if chance < 0.6 {
        "item_armor_jacket"
    } else if chance < 0.9 {
        "item_armor_combat"
    } else {
        "item_armor_body"
    }
}

/// Sphere chase speed from distance: >500 -> 500, <20 -> distance per frame,
/// else distance.
pub fn sphere_chase_speed(distance: f64, frame_seconds: f64) -> f64 {
    if distance > 500.0 {
        500.0
    } else if distance < 20.0 {
        distance / frame_seconds
    } else {
        distance
    }
}

#[cfg(test)]
mod missionpack_tests {
    use super::*;

    #[test]
    fn damage_cases() {
        assert_eq!(missionpack_damage("ripper"), Some(34));
        assert_eq!(missionpack_damage("doppleHunter"), Some(55));
        assert_eq!(missionpack_damage("nope"), None);
        assert!(valid_classic("base", 33));
        assert!(valid_classic("xatrix", 39));
        assert!(valid_classic("rogue", 40));
        assert!(valid_classic("rogue", 55));
        assert!(valid_classic("ctf", 34));
        assert!(!valid_classic("base", 34));
        assert!(!valid_classic("rogue", 39));
    }

    #[test]
    fn native_cases() {
        assert_eq!(canonical_from_native_classic("base", 11), Some(11));
        assert_eq!(
            canonical_from_native_classic("ctf", 34),
            Some(CANONICAL_GRAPPLE)
        );
        assert_eq!(
            canonical_from_native_classic("base", 11 + FRIENDLY_FIRE as i64),
            Some(11 + FRIENDLY_FIRE)
        );
        assert_eq!(canonical_from_native_classic("base", 34), None);
        assert_eq!(canonical_from_native_classic("base", 99), None);
        assert_eq!(canonical_from_native_rerelease(11, false), Some(11));
        assert_eq!(
            canonical_from_native_rerelease(22, false),
            Some(CANONICAL_TELEFRAG)
        );
        assert_eq!(canonical_from_native_rerelease(56, false), Some(55));
        assert_eq!(
            canonical_from_native_rerelease(57, false),
            Some(CANONICAL_GRAPPLE)
        );
        assert_eq!(
            canonical_from_native_rerelease(58, true),
            Some(CANONICAL_BLUE_BLASTER + FRIENDLY_FIRE)
        );
        assert_eq!(canonical_from_native_rerelease(59, false), None);
        assert_eq!(
            native_from_canonical_classic("ctf", CANONICAL_GRAPPLE as i64),
            Some(34)
        );
        assert_eq!(native_from_canonical_classic("base", 34), None);
        assert_eq!(
            native_from_canonical_rerelease(CANONICAL_GRAPPLE as i64),
            Some((57, false))
        );
        assert_eq!(
            native_from_canonical_rerelease(CANONICAL_TELEFRAG as i64),
            Some((22, false))
        );
        assert_eq!(native_from_canonical_rerelease(55), Some((56, false)));
        // round-trip
        let c = canonical_from_native_rerelease(40, true).unwrap();
        let (raw, friendly) = native_from_canonical_rerelease(c as i64).unwrap();
        assert_eq!((raw, friendly), (40, true));
    }

    #[test]
    fn random_cases() {
        assert_eq!(
            random_category("weapon_blaster", &RANDOM_CLASSIC),
            Some("weapon")
        );
        assert_eq!(random_category("ammo_nuke", &RANDOM_CLASSIC), Some("power"));
        assert_eq!(random_category("key_nuke", &RANDOM_CLASSIC), Some("key"));
        assert_eq!(random_category("weapon_boomer", &RANDOM_CLASSIC), None);
        assert_eq!(
            random_category("weapon_boomer", &RANDOM_RERELEASE),
            Some("weapon")
        );
        assert_eq!(random_pick_classic(&["a", "b", "c"], 0.5), Some("b"));
        assert_eq!(random_pick_classic(&["a", "b", "c"], 0.99), Some("c"));
        assert_eq!(random_pick_classic(&["a", "b", "c"], 0.0), None);
        assert_eq!(classic_health_substitute(0.5), "item_health");
        assert_eq!(classic_health_substitute(0.7), "item_health_large");
        assert_eq!(classic_health_substitute(0.95), "item_adrenaline");
        assert_eq!(classic_health_substitute(0.995), "item_health_mega");
        assert_eq!(classic_armor_substitute(0.5), "item_armor_jacket");
        assert_eq!(classic_armor_substitute(0.95), "item_armor_body");
        assert!((sphere_chase_speed(600.0, 0.1) - 500.0).abs() < 1e-9);
        assert!((sphere_chase_speed(10.0, 0.1) - 100.0).abs() < 1e-9);
        assert!((sphere_chase_speed(100.0, 0.1) - 100.0).abs() < 1e-9);
    }
}

// ---------------------------------------------------------------------------
// Armory assembly: port of `registerQ2MissionPackArmory`
// (`src/content/q2/missionpacks/index.ts`) over the shared weapon/item
// authorities in `src/content/q2/missionpacks/weapons/player.ts`.
// Kernel tables (`q2_missionpack_weapons`, `q2_missionpack_items`,
// `q2_missionpack_modes`, `q2_missionpack_projectiles`) are reused; the
// live `Q2Weapons`/`Q2Items` authorities are host-owned (see unresolved).
// ---------------------------------------------------------------------------

use crate::q2_missionpack_items::MissionPack;
use crate::q2_missionpack_weapons::{WeaponFrames, ROGUE_WEAPONS, XATRIX_WEAPONS};

/// Q2 edition selecting classic vs rerelease arsenals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Classic,
    Rerelease,
}

/// Rerelease fallback order from `registerQ2MissionPackArmory` (16 entries).
pub const RERELEASE_FALLBACK_ORDER: &[&str] = &[
    "disintegrator",
    "railgun",
    "heatbeam",
    "ionripper",
    "hyperblaster",
    "etf_rifle",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "phalanx",
    "rocketlauncher",
    "grenadelauncher",
    "proxlauncher",
    "chainfist",
    "blaster",
];

/// Rogue fallback order from `Q2MissionPackWeapons::register` (8 entries).
pub const ROGUE_FALLBACK_ORDER: &[&str] = &[
    "railgun",
    "heatbeam",
    "etf_rifle",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "blaster",
];

/// Sphere kinds launched by `Q2MissionPackSpheres` (`item_sphere_*`).
pub const SPHERE_KINDS: &[&str] = &["vengeance", "hunter", "defender"];

/// Mode classnames from `modes/index.ts` (`Q2Tag`, `Q2DeathBall`).
pub const MODE_CLASSNAMES: &[&str] = &["game_tag", "dm_dball_ball", "dm_dball_team1_start", "dm_dball_team2_start"];

/// Effective weapon after edition tweaks (`weapons/player.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveWeapon {
    pub name: String,
    pub item: &'static str,
    pub classname: &'static str,
    pub ammo: Option<&'static str>,
    pub quantity: i32,
    pub warning: i32,
    pub view_model: &'static str,
    pub world_model: &'static str,
    pub player_model: i32,
    pub activate_last: i32,
    pub fire_last: i32,
    pub idle_last: i32,
    pub deactivate_last: i32,
    pub fires: Vec<i32>,
    pub repeating: bool,
    pub no_haste: bool,
}

/// Packs armed by `registerQ2MissionPackArmory`: rerelease arms both packs.
pub fn missionpack_packs(pack: MissionPack, edition: Edition) -> Vec<MissionPack> {
    match edition {
        Edition::Rerelease => vec![MissionPack::Xatrix, MissionPack::Rogue],
        Edition::Classic => vec![pack],
    }
}

/// Base table for a pack (`xatrixWeaponDefinitions` / `rogueWeaponDefinitions`).
pub fn missionpack_weapon_table(pack: MissionPack) -> &'static [WeaponFrames] {
    match pack {
        MissionPack::Xatrix => XATRIX_WEAPONS,
        MissionPack::Rogue => ROGUE_WEAPONS,
    }
}

/// Effective weapon with rerelease tweaks applied.
///
/// classic: unchanged. rerelease: ionripper -> activate 5 / fire 7 /
/// fires [6]; heatbeam -> repeating, idle 42 / deactivate 47;
/// chainfist | etf_rifle -> repeating.
pub fn effective_weapon(weapon: &'static WeaponFrames, edition: Edition) -> EffectiveWeapon {
    let (activate_last, fire_last, fires, repeating, idle_last, deactivate_last) = match edition {
        Edition::Classic => (
            weapon.activate_last,
            weapon.fire_last,
            weapon.fires.to_vec(),
            weapon.repeating,
            weapon.idle_last,
            weapon.deactivate_last,
        ),
        Edition::Rerelease => match weapon.name {
            "ionripper" => (5, 7, vec![6], weapon.repeating, weapon.idle_last, weapon.deactivate_last),
            "heatbeam" => (weapon.activate_last, weapon.fire_last, weapon.fires.to_vec(), true, 42, 47),
            "chainfist" | "etf_rifle" => (weapon.activate_last, weapon.fire_last, weapon.fires.to_vec(), true, weapon.idle_last, weapon.deactivate_last),
            _ => (weapon.activate_last, weapon.fire_last, weapon.fires.to_vec(), weapon.repeating, weapon.idle_last, weapon.deactivate_last),
        },
    };
    EffectiveWeapon {
        name: weapon.name.to_string(),
        item: weapon.item,
        classname: weapon.classname,
        ammo: weapon.ammo,
        quantity: weapon.quantity,
        warning: weapon.warning,
        view_model: weapon.view_model,
        world_model: weapon.world_model,
        player_model: weapon.player_model,
        activate_last,
        fire_last,
        idle_last,
        deactivate_last,
        fires,
        repeating,
        no_haste: weapon.no_haste,
    }
}

/// Effective weapons for one pack under an edition.
pub fn effective_weapons(pack: MissionPack, edition: Edition) -> Vec<EffectiveWeapon> {
    missionpack_weapon_table(pack)
        .iter()
        .map(|w| effective_weapon(w, edition))
        .collect()
}

/// Fallback order for an armory: rerelease order wins under rerelease,
/// else the rogue order for rogue packs, else none.
pub fn armory_fallback_order(pack: MissionPack, edition: Edition) -> Vec<&'static str> {
    match edition {
        Edition::Rerelease => RERELEASE_FALLBACK_ORDER.to_vec(),
        Edition::Classic => match pack {
            MissionPack::Rogue => ROGUE_FALLBACK_ORDER.to_vec(),
            MissionPack::Xatrix => Vec::new(),
        },
    }
}

/// Trap/tesla throw weapons and their throw frame set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThrowFrames {
    pub sound_frame: i32,
    pub hold_frame: i32,
    pub fire_frame: i32,
}

/// Throw frames for trap/tesla, or None for fire-based weapons.
pub fn throw_frames(name: &str) -> Option<ThrowFrames> {
    match name {
        "trap" => Some(ThrowFrames { sound_frame: 5, hold_frame: 11, fire_frame: 12 }),
        "tesla" => Some(ThrowFrames { sound_frame: 99, hold_frame: 1, fire_frame: 2 }),
        _ => None,
    }
}

/// Fire callback name for a weapon (`Q2MissionPackWeapons::fire` dispatch).
pub fn fire_callback_name(name: &str) -> Option<&'static str> {
    match name {
        "ionripper" => Some("ion"),
        "phalanx" => Some("phalanx"),
        "etf_rifle" => Some("etf"),
        "disintegrator" => Some("tracker"),
        "heatbeam" => Some("heat"),
        "chainfist" => Some("chainfist"),
        "proxlauncher" => Some("prox"),
        "trap" => Some("throw"),
        "tesla" => Some("throw"),
        _ => None,
    }
}

/// Assembled armory (`registerQ2MissionPackArmory` return value).
#[derive(Clone, Debug, PartialEq)]
pub struct Armory {
    pub pack: MissionPack,
    pub edition: Edition,
    pub packs: Vec<MissionPack>,
    pub weapons: Vec<EffectiveWeapon>,
    pub fallback_order: Vec<&'static str>,
}

/// Assemble the armory: effective weapons concatenated over selected packs.
pub fn assemble_armory(pack: MissionPack, edition: Edition) -> Armory {
    let packs = missionpack_packs(pack, edition);
    let mut weapons = Vec::new();
    for selected in &packs {
        weapons.extend(effective_weapons(*selected, edition));
    }
    let fallback_order = armory_fallback_order(pack, edition);
    Armory { pack, edition, packs, weapons, fallback_order }
}

/// Spawn dispatch kind for armory classnames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorySpawnKind {
    Weapon,
    Ammo,
    Sphere,
    Mode,
    Projectile,
    Unknown,
}

/// Whether a classname is a registered missionpack weapon (either pack).
pub fn is_armory_weapon(classname: &str) -> bool {
    XATRIX_WEAPONS.iter().any(|w| w.classname == classname) || ROGUE_WEAPONS.iter().any(|w| w.classname == classname)
}

/// Whether a classname is a missionpack ammo item (either pack table).
pub fn is_armory_ammo(classname: &str) -> bool {
    crate::q2_missionpack_items::mission_weapon_inventory(crate::q2_missionpack_items::MissionPack::Xatrix, true)
        .iter()
        .any(|(item, _)| item == &format!("q2:{classname}"))
        || crate::q2_missionpack_items::mission_weapon_inventory(crate::q2_missionpack_items::MissionPack::Rogue, true)
            .iter()
            .any(|(item, _)| item == &format!("q2:{classname}"))
}

/// Classify a classname for armory spawn dispatch.
pub fn armory_spawn_kind(classname: &str) -> ArmorySpawnKind {
    if classname.starts_with("weapon_") {
        ArmorySpawnKind::Weapon
    } else if classname.starts_with("ammo_") {
        ArmorySpawnKind::Ammo
    } else if classname.starts_with("item_sphere_") || classname == "item_doppleganger" {
        ArmorySpawnKind::Sphere
    } else if MODE_CLASSNAMES.contains(&classname) {
        ArmorySpawnKind::Mode
    } else if classname == "tesla_mine" || classname == "item_foodcube" || classname.starts_with("nuke_") {
        ArmorySpawnKind::Projectile
    } else {
        ArmorySpawnKind::Unknown
    }
}

#[cfg(test)]
mod armory_tests {
    use super::*;
    use crate::q2_missionpack_weapons::missionpack_weapon;

    #[test]
    fn packs_and_fallbacks() {
        assert_eq!(
            missionpack_packs(MissionPack::Xatrix, Edition::Classic),
            vec![MissionPack::Xatrix]
        );
        assert_eq!(
            missionpack_packs(MissionPack::Xatrix, Edition::Rerelease),
            vec![MissionPack::Xatrix, MissionPack::Rogue]
        );
        assert_eq!(RERELEASE_FALLBACK_ORDER.len(), 16);
        assert_eq!(RERELEASE_FALLBACK_ORDER[0], "disintegrator");
        assert_eq!(RERELEASE_FALLBACK_ORDER[15], "blaster");
        assert_eq!(ROGUE_FALLBACK_ORDER.len(), 8);
        assert_eq!(armory_fallback_order(MissionPack::Rogue, Edition::Classic), ROGUE_FALLBACK_ORDER.to_vec());
        assert!(armory_fallback_order(MissionPack::Xatrix, Edition::Classic).is_empty());
        assert_eq!(
            armory_fallback_order(MissionPack::Xatrix, Edition::Rerelease),
            RERELEASE_FALLBACK_ORDER.to_vec()
        );
    }

    #[test]
    fn effective_weapon_tweaks() {
        let ion = missionpack_weapon("xatrixWeaponDefinitions", "ionripper").unwrap();
        let classic = effective_weapon(ion, Edition::Classic);
        assert_eq!(classic.activate_last, 4);
        assert_eq!(classic.fire_last, 6);
        assert_eq!(classic.fires, vec![5]);
        let rerelease = effective_weapon(ion, Edition::Rerelease);
        assert_eq!(rerelease.activate_last, 5);
        assert_eq!(rerelease.fire_last, 7);
        assert_eq!(rerelease.fires, vec![6]);
        let heat = missionpack_weapon("rogueWeaponDefinitions", "heatbeam").unwrap();
        let heat_r = effective_weapon(heat, Edition::Rerelease);
        assert!(heat_r.repeating);
        assert_eq!(heat_r.idle_last, 42);
        assert_eq!(heat_r.deactivate_last, 47);
        assert!(!effective_weapon(heat, Edition::Classic).repeating);
        let fist = missionpack_weapon("rogueWeaponDefinitions", "chainfist").unwrap();
        assert!(effective_weapon(fist, Edition::Rerelease).repeating);
        assert_eq!(throw_frames("trap"), Some(ThrowFrames { sound_frame: 5, hold_frame: 11, fire_frame: 12 }));
        assert_eq!(throw_frames("tesla"), Some(ThrowFrames { sound_frame: 99, hold_frame: 1, fire_frame: 2 }));
        assert_eq!(throw_frames("ionripper"), None);
        assert_eq!(fire_callback_name("ionripper"), Some("ion"));
        assert_eq!(fire_callback_name("nope"), None);
    }

    #[test]
    fn assembly_and_spawn() {
        let classic = assemble_armory(MissionPack::Xatrix, Edition::Classic);
        assert_eq!(classic.weapons.len(), 3);
        let rogue = assemble_armory(MissionPack::Rogue, Edition::Classic);
        assert_eq!(rogue.weapons.len(), 6);
        let rerelease = assemble_armory(MissionPack::Xatrix, Edition::Rerelease);
        assert_eq!(rerelease.weapons.len(), 9);
        assert_eq!(rerelease.packs.len(), 2);
        assert_eq!(armory_spawn_kind("weapon_phalanx"), ArmorySpawnKind::Weapon);
        assert_eq!(armory_spawn_kind("ammo_trap"), ArmorySpawnKind::Ammo);
        assert_eq!(armory_spawn_kind("item_sphere_hunter"), ArmorySpawnKind::Sphere);
        assert_eq!(armory_spawn_kind("item_doppleganger"), ArmorySpawnKind::Sphere);
        assert_eq!(armory_spawn_kind("game_tag"), ArmorySpawnKind::Mode);
        assert_eq!(armory_spawn_kind("tesla_mine"), ArmorySpawnKind::Projectile);
        assert_eq!(armory_spawn_kind("monster_gekk"), ArmorySpawnKind::Unknown);
        assert!(is_armory_weapon("ammo_trap"));
        assert!(is_armory_weapon("ammo_tesla"));
        assert!(!is_armory_weapon("weapon_blaster"));
        assert!(is_armory_ammo("ammo_trap"));
        assert!(!is_armory_ammo("ammo_bullets"));
        assert_eq!(SPHERE_KINDS, ["vengeance", "hunter", "defender"]);
    }

    #[test]
    fn integration_spawn_by_classname() {
        // Assemble the armory, then spawn a missionpack and a rerelease
        // monster by classname through the species tables (wired modules).
        let armory = assemble_armory(MissionPack::Rogue, Edition::Rerelease);
        assert_eq!(armory.weapons.len(), 9);
        assert_eq!(armory.fallback_order.len(), 16);
        let mission = crate::q2_missionpack_species::species("monster_widow").unwrap();
        assert_eq!(mission.health, 2000.0);
        let rerel = crate::q2_rerelease_species::species("monster_berserk").unwrap();
        assert_eq!(rerel.health, 240.0);
        let mission2 = crate::q2_missionpack_species::species("monster_gekk").unwrap();
        assert_eq!(mission2.initial_move, "gekk_move_stand");
        let rerel2 = crate::q2_rerelease_species::species("monster_guardian").unwrap();
        assert_eq!(rerel2.initial_move, "guardian_move_stand");
    }
}
