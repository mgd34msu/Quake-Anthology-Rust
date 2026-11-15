// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_missionpack_live;` to lib.rs (orchestrator step).
//! Mission-pack live layer (`src/content/q1/missionpacks/grapple.ts`
//! `RogueGrapple`, `presentation.ts` character poses/effects,
//! `monsters/species-variants.ts` rogue/hipnotic overrides). The TS classes
//! run on shared actors; this module mirrors them over `Q1EntityServices`
//! actors with the crate field/emit seams (telemetry for heads-up state,
//! named emit/field stubs for the register layer). Species-variant frame
//! tables are data: the monster runtime dispatches them.

use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_addon_ctf_live::{basis_q1, vadd, vlen, vscale, vsub};
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

// ---- missionpacks/grapple.ts (RogueGrapple) ----

/// Rogue hook model and weapon id.
pub const ROGUE_HOOK_MODEL: &str = "progs/hook.mdl";
pub const ROGUE_WEAPON: &str = "rogue:grapple";
/// Rogue hook speed / reset delay / fire delay.
pub const ROGUE_FLY_SPEED: f64 = 800.0;
pub const ROGUE_RESET_DELAY: f64 = 2.0;
pub const ROGUE_FIRE_DELAY: f64 = 0.1;
/// Rogue beam distance gate.
pub const ROGUE_BEAM_DISTANCE: f64 = 50.0;
/// Rogue grant gate (`deathmatch && teamplay >= 4`).
pub fn rogue_grant(deathmatch: i32, teamplay: i32) -> bool {
    deathmatch != 0 && teamplay >= 4
}

/// Rogue pull speed law (shared `distance <= 100 ? *10 : 1000`).
pub fn rogue_pull_speed(distance: f64) -> f64 {
    if distance <= 100.0 { distance * 10.0 } else { 1000.0 }
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at });
}

/// Live hook lookup (the TS finishes its lazy index scan on first use).
pub fn rogue_hook(game: &Q1EntityServices, owner: u64) -> Option<u64> {
    game.entities.iter().find(|e| e.classname == "hook" && e.owner == Some(owner)).map(|e| e.token)
}

/// Teleport window on the player actor (`teleportUntil` field).
pub fn rogue_teleport_until(game: &Q1EntityServices, actor: u64) -> f64 {
    game.entity(actor).map(|e| e.number("teleportUntil")).unwrap_or(0.0)
}

/// `fire`: launch `hook` (flymissile, 800, frame 1, 2s reset).
pub fn rogue_fire(game: &mut Q1EntityServices, actor: u64, view_angles: [f64; 3]) -> Option<u64> {
    if rogue_hook(game, actor).is_some() {
        if let Some(entity) = game.entity_mut(actor) {
            entity.fields.insert("rogue.weaponFrame".to_string(), "2".to_string());
        }
        return None;
    }
    let origin = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let forward = basis_q1(view_angles).forward;
    let hook = game.create("hook", None, None);
    if let Some(entity) = game.entity_mut(hook) {
        entity.owner = Some(actor);
        entity.movement = "flymissile".to_string();
        entity.solid = "bbox".to_string();
        entity.model = ROGUE_HOOK_MODEL.to_string();
        entity.frame = 1;
        entity.projectile_weapon = Some(ROGUE_WEAPON.to_string());
        entity.touch = Some("rogue:grapple-anchor".to_string());
        entity.origin = vadd(vadd(origin, vscale(forward, 16.0)), [0.0, 0.0, 16.0]);
        entity.velocity = vscale(forward, ROGUE_FLY_SPEED);
        entity.angles = view_angles;
        entity.bounds_min = [0.0, 0.0, 0.0];
        entity.bounds_max = [0.0, 0.0, 0.0];
    }
    let now = game.time;
    if let Some(entity) = game.entity_mut(actor) {
        entity.fields.insert("rogue.weaponFrame".to_string(), "1".to_string());
        entity.fields.insert("rogue.weaponAnimationAt".to_string(), format!("{}", f(now)));
        entity.fields.insert("rogue.attackFinished".to_string(), format!("{}", f(now + ROGUE_FIRE_DELAY)));
    }
    game.schedule(hook, ROGUE_RESET_DELAY, "rogue:grapple-reset");
    emit(game, "sound", "weapons/chain1.wav", Some(actor), origin);
    Some(hook)
}

/// `reset`: clear frames, schedule the fire gap, remove the hook.
pub fn rogue_reset(game: &mut Q1EntityServices, hook: u64) {
    let owner = game.entity(hook).and_then(|e| e.owner);
    if let Some(actor) = owner {
        let now = game.time;
        if let Some(entity) = game.entity_mut(actor) {
            entity.fields.insert("rogue.weaponFrame".to_string(), "0".to_string());
            entity.fields.insert("rogue.attackFinished".to_string(), format!("{}", f(now + 0.25)));
            entity.fields.insert("rogue.weaponAnimationAt".to_string(), "-1".to_string());
        }
    }
    let _ = game.remove(hook);
}

/// `anchor` outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RogueAnchor {
    IgnoredSelf,
    Reset,
    Anchored,
}

/// `anchor`: damage then stick (team-matched players and sky reset).
pub fn rogue_anchor(
    game: &mut Q1EntityServices,
    hook: u64,
    other: u64,
    targets: &mut HashMap<u64, u64>,
) -> RogueAnchor {
    let owner = game.entity(hook).and_then(|e| e.owner);
    let Some(owner) = owner else {
        rogue_reset(game, hook);
        return RogueAnchor::Reset;
    };
    if other == owner {
        return RogueAnchor::IgnoredSelf;
    }
    if game.entity(other).map(|e| e.text("ctf.team")).unwrap_or_default() == game.entity(owner).map(|e| e.text("ctf.team")).unwrap_or_default() && game.host.is_player(other) {
        rogue_reset(game, hook);
        return RogueAnchor::Reset;
    }
    let origin = game.entity(hook).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    if game.host.is_player(other) {
        emit(game, "sound", "player/axhit1.wav", Some(hook), origin);
        let _ = game.damage(other, hook, Some(owner), 10.0, "direct");
    } else {
        emit(game, "sound", "player/axhit2.wav", Some(hook), origin);
        if let Some(entity) = game.entity_mut(hook) {
            entity.velocity = [0.0, 0.0, 0.0];
            entity.angular_velocity = [0.0, 0.0, 0.0];
        }
    }
    let held = game.entity(owner).map(|e| e.text("rogue.attackHeld") == "1").unwrap_or(false);
    if let Some(entity) = game.entity_mut(hook) {
        entity.frame = 2;
        entity.count = 1.0;
        entity.solid = "none".to_string();
        entity.touch = None;
    }
    emit(game, "sound", "weapons/tink1.wav", Some(owner), origin);
    if !held {
        rogue_reset(game, hook);
        return RogueAnchor::Reset;
    }
    targets.insert(hook, other);
    if let Some(entity) = game.entity_mut(hook) {
        entity.fields.insert("rogue.target".to_string(), format!("{other}"));
    }
    game.schedule(hook, 0.0, "rogue:grapple-track");
    RogueAnchor::Anchored
}

/// `track`: pulse the anchored player / follow the anchor body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RogueTrack {
    Reset,
    Tracking,
}

/// `track` tick: 1-damage pulses on players, slidebox/player centering.
pub fn rogue_track(
    game: &mut Q1EntityServices,
    hook: u64,
    targets: &mut HashMap<u64, u64>,
) -> RogueTrack {
    let owner = game.entity(hook).and_then(|e| e.owner);
    let target = targets.get(&hook).copied().or_else(|| game.entity(hook).and_then(|e| e.text("rogue.target").parse::<u64>().ok()));
    let (Some(owner), Some(target)) = (owner, target) else {
        rogue_reset(game, hook);
        return RogueTrack::Reset;
    };
    if game.host.health_of(owner) <= 0.0 || game.host.health_of(target) <= 0.0 {
        rogue_reset(game, hook);
        return RogueTrack::Reset;
    }
    if game.host.is_player(target) {
        if rogue_teleport_until(game, target) > game.time {
            rogue_reset(game, hook);
            return RogueTrack::Reset;
        }
        let origin = game.entity(target).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        if let Some(entity) = game.entity_mut(hook) {
            entity.origin = origin;
        }
        emit(game, "sound", "pendulum/hit.wav", Some(hook), origin);
        let _ = game.damage(target, hook, Some(owner), 1.0, "direct");
        emit(game, "blood", "20", Some(hook), origin);
    }
    let body = game.entity(target).map(|e| (e.origin, e.bounds_min, e.bounds_max, e.velocity)).unwrap_or(([0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]));
    let centered = game.host.is_player(target) || game.entity(target).map(|e| e.solid.as_str() == "slidebox").unwrap_or(false);
    if let Some(entity) = game.entity_mut(hook) {
        if centered {
            entity.origin = vadd(body.0, vscale(vadd(body.1, body.2), 0.5));
            entity.velocity = [0.0, 0.0, 0.0];
        } else {
            entity.velocity = body.3;
        }
    }
    game.schedule(hook, 0.1, "rogue:grapple-track");
    RogueTrack::Tracking
}

/// `service` (player frame): pull toward the anchored hook, beam past 50.
pub fn rogue_service(game: &mut Q1EntityServices, actor: u64, jump_held: bool, attack_held: bool) -> bool {
    let Some(hook) = rogue_hook(game, actor) else {
        return false;
    };
    let hook_origin = game.entity(hook).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let body_origin = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let body_angles = game.entity(actor).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    let distance = vlen(vsub(hook_origin, body_origin));
    let anchored = game.entity(hook).map(|e| e.count == 1.0).unwrap_or(false);
    if anchored {
        if (!attack_held && game.entity(actor).map(|e| e.text("rogue.weapon") == ROGUE_WEAPON).unwrap_or(false))
            || rogue_teleport_until(game, actor) > game.time
        {
            rogue_reset(game, hook);
            return true;
        }
        let basis = basis_q1(body_angles);
        let anchor_origin = vadd(body_origin, vadd(vscale(basis.up, if jump_held { 0.0 } else { 16.0 }), vscale(basis.forward, 16.0)));
        let direction = vsub(hook_origin, anchor_origin);
        let speed = rogue_pull_speed(vlen(direction));
        let velocity = if vlen(direction) == 0.0 { [0.0, 0.0, 0.0] } else { vscale(crate::q1_addon_ctf_live::vnorm(direction), speed) };
        if let Some(entity) = game.entity_mut(actor) {
            entity.velocity = velocity;
            entity.ground = None;
        }
    }
    if distance > ROGUE_BEAM_DISTANCE {
        emit(game, "beam", "grapple", Some(hook), hook_origin);
        emit(game, "beam-end", "grapple", Some(hook), vadd(body_origin, [0.0, 0.0, 16.0]));
    }
    true
}

/// `animate`: frame 1 -> 2 after 0.1s while the hook flies.
pub fn rogue_animate(game: &mut Q1EntityServices, actor: u64) -> bool {
    if rogue_hook(game, actor).is_none() {
        return false;
    }
    let frame = game.entity(actor).map(|e| e.number("rogue.weaponFrame")).unwrap_or(0.0) as i32;
    let at = game.entity(actor).map(|e| e.number("rogue.weaponAnimationAt")).unwrap_or(-1.0);
    if frame != 1 || game.time < at + 0.1 {
        return false;
    }
    if let Some(entity) = game.entity_mut(actor) {
        entity.fields.insert("rogue.weaponFrame".to_string(), "2".to_string());
    }
    emit(game, "weapon", ROGUE_WEAPON, Some(actor), [0.0, 0.0, 0.0]);
    true
}

// ---- presentation.ts ----

/// Hammer character definition (`playham.mdl` frame ranges).
pub const HAMMER_MODEL: &str = "progs/playham.mdl";
pub const HAMMER_STAND: (i32, i32) = (6, 12);
pub const HAMMER_RUN: (i32, i32) = (0, 6);
pub const HAMMER_PAIN: (i32, i32) = (18, 6);
pub const HAMMER_DEATH: (i32, i32) = (24, 8);

/// `missionPackCharacterPose` verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackPose {
    Idle,
    Hammer(i32),
    LaserFrame(i32),
    NailFrame(i32),
    MultiFrame(i32),
}

/// Attack window (0.1s ticks, 6 frames).
pub fn pack_attack_elapsed(animation_at: f64, time: f64) -> Option<i32> {
    if animation_at < 0.0 || time < animation_at {
        return None;
    }
    let elapsed = ((time - animation_at) / 0.1).floor() as i32;
    if elapsed >= 0 && elapsed < 6 {
        Some(elapsed)
    } else {
        None
    }
}

/// `missionPackCharacterPose`: hammer/laser/nail/proximity poses.
pub fn missionpack_character_pose(
    pack: &str,
    weapon: &str,
    weapon_frame: i32,
    continuous_firing: bool,
    attack_elapsed: Option<i32>,
    animation_base: i32,
) -> PackPose {
    if pack == "hipnotic" && weapon == "hipnotic:mjolnir" {
        return match attack_elapsed {
            Some(elapsed) => PackPose::Hammer(animation_base + elapsed),
            None => PackPose::Idle,
        };
    }
    if continuous_firing {
        if weapon == "hipnotic:laser" {
            return PackPose::LaserFrame(if weapon_frame == 1 { 103 } else { 104 });
        }
        if weapon == "rogue:lava-nailgun" || weapon == "rogue:lava-supernailgun" {
            return PackPose::NailFrame(if weapon_frame % 2 == 1 { 103 } else { 104 });
        }
    }
    if let Some(elapsed) = attack_elapsed {
        if weapon == "hipnotic:proximity" || weapon == "rogue:multi-grenade" || weapon == "rogue:multi-rocket" {
            return PackPose::MultiFrame(107 + elapsed);
        }
    }
    PackPose::Idle
}

/// Hipnotic head-fly timer gate (`hipnotic:head-flies`).
pub fn head_flies_chance(health: f64, world_type: f64, random: f64) -> bool {
    health <= 0.0 && world_type != 2.0 && random < 0.1
}

/// Footstep sound roll (`misc/foot{1..7}.wav`).
pub fn footstep_sound(roll: f64) -> i32 {
    if roll < 0.14 {
        1
    } else if roll < 0.29 {
        2
    } else if roll < 0.43 {
        3
    } else if roll < 0.58 {
        4
    } else if roll < 0.72 {
        5
    } else if roll < 0.86 {
        6
    } else {
        7
    }
}

/// Footstep distance reset after a stride (`>190` resets, else halve).
pub fn footstep_reset(distance: f64) -> f64 {
    if distance > 190.0 { 0.0 } else { f(0.5 * (distance - 95.0)) }
}

/// Footstep accumulator step result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footstep {
    pub distance: f64,
    pub stepped: bool,
    pub sound: Option<i32>,
}

/// `MigrationPackCharacterEffects::frame` footstep accumulation.
pub fn footstep_accumulate(carried: f64, origin: [f64; 3], old_origin: [f64; 3], grounded: bool, roll: f64) -> Footstep {
    let traveled = vlen(vsub(origin, old_origin));
    let mut distance = f(carried + traveled);
    let mut sound = None;
    let mut stepped = false;
    if grounded && distance > 95.0 {
        stepped = true;
        distance = footstep_reset(distance);
        sound = Some(footstep_sound(roll));
    }
    Footstep { distance, stepped, sound }
}

/// Hipnotic gate: hammer actors stride under 18, hipnotic braces under 29.
pub fn footstep_locomotion(model: &str, frame: i32) -> bool {
    if model == HAMMER_MODEL {
        frame < 18
    } else {
        frame < 29
    }
}

// ---- species-variants.ts ----

/// Statue frozen frames (knight/hellknight).
pub const STATUE_FROZEN: [(&str, i32); 2] = [("knight", 44), ("hellknight", 73)];
/// Statue gib model set.
pub const STATUE_GIBS: [&str; 3] = ["statgib1", "statgib2", "statgib3"];
/// Statue sound remap (`knight/idle.wav` etc. -> `statue/*`).
pub fn statue_sound(path: &str) -> &str {
    match path {
        "knight/idle.wav" | "hknight/idle.wav" => "statue/idle.wav",
        "knight/khurt.wav" | "hknight/pain1.wav" => "statue/pain.wav",
        "knight/kdeath.wav" | "hknight/death1.wav" => "statue/death.wav",
        other => other,
    }
}

/// Statue frozen frame for a species.
pub fn statue_frozen(species: &str) -> Option<i32> {
    STATUE_FROZEN.iter().find(|(name, _)| *name == species).map(|(_, frame)| *frame)
}

/// Statue gib gate (spawnflag bit 2, below gib health, has a head).
pub fn statue_gib(health: f64, gib_health: f64, has_head: bool) -> bool {
    health < gib_health && has_head
}

/// Rogue zombie escape waits (16 frames).
pub const ESCAPE_WAITS: [f64; 16] = [
    0.2, 0.2, 0.2, 0.2, 0.15, 0.15, 0.15, 0.15, 0.15, 0.15, 0.1, 0.1, 0.1, 0.15, 0.15, 0.1,
];

/// Rogue zombie spawn mode from `rogue.zstate` (0 normal, 1 lying, 2 sneaky).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZombieMode {
    Normal,
    Lying,
    Sneaky,
}

/// `zombie` spawn flags -> mode (lying wins, sneaky second).
pub fn zombie_mode(spawnflags: i32) -> ZombieMode {
    if (spawnflags & 2) != 0 {
        ZombieMode::Lying
    } else if (spawnflags & 8) != 0 {
        ZombieMode::Sneaky
    } else {
        ZombieMode::Normal
    }
}

/// Tarbaby (skin, health) tiers.
pub const TARBABY_TIERS: [(i32, i64); 3] = [(0, 80), (1, 60), (2, 100)];

/// Tarbaby tier roll (`tarbaby` spawn).
pub fn tarbaby_tier(spawnflags: i32, skill: i32, random: f64) -> usize {
    if (spawnflags & 8) != 0 {
        2
    } else if (spawnflags & 4) != 0 {
        1
    } else if (spawnflags & 2) != 0 {
        0
    } else {
        let roll = f(f(skill as f64 * 0.2) + random);
        if roll > 0.8 && skill > 1 {
            2
        } else if roll > 0.5 {
            1
        } else {
            0
        }
    }
}

/// Tarbaby mitosis roll (35% on pain).
pub fn tarbaby_mitosis(random: f64) -> bool {
    random < 0.35
}

/// Ogre boss promotion roll (skill > 0, 25%).
pub fn ogre_boss_promote(spawnflags: i32, skill: i32, random: f64) -> bool {
    spawnflags <= 1 && skill > 0 && random <= 0.25
}

/// Boss-ogre multi-grenade velocity (600 aimed, 200 up).
pub fn ogre_boss_velocity(direction: [f64; 3]) -> [f64; 3] {
    [direction[0] * 600.0, direction[1] * 600.0, 200.0]
}

/// Hipnotic lying zombie gate (spawnflag 4 exactly).
pub fn hipnotic_lying_zombie(spawnflags: i32) -> bool {
    (spawnflags & 5) == 4
}

/// Hipnotic rotfish gib gate (below -20 health).
pub fn hipnotic_fish_gib(health: f64) -> bool {
    health < -20.0
}

// ---- Pickup rules (`missionpacks/pickup-rules.ts`) ----

/// `rogueRank`: packed order index + 1, default 12.
pub fn rogue_weapon_rank(weapon: &str) -> usize {
    const ORDER: [&str; 11] = [
        "rogue:plasma",
        "lightning",
        "rogue:multi-rocket",
        "rocketlauncher",
        "rogue:lava-supernailgun",
        "supernailgun",
        "rogue:multi-grenade",
        "grenadelauncher",
        "rogue:lava-nailgun",
        "supershotgun",
        "nailgun",
    ];
    ORDER.iter().position(|candidate| *candidate == weapon).map(|rank| rank + 1).unwrap_or(12)
}

/// `weaponRank` dispatch: hipnotic vs rogue ladder.
pub fn missionpack_weapon_rank(pack: &str, weapon: &str) -> usize {
    if pack == "hipnotic" {
        crate::q1_mission_weapons::hipnotic_weapon_rank(weapon)
    } else {
        rogue_weapon_rank(weapon)
    }
}

/// `stays`: coop, DM 2, or rerelease DM 3/5 leave the weapon in place.
pub fn missionpack_weapon_leave(game: &Q1EntityServices) -> bool {
    game.coop || game.deathmatch == 2 || (game.edition_rerelease && [3, 5].contains(&game.deathmatch))
}

/// `autoSwitch`: grapple hold blocks rogue switching; else classic always,
/// or always / new-unowned.
pub fn missionpack_auto_switch(
    game: &Q1EntityServices,
    pack: &str,
    held_weapon: &str,
    attack_held: bool,
    auto_mode: &str,
    was_owned: bool,
) -> bool {
    if pack == "rogue" && held_weapon == "rogue:grapple" && attack_held {
        return false;
    }
    !game.edition_rerelease || auto_mode == "always" || (auto_mode == "new" && !was_owned)
}

/// Powered-weapon ammo table for a staying grant.
pub fn missionpack_powered_ammo(weapon: &str) -> Option<(&'static str, i32)> {
    match weapon {
        "lightning" => Some(("rogue:ammo/plasma", 5)),
        "rocketlauncher" | "grenadelauncher" => Some(("rogue:ammo/multi-rockets", 3)),
        "nailgun" | "supernailgun" => Some(("rogue:ammo/lava-nails", 20)),
        _ => None,
    }
}

/// `weaponGranted` upgrade for a rogue grant (powered-ammo gated).
pub fn missionpack_weapon_upgrade(game: &Q1EntityServices, actor: u64, weapon: &str) -> String {
    let plasma = crate::q1_spawns2::inv_count(game, actor, "rogue:ammo/plasma");
    let multi = crate::q1_spawns2::inv_count(game, actor, "rogue:ammo/multi-rockets");
    let lava = crate::q1_spawns2::inv_count(game, actor, "rogue:ammo/lava-nails");
    match weapon {
        "lightning" if plasma > 0 => "rogue:plasma".to_string(),
        "rocketlauncher" if multi > 0 => "rogue:multi-rocket".to_string(),
        "grenadelauncher" if multi > 0 => "rogue:multi-grenade".to_string(),
        "supernailgun" if lava > 1 => "rogue:lava-supernailgun".to_string(),
        "nailgun" if lava > 0 => "rogue:lava-nailgun".to_string(),
        _ => weapon.to_string(),
    }
}

/// `weaponGranted`: combos, powered ammo on stay, upgrade mapping.
pub fn missionpack_weapon_granted(game: &mut Q1EntityServices, pack: &str, actor: u64, weapon: &str) -> String {
    if pack != "rogue" {
        return weapon.to_string();
    }
    if let Some(entity) = game.entity_mut(actor) {
        entity.fields.insert("rogue:combos".to_string(), "1".to_string());
    }
    emit(game, "enable-combos", "", Some(actor), [0.0, 0.0, 0.0]);
    if missionpack_weapon_leave(game) {
        if let Some((item, count)) = missionpack_powered_ammo(weapon) {
            crate::q1_spawns2::inv_give(game, actor, item, count);
        }
    }
    missionpack_weapon_upgrade(game, actor, weapon)
}

/// `respawn`: classic never respawns the listed pickups outside DM1.
pub fn missionpack_respawn(game: &Q1EntityServices, classname: &str, delay: i64) -> i64 {
    if !game.edition_rerelease
        && game.deathmatch != 1
        && (classname.starts_with("item_armor")
            || classname.starts_with("weapon_")
            || ["item_shells", "item_spikes", "item_rockets", "item_cells", "item_weapon"].contains(&classname))
    {
        -1
    } else {
        delay
    }
}

/// Registered pickup-rules identity (`Q1PickupRules`).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackPickupRules {
    pub id: String,
    pub pack: String,
}

/// `registerMissionPackPickupRules`: record the rules id on the world.
pub fn register_missionpack_pickup_rules(game: &mut Q1EntityServices, pack: &str) -> MissionPackPickupRules {
    let rules = MissionPackPickupRules { id: format!("q1:{pack}:pickups"), pack: pack.to_string() };
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor.fields.insert("pickup_rules".to_string(), rules.id.clone());
        }
    }
    rules
}

// ---- register layer ----

/// Register mission-pack named continuations (emit/field stubs).
pub fn register_missionpack_live(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register(
        "rogue:grapple-reset",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                rogue_reset(game, token);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "rogue:grapple-anchor",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                let mut targets = HashMap::new();
                let _ = rogue_anchor(game, token, other, &mut targets);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "rogue:grapple-track",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let mut targets = HashMap::new();
                let _ = rogue_track(game, token, &mut targets);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "hipnotic:head-flies",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let owner = game.entity(token).and_then(|e| e.owner).unwrap_or(0);
                let health = game.host.health_of(owner);
                let world_type = game.entity(token).map(|e| e.number("worldtype")).unwrap_or(0.0);
                if head_flies_chance(health, world_type, game.host.random()) {
                    emit(game, "sound", "misc/flys.wav", Some(owner), [0.0, 0.0, 0.0]);
                }
                game.remove(token)
            }));
            handlers
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod q1_missionpack_live_tests {
    use super::*;
    use crate::q1_entity_services::NullQ1Host;

    #[test]
    fn rogue_grapple_basics() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(NullQ1Host);
        game.time = 5.0;
        assert!(rogue_grant(1, 4));
        assert!(!rogue_grant(0, 4));
        assert!(!rogue_grant(1, 3));
        assert_eq!(rogue_pull_speed(50.0), 500.0);
        assert_eq!(rogue_pull_speed(200.0), 1000.0);
        let actor = game.create("player", None, None);
        if let Some(entity) = game.entity_mut(actor) {
            entity.origin = [0.0, 0.0, 40.0];
        }
        let hook = rogue_fire(&mut game, actor, [0.0, 0.0, 0.0]).expect("hook");
        assert_eq!(rogue_hook(&game, actor), Some(hook));
        assert_eq!(game.entity(actor).unwrap().number("rogue.weaponFrame"), 1.0);
        // Fire is gated while a hook lives (frame 2).
        assert!(rogue_fire(&mut game, actor, [0.0, 0.0, 0.0]).is_none());
        rogue_reset(&mut game, hook);
        assert!(rogue_hook(&game, actor).is_none());
        let mut targets = HashMap::new();
        let dummy = game.create("monster_knight", None, None);
        let hook2 = rogue_fire(&mut game, actor, [0.0, 0.0, 0.0]).expect("hook2");
        if let Some(entity) = game.entity_mut(actor) {
            entity.fields.insert("rogue.attackHeld".to_string(), "1".to_string());
        }
        assert_eq!(rogue_anchor(&mut game, hook2, dummy, &mut targets), RogueAnchor::Anchored);
        assert_eq!(targets.get(&hook2), Some(&dummy));
    }

    #[test]
    fn poses_and_effects() {
        assert_eq!(pack_attack_elapsed(0.0, 0.05), Some(0));
        assert_eq!(pack_attack_elapsed(0.0, 0.15), Some(1));
        assert_eq!(pack_attack_elapsed(0.0, 5.0), None);
        assert_eq!(missionpack_character_pose("hipnotic", "hipnotic:mjolnir", 0, false, Some(2), 10), PackPose::Hammer(12));
        assert_eq!(missionpack_character_pose("hipnotic", "hipnotic:laser", 1, true, None, 0), PackPose::LaserFrame(103));
        assert_eq!(missionpack_character_pose("rogue", "rogue:lava-nailgun", 2, true, None, 0), PackPose::NailFrame(104));
        assert_eq!(missionpack_character_pose("rogue", "rogue:multi-rocket", 0, false, Some(3), 0), PackPose::MultiFrame(110));
        assert_eq!(footstep_sound(0.05), 1);
        assert_eq!(footstep_sound(0.5), 4);
        assert_eq!(footstep_sound(0.99), 7);
        assert_eq!(footstep_reset(200.0), 0.0);
        assert_eq!(footstep_reset(150.0), 27.5);
        let step = footstep_accumulate(100.0, [200.0, 0.0, 0.0], [0.0, 0.0, 0.0], true, 0.05);
        assert!(step.stepped);
        assert_eq!(step.sound, Some(1));
        assert!(footstep_locomotion(HAMMER_MODEL, 17));
        assert!(!footstep_locomotion("progs/hipnotic.mdl", 30));
        assert!(head_flies_chance(0.0, 0.0, 0.05));
        assert!(!head_flies_chance(0.0, 2.0, 0.05));
    }

    #[test]
    fn species_variants() {
        assert_eq!(statue_frozen("knight"), Some(44));
        assert_eq!(statue_frozen("hellknight"), Some(73));
        assert_eq!(statue_sound("knight/idle.wav"), "statue/idle.wav");
        assert_eq!(statue_sound("ogre/gibbed.wav"), "ogre/gibbed.wav");
        assert!(statue_gib(50.0, 100.0, true));
        assert!(!statue_gib(150.0, 100.0, true));
        assert_eq!(ESCAPE_WAITS.len(), 16);
        assert_eq!(zombie_mode(2), ZombieMode::Lying);
        assert_eq!(zombie_mode(8), ZombieMode::Sneaky);
        assert_eq!(zombie_mode(1), ZombieMode::Normal);
        assert_eq!(tarbaby_tier(8, 0, 0.0), 2);
        assert_eq!(tarbaby_tier(4, 0, 0.0), 1);
        assert_eq!(TARBABY_TIERS.len(), 3);
        assert!(tarbaby_mitosis(0.2));
        assert!(!tarbaby_mitosis(0.5));
        assert!(ogre_boss_promote(0, 1, 0.2));
        assert!(!ogre_boss_promote(2, 1, 0.2));
        assert_eq!(ogre_boss_velocity([1.0, 0.0, 0.0]), [600.0, 600.0 * 0.0, 200.0]);
        assert!(hipnotic_lying_zombie(4));
        assert!(hipnotic_lying_zombie(6));
        assert!(hipnotic_fish_gib(-30.0));
        assert!(!hipnotic_fish_gib(-10.0));
    }

    #[test]
    fn live_registers() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(NullQ1Host);
        register_missionpack_live(&mut game).unwrap();
        assert!(game.named.contains("rogue:grapple-reset"));
        assert!(game.named.contains("rogue:grapple-anchor"));
        assert!(game.named.contains("hipnotic:head-flies"));
    }

    #[test]
    fn pickup_rules_pipeline() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(NullQ1Host);
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        let actor = game.create("player", None, None);
        // Rank ladders.
        assert_eq!(rogue_weapon_rank("rogue:plasma"), 1);
        assert_eq!(rogue_weapon_rank("lightning"), 2);
        assert_eq!(rogue_weapon_rank("nailgun"), 11);
        assert_eq!(rogue_weapon_rank("axe"), 12);
        assert_eq!(missionpack_weapon_rank("hipnotic", "hipnotic:laser"), 3);
        // Leave / auto-switch.
        assert!(!missionpack_weapon_leave(&game));
        game.deathmatch = 2;
        assert!(missionpack_weapon_leave(&game));
        game.deathmatch = 0;
        game.coop = true;
        assert!(missionpack_weapon_leave(&game));
        game.coop = false;
        game.edition_rerelease = true;
        assert!(!missionpack_auto_switch(&game, "rogue", "rogue:grapple", true, "always", false));
        assert!(missionpack_auto_switch(&game, "rogue", "rocketlauncher", false, "always", true));
        assert!(missionpack_auto_switch(&game, "rogue", "rocketlauncher", false, "new", false));
        assert!(!missionpack_auto_switch(&game, "rogue", "rocketlauncher", false, "new", true));
        game.edition_rerelease = false;
        assert!(missionpack_auto_switch(&game, "rogue", "rocketlauncher", false, "never", true));
        // Respawn.
        assert_eq!(missionpack_respawn(&game, "weapon_nailgun", 20), -1);
        assert_eq!(missionpack_respawn(&game, "item_shells", 20), -1);
        assert_eq!(missionpack_respawn(&game, "item_health", 20), 20);
        game.deathmatch = 1;
        assert_eq!(missionpack_respawn(&game, "weapon_nailgun", 20), 20);
        game.deathmatch = 0;
        // Granted: powered ammo on stay upgrades the granted weapon.
        game.coop = true;
        let granted = missionpack_weapon_granted(&mut game, "rogue", actor, "lightning");
        assert_eq!(granted, "rogue:plasma");
        assert_eq!(crate::q1_spawns2::inv_count(&game, actor, "rogue:ammo/plasma"), 5);
        let granted = missionpack_weapon_granted(&mut game, "rogue", actor, "nailgun");
        assert_eq!(granted, "rogue:lava-nailgun");
        assert_eq!(crate::q1_spawns2::inv_count(&game, actor, "rogue:ammo/lava-nails"), 20);
        // Hipnotic never upgrades.
        assert_eq!(missionpack_weapon_granted(&mut game, "hipnotic", actor, "lightning"), "lightning");
        // Register records the id.
        let rules = register_missionpack_pickup_rules(&mut game, "rogue");
        assert_eq!(rules.id, "q1:rogue:pickups");
        assert_eq!(game.entity(world).unwrap().text("pickup_rules"), "q1:rogue:pickups");
    }
}
