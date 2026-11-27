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
pub const MODE_CLASSNAMES: &[&str] = &[
    "game_tag",
    "dm_dball_ball",
    "dm_dball_team1_start",
    "dm_dball_team2_start",
];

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
            "ionripper" => (
                5,
                7,
                vec![6],
                weapon.repeating,
                weapon.idle_last,
                weapon.deactivate_last,
            ),
            "heatbeam" => (
                weapon.activate_last,
                weapon.fire_last,
                weapon.fires.to_vec(),
                true,
                42,
                47,
            ),
            "chainfist" | "etf_rifle" => (
                weapon.activate_last,
                weapon.fire_last,
                weapon.fires.to_vec(),
                true,
                weapon.idle_last,
                weapon.deactivate_last,
            ),
            _ => (
                weapon.activate_last,
                weapon.fire_last,
                weapon.fires.to_vec(),
                weapon.repeating,
                weapon.idle_last,
                weapon.deactivate_last,
            ),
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
        "trap" => Some(ThrowFrames {
            sound_frame: 5,
            hold_frame: 11,
            fire_frame: 12,
        }),
        "tesla" => Some(ThrowFrames {
            sound_frame: 99,
            hold_frame: 1,
            fire_frame: 2,
        }),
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
    Armory {
        pack,
        edition,
        packs,
        weapons,
        fallback_order,
    }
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
    XATRIX_WEAPONS.iter().any(|w| w.classname == classname)
        || ROGUE_WEAPONS.iter().any(|w| w.classname == classname)
}

/// Whether a classname is a missionpack ammo item (either pack table).
pub fn is_armory_ammo(classname: &str) -> bool {
    crate::q2_missionpack_items::mission_weapon_inventory(
        crate::q2_missionpack_items::MissionPack::Xatrix,
        true,
    )
    .iter()
    .any(|(item, _)| item == &format!("q2:{classname}"))
        || crate::q2_missionpack_items::mission_weapon_inventory(
            crate::q2_missionpack_items::MissionPack::Rogue,
            true,
        )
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
    } else if classname == "tesla_mine"
        || classname == "item_foodcube"
        || classname.starts_with("nuke_")
    {
        ArmorySpawnKind::Projectile
    } else {
        ArmorySpawnKind::Unknown
    }
}

// ---------------------------------------------------------------------------
// Live armory install: port of `registerQ2MissionPackArmory`
// (`src/content/q2/missionpacks/index.ts`) over the shared authorities.
// The live `Q2Weapons` authority is `q2_weapons::Q2WeaponsRegistry`
// (`register`/`setFallbackOrder` seams) and the live `Q2ItemModule`
// authority is `q2_base_items::Q2ItemModule` (`register` seam); weapon and
// ammo tables are reused from `q2_missionpack_weapons` /
// `q2_missionpack_items`, never duplicated here. The TS-installed
// `Q2MissionPackProjectiles` / `Q2MissionPackSpheres` /
// `Q2MissionPackDoppleganger` singletons have no Rust singleton
// counterparts: their fire/launch/use bodies are host-owned remainders
// (see `fire_callback_name`, `mission_item_spawn` and the `use_tag`s
// below); this layer performs the definition/registration composition
// exactly as TS defines it and returns the installed plans.
// ---------------------------------------------------------------------------

use crate::q2_base_items::{
    ConsoleGive, InfiniteAmmoQuantity, ItemKindData, Q2ItemDefinition, Q2ItemModule,
};
use crate::q2_missionpack_items::{
    mission_item_spawn, rerelease_capacity, rerelease_quantity, sphere_respawn,
    weapon_display_name, weapon_icon, ItemSpawn, ROGUE_AMMO, XATRIX_AMMO,
};
use crate::q2_missionpack_weapons::{ionripper_selected, phalanx_selected};
use crate::q2_weapons::{Q2WeaponsRegistry, WeaponExtensionKind};

/// Extension kind for one missionpack weapon (`weapons/player.ts`
/// `register`: trap/tesla carry `held`; classic Xatrix ionripper/phalanx
/// carry `selection`; every weapon carries `think` + `fire`).
pub fn weapon_extension_kind(
    pack: MissionPack,
    edition: Edition,
    name: &str,
) -> WeaponExtensionKind {
    WeaponExtensionKind {
        has_think: true,
        has_held: name == "trap" || name == "tesla",
        has_selection: edition == Edition::Classic
            && pack == MissionPack::Xatrix
            && (name == "ionripper" || name == "phalanx"),
    }
}

/// Selection gate (`weapons/player.ts` `choose`): the definition's item
/// is required, then the hyperblaster/railgun rule. Host performs the
/// inventory reads; kernels are reused, never duplicated.
pub fn selection_choose(
    name: &str,
    has_item: bool,
    has_slugs: bool,
    has_magslug: bool,
    current_weapon: &str,
) -> bool {
    match name {
        "ionripper" => ionripper_selected(has_item, current_weapon),
        "phalanx" => phalanx_selected(has_item, has_slugs, has_magslug, current_weapon),
        _ => false,
    }
}

/// Register one pack's weapons (`Q2MissionPackWeapons::register`):
/// extension rows in table order, then the rogue fallback order.
pub fn register_missionpack_weapons(
    registry: &mut Q2WeaponsRegistry,
    pack: MissionPack,
    edition: Edition,
) -> Result<Vec<&'static str>, String> {
    let mut registered = Vec::new();
    for weapon in missionpack_weapon_table(pack) {
        let kind = weapon_extension_kind(pack, edition, weapon.name);
        registry.register(weapon.name, Some(kind))?;
        registered.push(weapon.name);
    }
    if pack == MissionPack::Rogue {
        let order: Vec<String> = ROGUE_FALLBACK_ORDER
            .iter()
            .map(|name| name.to_string())
            .collect();
        registry.set_fallback_order(&order)?;
    }
    Ok(registered)
}

/// Shared ammo row -> item definition (`items.ts` `Q2MissionPackItems::
/// register` ammo leg): rerelease capacity + quantity overrides; trap
/// goes infinite-`null` under rerelease, tesla is infinite-`null` always.
fn mission_ammo_definition(
    row: &(&str, &str, &str, &str, i32, i32, bool),
    edition: Edition,
) -> Q2ItemDefinition {
    let (classname, name, icon, model, quantity, capacity, weapon_ammo) = *row;
    let rerelease = edition == Edition::Rerelease;
    if classname.starts_with("key_") {
        return Q2ItemDefinition {
            classname: classname.to_string(),
            model: model.to_string(),
            icon: icon.to_string(),
            name: name.to_string(),
            sound: "items/pkup.wav".to_string(),
            rotate: true,
            respawn: 0,
            console_give: ConsoleGive::Pickup,
            kind: ItemKindData::Key,
        };
    }
    let capacity = rerelease_capacity(classname, capacity, true, rerelease);
    let quantity = rerelease_quantity(classname)
        .filter(|_| rerelease)
        .unwrap_or(quantity);
    let infinite = if classname == "ammo_tesla" || (classname == "ammo_trap" && rerelease) {
        InfiniteAmmoQuantity::Null
    } else {
        InfiniteAmmoQuantity::Undefined
    };
    Q2ItemDefinition {
        classname: classname.to_string(),
        model: model.to_string(),
        icon: icon.to_string(),
        name: name.to_string(),
        sound: "misc/am_pkup.wav".to_string(),
        rotate: classname == "ammo_trap",
        respawn: 30,
        console_give: ConsoleGive::Pickup,
        kind: ItemKindData::Ammo {
            quantity,
            capacity,
            weapon_ammo,
            infinite_ammo_quantity: infinite,
        },
    }
}

/// Custom item definition with host-executed pickup/use tags.
fn mission_custom(
    classname: &str,
    name: &str,
    icon: &str,
    model: &str,
    sound: &str,
    rotate: bool,
    respawn: i32,
    capacity: i32,
    quantity: i32,
    droppable: bool,
) -> Q2ItemDefinition {
    Q2ItemDefinition {
        classname: classname.to_string(),
        model: model.to_string(),
        icon: icon.to_string(),
        name: name.to_string(),
        sound: sound.to_string(),
        rotate,
        respawn,
        console_give: ConsoleGive::Pickup,
        kind: ItemKindData::Custom {
            capacity,
            quantity,
            coop_stay: false,
            droppable,
            pickup_tag: classname.to_string(),
            use_tag: Some(classname.to_string()),
        },
    }
}

/// Power definition (`items.ts` `power()`): 32767 capacity, droppable,
/// respawn 60; use/pickup bodies stay tagged host remainders.
fn mission_power(classname: &str, name: &str, icon: &str, model: &str) -> Q2ItemDefinition {
    mission_custom(
        classname,
        name,
        icon,
        model,
        "items/pkup.wav",
        true,
        60,
        32767,
        1,
        true,
    )
}

/// Register one pack's items (`Q2MissionPackItems::register`) over the
/// shared item module: ammo rows, weapon visuals, then the pack customs.
pub fn register_missionpack_items(
    module: &mut Q2ItemModule,
    pack: MissionPack,
    edition: Edition,
) -> Result<Vec<String>, String> {
    let mut registered = Vec::new();
    let ammo: &[(&str, &str, &str, &str, i32, i32, bool)] = match pack {
        MissionPack::Xatrix => &XATRIX_AMMO,
        MissionPack::Rogue => &ROGUE_AMMO,
    };
    for row in ammo {
        module.register(mission_ammo_definition(row, edition))?;
        registered.push(row.0.to_string());
    }
    for weapon in missionpack_weapon_table(pack) {
        let Some(display) = weapon_display_name(weapon.name) else {
            continue;
        };
        let Some(icon) = weapon_icon(weapon.name) else {
            continue;
        };
        module.register(Q2ItemDefinition {
            classname: weapon.classname.to_string(),
            model: weapon.world_model.to_string(),
            icon: icon.to_string(),
            name: display.to_string(),
            sound: "misc/w_pkup.wav".to_string(),
            rotate: true,
            respawn: 30,
            console_give: ConsoleGive::Pickup,
            kind: ItemKindData::Weapon {
                ammo: weapon.ammo.map(|ammo| ammo.to_string()),
                coop_stay: Some(edition == Edition::Rerelease),
            },
        })?;
        registered.push(weapon.classname.to_string());
    }
    let extra: Vec<Q2ItemDefinition> = match pack {
        MissionPack::Xatrix => vec![
            mission_power(
                "item_quadfire",
                "DualFire Damage",
                "p_quadfire",
                "models/items/quadfire/tris.md2",
            ),
            mission_custom(
                "item_foodcube",
                "Health",
                "i_health",
                "models/objects/trapfx/tris.md2",
                "items/s_health.wav",
                false,
                0,
                0,
                0,
                false,
            ),
        ],
        MissionPack::Rogue => {
            let mut rows = Vec::new();
            if edition == Edition::Classic {
                rows.push(mission_custom(
                    "item_compass",
                    "compass",
                    "p_compass",
                    "models/objects/fire/tris.md2",
                    "items/pkup.wav",
                    true,
                    60,
                    32767,
                    1,
                    false,
                ));
            }
            rows.push(mission_custom(
                "item_doppleganger",
                "Doppleganger",
                "p_doppleganger",
                "models/items/dopple/tris.md2",
                "items/pkup.wav",
                true,
                90,
                1,
                1,
                true,
            ));
            rows.push(mission_power(
                "item_double",
                "Double Damage",
                "p_double",
                "models/items/ddamage/tris.md2",
            ));
            rows.push(mission_power(
                "item_ir_goggles",
                "IR Goggles",
                "p_ir",
                "models/items/goggles/tris.md2",
            ));
            rows.push(mission_custom(
                "ammo_nuke",
                "A-M Bomb",
                "p_nuke",
                "models/weapons/g_nuke/tris.md2",
                "misc/am_pkup.wav",
                true,
                300,
                1,
                1,
                true,
            ));
            for kind in SPHERE_KINDS {
                let model = if *kind == "vengeance" {
                    "models/items/vengnce/tris.md2".to_string()
                } else {
                    format!("models/items/{kind}/tris.md2")
                };
                rows.push(mission_custom(
                    &format!("item_sphere_{kind}"),
                    &format!("{kind} sphere"),
                    &format!("p_{kind}"),
                    &model,
                    "items/pkup.wav",
                    true,
                    sphere_respawn(kind).unwrap_or(60),
                    32767,
                    1,
                    false,
                ));
            }
            rows
        }
    };
    for definition in extra {
        registered.push(definition.classname.clone());
        module.register(definition)?;
    }
    Ok(registered)
}

/// Install result (`registerQ2MissionPackArmory` return value over the
/// shared authorities: installed weapon names + item classnames).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveArmory {
    pub pack: MissionPack,
    pub edition: Edition,
    pub packs: Vec<MissionPack>,
    pub weapons: Vec<&'static str>,
    pub items: Vec<String>,
    pub fallback_order: Vec<&'static str>,
}

/// Install the selected arsenal into the shared authorities: register
/// weapons + items for each selected pack (rerelease arms both), then
/// apply the rerelease fallback order under rerelease.
pub fn register_armory(
    weapons: &mut Q2WeaponsRegistry,
    items: &mut Q2ItemModule,
    pack: MissionPack,
    edition: Edition,
) -> Result<LiveArmory, String> {
    let packs = missionpack_packs(pack, edition);
    let mut installed_weapons = Vec::new();
    let mut installed_items = Vec::new();
    for selected in &packs {
        let now_weapons = register_missionpack_weapons(weapons, *selected, edition)?;
        installed_weapons.extend(now_weapons);
        let now_items = register_missionpack_items(items, *selected, edition)?;
        installed_items.extend(now_items);
    }
    let fallback_order = armory_fallback_order(pack, edition);
    if edition == Edition::Rerelease {
        let order: Vec<String> = fallback_order.iter().map(|name| name.to_string()).collect();
        weapons.set_fallback_order(&order)?;
    }
    Ok(LiveArmory {
        pack,
        edition,
        packs,
        weapons: installed_weapons,
        items: installed_items,
        fallback_order,
    })
}

/// Assembled armory with live dispatch (`registerQ2MissionPackArmory`
/// over [`assemble_armory`]). Spawn/fire orchestration delegates to the
/// existing kernels (`armory_spawn_kind`, `fire_callback_name`,
/// `mission_item_spawn`); projectile/sphere/doppleganger execution
/// stays a documented host remainder.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmoryModule {
    pub pack: MissionPack,
    pub edition: Edition,
    pub packs: Vec<MissionPack>,
    pub weapons: Vec<EffectiveWeapon>,
    pub fallback_order: Vec<&'static str>,
}

impl ArmoryModule {
    /// Assemble the module without touching the host authorities.
    pub fn assemble(pack: MissionPack, edition: Edition) -> Self {
        let armory = assemble_armory(pack, edition);
        Self {
            pack: armory.pack,
            edition: armory.edition,
            packs: armory.packs,
            weapons: armory.weapons,
            fallback_order: armory.fallback_order,
        }
    }

    /// Install the selected packs into the shared authorities.
    pub fn install(
        &self,
        weapons: &mut Q2WeaponsRegistry,
        items: &mut Q2ItemModule,
    ) -> Result<LiveArmory, String> {
        register_armory(weapons, items, self.pack, self.edition)
    }

    /// Spawn dispatch kind for an armory classname.
    pub fn spawn_kind(&self, classname: &str) -> ArmorySpawnKind {
        armory_spawn_kind(classname)
    }

    /// Fire callback name for a mission weapon (`Q2MissionPackWeapons::
    /// fire` switch); unknown names return None and the host fails closed.
    pub fn fire_callback(&self, name: &str) -> Option<&'static str> {
        fire_callback_name(name)
    }

    /// Missionpack item spawn dispatch (`Q2MissionPackItems::spawn`).
    pub fn item_spawn(
        &self,
        classname: &str,
        deathmatch: bool,
        flags: i32,
        spawnflags: i32,
        descriptor_known: bool,
    ) -> ItemSpawn {
        mission_item_spawn(
            classname,
            self.pack,
            self.edition == Edition::Rerelease,
            deathmatch,
            flags,
            spawnflags,
            descriptor_known,
        )
    }

    /// Whether a weapon name was installed by this module.
    pub fn has_weapon(&self, name: &str) -> bool {
        self.weapons.iter().any(|weapon| weapon.name == name)
    }
}

// ---------------------------------------------------------------------------
// TS-named singleton graph: port of `registerQ2MissionPackArmory`
// (`src/content/q2/missionpacks/index.ts`), following the same shape as
// `register_armory` / `ArmoryModule` above. Construction order mirrors TS:
// projectiles (base = hooks.weapons) -> weapons (projectiles) -> spheres
// (projectiles) -> doppleganger (spheres + hooks.weapons) -> items (hooks,
// pack, hooks.items); per-pack registration reuses
// `register_missionpack_weapons` / `register_missionpack_items` via
// `register_armory` (never duplicated), and the rerelease fallback order
// is installed under rerelease only. Projectile/sphere/doppleganger fire,
// launch and use bodies stay host-executed through the existing kernels
// (`fire_callback_name`, `mission_item_spawn`); the plans below carry the
// constructor wiring so the returned graph matches the TS object graph.
// ---------------------------------------------------------------------------

/// Projectiles singleton plan (`new Q2MissionPackProjectiles({ ...hooks,
/// base: hooks.weapons })`): base authority is `hooks.weapons`; fire
/// dispatch routes through [`fire_callback_name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionProjectiles {
    pub pack: MissionPack,
    pub edition: Edition,
}

/// Weapons singleton plan (`new Q2MissionPackWeapons(projectiles)`):
/// effective frames via [`assemble_armory`], installation via
/// `register_missionpack_weapons`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionWeapons {
    pub pack: MissionPack,
    pub edition: Edition,
}

/// Spheres singleton plan (`new Q2MissionPackSpheres(projectiles, hooks)`):
/// sphere kinds via [`SPHERE_KINDS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionSpheres {
    pub pack: MissionPack,
    pub edition: Edition,
}

/// Doppleganger singleton plan (`new Q2MissionPackDoppleganger(spheres,
/// hooks.weapons)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionDoppleganger {
    pub pack: MissionPack,
    pub edition: Edition,
}

/// Items singleton plan (`new Q2MissionPackItems(hooks, pack, hooks.items)`):
/// constructor holds `pack`; per-pack rows via `register_missionpack_items`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionItems {
    pub pack: MissionPack,
    pub edition: Edition,
}

/// Full `registerQ2MissionPackArmory` return graph: the five singleton
/// plans above plus the live install record ([`LiveArmory`]).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackArmory {
    pub pack: MissionPack,
    pub edition: Edition,
    pub packs: Vec<MissionPack>,
    pub projectiles: MissionProjectiles,
    pub weapons: MissionWeapons,
    pub spheres: MissionSpheres,
    pub doppleganger: MissionDoppleganger,
    pub items: MissionItems,
    pub fallback_order: Vec<&'static str>,
    pub live: LiveArmory,
}

/// Install the selected arsenal into the shared authorities (TS
/// `registerQ2MissionPackArmory(pack, hooks, edition)`): build the
/// singleton plans in TS constructor order, register weapons + items for
/// each selected pack (rerelease arms both), then apply the rerelease
/// fallback order under rerelease. The `weapons` / `items` authorities
/// are the `hooks.weapons` / `hooks.items` seams.
pub fn register_q2_missionpack_armory(
    weapons: &mut Q2WeaponsRegistry,
    items: &mut Q2ItemModule,
    pack: MissionPack,
    edition: Edition,
) -> Result<MissionPackArmory, String> {
    let projectiles = MissionProjectiles { pack, edition };
    let weapons_singleton = MissionWeapons { pack, edition };
    let spheres = MissionSpheres { pack, edition };
    let doppleganger = MissionDoppleganger { pack, edition };
    let items_singleton = MissionItems { pack, edition };
    let live = register_armory(weapons, items, pack, edition)?;
    let packs = live.packs.clone();
    let fallback_order = live.fallback_order.clone();
    Ok(MissionPackArmory {
        pack,
        edition,
        packs,
        projectiles,
        weapons: weapons_singleton,
        spheres,
        doppleganger,
        items: items_singleton,
        fallback_order,
        live,
    })
}

impl MissionPackArmory {
    /// Fire callback name for a mission weapon (`Q2MissionPackWeapons::
    /// fire` switch); unknown names return None and the host fails closed.
    pub fn fire_callback(&self, name: &str) -> Option<&'static str> {
        fire_callback_name(name)
    }

    /// Spawn dispatch kind for an armory classname.
    pub fn spawn_kind(&self, classname: &str) -> ArmorySpawnKind {
        armory_spawn_kind(classname)
    }

    /// Missionpack item spawn dispatch (`Q2MissionPackItems::spawn`).
    pub fn item_spawn(
        &self,
        classname: &str,
        deathmatch: bool,
        flags: i32,
        spawnflags: i32,
        descriptor_known: bool,
    ) -> ItemSpawn {
        mission_item_spawn(
            classname,
            self.pack,
            self.edition == Edition::Rerelease,
            deathmatch,
            flags,
            spawnflags,
            descriptor_known,
        )
    }

    /// Sphere kinds launched by the spheres singleton.
    pub fn sphere_kinds(&self) -> &'static [&str] {
        SPHERE_KINDS
    }

    /// Effective weapons for the installed packs under the edition.
    pub fn effective(&self) -> Vec<EffectiveWeapon> {
        assemble_armory(self.pack, self.edition).weapons
    }

    /// Whether a weapon name was installed by this armory.
    pub fn has_weapon(&self, name: &str) -> bool {
        self.live.weapons.contains(&name)
    }

    /// Whether an item classname was installed by this armory.
    pub fn has_item(&self, classname: &str) -> bool {
        self.live
            .items
            .iter()
            .any(|item| item.as_str() == classname)
    }
}

// ---------------------------------------------------------------------------
// Plan execution wiring: the singleton plans above
// (`MissionProjectiles` / `MissionSpheres` / `MissionDoppleganger` /
// `MissionItems`, built in TS constructor order by
// `register_q2_missionpack_armory`) delegate through the host-loop legs
// below, mirroring TS `registerQ2MissionPackArmory`
// (`missionpacks/index.ts`): projectiles (base = hooks.weapons) ->
// weapons (projectiles) -> spheres (projectiles, hooks) -> doppleganger
// (spheres, hooks.weapons) -> items (hooks, pack, hooks.items), with
// per-pack `items.register(..., projectiles, spheres, doppleganger, ...)`
// (`index.ts:28`) and the composition `registerCallbacks` hook
// (`composition/q2/index.ts:395-397`: projectiles, spheres, doppleganger).
//
// Host-loop sibling legs (build phase executes everything else):
// live legs run against the `*LiveHost` seams — mines
// (`q2_mines::MineLive::{throw_mine, fire_prox, fire_tesla,
// spawn_bad_area, bad_area_entity, bad_area, mark_tesla_area,
// grenade_effect}` + think/touch/die dispatch), spheres
// (`q2_spheres::{launch_live, owner_damaged_live, owner_died_live,
// disconnect_live}` + think/pain/die/touch dispatch) and doppleganger
// (`q2_doppleganger::DopplegangerLive::{use_item, fire, timeout, pain,
// die, body_think}`); pure-plan legs have no live host sibling (no
// `BoltLiveHost` / `TrapLiveHost` / nuke live module exists) and the
// host loop replays the returned plans — bolt fires
// (`q2_missionpack_projectiles::fire_*_plan`), trap
// (`q2_trap::trap_fire_plan`) and nuke (`q2_nuke::NukeModule::fire_nuke`)
// fires, plus item orchestration (`mission_item_spawn_plan`,
// `random_respawn_plan`, ammo-pack configure, power expiry, pickup/use
// gates). Inventory give/consume, entity spawn/move/schedule/remove,
// trace/pointContents/combat/sound/effect emissions stay host-side
// behind those seams and are never invented here.
// ---------------------------------------------------------------------------

use crate::q2_doppleganger::{
    DopplegangerBodyAction, DopplegangerBodyState, DopplegangerLive, DopplegangerLiveHost,
};
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_mines::{
    die_dispatch_live as mine_die_dispatch_live, register_mines_live,
    think_dispatch_live as mine_think_dispatch_live,
    touch_dispatch_live as mine_touch_dispatch_live, MineContact, MineLive, MineLiveHost,
};
use crate::q2_missionpack_items::{
    ammo_pack_changes, ammo_pack_configure, compass_pickup_allowed, compass_text, compass_yaw,
    dopple_pickup_allowed, foodcube_health, mission_item_spawn_plan, nuke_pickup_allowed,
    nuke_use_multiplier, power_auto_use, random_respawn_plan, skill_blocked, sphere_auto_use,
    sphere_pickup_allowed, AmmoPackChange, MissionPackPowers, MissionPackPowerups,
    MissionSpawnPlan, PowerKind, RandomRespawnPlan,
};
use crate::q2_missionpack_projectiles::{
    fire_blaster2_plan, fire_blue_blaster_plan, fire_flechette_plan, fire_heat_rocket_plan,
    fire_ion_ripper_plan, fire_plasma_plan, fire_tracker_plan, Blaster2FirePlan, BlueBlasterPlan,
    FlechetteFirePlan, HeatRocketPlan, IonFirePlan, PlasmaFirePlan, TrackerFirePlan,
};
use crate::q2_missionpack_state::ActorId;
use crate::q2_nuke::{NukeFirePlan, NukeModule};
use crate::q2_spheres::{
    die_dispatch_live as sphere_die_dispatch_live, disconnect_live, launch_live,
    owner_damaged_live, owner_died_live, pain_dispatch_live as sphere_pain_dispatch_live,
    register_spheres_live, think_dispatch_live as sphere_think_dispatch_live,
    touch_dispatch_live as sphere_touch_dispatch_live, SphereCallbackKind, SphereKind,
    SphereLiveHost, SphereState,
};
use crate::q2_trap::{trap_fire_plan, TrapFirePlan};

/// Projectiles plan execution over the live mines singleton
/// (`Q2MissionPackProjectiles` base = `hooks.weapons`; mine lifecycle
/// lives in `q2_mines::MineLive`).
impl MissionProjectiles {
    /// Register the mine callbacks (`callbacks` getter via
    /// `q2_mines::MineLive::register`).
    pub fn register(&self, host: &mut dyn MineLiveHost) {
        register_mines_live(host);
    }

    /// Mine think dispatch by callback name.
    pub fn think_dispatch(
        &self,
        host: &mut dyn MineLiveHost,
        entity: i32,
        name: &str,
    ) -> Option<&'static str> {
        mine_think_dispatch_live(host, entity, name)
    }

    /// Mine touch dispatch by callback name.
    pub fn touch_dispatch(
        &self,
        host: &mut dyn MineLiveHost,
        entity: i32,
        name: &str,
        contact: &MineContact,
    ) -> Option<&'static str> {
        mine_touch_dispatch_live(host, entity, name, contact)
    }

    /// Mine die dispatch by callback name.
    pub fn die_dispatch(
        &self,
        host: &mut dyn MineLiveHost,
        entity: i32,
        name: &str,
        inflictor: Option<i32>,
    ) -> Option<&'static str> {
        mine_die_dispatch_live(host, entity, name, inflictor)
    }

    /// `throwMine(self, game, classname, start, direction, speed)`
    /// (`mines.ts:97`): shared mine lob behind `fireProx`/`fireTesla`/
    /// `fireTrap`/`fireNuke`. Live sibling: `q2_mines::MineLive::throw_mine`.
    /// Returns the created entity id, `None` on creation failure.
    pub fn throw_mine(
        &self,
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        classname: &str,
        start: [f64; 3],
        direction: [f64; 3],
        speed: f64,
    ) -> Option<i32> {
        MineLive::throw_mine(host, self_actor, classname, start, direction, speed)
    }

    /// `fireProx(self, game, start, direction, multiplier, speed)`
    /// (`mines.ts:241`): live sibling `q2_mines::MineLive::fire_prox`.
    /// Returns the created mine id, `None` on creation failure.
    pub fn fire_prox(
        &self,
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        start: [f64; 3],
        direction: [f64; 3],
        multiplier: i32,
        speed: f64,
    ) -> Option<i32> {
        MineLive::fire_prox(host, self_actor, start, direction, multiplier, speed)
    }

    /// `fireTesla(self, game, start, direction, multiplier, speed)`
    /// (`mines.ts:392`): live sibling `q2_mines::MineLive::fire_tesla`.
    /// Returns the created mine id, `None` on creation failure.
    pub fn fire_tesla(
        &self,
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        start: [f64; 3],
        direction: [f64; 3],
        multiplier: i32,
        speed: f64,
    ) -> Option<i32> {
        MineLive::fire_tesla(host, self_actor, start, direction, multiplier, speed)
    }

    /// `spawnBadArea(game, min, max, lifespan, owner)` (`mines.ts:45`):
    /// live sibling `q2_mines::MineLive::spawn_bad_area`.
    pub fn spawn_bad_area(
        &self,
        host: &mut dyn MineLiveHost,
        min: [f64; 3],
        max: [f64; 3],
        lifespan: f64,
        owner: Option<i32>,
    ) -> Option<i32> {
        MineLive::spawn_bad_area(host, min, max, lifespan, owner)
    }

    /// `badAreaEntity(actor, game, origin?)` (`mines.ts:58`): live
    /// sibling `q2_mines::MineLive::bad_area_entity`.
    pub fn bad_area_entity(
        &self,
        host: &mut dyn MineLiveHost,
        actor: i32,
        origin: Option<[f64; 3]>,
    ) -> Option<i32> {
        MineLive::bad_area_entity(host, actor, origin)
    }

    /// `badArea(actor, game)` (`mines.ts:73`): live sibling
    /// `q2_mines::MineLive::bad_area`.
    pub fn bad_area(&self, host: &mut dyn MineLiveHost, actor: i32) -> bool {
        MineLive::bad_area(host, actor)
    }

    /// `markTeslaArea(self, game, tesla)` (`mines.ts:77`): live sibling
    /// `q2_mines::MineLive::mark_tesla_area`.
    pub fn mark_tesla_area(
        &self,
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        tesla: i32,
    ) -> bool {
        MineLive::mark_tesla_area(host, self_actor, tesla)
    }

    /// `grenadeEffect(entity, game)` (`mines.ts:259`): live sibling
    /// `q2_mines::MineLive::grenade_effect`.
    pub fn grenade_effect(&self, host: &mut dyn MineLiveHost, entity: i32) {
        MineLive::grenade_effect(host, entity)
    }

    /// `fireIonRipper(self, game, start, direction, damage, speed, effects)`
    /// (`bolts.ts:106`): pure-plan host leg over
    /// `q2_missionpack_projectiles::fire_ion_ripper_plan`. No
    /// `BoltLiveHost` sibling exists; the host loop replays spawn,
    /// touch/spark schedule, publish, dodge and initial-touch from
    /// the returned plan.
    pub fn fire_ion_ripper(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> IonFirePlan {
        fire_ion_ripper_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            effects,
            self.edition == Edition::Rerelease,
        )
    }

    /// `fireBlueBlaster(self, game, start, direction, damage, speed, effects)`
    /// (`bolts.ts:121`): pure-plan host leg over
    /// `q2_missionpack_projectiles::fire_blue_blaster_plan` (base
    /// `fireBlaster` record + model swap). Host loop calls base
    /// `fireBlaster`, then replays the swap/show leg.
    pub fn fire_blue_blaster(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> BlueBlasterPlan {
        fire_blue_blaster_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            effects,
            self.edition == Edition::Rerelease,
        )
    }

    /// `fireHeatRocket(self, game, start, direction, damage, speed, radius,
    /// radiusDamage, turnFraction = 0.075)` (`bolts.ts:206`): pure-plan
    /// host leg over
    /// `q2_missionpack_projectiles::fire_heat_rocket_plan` (base
    /// `fireRocket` record + accel/speed/movedir + think schedule).
    pub fn fire_heat_rocket(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
        turn_fraction: f64,
        frame_seconds: f64,
    ) -> HeatRocketPlan {
        fire_heat_rocket_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            radius,
            radius_damage,
            turn_fraction,
            self.edition == Edition::Rerelease,
            frame_seconds,
        )
    }

    /// `firePlasma(self, game, start, direction, damage, speed, radius,
    /// radiusDamage)` (`bolts.ts:263`): pure-plan host leg over
    /// `q2_missionpack_projectiles::fire_plasma_plan`.
    pub fn fire_plasma(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) -> PlasmaFirePlan {
        fire_plasma_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            radius,
            radius_damage,
            self.edition == Edition::Rerelease,
        )
    }

    /// `fireFlechette(self, game, start, direction, damage, speed, kick)`
    /// (`bolts.ts:307`): pure-plan host leg over
    /// `q2_missionpack_projectiles::fire_flechette_plan` (rerelease
    /// initial-touch else classic dodge, exactly one).
    pub fn fire_flechette(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        kick: f64,
    ) -> FlechetteFirePlan {
        fire_flechette_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            kick,
            self.edition == Edition::Rerelease,
        )
    }

    /// `fireBlaster2(self, game, start, direction, damage, speed, effects)`
    /// (`bolts.ts:369`): pure-plan host leg over
    /// `q2_missionpack_projectiles::fire_blaster2_plan`.
    pub fn fire_blaster2(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> Blaster2FirePlan {
        fire_blaster2_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            effects,
            self.edition == Edition::Rerelease,
        )
    }

    /// `fireTracker(self, game, start, direction, damage, speed, enemy)`
    /// (`bolts.ts:481`): pure-plan host leg over
    /// `q2_missionpack_projectiles::fire_tracker_plan` (latched fly
    /// schedule when `enemy` is present, else free lifetime).
    pub fn fire_tracker(
        &self,
        shooter: i32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        enemy: Option<i32>,
    ) -> TrackerFirePlan {
        fire_tracker_plan(
            shooter,
            start,
            direction,
            damage,
            speed,
            enemy,
            self.edition == Edition::Rerelease,
        )
    }

    /// `fireTrap(self, game, start, direction, damage, speed, timer,
    /// radius, held)` (`trap.ts:294`): pure-plan host leg over
    /// `q2_trap::trap_fire_plan` (`food_cube_trap` rerelease off
    /// `rerelease/Trap_Think`, `htrap` classic off `Trap_Think`; instant
    /// `radiusDamage` leg when classic `timer <= 0`). No `TrapLiveHost`
    /// sibling exists; the host loop replays `throwMine` + the plan.
    pub fn fire_trap(
        &self,
        timer: f64,
        damage: f64,
        radius: f64,
        held: bool,
        gravity: f64,
        is_player: bool,
        players_collide: bool,
    ) -> TrapFirePlan {
        trap_fire_plan(
            self.edition == Edition::Rerelease,
            held,
            timer,
            damage,
            radius,
            gravity,
            is_player,
            players_collide,
        )
    }

    /// `fireNuke(self, game, start, direction, speed, multiplier)`
    /// (`nuke.ts:126`): pure-plan host leg over
    /// `q2_nuke::NukeModule::fire_nuke` (`nuke` off `Nuke_Think`, fuse
    /// 10, bounds `[-8,-8,0]`..`[8,8,16]`). No live nuke host exists;
    /// the host loop replays `throwMine` + the plan. `start`/`direction`
    /// /`speed` stay host-side inputs to that replay.
    pub fn fire_nuke(&self, multiplier: i32) -> NukeFirePlan {
        NukeModule.fire_nuke(multiplier)
    }
}

/// Spheres plan execution over `q2_spheres::launch_live` plus the
/// owner/callback dispatch (`Q2MissionPackSpheres`).
impl MissionSpheres {
    /// Register the sphere callbacks (`callbacks` getter).
    pub fn register(&self, registry: &mut Q2LiveCallbacks) -> Result<(), String> {
        register_spheres_live(registry)
    }

    /// `launch(owner, game, kind, dopple=false)`: register callbacks,
    /// drop the old owned sphere (non-dopple), stamp spawnfields and the
    /// kind think, publish, idle-loop. `Err` on unknown kind or
    /// creation failure.
    pub fn launch(
        &self,
        host: &mut dyn SphereLiveHost,
        registry: &mut Q2LiveCallbacks,
        state: &mut SphereState,
        owner: i32,
        kind: &str,
        dopple: bool,
    ) -> Result<i32, String> {
        let parsed =
            SphereKind::parse(kind).ok_or_else(|| format!("sphere launch: unknown kind {kind}"))?;
        launch_live(host, registry, state, owner, parsed, dopple)
    }

    /// `ownedSphere(actor, game)`: the live owned-sphere lookup (first
    /// match, dopple bit clear).
    pub fn owned_sphere(&self, host: &mut dyn SphereLiveHost, actor: i32) -> Option<i32> {
        host.owned_sphere(actor)
    }

    /// `ownerDamaged(actor, attack, game)`: forward the zero-damage pain
    /// to the owned sphere.
    pub fn owner_damaged(
        &self,
        host: &mut dyn SphereLiveHost,
        state: &mut SphereState,
        actor: i32,
        attacker: Option<i32>,
    ) {
        owner_damaged_live(host, state, actor, attacker)
    }

    /// `ownerDied(actor, game, attack)`: run the owned sphere die leg.
    pub fn owner_died(&self, host: &mut dyn SphereLiveHost, state: &SphereState, actor: i32) {
        owner_died_live(host, state, actor)
    }

    /// `disconnect(actor, game)`: remove the owned sphere, if any.
    pub fn disconnect(&self, host: &mut dyn SphereLiveHost, actor: i32) -> Option<i32> {
        disconnect_live(host, actor)
    }

    /// Think dispatch by callback name.
    pub fn think_dispatch(
        &self,
        host: &mut dyn SphereLiveHost,
        state: &mut SphereState,
        entity: i32,
        name: &str,
    ) -> Option<SphereCallbackKind> {
        sphere_think_dispatch_live(host, state, entity, name)
    }

    /// Pain dispatch by callback name.
    pub fn pain_dispatch(
        &self,
        host: &mut dyn SphereLiveHost,
        state: &mut SphereState,
        entity: i32,
        name: &str,
        attacker: Option<i32>,
    ) -> Option<SphereCallbackKind> {
        sphere_pain_dispatch_live(host, state, entity, name, attacker)
    }

    /// Die dispatch by callback name.
    pub fn die_dispatch(
        &self,
        host: &mut dyn SphereLiveHost,
        state: &SphereState,
        entity: i32,
        name: &str,
    ) -> Option<SphereCallbackKind> {
        sphere_die_dispatch_live(host, state, entity, name)
    }

    /// Touch dispatch by callback name.
    pub fn touch_dispatch(
        &self,
        host: &mut dyn SphereLiveHost,
        state: &SphereState,
        entity: i32,
        name: &str,
        other: i32,
        surface_flags: i32,
        plane_normal: [f64; 3],
    ) -> Option<SphereCallbackKind> {
        sphere_touch_dispatch_live(
            host,
            state,
            entity,
            name,
            other,
            surface_flags,
            plane_normal,
        )
    }
}

/// Doppleganger plan execution over `q2_doppleganger::DopplegangerLive`
/// (`Q2MissionPackDoppleganger` over `(spheres, hooks.weapons)`).
impl MissionDoppleganger {
    /// Register the doppleganger callbacks (`callbacks` getter).
    pub fn register(&self, registry: &mut Q2LiveCallbacks) -> Result<(), String> {
        DopplegangerLive::register(registry)
    }

    /// TS `use(owner, game)` / `item_doppleganger` use hook.
    pub fn use_item(
        &self,
        host: &mut dyn DopplegangerLiveHost,
        registry: &mut Q2LiveCallbacks,
        owner: i32,
    ) -> Result<bool, String> {
        DopplegangerLive::use_item(host, registry, owner)
    }

    /// TS `fire(owner, game, start, direction)`.
    pub fn fire(
        &self,
        host: &mut dyn DopplegangerLiveHost,
        registry: &mut Q2LiveCallbacks,
        owner: i32,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<i32, String> {
        DopplegangerLive::fire(host, registry, owner, start, direction)
    }

    /// TS `timeout`: explode the chained body, then the base.
    pub fn timeout(&self, host: &mut dyn DopplegangerLiveHost, entity: i32) {
        DopplegangerLive::timeout(host, entity)
    }

    /// TS `pain`: record the attacker as the enemy.
    pub fn pain(&self, host: &mut dyn DopplegangerLiveHost, entity: i32, attacker: Option<i32>) {
        DopplegangerLive::pain(host, entity, attacker)
    }

    /// TS `die`: retaliation sphere, then the timeout.
    pub fn die(
        &self,
        host: &mut dyn DopplegangerLiveHost,
        entity: i32,
        enemy: Option<i32>,
        reaction_attacker: Option<i32>,
    ) {
        DopplegangerLive::die(host, entity, enemy, reaction_attacker)
    }

    /// TS `bodyThink`: yaw track / jitter / frame cycle.
    pub fn body_think(
        &self,
        host: &mut dyn DopplegangerLiveHost,
        state: &mut DopplegangerBodyState,
        actor: i32,
    ) -> DopplegangerBodyAction {
        DopplegangerLive::body_think(host, state, actor)
    }
}

/// Items plan execution over the sphere/doppleganger use hooks, the
/// spawn/random/power orchestration and the pickup/use gates
/// (`items.register(..., projectiles, spheres, doppleganger, ...)`
/// `use`/`pickup` closures). Sphere `use` rejects when the owner
/// already owns a sphere (inventory consume stays host-bound);
/// doppleganger `use` consumes inside `q2_doppleganger::use_live`.
/// Spawn/random/power state lives in the caller-supplied
/// [`MissionPackPowers`]; this plan stays stateless and forwards.
impl MissionItems {
    /// Sphere `use` (`item_sphere_*`): fail closed when already owned,
    /// else launch (non-dopple). `Err` on unknown kind or creation
    /// failure.
    pub fn sphere_use(
        &self,
        host: &mut dyn SphereLiveHost,
        registry: &mut Q2LiveCallbacks,
        state: &mut SphereState,
        owner: i32,
        kind: &str,
    ) -> Result<bool, String> {
        if host.owned_sphere(owner).is_some() {
            return Ok(false);
        }
        let parsed =
            SphereKind::parse(kind).ok_or_else(|| format!("sphere launch: unknown kind {kind}"))?;
        launch_live(host, registry, state, owner, parsed, false)?;
        Ok(true)
    }

    /// Doppleganger `use` (`item_doppleganger`): find/grow/fire via the
    /// live singleton; each reject is `Ok(false)`.
    pub fn dopple_use(
        &self,
        host: &mut dyn DopplegangerLiveHost,
        registry: &mut Q2LiveCallbacks,
        owner: i32,
    ) -> Result<bool, String> {
        DopplegangerLive::use_item(host, registry, owner)
    }

    /// `spawn(entity, game)` (`items.ts:192`): full pure plan over
    /// `q2_missionpack_items::mission_item_spawn_plan` (rename, quadfire
    /// random, removal gates, spawnflag clamp, foodcube mutation). The
    /// host loop replays `renamed_classname` -> `descriptor` ->
    /// removal/`spawnflags` -> foodcube in order; `random` is
    /// `game.host.random()` and is consumed only for classic-rogue
    /// `item_quadfire`. Sibling: `MissionPackItems::spawn_plan`.
    pub fn spawn_plan(
        &self,
        classname: &str,
        deathmatch: bool,
        flags: i32,
        spawnflags: i32,
        descriptor_known: bool,
        random: f64,
    ) -> MissionSpawnPlan {
        mission_item_spawn_plan(
            classname,
            self.pack,
            self.edition == Edition::Rerelease,
            deathmatch,
            flags,
            spawnflags,
            descriptor_known,
            random,
        )
    }

    /// `randomRespawn(entity, game, settings)` (`items.ts:246`): pure
    /// plan over `q2_missionpack_items::random_respawn_plan`. The host
    /// loop resolves `itemDefinition` to `(item_classname, item_kind)`,
    /// then replays `Replace` via `replaceItem` or `Create` via
    /// create/move/gravity + `spawn` + render-flag add.
    pub fn random_respawn_plan(
        &self,
        entity_classname: &str,
        item_classname: Option<&str>,
        item_kind: Option<&str>,
        settings: &crate::q2_random_items::Q2RandomItemSettings,
        random: f64,
        rerelease_random: Option<usize>,
    ) -> RandomRespawnPlan {
        random_respawn_plan(
            entity_classname,
            item_classname,
            item_kind,
            self.pack,
            self.edition == Edition::Rerelease,
            settings,
            random,
            rerelease_random,
        )
    }

    /// `ammoPack(player, game, full, pack)` (`items.ts:467`): change
    /// rows in TS order over
    /// `q2_missionpack_items::ammo_pack_changes`. The host loop applies
    /// each row via inventory `configure` + `give` (see
    /// [`MissionItems::ammo_pack_configure`]).
    pub fn ammo_pack_changes(&self, full: bool) -> Vec<AmmoPackChange> {
        ammo_pack_changes(self.pack, full, self.edition == Edition::Rerelease)
    }

    /// `ammoPack` configure step
    /// (`q2_missionpack_items::ammo_pack_configure`): preserve `count`,
    /// capacity is `max(current, change_capacity)`. Host performs the
    /// inventory read/write around this.
    pub fn ammo_pack_configure(
        &self,
        current_count: i32,
        current_capacity: i32,
        change_capacity: i32,
    ) -> (i32, i32) {
        ammo_pack_configure(current_count, current_capacity, change_capacity)
    }

    /// `powerups(actor)` (`items.ts:453`): stored timers, zero when
    /// absent. State lives in the caller-supplied
    /// [`MissionPackPowers`] (the single `powers` map the armory
    /// owns); this leg is the stateless forwarder.
    pub fn powerups(&self, powers: &MissionPackPowers, actor: ActorId) -> MissionPackPowerups {
        powers.powerups(actor)
    }

    /// `input(actor, input)` (`items.ts:457`): merge `quadFireUntil` /
    /// `doubleUntil` as `max(input, powers)` via
    /// [`MissionPackPowers::input_merge`].
    pub fn input_merge(
        &self,
        powers: &MissionPackPowers,
        actor: ActorId,
        input_quad: f64,
        input_double: f64,
    ) -> (f64, f64) {
        powers.input_merge(actor, input_quad, input_double)
    }

    /// `power()` use application (`items.ts:498`): `max(now, current) +
    /// timeout` via [`MissionPackPowers::power_use`]. Consume stays
    /// host-bound (inventory `consume` must succeed first); the host
    /// loop then emits the kind sound (and, for `Ir`, the `ir`
    /// player effect) and replays the returned expiry.
    pub fn power_use(
        &self,
        powers: &mut MissionPackPowers,
        actor: ActorId,
        kind: PowerKind,
        now: f64,
        timeout: Option<f64>,
    ) -> f64 {
        powers.power_use(actor, kind, now, timeout)
    }

    /// `power()` pickup gate (`items.ts:532`): skill limit +
    /// `give > 0`; automatic use when deathmatch flag 16 or a dropped
    /// quadfire is picked up. The host loop performs `give`, then
    /// invokes [`MissionItems::power_use`] when
    /// `power_auto_use` holds.
    pub fn power_pickup(
        &self,
        kind: PowerKind,
        skill: i32,
        count: i32,
        give_ok: bool,
        spawnflags: i32,
        deathmatch_flags: i32,
    ) -> (bool, bool) {
        let pickup_ok = !skill_blocked(skill, count) && give_ok;
        let auto_use = pickup_ok && power_auto_use(kind, spawnflags, deathmatch_flags);
        (pickup_ok, auto_use)
    }

    /// `reset(actor)` (`items.ts:462`): drop stored powers.
    pub fn reset(&self, powers: &mut MissionPackPowers, actor: ActorId) {
        powers.reset(actor)
    }

    /// `capture(game)` (`items.ts:485`): live-actor checkpoint via
    /// [`MissionPackPowers::capture`].
    pub fn capture(
        &self,
        powers: &MissionPackPowers,
        is_live: impl Fn(ActorId) -> bool,
    ) -> crate::q2_missionpack_items::MissionPackItemsCheckpoint {
        powers.capture(is_live)
    }

    /// `restore(game, checkpoint)` (`items.ts:493`): restore via
    /// [`MissionPackPowers::restore`].
    pub fn restore(
        &self,
        powers: &mut MissionPackPowers,
        checkpoint: &crate::q2_missionpack_items::MissionPackItemsCheckpoint,
        resolve: impl Fn(&crate::q2_checkpoint::SavedActor) -> Option<ActorId>,
    ) {
        powers.restore(checkpoint, resolve)
    }

    /// `ammo_nuke` `use` multiplier (`items.ts:398`): stored + input
    /// quad/double timers -> `nuke_use_multiplier`. The host loop
    /// consumes `q2:ammo_nuke`, reads weapons-input timers, then calls
    /// [`MissionProjectiles::fire_nuke`] with the returned multiplier
    /// (mirrors TS `items.use` -> `projectiles.fireNuke`).
    pub fn nuke_multiplier(
        &self,
        quad_input: f64,
        powers: &MissionPackPowerups,
        double_input: f64,
        no_stack_double: bool,
        now: f64,
    ) -> i32 {
        nuke_use_multiplier(quad_input, powers, double_input, no_stack_double, now)
    }

    /// Sphere `pickup` gate (`items.ts:439`): no owned sphere, skill
    /// limit, `give > 0` via `sphere_pickup_allowed`. The host loop
    /// performs `give`; on success it invokes
    /// [`MissionItems::sphere_use`] when `sphere_auto_use` holds
    /// (deathmatch flag 16).
    pub fn sphere_pickup(&self, skill: i32, count: i32, owned: bool, give_ok: bool) -> bool {
        sphere_pickup_allowed(skill, count, owned, give_ok)
    }

    /// Sphere auto-use gate (`items.ts:444`): deathmatch flag 16.
    pub fn sphere_auto_use(&self, deathmatch: bool, flags: i32) -> bool {
        sphere_auto_use(deathmatch, flags)
    }

    /// `item_doppleganger` `pickup` gate (`items.ts:376`): deathmatch
    /// only + `give > 0`. The `use` leg is [`MissionItems::dopple_use`].
    pub fn dopple_pickup(&self, deathmatch: bool, give_ok: bool) -> bool {
        dopple_pickup_allowed(deathmatch, give_ok)
    }

    /// `ammo_nuke` `pickup` gate (`items.ts:397`): `give > 0`. The
    /// `use` leg is [`MissionItems::nuke_multiplier`] + projectiles
    /// `fire_nuke`.
    pub fn nuke_pickup(&self, give_ok: bool) -> bool {
        nuke_pickup_allowed(give_ok)
    }

    /// `item_foodcube` `pickup` (`items.ts:319`): `health + count`,
    /// `None` when health is absent (pickup fails closed). The host
    /// loop performs the combat `setHealth` write.
    pub fn foodcube_pickup(&self, health: Option<f64>, count: i32) -> Option<f64> {
        foodcube_health(health, count)
    }

    /// `item_compass` `pickup` gate (`items.ts:342`): skill limit +
    /// `give > 0`.
    pub fn compass_pickup(&self, skill: i32, count: i32, give_ok: bool) -> bool {
        compass_pickup_allowed(skill, count, give_ok)
    }

    /// `item_compass` `use` text (`items.ts:349`): input yaw else body
    /// yaw (truncated, wrapped 0..360) -> `compass_text`. The host
    /// loop emits the printed origin/dir line.
    pub fn compass_use(&self, origin: [f64; 3], input_yaw: Option<f64>, body_yaw: f64) -> String {
        let yaw = compass_yaw(input_yaw, body_yaw);
        compass_text(origin, yaw)
    }
}

/// Composition callbacks registration (TS `composition/q2/index.ts:395-397`
/// `registerCallbacks`: projectiles, spheres, doppleganger, in that order).
impl MissionPackArmory {
    /// Register the armory callbacks: mines (projectiles) first, then
    /// spheres, then doppleganger. Mines ride the `MineLiveHost` seam,
    /// spheres/doppleganger ride the shared `Q2LiveCallbacks` registry.
    pub fn register_callbacks(
        &self,
        registry: &mut Q2LiveCallbacks,
        mine_host: &mut dyn MineLiveHost,
    ) -> Result<(), String> {
        self.projectiles.register(mine_host);
        self.spheres.register(registry)?;
        self.doppleganger.register(registry)?;
        Ok(())
    }
}
