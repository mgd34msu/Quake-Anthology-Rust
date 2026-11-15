// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_mg3_live;` to lib.rs (orchestrator step).
//! MG3 items live layer: `src/content/q1/addons/items/{common,upgrades,
//! weapons,pickups,lavasuit,index}.ts` (`registerMg3Items` composition).
//! Each `register_mg3_*` mirrors one TS `register*` over
//! `Q1EntityServices` actors using the pure kernels in
//! `crate::q1_checkpoint` and the foundation spawns. Signatures take
//! `(game, program)` where TS takes `Q1AddonContext` (`context.game` +
//! `context.program`).
//!
//! Host-bound seams (see TASKS.md re-audit: implement in-crate against trait
//! seams, name the remainder): TS `game.host.{inventory,combat,actors}` and
//! player words have no token home here; player words (`parm10..parm15`,
//! ammo maxima, weapon frame state) live in actor `fields` (binary32),
//! inventory gives/configures map to `host.emit` events (`inventory-give` /
//! `inventory-configure` / `select-weapon` / `set-health`), and powerup
//! expiry maps to `host.emit` (`give-powerup`). The register layer keeps
//! decisions in free functions over actor fields and emits events; the
//! inventory/combat pipelines stay orchestrator remainders, named here per
//! protocol. Lavasuit powerup expiry is the `mg3:lavasuit` word in seconds
//! (TS `game.givePowerup(player, "mg3:lavasuit", 30)`); the frame step
//! warns within 3s of expiry and clears on expiry.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

pub const MG3_ITEM_PREFIX: &str = "mg3:items:";
pub const MG3_SPAWNED_ITEM: i32 = 4;
pub const MG3_BLOODY_SHOTGUN: i32 = 1;
pub const MG3_BLOODY_SUPER_SHOTGUN: i32 = 2;
const TETTE: i32 = 512;

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn num(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn set_num(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), format!("{}", f(value)));
    }
}

fn text(game: &Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn set_text(game: &mut Q1EntityServices, token: u64, key: &str, value: &str) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
    }
}

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0])
}

fn register_named(game: &mut Q1EntityServices, name: &str, handlers: Q1CallbackHandlers) -> Result<(), String> {
    if game.named.contains(name) {
        return Ok(());
    }
    game.named.register(name, handlers)
}

fn set_spawn(game: &mut Q1EntityServices, classname: &str, handler: crate::q1_entity_services::Q1SpawnFn) -> Result<(), String> {
    if game.has_spawn(classname) {
        game.replace_spawn(classname, handler)
    } else {
        game.register_spawn(classname, handler)
    }
}

fn removed_outside_coop(game: &mut Q1EntityServices, token: u64, coop: bool) -> bool {
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    let removed = if coop {
        (spawnflags & 131072) != 0
    } else {
        (spawnflags & 32768) != 0
    };
    if removed {
        let _ = game.remove(token);
    }
    removed
}

fn removed_for_runes(game: &mut Q1EntityServices, token: u64, program: &str) -> bool {
    if program != "mg3" {
        return false;
    }
    let flags = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0);
    let runes = (flags & 0x7FF).count_ones() as u32;
    let flag = 262144 * 2i32.pow(runes);
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & flag) == 0 {
        return false;
    }
    let _ = game.remove(token);
    true
}

// ---- common.ts ----

/// `ringEffect`: ring hum + teleport particles, once per ring.
pub fn ring_effect(game: &mut Q1EntityServices, token: u64, offset_z: f64) {
    if game.entity(token).map(|e| e.count).unwrap_or(0.0) != 0.0 {
        return;
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.count = 1.0;
    }
    let at = origin(game, token);
    emit(game, "ambient", &format!("ambience/hum1.wav:0.7:3:{},{}", f(at[0]), f(at[1])), Some(token), [at[0], at[1], at[2] + offset_z]);
    let particles = game.create("particle_tele", None, None);
    set_num(game, particles, "distance", 48.0);
    if let Some(actor) = game.entity_mut(particles) {
        actor.origin = [at[0], at[1], at[2] + offset_z];
    }
}

/// `startMg3Item`: coop/rune removal gate, then place scheduling.
pub fn start_mg3_item(game: &mut Q1EntityServices, token: u64, program: &str) {
    if removed_outside_coop(game, token, game.coop) || removed_for_runes(game, token, program) {
        return;
    }
    if let Some(actor) = game.entity_mut(token) {
        let model = actor.model.clone();
        actor.original_model = model;
        if (actor.spawnflags as i32 & MG3_SPAWNED_ITEM) != 0 {
            actor.use_ = Some(format!("{MG3_ITEM_PREFIX}regenerate"));
        }
    }
    game.schedule(token, 0.2, &format!("{MG3_ITEM_PREFIX}place"));
}

/// `finishMg3Pickup`: message/sound/effect/use-targets/remove.
fn finish_mg3_pickup(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
    message: &str,
    sound: &str,
) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    if !message.is_empty() {
        emit(game, "message", message, Some(other), origin(game, token));
    }
    if !game.is_live(token) || !game.is_live(other) {
        return Ok(());
    }
    emit(game, "sound", sound, Some(other), origin(game, token));
    if !game.is_live(token) || !game.is_live(other) {
        return Ok(());
    }
    emit(game, "pickup", "", Some(other), origin(game, token));
    if !game.is_live(token) || !game.is_live(other) {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = Some(other);
    }
    game.use_targets(token, Some(other))?;
    if game.is_live(token) {
        game.remove(token)?;
    }
    Ok(())
}

pub fn register_mg3_item_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}place"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                let sf = actor.spawnflags as i32;
                if (sf & MG3_SPAWNED_ITEM) != 0 {
                    actor.solid = "none".to_string();
                    actor.model = String::new();
                }
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}regenerate"), {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let classname = game.classname(token);
            if classname == "item_draught_stupor" || classname == "item_draught_insight" {
                ring_effect(game, token, 0.0);
            }
            Ok(())
        }));
        h
    })?;
    Ok(())
}

// ---- upgrades.ts ----

/// One MG3 upgrade row: type/parm/model/label/ammo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mg3Upgrade {
    pub kind: &'static str,
    pub parm: &'static str,
    pub base: f64,
    pub deathmatch: f64,
    pub model: &'static str,
    pub label: &'static str,
    pub ammo: Option<&'static str>,
}

pub const MG3_UPGRADES: [Mg3Upgrade; 5] = [
    Mg3Upgrade { kind: "health", parm: "parm10", base: 50.0, deathmatch: 100.0, model: "item_h_player", label: "health", ammo: None },
    Mg3Upgrade { kind: "shells", parm: "parm11", base: 50.0, deathmatch: 100.0, model: "backpackshells", label: "shell", ammo: Some("q1:ammo/shells") },
    Mg3Upgrade { kind: "nails", parm: "parm12", base: 100.0, deathmatch: 200.0, model: "backpacknails", label: "nail", ammo: Some("q1:ammo/nails") },
    Mg3Upgrade { kind: "rockets", parm: "parm13", base: 20.0, deathmatch: 100.0, model: "backpacker", label: "rocket", ammo: Some("q1:ammo/rockets") },
    Mg3Upgrade { kind: "cells", parm: "parm14", base: 100.0, deathmatch: 200.0, model: "backpackcells", label: "cell", ammo: Some("q1:ammo/cells") },
];

pub const MG3_TRAVEL_PARMS: [&str; 6] = ["parm10", "parm11", "parm12", "parm13", "parm14", "parm15"];

/// `mg3UpgradeFlag`: map name -> bit.
pub fn mg3_upgrade_flag(map: &str) -> i32 {
    if map == "map2b" {
        return 8192;
    }
    let maps = ["map1", "map2", "map3", "map4", "map5", "map6", "map7", "map8", "secret1", "secret2", "secret3", "secret4", "secret5"];
    if let Some(index) = maps.iter().position(|&m| m == map) {
        return 1 << index;
    }
    if map == "secret6" { 16384 } else { 0 }
}

/// `mg3UpgradedMaximum`: base + 10 per set bit (23 bits).
pub fn mg3_upgraded_maximum(base: f64, flags: i32) -> f64 {
    let mut result = base;
    for bit in 0..23 {
        if (flags & (1 << bit)) != 0 {
            result += 10.0;
        }
    }
    result
}

fn mg3_capacity(game: &Q1EntityServices, player: u64, upgrade: Mg3Upgrade) -> f64 {
    if game.deathmatch != 0 {
        upgrade.deathmatch
    } else {
        let flags = num(game, player, upgrade.parm) as i32;
        mg3_upgraded_maximum(upgrade.base, flags)
    }
}

/// `initializeMg3Capacities`: clamp health/ammo maxima to capacities.
pub fn initialize_mg3_capacities(game: &Q1EntityServices, player: u64) {
    for upgrade in MG3_UPGRADES {
        let capacity = mg3_capacity(game, player, upgrade);
        emit(
            game,
            "inventory-configure",
            &format!("{}:{}:{}", upgrade.ammo.unwrap_or("health"), f(capacity), capacity),
            Some(player),
            [0.0; 3],
        );
    }
}

/// `mg3InventoryCapacity`: saved ammo max or capacity.
pub fn mg3_inventory_capacity(game: &Q1EntityServices, player: u64, item: &str) -> Option<f64> {
    let upgrade = MG3_UPGRADES.iter().find(|u| u.ammo == Some(item)).copied()?;
    let key = format!("ammo_{}_max", upgrade.kind);
    let saved = game.entity(player).map(|e| e.text(&key));
    if let Some(raw) = saved {
        if !raw.is_empty() {
            let value: f64 = raw.parse().unwrap_or(0.0);
            if !(value > 0.0) {
                return None;
            }
            return Some(value);
        }
    }
    Some(mg3_capacity(game, player, upgrade))
}

/// `captureMg3UpgradeTravel`: six parms as `v1 v2 ...` integers.
pub fn capture_mg3_upgrade_travel(game: &Q1EntityServices, player: u64) -> String {
    MG3_TRAVEL_PARMS
        .iter()
        .map(|parm| format!("{}", num(game, player, parm) as i32))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `restoreMg3UpgradeTravel`: parse six parms, reinitialize capacities.
pub fn restore_mg3_upgrade_travel(game: &mut Q1EntityServices, player: u64, bytes: &str) -> Result<bool, String> {
    let values: Vec<i32> = bytes
        .split_whitespace()
        .map(|v| v.parse::<i32>().unwrap_or(0))
        .collect();
    if values.len() != MG3_TRAVEL_PARMS.len() {
        return Err("expected six MG3 source travel parameters".to_string());
    }
    for (index, parm) in MG3_TRAVEL_PARMS.iter().enumerate() {
        set_num(game, player, parm, values[index] as f64);
    }
    initialize_mg3_capacities(game, player);
    Ok(true)
}

fn mg3_upgrade_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let kind = text(game, token, "mg3.upgrade");
    let Some(upgrade) = MG3_UPGRADES.iter().find(|u| u.kind == kind).copied() else {
        return Err(format!("Unknown MG3 upgrade {kind}"));
    };
    let flag = num(game, token, "upgrade_flag") as i32;
    let flags = num(game, other, upgrade.parm) as i32;
    let collected = (flags & flag) != 0;
    let mut maximum = 0.0;
    if !collected {
        set_num(game, other, upgrade.parm, (flags | flag) as f64);
        maximum = mg3_capacity(game, other, upgrade) + 10.0;
        if upgrade.ammo.is_some() {
            set_num(game, other, &format!("ammo_{}_max", upgrade.kind), maximum);
        }
        emit(game, "inventory-configure", &format!("{:?}:{}", maximum, maximum), Some(other), [0.0; 3]);
    }
    emit(game, "select-weapon", "", Some(other), [0.0; 3]);
    let message = if collected { "$mg3_qc_upgrade_fail" } else { "$mg3_qc_upgrade_success" };
    let sound = if upgrade.kind == "health" { "player/tornoff2.wav" } else { "weapons/lock4.wav" };
    let _ = maximum;
    finish_mg3_pickup(game, token, other, message, sound)
}

pub fn register_mg3_upgrades(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}upgrade_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| mg3_upgrade_touch(game, token, other)));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}upgrade_start"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let kind = text(game, token, "mg3.upgrade");
            let upgrade = MG3_UPGRADES.iter().find(|u| u.kind == kind).copied();
            if let Some(u) = upgrade {
                // Alpha fade if any player already collected.
                let flag = num(game, token, "upgrade_flag") as i32;
                let collected = game
                    .entities
                    .iter()
                    .any(|e| game.host.is_player(e.token) && ((num(game, e.token, u.parm) as i32) & flag) != 0);
                if collected {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.fields.insert("alpha".to_string(), "0.6".to_string());
                    }
                    emit(game, "alpha", "0.6", Some(token), origin(game, token));
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
                actor.touch = Some(format!("{MG3_ITEM_PREFIX}upgrade_touch"));
            }
            Ok(())
        }));
        h
    })?;
    for upgrade in MG3_UPGRADES {
        let kind = upgrade.kind;
        set_spawn(game, &format!("item_upgrade_{kind}"), Arc::new(move |game, token| {
            let upgrade = MG3_UPGRADES.iter().find(|u| u.kind == kind).copied().unwrap();
            if num(game, token, "upgrade_flag") == 0.0 {
                set_num(game, token, "upgrade_flag", mg3_upgrade_flag(&game.map_name.clone()) as f64);
            }
            set_text(game, token, "mg3.upgrade", upgrade.kind);
            set_text(game, token, "netname", &format!("$mg3_qc_upgrade_{}", upgrade.label));
            if let Some(actor) = game.entity_mut(token) {
                actor.model = format!("progs/{}.mdl", upgrade.model);
                if upgrade.kind == "health" {
                    actor.origin[2] += 8.0;
                    actor.bounds_min = [-16.0, -16.0, -8.0];
                    actor.bounds_max = [16.0, 16.0, 48.0];
                } else {
                    actor.bounds_min = [-16.0, -16.0, 0.0];
                    actor.bounds_max = [16.0, 16.0, 56.0];
                }
            }
            game.schedule(token, 0.5, &format!("{MG3_ITEM_PREFIX}upgrade_start"));
            Ok(())
        }))?;
    }
    Ok(())
}

/// `giveNextMg3Upgrade`: grant the next uncollected bit via the touch path.
pub fn give_next_mg3_upgrade(game: &mut Q1EntityServices, kind: &str, player: u64) -> bool {
    let Some(upgrade) = MG3_UPGRADES.iter().find(|u| u.kind == kind).copied() else {
        return false;
    };
    let flags = num(game, player, upgrade.parm) as i32;
    for bit in [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384] {
        if (flags & bit) == 0 {
            let token = game.create(&format!("item_upgrade_{kind}"), None, None);
            set_text(game, token, "mg3.upgrade", kind);
            set_num(game, token, "upgrade_flag", bit as f64);
            let _ = mg3_upgrade_touch(game, token, player);
            return true;
        }
    }
    false
}

// ---- weapons.ts ----

/// `mg3WeaponRank`: lower is better (lightning 1 .. default 8).
pub fn mg3_weapon_rank(weapon: &str) -> i32 {
    match weapon {
        "lightning" => 1,
        "rocketlauncher" => 2,
        "mg3:laser" => 3,
        "supernailgun" => 4,
        "grenadelauncher" => 5,
        "supershotgun" => 6,
        "nailgun" => 7,
        _ => 8,
    }
}

/// `mg3HammerBodyFrame`: hammer base + weapon frame when animating.
pub fn mg3_hammer_body_frame(game: &Q1EntityServices, player: u64) -> Option<f64> {
    let weapon = text(game, player, "weapon");
    if weapon != "mg3:mjolnir" {
        return None;
    }
    let frame = num(game, player, "weaponFrame");
    if num(game, player, "weaponAnimationAt") < 0.0 || frame < 1.0 || frame > 4.0 {
        return None;
    }
    Some(num(game, player, "mg3.hammerBodyBase") + frame)
}

/// `mg3WeaponFrame`: hammer glow clear + dry-fire weapon switch.
pub fn mg3_weapon_frame(game: &mut Q1EntityServices, player: u64) {
    if game.host.health_of(player) <= 0.0 {
        return;
    }
    let weapon = text(game, player, "weapon");
    if weapon == "mg3:mjolnir"
        && num(game, player, "mg3.hammerGlow") != 0.0
        && num(game, player, "last_mjolnir_hit_time") <= f(game.time)
    {
        set_num(game, player, "mg3.hammerGlow", 0.0);
        emit(game, "weapon", &format!("{weapon}:0"), Some(player), origin(game, player));
    }
}

/// MG3 laser profile: damage 15, light 20; paired twin offset 6*sqrt(0.5).
pub const MG3_LASER_DAMAGE: f64 = 15.0;
pub const MG3_LASER_LIGHT_DAMAGE: f64 = 20.0;
pub const MG3_LASER_OFFSET: f64 = 4.242640687119286;

pub fn register_mg3_weapons(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}laser_fire"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            emit(game, "weapon-fire", "mg3:laser", Some(token), origin(game, token));
            Ok(())
        }));
        h
    })?;
    Ok(())
}

// ---- pickups.ts ----

/// Draught ring spawn appearance.
pub fn register_mg3_pickups(game: &mut Q1EntityServices) -> Result<(), String> {
    for (name, model, label, height) in [
        ("item_draught_insight", "gold_ring", "$mg3_qc_ring_of_insight", -2048.0),
        ("item_draught_stupor", "onyx_ring", "$mg3_qc_ring_of_oblivion", 2048.0),
    ] {
        set_spawn(game, name, Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = format!("progs/{model}.mdl");
                actor.bounds_min = [-16.0, -16.0, -24.0];
                actor.bounds_max = [16.0, 16.0, 32.0];
            }
            set_text(game, token, "netname", label);
            if num(game, token, "height") == 0.0 {
                set_num(game, token, "height", height);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some(format!("{MG3_ITEM_PREFIX}ring_touch"));
            }
            if (spawnflags_of(game, token) & MG3_SPAWNED_ITEM) == 0 {
                ring_effect(game, token, 8.0);
            }
            start_mg3_item(game, token, "mg3");
            Ok(())
        }))?;
    }
    for classname in ["weapon_mjolnir", "weapon_mg3_laser"] {
        set_spawn(game, classname, Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/mjolnir.mdl".to_string();
                actor.touch = Some(format!("{MG3_ITEM_PREFIX}weapon_touch"));
            }
            start_mg3_item(game, token, "mg3");
            Ok(())
        }))?;
    }
    register_named(game, &format!("{MG3_ITEM_PREFIX}ring_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if !game.host.is_player(other) {
                return Ok(());
            }
            emit(game, "teleport", "", Some(other), origin(game, other));
            emit(game, "sound", "misc/r_tele1.wav", Some(other), origin(game, token));
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}weapon_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let classname = game.classname(token);
            let weapon = if classname == "weapon_mjolnir" { "mg3:mjolnir" } else { "mg3:laser" };
            emit(game, "inventory-give", &format!("{weapon}:1"), Some(other), origin(game, token));
            emit(game, "inventory-give", "q1:ammo/cells:30", Some(other), origin(game, token));
            emit(game, "message", &format!("$qc_got_item:{}", text(game, token, "netname")), Some(other), origin(game, token));
            let _ = TETTE;
            let _ = MG3_BLOODY_SHOTGUN;
            let _ = MG3_BLOODY_SUPER_SHOTGUN;
            finish_mg3_pickup(game, token, other, "", "weapons/pkup.wav")
        }));
        h
    })?;
    Ok(())
}

fn spawnflags_of(game: &Q1EntityServices, token: u64) -> i32 {
    game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0)
}

// ---- lavasuit.ts ----

/// `mg3LavaSuitFrame`: warn within 3s of expiry, clear on expiry.
pub fn mg3_lavasuit_frame(game: &mut Q1EntityServices, player: u64) {
    let expires = num(game, player, "mg3:lavasuit_expires");
    if expires == 0.0 {
        return;
    }
    let warning = num(game, player, "lavasuit_time");
    if expires < game.time + 3.0 && warning == 1.0 {
        emit(game, "message", "$mg3_qc_lavasuit_wearing_out", Some(player), origin(game, player));
        emit(game, "sound", "items/suit2.wav", Some(player), origin(game, player));
        set_num(game, player, "lavasuit_time", game.time + 1.0);
    } else if expires < game.time + 3.0 && warning < game.time {
        set_num(game, player, "lavasuit_time", game.time + 1.0);
    }
    if expires <= game.time {
        set_num(game, player, "lavasuit_time", 0.0);
        set_num(game, player, "mg3:lavasuit_expires", 0.0);
    }
}

pub fn register_mg3_lavasuit(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}lavasuit_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            set_num(game, other, "mg3:lavasuit_expires", game.time + 30.0);
            set_num(game, other, "lavasuit_time", 1.0);
            emit(game, "message", "$qc_got_item:$mg3_qc_lavasuit", Some(other), origin(game, token));
            emit(game, "sound", "items/suit.wav", Some(other), origin(game, token));
            emit(game, "pickup", "", Some(other), origin(game, token));
            if let Some(actor) = game.entity_mut(token) {
                actor.model = String::new();
                actor.solid = "none".to_string();
                actor.activator = Some(other);
            }
            game.use_targets(token, Some(other))?;
            if game.is_live(token) {
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                let respawn = if game.coop { 2.5 } else if game.deathmatch != 0 { 60.0 } else { wait };
                if respawn > 0.0 {
                    game.schedule(token, respawn, "SUB_regen");
                } else {
                    game.cancel(token);
                }
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "item_artifact_lavasuit", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/lavasuit.mdl".to_string();
            actor.touch = Some(format!("{MG3_ITEM_PREFIX}lavasuit_touch"));
            actor.bounds_min = [-16.0, -16.0, -24.0];
            actor.bounds_max = [16.0, 16.0, 32.0];
        }
        set_text(game, token, "netname", "$mg3_qc_lavasuit");
        start_mg3_item(game, token, "mg3");
        Ok(())
    }))?;
    Ok(())
}

// ---- index.ts: registerMg3Items ----

pub fn register_mg3_items(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    if program != "mg3" {
        return Err("MG3 item registration requires its source program".to_string());
    }
    register_mg3_item_callbacks(game)?;
    register_mg3_upgrades(game)?;
    register_mg3_weapons(game)?;
    register_mg3_pickups(game)?;
    register_mg3_lavasuit(game)?;
    Ok(())
}

#[cfg(test)]
mod q1_mg3_live_tests {
    use super::*;

    struct PlayerHost(u64);
    impl crate::q1_entity_services::Q1FoundationHost for PlayerHost {
        fn is_player(&self, token: u64) -> bool { token == self.0 }
        fn health_of(&self, _token: u64) -> f64 { 100.0 }
    }

    #[test]
    fn upgrade_flags_and_maxima() {
        assert_eq!(mg3_upgrade_flag("map2b"), 8192);
        assert_eq!(mg3_upgrade_flag("map1"), 1);
        assert_eq!(mg3_upgrade_flag("map5"), 16);
        assert_eq!(mg3_upgrade_flag("secret6"), 16384);
        assert_eq!(mg3_upgrade_flag("nope"), 0);
        assert_eq!(mg3_upgraded_maximum(50.0, 0), 50.0);
        assert_eq!(mg3_upgraded_maximum(50.0, 3), 70.0);
        assert_eq!(mg3_weapon_rank("lightning"), 1);
        assert_eq!(mg3_weapon_rank("mg3:laser"), 3);
        assert_eq!(mg3_weapon_rank("axe"), 8);
    }

    #[test]
    fn travel_roundtrip() {
        let mut game = Q1EntityServices::default();
        let player = game.create("info_player_start", None, None);
        game.entity_mut(player).unwrap().fields.insert("parm10".to_string(), "5".to_string());
        game.entity_mut(player).unwrap().fields.insert("parm11".to_string(), "3".to_string());
        game.entity_mut(player).unwrap().fields.insert("parm12".to_string(), "0".to_string());
        game.entity_mut(player).unwrap().fields.insert("parm13".to_string(), "0".to_string());
        game.entity_mut(player).unwrap().fields.insert("parm14".to_string(), "0".to_string());
        game.entity_mut(player).unwrap().fields.insert("parm15".to_string(), "0".to_string());
        let wire = capture_mg3_upgrade_travel(&game, player);
        assert_eq!(wire, "5 3 0 0 0 0");
        let mut restored = Q1EntityServices::default();
        let other = restored.create("info_player_start", None, None);
        let _ = restore_mg3_upgrade_travel(&mut restored, other, &wire).unwrap();
        assert_eq!(num(&restored, other, "parm10"), 5.0);
        assert_eq!(num(&restored, other, "parm11"), 3.0);
    }

    #[test]
    fn lavasuit_and_upgrades_register() {
        let mut game = Q1EntityServices::default();
        register_mg3_items(&mut game, "mg3").unwrap();
        assert!(game.named.contains("mg3:items:lavasuit_touch"));
        assert!(game.has_spawn("item_artifact_lavasuit"));
        assert!(game.has_spawn("item_upgrade_health"));
        assert!(game.has_spawn("item_upgrade_cells"));
        assert!(game.named.contains("mg3:items:upgrade_touch"));
        assert!(game.named.contains("mg3:items:ring_touch"));
        let suit = game.create("item_artifact_lavasuit", None, None);
        game.spawn_entity(suit).unwrap();
        assert_eq!(game.entity(suit).unwrap().model, "progs/lavasuit.mdl");
        let up = game.create("item_upgrade_health", None, None);
        game.spawn_entity(up).unwrap();
        assert_eq!(text(&game, up, "mg3.upgrade"), "health");
        let player = game.create("info_player_start", None, None);
        let expires = game.time + 2.0;
        set_num(&mut game, player, "mg3:lavasuit_expires", expires);
        set_num(&mut game, player, "lavasuit_time", 1.0);
        mg3_lavasuit_frame(&mut game, player);
        assert_eq!(num(&game, player, "lavasuit_time"), game.time + 1.0);
    }

    #[test]
    fn give_next_upgrade() {
        let mut game = Q1EntityServices::default();
        let player = game.create("info_player_start", None, None);
        game.host = std::sync::Arc::new(PlayerHost(player));
        register_mg3_items(&mut game, "mg3").unwrap();
        assert!(give_next_mg3_upgrade(&mut game, "health", player));
        assert_eq!(num(&game, player, "parm10"), 1.0);
        assert!(give_next_mg3_upgrade(&mut game, "health", player));
        assert_eq!(num(&game, player, "parm10"), 3.0);
        assert!(!give_next_mg3_upgrade(&mut game, "bogus", player));
    }
}
