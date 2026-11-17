// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 backpack kernels. Pure core of
//! `src/content/q1/base/projectiles.ts` (backpack contents).

/// Backpack lifetime: 120 seconds.
pub const PACK_LIFETIME: f64 = 120.0;
/// Backpack movement flag.
pub const PACK_FLAG: i32 = 256;
/// Backpack model.
pub const PACK_MODEL: &str = "progs/backpack.mdl";
/// Launch z velocity.
pub const PACK_LAUNCH_Z: f64 = 300.0;
/// Launch bounds.
pub const PACK_BOUNDS: [f64; 6] = [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0];

/// Rerelease ammo floor for a weapon.
pub fn ammo_floor(weapon: &str) -> usize {
    match weapon {
        "shotgun" | "supershotgun" => 5,
        "nailgun" | "supernailgun" => 20,
        "rocketlauncher" | "grenadelauncher" => 5,
        "lightning" => 15,
        _ => 0,
    }
}
/// Backpack message prefix (rerelease).
pub const PACK_GOT: &str = "$qc_backpack_got";
/// Rogue base weapon: lava/multi/plasma -> base class.
pub fn rogue_base_weapon(weapon: &str) -> &'static str {
    match weapon {
        "rogue:lava-nailgun" => "nailgun",
        "rogue:lava-supernailgun" => "supernailgun",
        "rogue:multi-grenade" => "grenadelauncher",
        "rogue:multi-rocket" => "rocketlauncher",
        "rogue:plasma" => "lightning",
        "axe" => "axe",
        "shotgun" => "shotgun",
        "supershotgun" => "supershotgun",
        "nailgun" => "nailgun",
        "supernailgun" => "supernailgun",
        "grenadelauncher" => "grenadelauncher",
        "rocketlauncher" => "rocketlauncher",
        "lightning" => "lightning",
        _ => "axe",
    }
}

/// Classic backpack weapon name.
pub fn backpack_weapon_name(weapon: &str) -> Option<&'static str> {
    Some(match weapon {
        "axe" => "Axe",
        "shotgun" => "Shotgun",
        "supershotgun" => "Double-barrelled Shotgun",
        "nailgun" => "Nailgun",
        "supernailgun" => "Super Nailgun",
        "grenadelauncher" => "Grenade Launcher",
        "rocketlauncher" => "Rocket Launcher",
        "lightning" => "Thunderbolt",
        "hipnotic:laser" => "Laser Cannon",
        "hipnotic:proximity" => "Proximity Gun",
        "hipnotic:mjolnir" => "Mjolnir",
        _ => return None,
    })
}
/// Classic backpack classic text: weapon + positive ammo entries.
pub fn backpack_classic_text(weapon: Option<&str>, shells: i32, nails: i32, rockets: i32, cells: i32) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = weapon.and_then(backpack_weapon_name) {
        parts.push(format!("the {}", name));
    }
    for (count, label) in [(shells, "shells"), (nails, "nails"), (rockets, "rockets"), (cells, "cells")] {
        if count > 0 {
            parts.push(format!("{} {}", count, label));
        }
    }
    format!("You get {}", parts.join(", "))
}

/// Backpack sound.
pub const PACK_SOUND: &str = "weapons/lock4.wav";
/// Launch xy velocity.
pub fn launch_xy(rand: f64) -> f64 {
    -100.0 + rand * 200.0
}

// --- Live layer (missionpacks/backpacks.ts over Q1EntityServices) ---
// `dropMissionPackBackpack` / `tossRogueBackpack` / `tossRogueWeapon` /
// `registerRogueTossCallbacks`, plus `backpackTouch` and its
// `registerProjectileCallbacks` entry (`base:backpack_touch`) from
// `base/projectiles.ts`. Inventory lives in `inv:<item>` fields
// (see `q1_spawns2`); weapon selection and messages map to `host.emit`.

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use std::sync::Arc;

fn emit_bp(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]),
    });
}

fn inv_count_bp(game: &Q1EntityServices, player: u64, item: &str) -> i32 {
    crate::q1_spawns2::inv_count(game, player, item)
}

fn inv_give_bp(game: &mut Q1EntityServices, player: u64, item: &str, count: i32) {
    crate::q1_spawns2::inv_give(game, player, item, count);
}

fn inv_consume_bp(game: &mut Q1EntityServices, player: u64, item: &str, count: i32) {
    let cur = inv_count_bp(game, player, item);
    let next = (cur - count).max(0);
    if let Some(a) = game.entity_mut(player) {
        a.fields.insert(format!("inv:{item}"), format!("{next}"));
    }
    emit_bp(game, "inventory-consume", &format!("{item}:{count}"), Some(player));
}

fn player_weapon_bp(game: &Q1EntityServices, player: u64) -> String {
    game.entity(player).map(|e| e.text("weapon")).unwrap_or_else(|| "shotgun".to_string())
}

fn teamplay_bp(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("teamplay") as i32)
        .unwrap_or(0)
}

/// Weapon item id (`weaponItem`).
pub fn weapon_item_bp(weapon: &str) -> String {
    format!("q1:weapon/{weapon}")
}

/// Ammo item for a weapon (mission table first, then base `ammoItem`).
pub fn weapon_ammo_bp(weapon: &str) -> Option<String> {
    for def in crate::q1_mission_weapons::MISSION_WEAPONS {
        if def.id == weapon {
            return def.ammo.map(str::to_string);
        }
    }
    crate::q1_entity_services::ammo_item(weapon).map(str::to_string)
}

/// Shared `dropBackpack` entity (base/projectiles.ts): contents stored in
/// `pack:*` fields, rerelease floors applied, 120s `SUB_Remove` schedule.
#[allow(clippy::too_many_arguments)]
pub fn drop_backpack_entity(
    game: &mut Q1EntityServices,
    origin: [f64; 3],
    weapon: Option<&str>,
    shells: i32,
    nails: i32,
    rockets: i32,
    cells: i32,
    extra: &[(&str, i32)],
    selection: &str,
    avoid_lightning: bool,
    owner_delay: f64,
    launch_origin: Option<[f64; 3]>,
    launch_velocity: Option<[f64; 3]>,
    movement: &str,
) -> Option<u64> {
    let extra_total: i32 = extra.iter().map(|(_, c)| *c).sum();
    if shells + nails + rockets + cells + extra_total == 0 {
        return None;
    }
    let rerelease = game.edition_rerelease;
    let dropped = crate::q1_projectiles::backpack_dropped(
        shells as i64,
        nails as i64,
        rockets as i64,
        cells as i64,
        weapon,
        rerelease,
    );
    let pack = game.create("item_backpack", None, None);
    let at = launch_origin.unwrap_or([origin[0], origin[1], origin[2] - 24.0]);
    let vel = launch_velocity.unwrap_or([
        -100.0 + game.host.random() * 200.0,
        -100.0 + game.host.random() * 200.0,
        PACK_LAUNCH_Z,
    ]);
    if let Some(a) = game.entity_mut(pack) {
        a.model = PACK_MODEL.to_string();
        a.solid = "trigger".to_string();
        a.movement = movement.to_string();
        a.movement_flags |= PACK_FLAG;
        a.touch = Some("base:backpack_touch".to_string());
        a.origin = at;
        a.velocity = vel;
        a.bounds_min = [-16.0, -16.0, 0.0];
        a.bounds_max = [16.0, 16.0, 56.0];
        a.fields.insert("pack:weapon".to_string(), weapon.unwrap_or("").to_string());
        a.fields.insert("pack:shells".to_string(), format!("{}", dropped[0]));
        a.fields.insert("pack:nails".to_string(), format!("{}", dropped[1]));
        a.fields.insert("pack:rockets".to_string(), format!("{}", dropped[2]));
        a.fields.insert("pack:cells".to_string(), format!("{}", dropped[3]));
        a.fields.insert("pack:selection".to_string(), selection.to_string());
        a.fields.insert(
            "pack:avoid_lightning".to_string(),
            if avoid_lightning { "1".to_string() } else { "0".to_string() },
        );
        a.fields.insert("pack:owner_delay".to_string(), format!("{owner_delay}"));
        for (item, count) in extra {
            a.fields.insert(format!("pack:extra:{item}"), format!("{count}"));
        }
    }
    game.schedule(pack, PACK_LIFETIME, "SUB_Remove");
    Some(pack)
}

/// `dropMissionPackBackpack` (missionpacks/backpacks.ts).
pub fn drop_mission_pack_backpack(game: &mut Q1EntityServices, player: u64, pack: &str) -> Option<u64> {
    // TS: a missing player state or body drops nothing.
    if game.entity(player).is_none() {
        return None;
    }
    let weapon = player_weapon_bp(game, player);
    let origin = game.entity(player).map(|e| e.origin).unwrap_or([0.0; 3]);
    let shells = inv_count_bp(game, player, "q1:ammo/shells");
    let nails = inv_count_bp(game, player, "q1:ammo/nails");
    let rockets = inv_count_bp(game, player, "q1:ammo/rockets");
    let cells = inv_count_bp(game, player, "q1:ammo/cells");
    if pack == "hipnotic" {
        if shells + nails + rockets + cells == 0 {
            return None;
        }
        let cells = if game.edition_rerelease && (weapon == "hipnotic:laser" || weapon == "hipnotic:mjolnir") {
            cells.max(15)
        } else {
            cells
        };
        drop_backpack_entity(
            game, origin, Some(&weapon), shells, nails, rockets, cells, &[], "rank", true, 0.0, None, None, "toss",
        )
    } else {
        let lava = inv_count_bp(game, player, "rogue:ammo/lava-nails");
        let multi = inv_count_bp(game, player, "rogue:ammo/multi-rockets");
        let plasma = inv_count_bp(game, player, "rogue:ammo/plasma");
        // Plasma is omitted from the early empty check (both editions).
        if shells + nails + rockets + cells + lava + multi == 0 {
            return None;
        }
        let base = rogue_base_weapon(&weapon).to_string();
        drop_backpack_entity(
            game,
            origin,
            Some(&base),
            shells,
            nails,
            rockets,
            cells,
            &[
                ("rogue:ammo/lava-nails", lava),
                ("rogue:ammo/multi-rockets", multi),
                ("rogue:ammo/plasma", plasma),
            ],
            "source-default",
            game.edition_rerelease,
            1.0,
            None,
            None,
            "toss",
        )
    }
}

struct TossAmmo {
    item: &'static str,
    amount: i32,
    selected: &'static [&'static str],
    owners: &'static [&'static str],
}

const TOSS_AMMO: &[TossAmmo] = &[
    TossAmmo { item: "q1:ammo/shells", amount: 20, selected: &["shotgun", "supershotgun"], owners: &["shotgun", "supershotgun"] },
    TossAmmo { item: "q1:ammo/nails", amount: 20, selected: &["nailgun", "supernailgun"], owners: &["nailgun", "supernailgun"] },
    TossAmmo { item: "rogue:ammo/lava-nails", amount: 20, selected: &["rogue:lava-nailgun", "rogue:lava-supernailgun"], owners: &["nailgun", "supernailgun"] },
    TossAmmo { item: "q1:ammo/rockets", amount: 10, selected: &["grenadelauncher", "rocketlauncher"], owners: &["grenadelauncher", "rocketlauncher"] },
    TossAmmo { item: "rogue:ammo/multi-rockets", amount: 10, selected: &["rogue:multi-grenade", "rogue:multi-rocket"], owners: &["grenadelauncher", "rocketlauncher"] },
    TossAmmo { item: "q1:ammo/cells", amount: 20, selected: &["lightning"], owners: &["lightning"] },
    TossAmmo { item: "rogue:ammo/plasma", amount: 10, selected: &["rogue:plasma"], owners: &["lightning"] },
];

/// `tossRogueBackpack` (rogue impulse 20).
pub fn toss_rogue_backpack(game: &mut Q1EntityServices, player: u64) -> Option<u64> {
    if teamplay_bp(game) < 1 || game.entity(player).is_none() {
        return None;
    }
    let weapon = player_weapon_bp(game, player);
    let ammo = weapon_ammo_bp(&weapon)?;
    if inv_count_bp(game, player, &ammo) <= 0 {
        return None;
    }
    let origin = game.entity(player).map(|e| e.origin).unwrap_or([0.0; 3]);
    let mut amounts: std::collections::HashMap<String, i32> = std::collections::HashMap::new();
    for rule in TOSS_AMMO {
        let take = |game: &mut Q1EntityServices, amounts: &mut std::collections::HashMap<String, i32>| {
            let count = rule.amount.min(inv_count_bp(game, player, rule.item));
            inv_consume_bp(game, player, rule.item, count);
            amounts.insert(rule.item.to_string(), count);
        };
        if rule.selected.contains(&weapon.as_str()) {
            let mut a = amounts.clone();
            take(game, &mut a);
            amounts = a;
        }
        if rule.owners.iter().all(|w| inv_count_bp(game, player, &weapon_item_bp(w)) == 0) {
            let mut a = amounts.clone();
            take(game, &mut a);
            amounts = a;
        }
    }
    if amounts.values().sum::<i32>() == 0 {
        let text = crate::q1_missionpack_messages::mission_message_text(
            !game.edition_rerelease,
            "$qc_no_ammo_available",
        );
        emit_bp(game, "message", &text, Some(player));
        return None;
    }
    let angles = game.entity(player).map(|e| e.angles).unwrap_or([0.0; 3]);
    let forward = crate::q1_addon_ctf_live::basis_q1(angles).forward;
    let aimed = crate::q1_live::aim_forward(game, player, forward);
    let launch_o = [origin[0], origin[1], origin[2] + 16.0];
    let launch_v = [aimed[0] * 500.0, aimed[1] * 500.0, aimed[2] * 500.0];
    let backpack = drop_backpack_entity(
        game,
        origin,
        None,
        *amounts.get("q1:ammo/shells").unwrap_or(&0),
        *amounts.get("q1:ammo/nails").unwrap_or(&0),
        *amounts.get("q1:ammo/rockets").unwrap_or(&0),
        *amounts.get("q1:ammo/cells").unwrap_or(&0),
        &[
            ("rogue:ammo/lava-nails", *amounts.get("rogue:ammo/lava-nails").unwrap_or(&0)),
            ("rogue:ammo/multi-rockets", *amounts.get("rogue:ammo/multi-rockets").unwrap_or(&0)),
            ("rogue:ammo/plasma", *amounts.get("rogue:ammo/plasma").unwrap_or(&0)),
        ],
        "source-default",
        game.edition_rerelease,
        1.0,
        Some(launch_o),
        Some(launch_v),
        "bounce",
    )?;
    if let Some(a) = game.entity_mut(backpack) {
        a.owner = Some(player);
    }
    Some(backpack)
}

#[derive(Clone, Copy)]
pub struct TossWeaponDef {
    pub weapon: &'static str,
    pub powered: Option<&'static str>,
    pub classname: &'static str,
    pub model: &'static str,
    pub name: &'static str,
}

pub const TOSS_WEAPONS: &[TossWeaponDef] = &[
    TossWeaponDef { weapon: "supershotgun", powered: None, classname: "weapon_supershotgun", model: "progs/g_shot.mdl", name: "$qc_double_shotgun" },
    TossWeaponDef { weapon: "nailgun", powered: Some("rogue:lava-nailgun"), classname: "weapon_nailgun", model: "progs/g_nail.mdl", name: "$qc_nailgun" },
    TossWeaponDef { weapon: "supernailgun", powered: Some("rogue:lava-supernailgun"), classname: "weapon_supernailgun", model: "progs/g_nail2.mdl", name: "$qc_super_nailgun" },
    TossWeaponDef { weapon: "grenadelauncher", powered: Some("rogue:multi-grenade"), classname: "weapon_grenadelauncher", model: "progs/g_rock.mdl", name: "$qc_grenade_launcher" },
    TossWeaponDef { weapon: "rocketlauncher", powered: Some("rogue:multi-rocket"), classname: "weapon_rocketlauncher", model: "progs/g_rock2.mdl", name: "$qc_rocket_launcher" },
    TossWeaponDef { weapon: "lightning", powered: Some("rogue:plasma"), classname: "weapon_lightning", model: "progs/g_light.mdl", name: "$qc_thunderbolt" },
];

pub fn toss_weapon_def(weapon: &str) -> Option<&'static TossWeaponDef> {
    TOSS_WEAPONS.iter().find(|d| d.weapon == weapon || d.powered == Some(weapon))
}

/// `tossRogueWeapon` (rogue impulse 21, deathmatch 1 only).
pub fn toss_rogue_weapon(game: &mut Q1EntityServices, player: u64) -> Option<u64> {
    if game.deathmatch != 1 || teamplay_bp(game) < 1 || game.entity(player).is_none() {
        return None;
    }
    let weapon = player_weapon_bp(game, player);
    let def = toss_weapon_def(&weapon)?.clone();
    let origin = game.entity(player).map(|e| e.origin).unwrap_or([0.0; 3]);
    let angles = game.entity(player).map(|e| e.angles).unwrap_or([0.0; 3]);
    let forward = crate::q1_addon_ctf_live::basis_q1(angles).forward;
    let aimed = crate::q1_live::aim_forward(game, player, forward);
    let item = game.create(def.classname, None, None);
    if let Some(a) = game.entity_mut(item) {
        a.owner = Some(player);
        a.model = def.model.to_string();
        a.movement = "bounce".to_string();
        a.solid = "trigger".to_string();
        a.movement_flags |= 256;
        a.touch = Some("rogue:tossed-weapon-touch".to_string());
        a.origin = [origin[0], origin[1], origin[2] + 16.0];
        a.velocity = [aimed[0] * 500.0, aimed[1] * 500.0, aimed[2] * 500.0];
        a.bounds_min = [-16.0, -16.0, 0.0];
        a.bounds_max = [16.0, 16.0, 56.0];
    }
    inv_consume_bp(game, player, &weapon_item_bp(def.weapon), 1);
    if let Some(powered) = def.powered {
        inv_consume_bp(game, player, &weapon_item_bp(powered), 1);
    }
    game.schedule(item, 120.0, "SUB_Remove");
    // Select the best remaining weapon (rank order).
    let best = crate::q1_selection::choose_best_live(game, player);
    crate::q1_selection::select_weapon_live(game, player, &best);
    Some(item)
}

/// Enable rogue combos after a toss pickup (powered grants).
pub fn enable_combos_live(game: &mut Q1EntityServices, player: u64) {
    for (base, powered, ammo, msg) in crate::q1_mp_player::COMBOS {
        if inv_count_bp(game, player, &weapon_item_bp(base)) > 0
            && inv_count_bp(game, player, &weapon_item_bp(powered)) == 0
            && inv_count_bp(game, player, ammo) > 0
        {
            inv_give_bp(game, player, &weapon_item_bp(powered), 1);
            let text = crate::q1_missionpack_messages::mission_message_text(!game.edition_rerelease, msg);
            emit_bp(game, "message", &text, Some(player));
        }
    }
}

/// `registerRogueTossCallbacks` (rogue:tossed-weapon-touch).
pub fn register_rogue_toss_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    if game.named.contains("rogue:tossed-weapon-touch") {
        return Ok(());
    }
    let mut handlers = Q1CallbackHandlers::none();
    handlers.touch = Some(Arc::new(|game, item, other, _n| {
        let classname = game.classname(item);
        let Some(def) = TOSS_WEAPONS.iter().find(|d| d.classname == classname) else {
            return Ok(());
        };
        // TS `runtime.player(other)` must resolve: non-players cannot take.
        if !game.host.is_player(other) {
            return Ok(());
        }
        let owner = game.entity(item).and_then(|e| e.owner);
        let next_think = game.entity(item).map(|e| e.next_think).unwrap_or(0.0);
        if Some(other) == owner && next_think - game.time > 119.0 {
            return Ok(());
        }
        // TS has no health gate here: only player/definition/owner checks.
        let (text, _) = crate::q1_missionpack_messages::mission_pickup_message(
            !game.edition_rerelease,
            def.name,
        );
        emit_bp(game, "message", &text, Some(other));
        emit_bp(game, "sound", "weapons/pkup.wav", Some(other));
        emit_bp(game, "pickup", "", Some(other));
        inv_give_bp(game, other, &weapon_item_bp(def.weapon), 1);
        let _ = game.remove(item);
        let cur = game.entity(other).map(|e| e.text("weapon")).unwrap_or_else(|| "shotgun".to_string());
        let take = game.deathmatch == 0
            || crate::q1_missionpack_live::missionpack_weapon_rank("rogue", def.weapon)
                < crate::q1_missionpack_live::missionpack_weapon_rank("rogue", &cur);
        if take {
            crate::q1_selection::select_weapon_live(game, other, def.weapon);
        }
        enable_combos_live(game, other);
        Ok(())
    }));
    game.named.register("rogue:tossed-weapon-touch", handlers)
}

/// Pack contents read back from the `pack:*` fields `drop_backpack_entity`
/// wrote (TS: the `q1Creatures(game).backpacks` entry).
struct BackpackPack {
    weapon: Option<String>,
    shells: i32,
    nails: i32,
    rockets: i32,
    cells: i32,
    extra: Vec<(String, i32)>,
    selection: String,
    avoid_lightning: bool,
    owner_delay: f64,
    owner: Option<u64>,
    next_think: f64,
}

fn backpack_contents_bp(game: &Q1EntityServices, pack: u64) -> Result<BackpackPack, String> {
    let Some(actor) = game.entity(pack) else {
        return Err("Missing source backpack contents".to_string());
    };
    if !actor.fields.contains_key("pack:weapon") {
        return Err("Missing source backpack contents".to_string());
    }
    let weapon_text = actor.text("pack:weapon");
    // Rogue extras keep the TS drop order; any other stored extra follows
    // sorted by item (the `pack:extra:*` field map is unordered).
    let mut extra: Vec<(String, i32)> = Vec::new();
    for item in ["rogue:ammo/lava-nails", "rogue:ammo/multi-rockets", "rogue:ammo/plasma"] {
        let key = format!("pack:extra:{item}");
        if actor.fields.contains_key(&key) {
            extra.push((item.to_string(), actor.number(&key) as i32));
        }
    }
    let mut rest: Vec<(String, i32)> = Vec::new();
    for key in actor.fields.keys() {
        let Some(item) = key.strip_prefix("pack:extra:") else {
            continue;
        };
        if extra.iter().any(|(known, _)| known.as_str() == item) {
            continue;
        }
        rest.push((item.to_string(), actor.number(key) as i32));
    }
    rest.sort_by(|a, b| a.0.cmp(&b.0));
    extra.extend(rest);
    let avoid_lightning = match actor.fields.get("pack:avoid_lightning").map(String::as_str) {
        Some("1") => true,
        Some(_) => false,
        None => game.edition_rerelease,
    };
    Ok(BackpackPack {
        weapon: if weapon_text.is_empty() { None } else { Some(weapon_text) },
        shells: actor.number("pack:shells") as i32,
        nails: actor.number("pack:nails") as i32,
        rockets: actor.number("pack:rockets") as i32,
        cells: actor.number("pack:cells") as i32,
        extra,
        selection: actor.text("pack:selection"),
        avoid_lightning,
        owner_delay: actor.number("pack:owner_delay"),
        owner: actor.owner,
        next_think: actor.next_think,
    })
}

/// Registered mission-pack pickup-rules pack (`q1:<pack>:pickups` world
/// field from `registerMissionPackPickupRules`), if any.
fn pickup_rules_pack_bp(game: &Q1EntityServices) -> Option<String> {
    let world = game.world_token?;
    let id = game.entity(world)?.text("pickup_rules");
    let pack = id.strip_prefix("q1:")?.strip_suffix(":pickups")?;
    Some(pack.to_string())
}

/// `backpackTouch` fallback rank: the six base power weapons in order,
/// everything else 7 (`pickupRules.weaponRank` overrides).
fn backpack_rank_bp(rules_pack: Option<&str>, weapon: &str) -> usize {
    if let Some(pack) = rules_pack {
        return crate::q1_missionpack_live::missionpack_weapon_rank(pack, weapon);
    }
    const ORDER: [&str; 6] = [
        "lightning",
        "rocketlauncher",
        "supernailgun",
        "grenadelauncher",
        "supershotgun",
        "nailgun",
    ];
    ORDER.iter().position(|w| *w == weapon).map(|i| i + 1).unwrap_or(7)
}

fn backpack_feedback_bp(game: &Q1EntityServices, pack: u64, other: u64, contents: &BackpackPack, new_weapon: bool) {
    let text = if game.edition_rerelease {
        // `Q1HostEvent` carries no message parts, so only the got-prefix
        // text goes out (parts kernel: `q1_projectiles::backpack_rerelease_parts`).
        PACK_GOT.to_string()
    } else {
        let extra: Vec<(&str, i64)> = contents
            .extra
            .iter()
            .map(|(item, count)| (item.as_str(), *count as i64))
            .collect();
        crate::q1_projectiles::backpack_classic(
            contents.weapon.as_deref(),
            new_weapon,
            contents.shells as i64,
            contents.nails as i64,
            contents.rockets as i64,
            contents.cells as i64,
            &extra,
        )
    };
    emit_bp(game, "message", &text, Some(other));
    emit_bp(game, "sound", PACK_SOUND, Some(other));
    emit_bp(game, "effect", "pickup", Some(pack));
}

/// `backpackTouch` (base/projectiles.ts), direct-grant branch. The TS
/// `pickupAdmission` cargo branch has no seam on `Q1EntityServices` yet;
/// its selection kernels (`backpack_always` / `backpack_underwater` /
/// `backpack_pickup_selection`) already live in `q1_projectiles`.
pub fn backpack_touch_live(game: &mut Q1EntityServices, pack: u64, other: u64) -> Result<(), String> {
    let contents = backpack_contents_bp(game, pack)?;
    if game.entity(other).is_none() || !game.host.is_player(other) || game.health(other) <= 0.0 || !game.is_live(pack) {
        return Ok(());
    }
    if contents.owner == Some(other)
        && crate::q1_projectiles::backpack_owner_blocked(contents.next_think, game.time, contents.owner_delay)
    {
        return Ok(());
    }
    let weapon = contents.weapon.as_deref();
    let new_weapon = match weapon {
        Some(weapon) => inv_count_bp(game, other, &weapon_item_bp(weapon)) == 0,
        None => false,
    };
    let had_weapon = match weapon {
        Some(weapon) => inv_count_bp(game, other, &weapon_item_bp(weapon)) > 0,
        None => true,
    };
    for (item, count) in [
        ("q1:ammo/shells", contents.shells),
        ("q1:ammo/nails", contents.nails),
        ("q1:ammo/rockets", contents.rockets),
        ("q1:ammo/cells", contents.cells),
    ] {
        inv_give_bp(game, other, item, count);
    }
    for (item, count) in &contents.extra {
        inv_give_bp(game, other, item, *count);
    }
    if let Some(weapon) = weapon {
        let item = weapon_item_bp(weapon);
        inv_give_bp(game, other, &item, 1);
    }
    let current = player_weapon_bp(game, other);
    let selected = weapon.map(str::to_string).unwrap_or_else(|| current.clone());
    let rules_pack = pickup_rules_pack_bp(game);
    if let Some(pack_name) = rules_pack.as_deref() {
        // TS calls `weaponGranted` here and discards its result.
        let _ = crate::q1_missionpack_live::missionpack_weapon_granted(game, pack_name, other, &selected);
    }
    backpack_feedback_bp(game, pack, other, &contents, new_weapon);
    let mode_text = game.entity(other).map(|e| e.text("autoSwitch")).unwrap_or_default();
    let mode: &str = if mode_text.is_empty() { "always" } else { &mode_text };
    let auto_switch = match rules_pack.as_deref() {
        Some(pack_name) => {
            let attack_held = game.entity(other).map(|e| e.text("rogue.attackHeld") == "1").unwrap_or(false);
            crate::q1_missionpack_live::missionpack_auto_switch(game, pack_name, &current, attack_held, mode, had_weapon)
        }
        None => !game.edition_rerelease || crate::q1_pickups2::auto_switch(mode, had_weapon),
    };
    if auto_switch {
        let always = contents.selection != "rank" && !game.edition_rerelease && game.deathmatch == 0;
        let water_level = game.entity(other).map(|e| e.water_level).unwrap_or(0);
        let better = backpack_rank_bp(rules_pack.as_deref(), &selected)
            < backpack_rank_bp(rules_pack.as_deref(), &current)
            && !(contents.avoid_lightning && water_level != 0 && selected == "lightning");
        if always || better {
            crate::q1_selection::select_weapon_live(game, other, &selected);
        }
    }
    game.remove(pack)
}

/// `registerProjectileCallbacks` backpack entry (`base:backpack_touch`).
/// `q1_base_live::register_projectile_callbacks` still installs a no-op
/// stub under this name; whichever registration runs first wins.
pub fn register_backpack_touch_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    if game.named.contains("base:backpack_touch") {
        return Ok(());
    }
    let mut handlers = Q1CallbackHandlers::none();
    handlers.touch = Some(Arc::new(|game, pack, other, _n| backpack_touch_live(game, pack, other)));
    game.named.register("base:backpack_touch", handlers)
}

#[cfg(test)]
mod q1_backpack_tests {
    use super::*;

    #[test]
    fn floors() {
        assert_eq!(PACK_LIFETIME, 120.0);
        assert_eq!(PACK_FLAG, 256);
        assert_eq!(PACK_MODEL, "progs/backpack.mdl");
        assert_eq!(ammo_floor("shotgun"), 5);
        assert_eq!(ammo_floor("supershotgun"), 5);
        assert_eq!(ammo_floor("nailgun"), 20);
        assert_eq!(ammo_floor("supernailgun"), 20);
        assert_eq!(ammo_floor("rocketlauncher"), 5);
        assert_eq!(ammo_floor("grenadelauncher"), 5);
        assert_eq!(ammo_floor("lightning"), 15);
        assert_eq!(ammo_floor("axe"), 0);
        assert_eq!(PACK_LAUNCH_Z, 300.0);
        assert_eq!(PACK_BOUNDS, [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0]);
    }

    #[test]
    fn launch() {
        assert_eq!(PACK_GOT, "$qc_backpack_got");
        assert_eq!(PACK_SOUND, "weapons/lock4.wav");
        assert_eq!(launch_xy(0.0), -100.0);
        assert_eq!(launch_xy(0.5), 0.0);
        assert_eq!(launch_xy(1.0), 100.0);
        assert_eq!(backpack_weapon_name("nailgun"), Some("Nailgun"));
        assert_eq!(rogue_base_weapon("rogue:plasma"), "lightning");
        assert_eq!(
            backpack_classic_text(Some("shotgun"), 5, 0, 0, 0),
            "You get the Shotgun, 5 shells"
        );
    }
}

#[cfg(test)]
mod q1_backpack_live_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Arc;

    struct Host {
        health: f64,
    }
    impl Q1FoundationHost for Host {
        fn is_player(&self, _token: u64) -> bool {
            true
        }
        fn health_of(&self, _token: u64) -> f64 {
            self.health
        }
        fn random(&self) -> f64 {
            0.5
        }
    }

    fn grant(game: &mut Q1EntityServices, player: u64, item: &str, count: i32) {
        if let Some(a) = game.entity_mut(player) {
            a.fields.insert(format!("inv:{item}"), format!("{count}"));
        }
    }

    #[test]
    fn mission_drop_and_register() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(Host { health: 100.0 });
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        game.entity_mut(world).unwrap().fields.insert("teamplay".to_string(), "1".to_string());
        let player = game.create("player", None, None);
        game.entity_mut(player).unwrap().fields.insert("weapon".to_string(), "nailgun".to_string());
        grant(&mut game, player, "q1:ammo/shells", 10);
        let pack = drop_mission_pack_backpack(&mut game, player, "hipnotic").expect("backpack");
        assert_eq!(game.classname(pack), "item_backpack");
        assert_eq!(game.entity(pack).unwrap().text("pack:weapon"), "nailgun");
        assert_eq!(game.entity(pack).unwrap().text("pack:shells"), "10");
        // Empty rogue drop (plasma excluded from gate) is None.
        let rogue = game.create("player", None, None);
        game.entity_mut(rogue).unwrap().fields.insert("weapon".to_string(), "rogue:plasma".to_string());
        grant(&mut game, rogue, "rogue:ammo/plasma", 10);
        assert!(drop_mission_pack_backpack(&mut game, rogue, "rogue").is_none());
        grant(&mut game, rogue, "rogue:ammo/lava-nails", 5);
        let rogue_pack = drop_mission_pack_backpack(&mut game, rogue, "rogue").expect("rogue backpack");
        assert_eq!(game.entity(rogue_pack).unwrap().text("pack:weapon"), "lightning");
        register_rogue_toss_callbacks(&mut game).unwrap();
        assert!(game.named.contains("rogue:tossed-weapon-touch"));
        // Toss gate: teamplay 1, nailgun + nails.
        grant(&mut game, player, "q1:ammo/nails", 20);
        grant(&mut game, player, "q1:weapon/nailgun", 1);
        let tossed = toss_rogue_backpack(&mut game, player).expect("toss backpack");
        assert_eq!(game.entity(tossed).unwrap().owner, Some(player));
        assert_eq!(crate::q1_spawns2::inv_count(&game, player, "q1:ammo/nails"), 0);
        // Toss weapon needs deathmatch 1.
        game.deathmatch = 0;
        assert!(toss_rogue_weapon(&mut game, player).is_none());
        game.deathmatch = 1;
        grant(&mut game, player, "q1:weapon/rogue:lava-nailgun", 1);
        let item = toss_rogue_weapon(&mut game, player).expect("toss weapon");
        assert_eq!(game.classname(item), "weapon_nailgun");
        assert_eq!(crate::q1_spawns2::inv_count(&game, player, "q1:weapon/nailgun"), 0);
    }
}
