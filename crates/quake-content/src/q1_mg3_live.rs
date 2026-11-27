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
        actor
            .fields
            .insert(key.to_string(), format!("{}", f(value)));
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
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
}

fn register_named(
    game: &mut Q1EntityServices,
    name: &str,
    handlers: Q1CallbackHandlers,
) -> Result<(), String> {
    if game.named.contains(name) {
        return Ok(());
    }
    game.named.register(name, handlers)
}

fn set_spawn(
    game: &mut Q1EntityServices,
    classname: &str,
    handler: crate::q1_entity_services::Q1SpawnFn,
) -> Result<(), String> {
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
    let runes = (flags & 0x0F).count_ones();
    let flag = 262144 * 2i32.pow(runes);
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & flag) == 0 {
        return false;
    }
    let _ = game.remove(token);
    true
}

// ---- common.ts ----

/// `ringEffect` (`draught_fx`): optional ring hum + teleport particles, once per ring.
pub fn ring_effect_with_sound(
    game: &mut Q1EntityServices,
    token: u64,
    offset_z: f64,
    static_sound: bool,
) {
    if game.entity(token).map(|e| e.count).unwrap_or(0.0) != 0.0 {
        return;
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.count = 1.0;
    }
    let at = origin(game, token);
    if static_sound {
        emit(
            game,
            "ambient",
            &format!("ambience/hum1.wav:0.7:3:{},{}", f(at[0]), f(at[1])),
            Some(token),
            [at[0], at[1], at[2] + offset_z],
        );
    }
    let particles = game.create("particle_tele", None, None);
    set_num(game, particles, "distance", 48.0);
    if let Some(actor) = game.entity_mut(particles) {
        actor.origin = [at[0], at[1], at[2] + offset_z];
    }
}

/// `ringEffect`: ring hum + teleport particles, once per ring.
pub fn ring_effect(game: &mut Q1EntityServices, token: u64, offset_z: f64) {
    ring_effect_with_sound(game, token, offset_z, true);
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
            if let Some(actor) = game.entity_mut(token) {
                actor.model = actor.original_model.clone();
                actor.solid = "trigger".to_string();
            }
            emit(
                game,
                "sound",
                "items/itembk2.wav",
                Some(token),
                origin(game, token),
            );
            if classname == "item_draught_stupor" || classname == "item_draught_insight" {
                ring_effect_with_sound(game, token, 8.0, false);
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
    Mg3Upgrade {
        kind: "health",
        parm: "parm10",
        base: 50.0,
        deathmatch: 100.0,
        model: "item_h_player",
        label: "health",
        ammo: None,
    },
    Mg3Upgrade {
        kind: "shells",
        parm: "parm11",
        base: 50.0,
        deathmatch: 100.0,
        model: "backpackshells",
        label: "shell",
        ammo: Some("q1:ammo/shells"),
    },
    Mg3Upgrade {
        kind: "nails",
        parm: "parm12",
        base: 100.0,
        deathmatch: 200.0,
        model: "backpacknails",
        label: "nail",
        ammo: Some("q1:ammo/nails"),
    },
    Mg3Upgrade {
        kind: "rockets",
        parm: "parm13",
        base: 20.0,
        deathmatch: 100.0,
        model: "backpacker",
        label: "rocket",
        ammo: Some("q1:ammo/rockets"),
    },
    Mg3Upgrade {
        kind: "cells",
        parm: "parm14",
        base: 100.0,
        deathmatch: 200.0,
        model: "backpackcells",
        label: "cell",
        ammo: Some("q1:ammo/cells"),
    },
];

pub const MG3_TRAVEL_PARMS: [&str; 6] =
    ["parm10", "parm11", "parm12", "parm13", "parm14", "parm15"];

/// `mg3UpgradeFlag`: map name -> bit.
pub fn mg3_upgrade_flag(map: &str) -> i32 {
    if map == "map2b" {
        return 8192;
    }
    let maps = [
        "map1", "map2", "map3", "map4", "map5", "map6", "map7", "map8", "secret1", "secret2",
        "secret3", "secret4", "secret5",
    ];
    if let Some(index) = maps.iter().position(|&m| m == map) {
        return 1 << index;
    }
    if map == "secret6" {
        16384
    } else {
        0
    }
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
            &format!(
                "{}:{}:{}",
                upgrade.ammo.unwrap_or("health"),
                f(capacity),
                capacity
            ),
            Some(player),
            [0.0; 3],
        );
    }
}

/// `mg3InventoryCapacity`: saved ammo max or capacity.
pub fn mg3_inventory_capacity(game: &Q1EntityServices, player: u64, item: &str) -> Option<f64> {
    let upgrade = MG3_UPGRADES
        .iter()
        .find(|u| u.ammo == Some(item))
        .copied()?;
    let key = format!("ammo_{}_max", upgrade.kind);
    let saved = game.entity(player).map(|e| e.text(&key));
    if let Some(raw) = saved {
        if !raw.is_empty() {
            let value: f64 = raw.parse().unwrap_or(0.0);
            if !matches!(value.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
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
pub fn restore_mg3_upgrade_travel(
    game: &mut Q1EntityServices,
    player: u64,
    bytes: &str,
) -> Result<bool, String> {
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
        maximum = mg3_capacity(game, other, upgrade);
        if let Some(ammo_item) = upgrade.ammo {
            set_num(game, other, &format!("ammo_{}_max", upgrade.kind), maximum);
            emit(
                game,
                "inventory-configure",
                &format!("{ammo_item}:{maximum}:{maximum}"),
                Some(other),
                [0.0; 3],
            );
        } else {
            if let Some(actor) = game.entity_mut(other) {
                actor.max_health = maximum;
            }
            let current = game.health(other);
            if current < maximum {
                game.set_health(other, maximum);
            }
            emit(
                game,
                "set-health",
                &format!("{maximum}:{maximum}"),
                Some(other),
                [0.0; 3],
            );
        }
    }
    emit(game, "select-weapon", "", Some(other), [0.0; 3]);
    let message = if collected {
        "$mg3_qc_upgrade_fail"
    } else {
        "$mg3_qc_upgrade_success"
    };
    let sound = if upgrade.kind == "health" {
        "player/tornoff2.wav"
    } else {
        "weapons/lock4.wav"
    };
    let _ = maximum;
    finish_mg3_pickup(game, token, other, message, sound)
}

pub fn register_mg3_upgrades(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}upgrade_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            mg3_upgrade_touch(game, token, other)
        }));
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
                let collected = game.entities.iter().any(|e| {
                    game.host.is_player(e.token)
                        && ((num(game, e.token, u.parm) as i32) & flag) != 0
                });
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
        set_spawn(
            game,
            &format!("item_upgrade_{kind}"),
            Arc::new(move |game, token| {
                let upgrade = MG3_UPGRADES
                    .iter()
                    .find(|u| u.kind == kind)
                    .copied()
                    .unwrap();
                if num(game, token, "upgrade_flag") == 0.0 {
                    set_num(
                        game,
                        token,
                        "upgrade_flag",
                        mg3_upgrade_flag(&game.map_name.clone()) as f64,
                    );
                }
                set_text(game, token, "mg3.upgrade", upgrade.kind);
                set_text(
                    game,
                    token,
                    "netname",
                    &format!("$mg3_qc_upgrade_{}", upgrade.label),
                );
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
            }),
        )?;
    }
    Ok(())
}

/// `giveNextMg3Upgrade`: grant the next uncollected bit via the touch path.
pub fn give_next_mg3_upgrade(game: &mut Q1EntityServices, kind: &str, player: u64) -> bool {
    let Some(upgrade) = MG3_UPGRADES.iter().find(|u| u.kind == kind).copied() else {
        return false;
    };
    let flags = num(game, player, upgrade.parm) as i32;
    for bit in [
        1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384,
    ] {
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
        emit(
            game,
            "weapon",
            &format!("{weapon}:0"),
            Some(player),
            origin(game, player),
        );
    }
}

/// MG3 laser profile: damage 15, light 20; paired twin offset 6*sqrt(0.5).
pub const MG3_LASER_DAMAGE: f64 = 15.0;
pub const MG3_LASER_LIGHT_DAMAGE: f64 = 20.0;
pub const MG3_LASER_OFFSET: f64 = 4.242640687119286;
pub const MG3_LASER_SPEED: f64 = 1000.0;

/// Launch one MG3 laser bolt (`mg3_weapons.qc:113-148`).
pub fn mg3_launch_laser(
    game: &mut Q1EntityServices,
    owner: u64,
    start: [f64; 3],
    dir: [f64; 3],
    lit: bool,
) -> u64 {
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    let unit = if len > 0.0 {
        [f(dir[0] / len), f(dir[1] / len), f(dir[2] / len)]
    } else {
        [1.0, 0.0, 0.0]
    };
    let vel = [
        f(unit[0] * MG3_LASER_SPEED),
        f(unit[1] * MG3_LASER_SPEED),
        f(unit[2] * MG3_LASER_SPEED),
    ];
    let yaw = unit[1].atan2(unit[0]).to_degrees();
    let horiz = (unit[0] * unit[0] + unit[1] * unit[1]).sqrt();
    let pitch = (-unit[2]).atan2(horiz).to_degrees();
    emit(game, "sound", "hipweap/laserg.wav", Some(owner), start);
    let bolt = game.create("hiplaser", None, None);
    let now = game.time;
    if let Some(a) = game.entity_mut(bolt) {
        a.owner = Some(owner);
        a.movement = "flymissile".to_string();
        a.solid = "bbox".to_string();
        a.model = "progs/lasrspik.mdl".to_string();
        a.origin = start;
        a.bounds_min = [0.0; 3];
        a.bounds_max = [0.0; 3];
        a.speed = MG3_LASER_SPEED;
        a.damage = if lit {
            MG3_LASER_LIGHT_DAMAGE
        } else {
            MG3_LASER_DAMAGE
        };
        a.velocity = vel;
        a.angles = [f(pitch), f(yaw), 0.0];
        a.angular_velocity = [0.0, 0.0, 400.0];
        a.effects = if lit { 8 } else { 0 };
        a.attack_finished = f(now + 5.0);
        a.count = 0.0;
        a.touch = Some(format!("{MG3_ITEM_PREFIX}laser_touch"));
        a.fields.insert("lastvictim".to_string(), owner.to_string());
        a.fields.insert("cnt".to_string(), "0".to_string());
        a.fields.insert(
            "old_velocity".to_string(),
            format!("{} {} {}", vel[0], vel[1], vel[2]),
        );
    }
    game.schedule(bolt, 0.1, &format!("{MG3_ITEM_PREFIX}laser_think"));
    bolt
}

/// Fire MG3 Laser Cannon (`mg3_weapons.qc:155-220`): 1 cell, 0.10s cadence,
/// alternating twin side bolts (`stat == 0`, offset `±6*sqrt(0.5)`) and single
/// top bolt (`stat == 1`, offset `+6` up), 10% lit bolt (20 dmg vs 15 dmg).
pub fn mg3_fire_laser(
    game: &mut Q1EntityServices,
    player: u64,
    stat: i32,
) -> Result<Vec<u64>, String> {
    let cells = crate::q1_spawns2::inv_count(game, player, "q1:ammo/cells");
    if cells < 1 {
        return Ok(Vec::new());
    }
    crate::q1_spawns2::inv_give(game, player, "q1:ammo/cells", -1);
    let (pos, angles) = game
        .entity(player)
        .map(|e| (e.origin, e.angles))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    let (forward, right, up) = crate::q1_hipnotic_live::basis(angles);
    let base = [
        f(pos[0] + forward[0] * 14.0),
        f(pos[1] + forward[1] * 14.0),
        f(pos[2] + forward[2] * 14.0 + 12.0),
    ];
    let mut spawned = Vec::new();
    if stat == 0 {
        for side in [-MG3_LASER_OFFSET, MG3_LASER_OFFSET] {
            let start = [
                f(base[0] + right[0] * side),
                f(base[1] + right[1] * side),
                f(base[2] + right[2] * side),
            ];
            let lit = game.host.random() < 0.1;
            spawned.push(mg3_launch_laser(game, player, start, forward, lit));
        }
    } else {
        let start = [
            f(base[0] + up[0] * 6.0),
            f(base[1] + up[1] * 6.0),
            f(base[2] + up[2] * 6.0),
        ];
        let lit = game.host.random() < 0.1;
        spawned.push(mg3_launch_laser(game, player, start, forward, lit));
    }
    let now = game.time;
    if let Some(a) = game.entity_mut(player) {
        a.attack_finished = f(now + 0.1);
        a.effects |= 2;
    }
    emit(game, "weapon-fire", "mg3:laser", Some(player), pos);
    Ok(spawned)
}

/// Fire MG3 Mjolnir (`mg3_weapons.qc:459-570`): range 64, 40 base dmg
/// (120 vs zombie/szombie, 2x if lethal to gib), 0.2s 1st-hit cooldown +
/// `progs/v_hammer_glow.mdl` if cells >= 15; 2nd hit on same target within 0.5s
/// with `waterlevel < 2 && cells >= 15` spends 15 cells for 4 chain-lightning bolts.
pub fn mg3_fire_mjolnir(game: &mut Q1EntityServices, player: u64) -> Result<(), String> {
    let (pos, angles, water_level) = game
        .entity(player)
        .map(|e| (e.origin, e.angles, e.water_level))
        .unwrap_or(([0.0; 3], [0.0; 3], 0));
    let (forward, _, up) = crate::q1_hipnotic_live::basis(angles);
    let source = [pos[0], pos[1], f(pos[2] + 16.0)];
    let end = [
        f(source[0] + forward[0] * 64.0),
        f(source[1] + forward[1] * 64.0),
        f(source[2] + forward[2] * 64.0),
    ];
    let trace = game.trace(source, end, Some(player), true);
    let org = [
        f(trace.end[0] - forward[0] * 4.0),
        f(trace.end[1] - forward[1] * 4.0),
        f(trace.end[2] - forward[2] * 4.0),
    ];
    let now = game.time;
    if let Some(actor) = game.entity_mut(player) {
        actor.attack_finished = f(now + 0.4);
    }
    if let Some(target) = trace.actor.filter(|t| game.can_take_damage(*t)) {
        emit(game, "sound", "hipweap/mjolslap.wav", Some(player), org);
        emit(game, "effect", "blood", Some(target), org);
        let target_class = game.classname(target);
        let target_hp = game.health(target);
        let mut damage = 40.0;
        if target_class == "monster_zombie" || target_class == "monster_szombie" {
            damage = 120.0;
        } else if target_hp - damage < 0.0 {
            damage *= 2.0;
        }
        let last_hit_time = num(game, player, "last_mjolnir_hit_time");
        let last_hit = game
            .entity(player)
            .and_then(|e| e.fields.get("last_mjolnir_hit"))
            .and_then(|v| v.parse::<u64>().ok());
        let cells = crate::q1_spawns2::inv_count(game, player, "q1:ammo/cells");
        if last_hit_time > now {
            if last_hit == Some(target) && water_level < 2 && cells >= 15 {
                let drop = if water_level < 1 { 30.0 } else { 15.0 };
                let drop_end = [
                    f(source[0] - up[0] * drop),
                    f(source[1] - up[1] * drop),
                    f(source[2] - up[2] * drop),
                ];
                let floor_trace = game.trace(source, drop_end, Some(player), false);
                crate::q1_spawns2::inv_give(game, player, "q1:ammo/cells", -15);
                crate::q1_hipnotic_live::spawn_hipnotic_hammer_base_angled(
                    game,
                    player,
                    floor_trace.end,
                    angles,
                    "mg3:mjolnir",
                );
            } else {
                game.damage(target, player, Some(player), damage, "mg3:mjolnir")?;
            }
            set_num(game, player, "last_mjolnir_hit_time", now);
            if let Some(actor) = game.entity_mut(player) {
                actor.attack_finished = f(now + 0.5);
            }
        } else {
            set_num(game, player, "last_mjolnir_hit_time", now + 0.5);
            set_text(game, player, "last_mjolnir_hit", &target.to_string());
            if let Some(actor) = game.entity_mut(player) {
                actor.attack_finished = f(now + 0.2);
                if cells >= 15 {
                    actor.fields.insert(
                        "weaponmodel".to_string(),
                        "progs/v_hammer_glow.mdl".to_string(),
                    );
                }
            }
            if cells >= 15 {
                emit(
                    game,
                    "weapon-model",
                    "progs/v_hammer_glow.mdl",
                    Some(player),
                    pos,
                );
            }
            game.damage(target, player, Some(player), damage, "mg3:mjolnir")?;
        }
    } else if trace.fraction != 1.0 {
        emit(game, "sound", "hipweap/mjoltink.wav", Some(player), org);
        emit(game, "effect", "gunshot", Some(player), org);
        set_text(game, player, "last_mjolnir_hit", "");
    } else {
        emit(game, "sound", "weapons/ax1.wav", Some(player), pos);
        set_text(game, player, "last_mjolnir_hit", "");
    }
    emit(game, "weapon-fire", "mg3:mjolnir", Some(player), pos);
    Ok(())
}

pub fn register_mg3_weapons(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}laser_think"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let expires = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if game.time > expires {
                return game.remove(token);
            }
            let old_vel = game
                .entity(token)
                .map(|e| e.vector("old_velocity"))
                .unwrap_or([0.0; 3]);
            let yaw = old_vel[1].atan2(old_vel[0]).to_degrees();
            let horiz = (old_vel[0] * old_vel[0] + old_vel[1] * old_vel[1]).sqrt();
            let pitch = (-old_vel[2]).atan2(horiz).to_degrees();
            if let Some(a) = game.entity_mut(token) {
                a.movement_flags &= !512;
                a.velocity = old_vel;
                a.angles = [f(pitch), f(yaw), 0.0];
            }
            game.schedule(token, 0.1, &format!("{MG3_ITEM_PREFIX}laser_think"));
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}laser_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, normal| {
            let cnt = num(game, token, "cnt") + 1.0;
            set_num(game, token, "cnt", cnt);
            let world_tok = game.world_token;
            if let Some(a) = game.entity_mut(token) {
                a.owner = world_tok;
            }
            let lastvictim = game
                .entity(token)
                .and_then(|e| e.fields.get("lastvictim"))
                .and_then(|v| v.parse::<u64>().ok());
            let mut dmg = game
                .entity(token)
                .map(|e| e.damage)
                .unwrap_or(MG3_LASER_DAMAGE);
            let pos = origin(game, token);
            if game.health(other) != 0.0 {
                if lastvictim == Some(other) {
                    dmg = f(dmg * 0.5);
                }
                emit(game, "effect", "blood", Some(other), pos);
                game.damage(other, token, lastvictim, dmg, "mg3:laser")?;
            } else if cnt >= 3.0 || game.host.random() < 0.15 {
                emit(game, "effect", "gunshot", None, pos);
            } else {
                let old_vel = game
                    .entity(token)
                    .map(|e| e.vector("old_velocity"))
                    .unwrap_or([0.0; 3]);
                let olen =
                    (old_vel[0] * old_vel[0] + old_vel[1] * old_vel[1] + old_vel[2] * old_vel[2])
                        .sqrt();
                let u = if olen > 0.0 {
                    [old_vel[0] / olen, old_vel[1] / olen, old_vel[2] / olen]
                } else {
                    [1.0, 0.0, 0.0]
                };
                let normal = normal.unwrap_or([0.0, 0.0, 1.0]);
                let refl = [
                    u[0] + 2.0 * normal[0],
                    u[1] + 2.0 * normal[1],
                    u[2] + 2.0 * normal[2],
                ];
                let rlen = (refl[0] * refl[0] + refl[1] * refl[1] + refl[2] * refl[2])
                    .sqrt()
                    .max(1e-9);
                let speed = game
                    .entity(token)
                    .map(|e| e.speed)
                    .unwrap_or(MG3_LASER_SPEED);
                let next_vel = [
                    f(refl[0] / rlen * speed),
                    f(refl[1] / rlen * speed),
                    f(refl[2] / rlen * speed),
                ];
                let next_dmg = f(dmg * 0.9);
                if let Some(a) = game.entity_mut(token) {
                    a.damage = next_dmg;
                    a.velocity = next_vel;
                    a.movement_flags &= !512;
                    a.fields.insert(
                        "old_velocity".to_string(),
                        format!("{} {} {}", next_vel[0], next_vel[1], next_vel[2]),
                    );
                }
                emit(game, "sound", "hipweap/laserric.wav", Some(token), pos);
                return Ok(());
            }
            emit(game, "sound", "enforcer/enfstop.wav", Some(token), pos);
            game.remove(token)
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}laser_fire"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let stat = num(game, token, "mg3:laser_stat") as i32;
            let _ = mg3_fire_laser(game, token, stat)?;
            set_num(
                game,
                token,
                "mg3:laser_stat",
                if stat == 0 { 1.0 } else { 0.0 },
            );
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}mjolnir_fire"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(mg3_fire_mjolnir));
        h
    })?;
    Ok(())
}

// ---- pickups.ts ----

/// Draught ring spawn appearance.
pub fn register_mg3_pickups(game: &mut Q1EntityServices) -> Result<(), String> {
    for (name, model, label, height) in [
        (
            "item_draught_insight",
            "gold_ring",
            "$mg3_qc_ring_of_insight",
            -2048.0,
        ),
        (
            "item_draught_stupor",
            "onyx_ring",
            "$mg3_qc_ring_of_oblivion",
            2048.0,
        ),
    ] {
        set_spawn(
            game,
            name,
            Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.model = format!("progs/{model}.mdl");
                    actor.bounds_min = [-16.0, -16.0, -24.0];
                    actor.bounds_max = [16.0, 16.0, 32.0];
                }
                set_text(game, token, "netname", label);
                if num(game, token, "height") == 0.0 {
                    set_num(game, token, "height", height);
                }
                let override_dest = (spawnflags_of(game, token) & 1) != 0
                    && !game
                        .entity(token)
                        .map(|e| e.target.is_empty())
                        .unwrap_or(true);
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(if override_dest {
                        "teleport_touch".to_string()
                    } else {
                        format!("{MG3_ITEM_PREFIX}ring_touch")
                    });
                }
                if (spawnflags_of(game, token) & MG3_SPAWNED_ITEM) == 0 {
                    ring_effect_with_sound(game, token, 8.0, true);
                }
                start_mg3_item(game, token, "mg3");
                Ok(())
            }),
        )?;
    }
    set_spawn(
        game,
        "weapon_laser_gun",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/g_laserg.mdl".to_string();
                actor.bounds_min = [-16.0, -16.0, 0.0];
                actor.bounds_max = [16.0, 16.0, 56.0];
                actor.touch = Some(format!("{MG3_ITEM_PREFIX}weapon_touch"));
            }
            set_text(game, token, "netname", "$qc_laser_cannon");
            start_mg3_item(game, token, "mg3");
            Ok(())
        }),
    )?;
    set_spawn(
        game,
        "weapon_mjolnir",
        Arc::new(|game, token| {
            let silent_tele = (spawnflags_of(game, token) & 128) != 0;
            if silent_tele && num(game, token, "height") == 0.0 {
                set_num(game, token, "height", -2048.0);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/g_hammer.mdl".to_string();
                actor.bounds_min = [-16.0, -16.0, 0.0];
                actor.bounds_max = [16.0, 16.0, 56.0];
                actor.touch = Some(if silent_tele {
                    format!("{MG3_ITEM_PREFIX}mjolnir_touch")
                } else {
                    format!("{MG3_ITEM_PREFIX}weapon_touch")
                });
            }
            set_text(game, token, "netname", "$mg3_qc_hammer");
            start_mg3_item(game, token, "mg3");
            Ok(())
        }),
    )?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}ring_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if !game.host.is_player(other) {
                return Ok(());
            }
            let height = num(game, token, "height");
            let mut dest = origin(game, other);
            dest[2] = f(dest[2] + height + if height < 0.0 { 1.0 } else { 0.0 });
            game.set_origin(other, dest);
            let tdeath = game.create("teledeath", None, None);
            if let Some(td) = game.entity_mut(tdeath) {
                td.owner = Some(other);
                td.origin = dest;
                td.solid = "trigger".to_string();
                td.touch = Some("tdeath_touch".to_string());
            }
            game.schedule(tdeath, 0.2, "SUB_Remove");
            emit(game, "teleport", "", Some(other), dest);
            emit(game, "sound", "misc/r_tele1.wav", Some(other), dest);
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}weapon_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let classname = game.classname(token);
            let weapon = if classname == "weapon_mjolnir" {
                "mg3:mjolnir"
            } else {
                "mg3:laser"
            };
            emit(
                game,
                "inventory-give",
                &format!("{weapon}:1"),
                Some(other),
                origin(game, token),
            );
            emit(
                game,
                "inventory-give",
                "q1:ammo/cells:30",
                Some(other),
                origin(game, token),
            );
            emit(
                game,
                "message",
                &format!("$qc_got_item:{}", text(game, token, "netname")),
                Some(other),
                origin(game, token),
            );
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

/// `mg3LavaSuitFrame`: refresh `air_finished`, warn within 3s of expiry with `bf`, clear on expiry.
pub fn mg3_lavasuit_frame(game: &mut Q1EntityServices, player: u64) {
    let expires = num(game, player, "mg3:lavasuit_expires");
    if expires == 0.0 {
        return;
    }
    if expires > game.time {
        set_num(game, player, "air_finished", game.time + 12.0);
    }
    let warning = num(game, player, "lavasuit_time");
    if expires < game.time + 3.0 && warning == 1.0 {
        emit(
            game,
            "message",
            "$mg3_qc_lavasuit_wearing_out",
            Some(player),
            origin(game, player),
        );
        emit(
            game,
            "sound",
            "items/suit2.wav",
            Some(player),
            origin(game, player),
        );
        emit(
            game,
            "screen-flash",
            "bf",
            Some(player),
            origin(game, player),
        );
        set_num(game, player, "lavasuit_time", game.time + 1.0);
    } else if expires < game.time + 3.0 && warning < game.time {
        emit(
            game,
            "screen-flash",
            "bf",
            Some(player),
            origin(game, player),
        );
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
            emit(
                game,
                "message",
                "$qc_got_item:$mg3_qc_lavasuit",
                Some(other),
                origin(game, token),
            );
            emit(
                game,
                "sound",
                "items/suit.wav",
                Some(other),
                origin(game, token),
            );
            emit(game, "pickup", "", Some(other), origin(game, token));
            if let Some(actor) = game.entity_mut(token) {
                actor.model = String::new();
                actor.solid = "none".to_string();
                actor.activator = Some(other);
            }
            game.use_targets(token, Some(other))?;
            if game.is_live(token) {
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                let respawn = if game.coop {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.target = String::new();
                    }
                    2.5
                } else if game.deathmatch != 0 {
                    60.0
                } else {
                    wait
                };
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
    set_spawn(
        game,
        "item_artifact_lavasuit",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/lavasuit.mdl".to_string();
                actor.touch = Some(format!("{MG3_ITEM_PREFIX}lavasuit_touch"));
                actor.bounds_min = [-16.0, -16.0, -24.0];
                actor.bounds_max = [16.0, 16.0, 32.0];
            }
            set_text(game, token, "netname", "$mg3_qc_lavasuit");
            start_mg3_item(game, token, "mg3");
            Ok(())
        }),
    )?;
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
    crate::q1_campaign_live::register_mg3_remaining_pickups(game)?;
    register_mg3_lavasuit(game)?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct Mg3TestHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for Mg3TestHost {
        fn is_player(&self, token: u64) -> bool {
            token == 2
        }
        fn health_of(&self, _: u64) -> f64 {
            100.0
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
        fn damage(&self, _: u64, _: u64, _: Option<u64>, _: f64, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn mg3_live_weapons_upgrades_runes_rings_and_lavasuit() {
        let host = Arc::new(Mg3TestHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        let player = game.create("player", None, None);
        assert_eq!(player, 2);

        register_mg3_item_callbacks(&mut game).unwrap();
        register_mg3_pickups(&mut game).unwrap();
        register_mg3_weapons(&mut game).unwrap();
        register_mg3_upgrades(&mut game).unwrap();
        register_mg3_lavasuit(&mut game).unwrap();

        // #201: weapon_laser_gun & weapon_mjolnir models, netnames, bbox, spawnflags & 128.
        let lg = game.create("weapon_laser_gun", None, None);
        game.spawn_entity(lg).unwrap();
        assert_eq!(
            game.entity(lg).map(|e| e.model.as_str()),
            Some("progs/g_laserg.mdl")
        );
        assert_eq!(text(&game, lg, "netname"), "$qc_laser_cannon");

        let mj = game.create("weapon_mjolnir", None, None);
        game.entity_mut(mj).unwrap().spawnflags = 128.0;
        game.spawn_entity(mj).unwrap();
        assert_eq!(
            game.entity(mj).map(|e| e.model.as_str()),
            Some("progs/g_hammer.mdl")
        );
        assert_eq!(num(&game, mj, "height"), -2048.0);
        assert_eq!(
            game.entity(mj).and_then(|e| e.touch.as_deref()),
            Some("mg3:items:mjolnir_touch")
        );

        // #203: only bits 0..3 count for runes (BLOODY_ACTIVE=64 does not count as a rune).
        set_num(&mut game, world, "campaign_flags", 64.0);
        let item = game.create("item_draught_insight", None, None);
        game.entity_mut(item).unwrap().spawnflags = 262144.0 * 2.0; // NOT_IF_1_RUNE
        assert!(!removed_for_runes(&mut game, item, "mg3"));

        // #206: lavasuit refreshes air_finished and emits screen-flash bf on warning.
        game.time = 10.0;
        set_num(&mut game, player, "mg3:lavasuit_expires", 12.0);
        set_num(&mut game, player, "lavasuit_time", 1.0);
        mg3_lavasuit_frame(&mut game, player);
        assert_eq!(num(&game, player, "air_finished"), 22.0);
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "screen-flash" && e.detail == "bf"));

        // #591: MG3 laser fires twin side bolts (stat=0) and top bolt (stat=1).
        crate::q1_spawns2::inv_give(&mut game, player, "q1:ammo/cells", 10);
        let twin = mg3_fire_laser(&mut game, player, 0).unwrap();
        assert_eq!(twin.len(), 2);
        let top = mg3_fire_laser(&mut game, player, 1).unwrap();
        assert_eq!(top.len(), 1);
    }
}
