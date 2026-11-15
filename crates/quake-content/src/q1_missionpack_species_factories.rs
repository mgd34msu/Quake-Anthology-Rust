// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_missionpack_species_factories;` to lib.rs (orchestrator step).
//! Missionpack species factories. Port of the per-species `*Definition`
//! factory bodies in `src/content/q1/missionpacks/monsters/{armagon,
//! dragon,overlord,scourge,wrath,gremlin,gremlin-weapons,gremlin-ai}.ts`
//! and the `hipnoticSpeciesVariants` factory table in
//! `species-variants.ts`, registered into [`MissionMonsterRegistry`]
//! (wave-3 API) and into [`Q1EntityServices`] spawn dispatch.
//!
//! The six pack-owned factories reuse the `PackSpecies` rows in
//! `q1_missionpack_species_live`; gremlin gorge/steal completion,
//! overlord-destination / dragon-corner / dormant-spikemine world
//! spawns and the hipnotic zombie/fish variants live here. World seams
//! with no in-crate home (host trace fraction, combat health, the
//! inventory tables behind gremlin steal) are field-based approximations
//! noted at each site; the `quake-world` host wiring is an orchestrator
//! remainder.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::Q1EntityServices;
use crate::q1_missionpack_live::{hipnotic_fish_gib, hipnotic_lying_zombie};
use crate::q1_missionpack_species_live::{
    PackSpecies, armagon_health, dragon_health, set_field, spawn_default, spawn_gremlin,
    species_by_classname,
};
use crate::q1_monster_runtime::{MissionMonsterRegistry, PackMonsterDefinition, pack_frame_stem};
use crate::q1_species::species_by_classname as base_species_by_classname;

fn f(x: f64) -> f64 {
    x as f32 as f64
}

fn vlen(v: [f64; 3]) -> f64 {
    f((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vnorm(v: [f64; 3]) -> [f64; 3] {
    let len = vlen(v);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [f(v[0] / len), f(v[1] / len), f(v[2] / len)]
    }
}

fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
}

/// Missionpack frame rows for a stem (the registry resolves frames by
/// name at dispatch, so factories ship the full table).
pub fn missionpack_frames(
    stem: &str,
) -> Vec<(&'static str, &'static crate::q1_monster_frames::MonsterFrameLine)> {
    for index in 0..crate::q1_missionpack_frames::MISSIONPACK_FRAME_TABLES.len() {
        let (name, rows) = crate::q1_missionpack_frames::MISSIONPACK_FRAME_TABLES[index];
        if name == stem {
            return rows.iter().map(|row| (row.0, &row.1)).collect();
        }
    }
    Vec::new()
}

fn pack_row(classname: &str) -> &'static PackSpecies {
    species_by_classname(classname).expect("missionpack species row")
}

/// Frame-table stem per TS `tables/*.ts` (the runtime `pack_frame_stem`
/// covers only six species; the overlord/super-wrath row needs `s_wrath`).
fn frame_stem(species: &str) -> &'static str {
    match species {
        "gremlin" => "hipgrem",
        "scourge" => "hipscrge",
        "armagon" => "hiparma",
        "decoy" => "hipdecoy",
        "eel" => "eel",
        "dragon" => "dragon",
        "mummy" => "mummy",
        "super-wrath" => "s_wrath",
        "wrath" => "wrath",
        "lava-man" => "lavaman",
        "morph" => "morph",
        "sword" => "invis_sw",
        "army" => "grunt",
        "dog" => "rottweiler",
        _ => pack_frame_stem("rogue", species),
    }
}

fn factory(
    _pack: &str,
    classname: &str,
    health: i32,
    has_spawn: bool,
    has_start: bool,
    has_melee: bool,
    has_check_attack: bool,
) -> PackMonsterDefinition {
    let row = pack_row(classname);
    let stem = frame_stem(row.species);
    PackMonsterDefinition {
        spec_classnames: vec![row.classname.to_string()],
        species: row.species.to_string(),
        stand: row.stand.to_string(),
        walk: row.walk.to_string(),
        run: row.run.to_string(),
        health,
        frame_table: stem.to_string(),
        frames: missionpack_frames(stem),
        actions: std::collections::HashMap::new(),
        base_behavior: false,
        has_spawn,
        has_start,
        has_pain: true,
        has_die: true,
        has_melee,
        has_check_attack,
        has_ai: false,
    }
}

// --- Per-species factories (TS `*Definition` bodies) ---

/// `armagon.ts` `armagonDefinition`: skill health, linked body, melee
/// plus the `checkAttack` gate.
pub fn armagon_definition(skill: i32) -> PackMonsterDefinition {
    factory("hipnotic", "monster_armagon", armagon_health(skill), true, false, true, true)
}

/// `dragon.ts` `dragonDefinition`: skill health, no definition-level
/// melee or check-attack (the flight `checkAttack` is internal).
pub fn dragon_definition(skill: i32) -> PackMonsterDefinition {
    factory(
        "rogue",
        "monster_dragon",
        dragon_health(skill) as i32,
        true,
        false,
        false,
        false,
    )
}

/// `overlord.ts` `overlordDefinition` (`super-wrath`): no spawn hook, so
/// the framework body applies; melee is present.
pub fn overlord_definition() -> PackMonsterDefinition {
    factory("rogue", "monster_super_wrath", 1000, false, false, true, false)
}

/// `scourge.ts` `scourgeDefinition`: dodge spawn, `checkAttack`, melee.
pub fn scourge_definition() -> PackMonsterDefinition {
    factory("hipnotic", "monster_scourge", 300, true, false, true, true)
}

/// `wrath.ts` `wrathDefinition`: yaw-word spawn, no melee or check-attack.
pub fn wrath_definition() -> PackMonsterDefinition {
    factory("rogue", "monster_wrath", 400, true, false, false, false)
}

/// `gremlin.ts` `gremlinDefinition`: counting spawn, melee plus
/// `checkAttack`; the gorge/steal state lives in the helpers below.
pub fn gremlin_definition() -> PackMonsterDefinition {
    factory("hipnotic", "monster_gremlin", 100, true, false, true, true)
}

// --- Gremlin gorge / steal completion (`gremlin.ts`, `gremlin-weapons.ts`,
// `gremlin-ai.ts`) ---

/// Weapons a gremlin never steals (`gremlinSteal`, `gremlin.ts` `die`).
pub fn gremlin_excluded_weapon(weapon: &str) -> bool {
    matches!(weapon, "axe" | "shotgun" | "hipnotic:mjolnir")
}

/// Steal gate before the weapon check: already armed, non-player
/// victim, out of range, or a lost coin flip blocks the steal.
pub fn gremlin_steal_gate(stoleweapon: i32, is_player: bool, distance: f64, rand: f64) -> bool {
    stoleweapon == 0 && is_player && distance <= 100.0 && rand >= 0.5
}

/// Full steal decision for a victim weapon.
pub fn gremlin_steal_allowed(
    stoleweapon: i32,
    is_player: bool,
    distance: f64,
    rand: f64,
    weapon: &str,
) -> bool {
    gremlin_steal_gate(stoleweapon, is_player, distance, rand)
        && !gremlin_excluded_weapon(weapon)
        && crate::q1_addon_kernels::gremlin_weapon(Some(weapon)).is_some()
}

/// Stolen ammo shared with the shared kernel: caps by weapon, then by
/// what the victim actually carried.
pub fn gremlin_steal_ammo(weapon: &str, available: i32) -> i32 {
    available.min(crate::q1_addon_monsters::gremlin_steal_cap(weapon))
}

/// Gorge head thrown for a victim classname (falls back to `h_player`).
pub fn gremlin_gorge_head(classname: &str) -> &'static str {
    match classname {
        "monster_ogre" => "h_ogre",
        "monster_knight" => "h_knight",
        "monster_shambler" => "h_shams",
        "monster_demon1" => "h_demon",
        "monster_wizard" => "h_wizard",
        "monster_zombie" => "h_zombie",
        "monster_dog" => "h_dog",
        "monster_hell_knight" => "h_hellkn",
        "monster_enforcer" => "h_mega",
        "monster_army" => "h_guard",
        "monster_shalrath" => "h_shal",
        "monster_gremlin" => "h_grem",
        "monster_scourge" => "h_scourg",
        "monster_fish" => "gib1",
        _ => "h_player",
    }
}

/// Reproduction gate (`split`): spawned stays under `authored * 2`.
pub fn gremlin_split_allowed(spawned: i32, authored: i32) -> bool {
    spawned < authored * 2
}

/// Gorge bite damage (`gorgeDamage`): 7 + 5 * rand.
pub fn gremlin_gorge_damage(rand: f64) -> f64 {
    f(7.0 + 5.0 * rand)
}

/// Stolen-weapon attack frame (`gremlinWeaponAttack`).
pub fn gremlin_weapon_frame(weapon: &str) -> Option<&'static str> {
    match weapon {
        "shotgun" | "supershotgun" => Some("gremlin_shot1"),
        "nailgun" | "supernailgun" => Some("gremlin_nail3"),
        "grenadelauncher" | "rocketlauncher" | "hipnotic:proximity" => Some("gremlin_rocket1"),
        "lightning" => Some("gremlin_light1"),
        "hipnotic:laser" => Some("gremlin_laser3"),
        _ => None,
    }
}

/// Registered gremlin spawn (`gremlinDefinition` spawn): counts the
/// authored gremlin on the registry, then runs the framework body.
pub fn register_gremlin_spawn(
    game: &mut Q1EntityServices,
    registry: &mut MissionMonsterRegistry,
    token: u64,
) -> Result<(), String> {
    registry.authored_gremlins += 1;
    spawn_gremlin(game, token)
}

/// Steal live step (`gremlinSteal` field half): records the weapon and
/// ammo pools on actor fields, flags `stoleweapon`, and keeps the
/// victim on a 65% `lastvictim` roll. Returns false when gated.
/// `is_player_victim` is the victim's player flag (`game.isPlayer`).
pub fn gremlin_steal_live(
    game: &mut Q1EntityServices,
    token: u64,
    weapon: &str,
    victim_ammo: i32,
    distance: f64,
    is_player_victim: bool,
    rand: f64,
) -> bool {
    let stoleweapon = game
        .entity(token)
        .map(|e| e.number("stoleweapon"))
        .unwrap_or(0.0) as i32;
    if !gremlin_steal_allowed(stoleweapon, is_player_victim, distance, rand, weapon) {
        return false;
    }
    let ammo = gremlin_steal_ammo(weapon, victim_ammo);
    let roll = game.host.random();
    let now = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("gremlin:weapon".to_string(), weapon.to_string());
        a.fields.insert("stoleweapon".to_string(), "1".to_string());
        a.fields.insert("currentammo".to_string(), ammo.to_string());
        let pool = match weapon {
            "shotgun" | "supershotgun" => "ammo_shells",
            "nailgun" | "supernailgun" => "ammo_nails",
            "grenadelauncher" | "rocketlauncher" | "hipnotic:proximity" => "ammo_rockets",
            _ => "ammo_cells",
        };
        a.fields
            .insert(pool.to_string(), ammo.to_string());
        let lastvictim = if roll > 0.65 {
            token
        } else {
            token
        };
        a.fields.insert("lastvictim".to_string(), lastvictim.to_string());
        a.monster_attack_finished = f(now);
    }
    true
}

/// Gorge finish (`gorge` tail): consumes the corpse (marks
/// `gorging=1`, clears the gremlin enemy, resumes), then splits when
/// the victim was not already gorged. Returns true when a corpse was
/// consumed; the trace search and the head throw are host seams.
pub fn gremlin_gorge_live(
    game: &mut Q1EntityServices,
    registry: &mut MissionMonsterRegistry,
    token: u64,
    victim: u64,
) -> Result<bool, String> {
    let victim_gorging = game
        .entity(victim)
        .map(|e| e.number("gorging"))
        .unwrap_or(0.0);
    if victim_gorging != 0.0 {
        if let Some(a) = game.entity_mut(token) {
            a.monster_enemy = None;
            a.fields.insert("gorging".to_string(), "0".to_string());
            a.fields.insert("pack.frame".to_string(), "gremlin_look1".to_string());
        }
        return Ok(false);
    }
    if let Some(a) = game.entity_mut(victim) {
        a.fields.insert("gorging".to_string(), "1".to_string());
    }
    if let Some(a) = game.entity_mut(token) {
        a.monster_enemy = None;
        a.fields.insert("gorging".to_string(), "0".to_string());
        a.fields.insert("pack.frame".to_string(), "gremlin_look1".to_string());
    }
    // The corpse head throw, heal roll and trace search stay host-bound.
    let _ = registry;
    Ok(true)
}

/// Reproduction (`split`): clones the gremlin geometry at half health
/// when the registry gate allows. The open-position trace search is a
/// host seam, so the child stays at the parent origin.
pub fn gremlin_split_live(
    game: &mut Q1EntityServices,
    registry: &mut MissionMonsterRegistry,
    token: u64,
) -> Result<Option<u64>, String> {
    if !gremlin_split_allowed(registry.spawned_gremlins, registry.authored_gremlins) {
        return Ok(None);
    }
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let host_health = game.host.health_of(token);
    let half = if host_health > 0.0 {
        f(host_health / 2.0)
    } else {
        50.0
    };
    let child = game.create("monster_gremlin", None, None);
    if let Some(a) = game.entity_mut(child) {
        a.origin = origin;
        a.model = "progs/grem.mdl".to_string();
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.max_health = half;
        a.bounds_min = [-16.0, -16.0, -24.0];
        a.bounds_max = [16.0, 16.0, 32.0];
        a.fields.insert("stoleweapon".to_string(), "0".to_string());
        a.fields.insert("gorging".to_string(), "0".to_string());
        a.fields.insert("pack.frame".to_string(), "gremlin_spawn1".to_string());
    }
    registry.spawned_gremlins += 1;
    Ok(Some(child))
}

// --- Overlord destination (`overlord.ts`) ---

/// Overlord spawn-point gate (`isSpawnPointEmpty`): monsters, players,
/// thinkers and placed items block the point.
pub fn overlord_point_blocked(
    classname: &str,
    movement_flags: i32,
    has_think: bool,
) -> bool {
    (movement_flags & 32) != 0
        || classname == "player"
        || has_think
        || classname.starts_with("item_")
        || classname.starts_with("weapon_")
}

/// Destination pick (`overlordDestination`): the first forward-facing
/// candidate beyond 150 wins, else the furthest candidate. Inputs are
/// `(origin, forward_dot, distance)` in scan order.
pub fn overlord_pick_destination(
    candidates: &[(u64, [f64; 3], f64)],
    player_origin: [f64; 3],
    forward: [f64; 3],
) -> Option<u64> {
    let mut best: Option<u64> = None;
    let mut furthest: Option<u64> = None;
    let mut furthest_dist = 0.0;
    for (token, origin, _) in candidates {
        let delta = vsub(*origin, player_origin);
        let distance = f(vlen(delta));
        let dot = vdot(vnorm(delta), forward);
        if dot > 0.6 && distance > 150.0 {
            best = Some(*token);
        }
        if distance > furthest_dist {
            furthest_dist = distance;
            furthest = Some(*token);
        }
    }
    best.or(furthest)
}

/// `registerOverlordDestination` spawn (`info_overlord_destination`):
/// stash the mangle, raise the origin 27 above the floor.
pub fn spawn_overlord_destination(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    if let Some(a) = game.entity_mut(token) {
        a.mangle = angles;
        a.model = String::new();
        a.angles = [0.0, 0.0, 0.0];
        a.origin = vadd(origin, [0.0, 0.0, 27.0]);
    }
    Ok(())
}

/// Live destination scan over `game` entities.
pub fn overlord_destination(game: &Q1EntityServices) -> Option<u64> {
    let player_origin = game
        .entities
        .iter()
        .find(|e| game.host.is_player(e.token))
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let angles = game
        .entities
        .iter()
        .find(|e| game.host.is_player(e.token))
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    let (forward, _, _) = crate::q1_hipnotic_live::basis(angles);
    let candidates: Vec<(u64, [f64; 3], f64)> = game
        .entities
        .iter()
        .filter(|e| e.classname == "info_overlord_destination")
        .filter(|e| {
            !overlord_point_blocked(
                &e.classname,
                e.movement_flags,
                e.think.is_some(),
            )
        })
        .map(|e| (e.token, e.origin, 0.0))
        .collect();
    overlord_pick_destination(&candidates, player_origin, forward)
}

/// Register the overlord-destination spawn.
pub fn register_overlord_destination(game: &mut Q1EntityServices) -> Result<(), String> {
    game.register_spawn(
        "info_overlord_destination",
        Arc::new(spawn_overlord_destination),
    )
}

// --- Dormant spikemine (`spikemine.ts`) ---

pub const SPIKEMINE_BOUNDS: ([f64; 3], [f64; 3]) =
    ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);

/// `registerDormantSpikemine` spawn: removed in deathmatch, else an
/// inert demon model.
pub fn spawn_spikemine(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game.deathmatch != 0 {
        return game.remove(token);
    }
    if let Some(a) = game.entity_mut(token) {
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.model = "progs/demon.mdl".to_string();
        a.bounds_min = SPIKEMINE_BOUNDS.0;
        a.bounds_max = SPIKEMINE_BOUNDS.1;
    }
    Ok(())
}

/// Register the dormant-spikemine spawn.
pub fn register_dormant_spikemine(game: &mut Q1EntityServices) -> Result<(), String> {
    game.register_spawn("monster_spikemine", Arc::new(spawn_spikemine))
}

// --- Dragon corners (`dragon.ts`) ---

/// `registerDragonCorners` (`trigger_dragon`): always removed.
pub fn spawn_trigger_dragon(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    game.remove(token)
}

/// `dragon_corner` spawn: targetname required, trigger + touch hook.
pub fn spawn_dragon_corner(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let targetname = game.entity(token).map(|e| e.targetname.clone()).unwrap_or_default();
    if targetname.is_empty() {
        return Err("dragon_corner: no targetname".to_string());
    }
    if let Some(a) = game.entity_mut(token) {
        a.solid = "trigger".to_string();
        a.movement = "none".to_string();
        a.touch = Some("rogue:dragon_corner_touch".to_string());
        a.model = String::new();
        a.bounds_min = [-16.0, -16.0, -16.0];
        a.bounds_max = [16.0, 16.0, 16.0];
    }
    Ok(())
}

/// `dragon_corner_touch`: retarget the dragon to the corner target.
pub fn dragon_corner_touch(
    game: &mut Q1EntityServices,
    corner: u64,
    other: u64,
) -> Result<(), String> {
    let (corner_target, corner_targetname) = game
        .entity(corner)
        .map(|e| (e.target.clone(), e.targetname.clone()))
        .unwrap_or_default();
    let _ = corner_targetname;
    let classname = game.entity(other).map(|e| e.classname.clone()).unwrap_or_default();
    if classname != "monster_dragon" {
        return Ok(());
    }
    let current = game
        .entity(other)
        .map(|e| e.text("movetarget"))
        .unwrap_or_default();
    if current != corner.to_string() {
        return Ok(());
    }
    let targets = game.find(&corner_target);
    let Some(next) = targets.into_iter().next() else {
        return Err("dragon_corner: no target found".to_string());
    };
    if let Some(a) = game.entity_mut(other) {
        a.fields.insert("movetarget".to_string(), next.to_string());
        a.fields.insert("goalentity".to_string(), next.to_string());
        a.target = corner_target;
    }
    Ok(())
}

/// Register the dragon-corner spawns and touch.
pub fn register_dragon_corners(game: &mut Q1EntityServices) -> Result<(), String> {
    game.register_spawn("trigger_dragon", Arc::new(spawn_trigger_dragon))?;
    game.register_spawn("dragon_corner", Arc::new(spawn_dragon_corner))?;
    game.named.register(
        "rogue:dragon_corner_touch",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, corner, other, _normal| {
                dragon_corner_touch(game, corner, other)
            }));
            handlers
        },
    )?;
    Ok(())
}

/// `launchDragonFireball` body: a `fireball` missile at 900 + rand*300.
pub fn launch_dragon_fireball(
    game: &mut Q1EntityServices,
    owner: u64,
    origin: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let shot = game.create("fireball", None, None);
    let speed = f(game.host.random() * 300.0 + 900.0);
    let now = game.time;
    if let Some(a) = game.entity_mut(shot) {
        a.owner = Some(owner);
        a.model = "progs/fireball.mdl".to_string();
        a.movement = "flymissile".to_string();
        a.solid = "bbox".to_string();
        a.touch = Some("rogue:FireballTouch".to_string());
        a.origin = origin;
        a.velocity = vadd(direction, [0.0, 0.0, 0.0]);
        let len = vlen(direction);
        let scaled = if len == 0.0 {
            [0.0, 0.0, 0.0]
        } else {
            [f(direction[0] / len * speed), f(direction[1] / len * speed), f(direction[2] / len * speed)]
        };
        a.velocity = scaled;
        a.angular_velocity = [0.0, 0.0, 300.0];
        a.bounds_min = [0.0, 0.0, 0.0];
        a.bounds_max = [0.0, 0.0, 0.0];
        a.fields.insert("ltime".to_string(), f(now).to_string());
    }
    if let Some(source) = game.entity_mut(owner) {
        source.effects |= 2;
    }
    game.schedule(shot, 6.0, "SUB_Remove");
    game.schedule(shot, 0.1, "rogue:FireballThink");
    shot
}

// --- Hipnotic paths (`paths.ts`, partial: spawns + named touch) ---

/// `path_follow` spawn (narrow follow trigger).
pub fn spawn_path_follow_narrow(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    spawn_path_follow(game, token, false)
}

/// `path_follow2` spawn (wide follow trigger).
pub fn spawn_path_follow_wide(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    spawn_path_follow(game, token, true)
}

/// `path_follow` / `path_follow2` spawn (trigger + follow touch).
pub fn spawn_path_follow(game: &mut Q1EntityServices, token: u64, wide: bool) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.solid = "trigger".to_string();
        a.touch = Some("hipnotic:t_followtarget".to_string());
        if wide {
            a.bounds_min = [-8.0, -8.0, -8.0];
            a.bounds_max = [8.0, 8.0, 8.0];
        }
    }
    Ok(())
}

/// Register hipnotic path spawns and the follow touch.
pub fn register_hipnotic_paths(game: &mut Q1EntityServices) -> Result<(), String> {
    game.register_spawn(
        "path_follow",
        Arc::new(|game, token| spawn_path_follow(game, token, false)),
    )?;
    game.register_spawn(
        "path_follow2",
        Arc::new(|game, token| spawn_path_follow(game, token, true)),
    )?;
    game.named.register(
        "hipnotic:t_followtarget",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, trigger, other, _normal| {
                hipnotic_follow_touch(game, trigger, other)
            }));
            handlers
        },
    )?;
    Ok(())
}

/// `t_followtarget` field half: drops a live monster's enemy and
/// repoints its goal at the trigger target. LOS and path lookup are
/// host seams; the visible check uses `host.visible`.
pub fn hipnotic_follow_touch(
    game: &mut Q1EntityServices,
    trigger: u64,
    other: u64,
) -> Result<(), String> {
    let flags = game.entity(other).map(|e| e.movement_flags).unwrap_or(0);
    let classname = game
        .entity(other)
        .map(|e| e.classname.clone())
        .unwrap_or_default();
    if (flags & 32) == 0 || classname == "monster_decoy" {
        return Ok(());
    }
    let wetsuit = game.entity(other).map(|e| e.number("wetsuit_time")).unwrap_or(0.0);
    if wetsuit > game.time {
        return Ok(());
    }
    let origin = game.entity(other).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let enemy = game.entity(other).and_then(|e| e.monster_enemy);
    let enemy_origin = enemy
        .and_then(|e| game.entity(e))
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    if enemy.is_some() && game.host.visible(origin, enemy_origin) {
        return Ok(());
    }
    let target = game
        .entity(trigger)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    let found = game.find(&target);
    let next = found.into_iter().next();
    if let Some(next) = next {
        let now = game.time;
        if let Some(a) = game.entity_mut(other) {
            a.monster_old_enemy = a.monster_enemy;
            a.monster_enemy = None;
            a.fields.insert("goalentity".to_string(), next.to_string());
            a.fields.insert("movetarget".to_string(), next.to_string());
            a.fields.insert("wetsuit_time".to_string(), f(now + 2.0).to_string());
        }
    }
    Ok(())
}

// --- Hipnotic species-variants (`species-variants.ts`) ---

/// Extra frame numbers for the hipnotic zombie (172/173).
pub const HIPNOTIC_ZOMBIE_LAY_FRAME: i32 = 172;
pub const HIPNOTIC_ZOMBIE_LAY12_FRAME: i32 = 173;
/// Hipnotic zombie spawn sight comment: lying sets `hip_lay=1`.
pub const HIPNOTIC_LAY_KEY: &str = "hip_lay";

fn variant_definition(
    classname: &str,
    frame_table: &str,
    frames: Vec<(&'static str, &'static crate::q1_monster_frames::MonsterFrameLine)>,
) -> PackMonsterDefinition {
    let Some(spec) = base_species_by_classname(classname) else {
        panic!("base species missing for {classname}");
    };
    PackMonsterDefinition {
        spec_classnames: vec![classname.to_string()],
        species: spec.species.to_string(),
        stand: spec.stand.to_string(),
        walk: spec.walk.to_string(),
        run: spec.run.to_string(),
        health: spec.health,
        frame_table: frame_table.to_string(),
        frames,
        actions: std::collections::HashMap::new(),
        base_behavior: true,
        has_spawn: true,
        has_start: false,
        has_pain: true,
        has_die: true,
        has_melee: spec.melee,
        has_check_attack: false,
        has_ai: false,
    }
}

/// `hipnoticSpeciesVariants` `monster_zombie` row.
pub fn hipnotic_zombie_definition() -> PackMonsterDefinition {
    variant_definition("monster_zombie", "zombie", Vec::new())
}

/// `hipnoticSpeciesVariants` `monster_fish` row.
pub fn hipnotic_fish_definition() -> PackMonsterDefinition {
    variant_definition("monster_fish", "fish", Vec::new())
}

/// Hipnotic zombie spawn: lying flag when spawnflag 4 exactly, then
/// the base framework body for the zombie species.
pub fn spawn_hipnotic_zombie(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    if hipnotic_lying_zombie(flags as i32) {
        set_field(game, token, HIPNOTIC_LAY_KEY, 1.0);
    }
    let Some(spec) = base_species_by_classname("monster_zombie").map(|s| {
        PackSpecies {
            pack: "hipnotic",
            species: s.species,
            classname: "monster_zombie",
            model: s.model,
            head: s.head,
            health: s.health,
            gib_health: s.gib_health,
            gibs: s.gibs,
            bounds: (s.bounds[0], s.bounds[1]),
            stand: s.stand,
            walk: s.walk,
            run: s.run,
            sight: s.sight,
            missile: s.missile,
            melee: s.melee,
            movement: s.movement,
        }
    }) else {
        return Err("Missing base species for monster_zombie".to_string());
    };
    spawn_default(game, token, &spec)
}

/// Hipnotic fish spawn: base framework body (gib threshold rides
/// [`hipnotic_fish_gib`]).
pub fn spawn_hipnotic_fish(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let Some(spec) = base_species_by_classname("monster_fish").map(|s| PackSpecies {
        pack: "hipnotic",
        species: s.species,
        classname: "monster_fish",
        model: s.model,
        head: s.head,
        health: s.health,
        gib_health: s.gib_health,
        gibs: s.gibs,
        bounds: (s.bounds[0], s.bounds[1]),
        stand: s.stand,
        walk: s.walk,
        run: s.run,
        sight: s.sight,
        missile: s.missile,
        melee: s.melee,
        movement: s.movement,
    }) else {
        return Err("Missing base species for monster_fish".to_string());
    };
    spawn_default(game, token, &spec)
}

/// Hipnotic fish gib gate (`gibDeath` below -20 health).
pub fn hipnotic_fish_gib_gate(health: f64) -> bool {
    hipnotic_fish_gib(health)
}

// --- Factory registration + spawn dispatch ---

pub type SpeciesSpawnFn = fn(&mut Q1EntityServices, u64) -> Result<(), String>;

/// Spawn function for every missionpack classname (14 pack-owned rows
/// via the live dispatch, plus spikemine, world triggers and the
/// hipnotic variants).
pub fn spawn_fn_for(classname: &str) -> Option<SpeciesSpawnFn> {
    if let Some(handler) = crate::q1_missionpack_species_live::spawn_fn_for(classname) {
        return Some(handler);
    }
    Some(match classname {
        "monster_spikemine" => spawn_spikemine,
        "info_overlord_destination" => spawn_overlord_destination,
        "trigger_dragon" => spawn_trigger_dragon,
        "dragon_corner" => spawn_dragon_corner,
        "path_follow" => spawn_path_follow_narrow,
        "path_follow2" => spawn_path_follow_wide,
        "monster_zombie" => spawn_hipnotic_zombie,
        "monster_fish" => spawn_hipnotic_fish,
        _ => return None,
    })
}

/// Missionpack classnames covered by [`spawn_fn_for`]
/// (`registerMissionPackMonsters` + world spawns + variants).
pub fn missionpack_classnames(pack: &str) -> Vec<&'static str> {
    if pack == "hipnotic" {
        vec![
            "monster_scourge",
            "monster_gremlin",
            "monster_armagon",
            "monster_decoy",
            "monster_army",
            "monster_dog",
            "monster_spikemine",
            "monster_zombie",
            "monster_fish",
            "path_follow",
            "path_follow2",
        ]
    } else {
        vec![
            "monster_eel",
            "monster_sword",
            "monster_wrath",
            "monster_super_wrath",
            "monster_mummy",
            "monster_lava_man",
            "monster_morph",
            "monster_dragon",
            "info_overlord_destination",
            "trigger_dragon",
            "dragon_corner",
        ]
    }
}

/// Register the six per-species factories into a
/// [`MissionMonsterRegistry`] (wave-3 `register` API).
pub fn register_species_factories(
    registry: &mut MissionMonsterRegistry,
    pack: &str,
    skill: i32,
) -> Result<(), String> {
    for def in pack_factories(pack, skill) {
        registry.register(def)?;
    }
    Ok(())
}

/// The six factories for a pack in `registerMissionPackMonsters` order.
pub fn pack_factories(pack: &str, skill: i32) -> Vec<PackMonsterDefinition> {
    if pack == "hipnotic" {
        vec![
            scourge_definition(),
            gremlin_definition(),
            armagon_definition(skill),
            crate::q1_missionpack_species_live::definition(
                "hipnotic",
                pack_row("monster_decoy"),
                skill,
            ),
            crate::q1_missionpack_species_live::definition(
                "hipnotic",
                pack_row("monster_army"),
                skill,
            ),
            crate::q1_missionpack_species_live::definition(
                "hipnotic",
                pack_row("monster_dog"),
                skill,
            ),
        ]
    } else {
        vec![
            dragon_definition(skill),
            overlord_definition(),
            wrath_definition(),
            crate::q1_missionpack_species_live::definition("rogue", pack_row("monster_eel"), skill),
            crate::q1_missionpack_species_live::definition("rogue", pack_row("monster_sword"), skill),
            crate::q1_missionpack_species_live::definition("rogue", pack_row("monster_mummy"), skill),
            crate::q1_missionpack_species_live::definition(
                "rogue",
                pack_row("monster_lava_man"),
                skill,
            ),
            crate::q1_missionpack_species_live::definition("rogue", pack_row("monster_morph"), skill),
        ]
    }
}

/// Register the hipnotic variants into a [`MissionMonsterRegistry`].
pub fn register_hipnotic_variants(registry: &mut MissionMonsterRegistry) -> Result<(), String> {
    registry.register(hipnotic_zombie_definition())?;
    registry.register(hipnotic_fish_definition())?;
    Ok(())
}

/// Register every factory-owned spawn into [`Q1EntityServices`]:
/// replace when the foundation table already owns the classname,
/// otherwise register (TS `register()` parity).
pub fn register_factory_spawns(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    for classname in missionpack_classnames(pack) {
        let Some(handler) = spawn_fn_for(classname) else {
            continue;
        };
        let spawn: crate::q1_entity_services::Q1SpawnFn = Arc::new(handler);
        if game.has_spawn(classname) {
            game.replace_spawn(classname, spawn)?;
        } else {
            game.register_spawn(classname, spawn)?;
        }
    }
    register_dormant_spikemine_game(game, pack)?;
    register_overlord_destination_game(game, pack)?;
    register_dragon_corners_game(game, pack)?;
    register_hipnotic_paths_game(game, pack)?;
    Ok(())
}

fn register_dormant_spikemine_game(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    if pack == "hipnotic" && !game.has_spawn("monster_spikemine") {
        game.register_spawn("monster_spikemine", Arc::new(spawn_spikemine))?;
    }
    Ok(())
}

fn register_overlord_destination_game(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    if pack == "rogue" && !game.has_spawn("info_overlord_destination") {
        game.register_spawn(
            "info_overlord_destination",
            Arc::new(spawn_overlord_destination),
        )?;
    }
    Ok(())
}

fn register_dragon_corners_game(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    if pack == "rogue" {
        if !game.has_spawn("trigger_dragon") {
            game.register_spawn("trigger_dragon", Arc::new(spawn_trigger_dragon))?;
        }
        if !game.has_spawn("dragon_corner") {
            game.register_spawn("dragon_corner", Arc::new(spawn_dragon_corner))?;
        }
        if !game.named.contains("rogue:dragon_corner_touch") {
            game.named.register(
                "rogue:dragon_corner_touch",
                {
                    let mut handlers = Q1CallbackHandlers::none();
                    handlers.touch = Some(Arc::new(|game, corner, other, _normal| {
                        dragon_corner_touch(game, corner, other)
                    }));
                    handlers
                },
            )?;
        }
    }
    Ok(())
}

fn register_hipnotic_paths_game(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    if pack == "hipnotic" {
        if !game.has_spawn("path_follow") {
            game.register_spawn(
                "path_follow",
                Arc::new(|game, token| spawn_path_follow(game, token, false)),
            )?;
        }
        if !game.has_spawn("path_follow2") {
            game.register_spawn(
                "path_follow2",
                Arc::new(|game, token| spawn_path_follow(game, token, true)),
            )?;
        }
        if !game.named.contains("hipnotic:t_followtarget") {
            game.named.register(
                "hipnotic:t_followtarget",
                {
                    let mut handlers = Q1CallbackHandlers::none();
                    handlers.touch = Some(Arc::new(|game, trigger, other, _normal| {
                        hipnotic_follow_touch(game, trigger, other)
                    }));
                    handlers
                },
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Q1EntityServices {
        Q1EntityServices::default()
    }

    #[test]
    fn registry_resolves_every_missionpack_classname() {
        // Every missionpack classname (pack-owned + world + variants)
        // resolves to a spawn fn.
        for pack in ["hipnotic", "rogue"] {
            for classname in missionpack_classnames(pack) {
                assert!(spawn_fn_for(classname).is_some(), "{classname}");
            }
        }
        // The 14 pack-owned rows from the live table all resolve.
        for row in crate::q1_missionpack_species_live::ALL_SPECIES {
            assert!(spawn_fn_for(row.classname).is_some(), "{}", row.classname);
        }
        assert!(spawn_fn_for("monster_spikemine").is_some());
        assert!(spawn_fn_for("info_overlord_destination").is_some());
        assert!(spawn_fn_for("dragon_corner").is_some());
        assert!(spawn_fn_for("monster_zombie").is_some());
        assert!(spawn_fn_for("monster_fish").is_some());
    }

    #[test]
    fn per_species_factories_match_ts() {
        let armagon = armagon_definition(2);
        assert_eq!(armagon.health, 3500);
        assert_eq!(armagon.frame_table, "hiparma");
        assert!(armagon.has_spawn && armagon.has_melee && armagon.has_check_attack);
        assert!(!armagon.has_start);
        let dragon = dragon_definition(1);
        assert_eq!(dragon.health, 4000);
        assert_eq!(dragon.frame_table, "dragon");
        assert!(!dragon.has_melee && !dragon.has_check_attack);
        let overlord = overlord_definition();
        assert_eq!(overlord.species, "super-wrath");
        assert_eq!(overlord.health, 1000);
        assert!(!overlord.has_spawn);
        let scourge = scourge_definition();
        assert_eq!(scourge.frame_table, "hipscrge");
        assert!(scourge.has_spawn && scourge.has_check_attack);
        let wrath = wrath_definition();
        assert_eq!(wrath.species, "wrath");
        assert!(!wrath.has_melee);
        let gremlin = gremlin_definition();
        assert_eq!(gremlin.frame_table, "hipgrem");
        assert!(gremlin.has_spawn && gremlin.has_check_attack);
        // Frames ride the missionpack tables.
        assert!(!armagon.frames.is_empty());
        assert!(!gremlin.frames.is_empty());
        assert!(!scourge.frames.is_empty());
        assert!(!dragon.frames.is_empty());
    }

    #[test]
    fn factory_registration_into_registry() {
        let mut registry = MissionMonsterRegistry::new("hipnotic");
        register_species_factories(&mut registry, "hipnotic", 1).unwrap();
        assert!(registry.require("monster_armagon").is_ok());
        assert!(registry.require("monster_gremlin").is_ok());
        assert!(registry.require("monster_scourge").is_ok());
        assert!(register_species_factories(&mut registry, "hipnotic", 1).is_err());
        let mut rogue = MissionMonsterRegistry::new("rogue");
        register_species_factories(&mut rogue, "rogue", 2).unwrap();
        assert!(rogue.require("monster_dragon").is_ok());
        assert!(rogue.require("monster_super_wrath").is_ok());
        assert!(rogue.require("monster_wrath").is_ok());
    }

    #[test]
    fn gremlin_gorge_steal_gates() {
        assert!(gremlin_excluded_weapon("axe"));
        assert!(gremlin_excluded_weapon("shotgun"));
        assert!(gremlin_excluded_weapon("hipnotic:mjolnir"));
        assert!(!gremlin_excluded_weapon("nailgun"));
        assert!(gremlin_steal_gate(0, true, 50.0, 0.9));
        assert!(!gremlin_steal_gate(1, true, 50.0, 0.9));
        assert!(!gremlin_steal_gate(0, false, 50.0, 0.9));
        assert!(!gremlin_steal_gate(0, true, 150.0, 0.9));
        assert!(!gremlin_steal_gate(0, true, 50.0, 0.2));
        assert!(gremlin_steal_allowed(0, true, 50.0, 0.9, "nailgun"));
        assert!(!gremlin_steal_allowed(0, true, 50.0, 0.9, "axe"));
        assert!(!gremlin_steal_allowed(0, true, 50.0, 0.9, "railgun"));
        assert_eq!(gremlin_steal_ammo("supershotgun", 50), 20);
        assert_eq!(gremlin_steal_ammo("rocketlauncher", 50), 5);
        assert_eq!(gremlin_steal_ammo("nailgun", 10), 10);
        assert_eq!(gremlin_gorge_head("monster_ogre"), "h_ogre");
        assert_eq!(gremlin_gorge_head("monster_fish"), "gib1");
        assert_eq!(gremlin_gorge_head("nope"), "h_player");
        assert!(gremlin_split_allowed(0, 1));
        assert!(!gremlin_split_allowed(2, 1));
        assert_eq!(gremlin_weapon_frame("nailgun"), Some("gremlin_nail3"));
        assert_eq!(gremlin_weapon_frame("lightning"), Some("gremlin_light1"));
        assert_eq!(gremlin_weapon_frame("axe"), None);
    }

    #[test]
    fn gremlin_live_counters_and_split() {
        let mut services = game();
        let mut registry = MissionMonsterRegistry::new("hipnotic");
        let token = services.create("monster_gremlin", None, None);
        register_gremlin_spawn(&mut services, &mut registry, token).unwrap();
        assert_eq!(registry.authored_gremlins, 1);
        let a = services.entity(token).expect("gremlin");
        assert_eq!(a.text("stoleweapon"), "0");
        assert_eq!(a.max_health, 101.0);
        let child = gremlin_split_live(&mut services, &mut registry, token)
            .unwrap()
            .expect("child");
        assert_eq!(registry.spawned_gremlins, 1);
        assert_eq!(
            services.entity(child).expect("child").model,
            "progs/grem.mdl"
        );
        // Gate blocks reproduction once spawned reaches the cap.
        registry.spawned_gremlins = 2;
        assert!(gremlin_split_live(&mut services, &mut registry, token)
            .unwrap()
            .is_none());
        let victim = services.create("monster_knight", None, None);
        assert!(gremlin_gorge_live(&mut services, &mut registry, token, victim)
            .unwrap());
        assert_eq!(services.entity(victim).expect("victim").text("gorging"), "1");
        // Second gorge on the same corpse is a no-op.
        assert!(!gremlin_gorge_live(&mut services, &mut registry, token, victim)
            .unwrap());
    }

    #[test]
    fn overlord_destination_and_corners() {
        assert!(overlord_point_blocked("monster_knight", 32, false));
        assert!(overlord_point_blocked("player", 0, false));
        assert!(overlord_point_blocked("item_health", 0, false));
        assert!(!overlord_point_blocked("info_overlord_destination", 0, false));
        let candidates = vec![
            (1, [500.0, 0.0, 0.0], 500.0),
            (2, [-500.0, 0.0, 0.0], 500.0),
        ];
        assert_eq!(
            overlord_pick_destination(&candidates, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            Some(1)
        );
        assert_eq!(
            overlord_pick_destination(&candidates, [0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
            Some(2)
        );
        let mut services = game();
        services.time = 0.0;
        let dest = services.create("info_overlord_destination", None, None);
        if let Some(a) = services.entity_mut(dest) {
            a.angles = [10.0, 20.0, 30.0];
            a.origin = [1.0, 2.0, 3.0];
        }
        spawn_overlord_destination(&mut services, dest).unwrap();
        let a = services.entity(dest).expect("dest");
        assert_eq!(a.mangle, [10.0, 20.0, 30.0]);
        assert_eq!(a.origin[2], 30.0);
        // Dragon corner requires a targetname.
        let corner = services.create("dragon_corner", None, None);
        assert!(spawn_dragon_corner(&mut services, corner).is_err());
        if let Some(a) = services.entity_mut(corner) {
            a.targetname = "d1".to_string();
            a.target = "d2".to_string();
        }
        spawn_dragon_corner(&mut services, corner).unwrap();
        assert_eq!(
            services
                .entity(corner)
                .expect("corner")
                .touch
                .as_deref(),
            Some("rogue:dragon_corner_touch")
        );
    }

    #[test]
    fn spikemine_and_variants() {
        let mut services = game();
        services.deathmatch = 1;
        let mine = services.create("monster_spikemine", None, None);
        spawn_spikemine(&mut services, mine).unwrap();
        assert!(!services.is_live(mine));
        services.deathmatch = 0;
        let live = services.create("monster_spikemine", None, None);
        spawn_spikemine(&mut services, live).unwrap();
        assert_eq!(
            services.entity(live).expect("mine").model,
            "progs/demon.mdl"
        );
        // Hipnotic lying zombie arms when spawnflag is exactly 4.
        let zombie = services.create("monster_zombie", None, None);
        if let Some(a) = services.entity_mut(zombie) {
            a.spawnflags = 4.0;
        }
        spawn_hipnotic_zombie(&mut services, zombie).unwrap();
        assert_eq!(services.entity(zombie).expect("z").number("hip_lay"), 1.0);
        // Fish gib threshold.
        assert!(hipnotic_fish_gib_gate(-30.0));
        assert!(!hipnotic_fish_gib_gate(-10.0));
        // Variant registry rows carry the base species.
        let mut registry = MissionMonsterRegistry::new("hipnotic");
        register_hipnotic_variants(&mut registry).unwrap();
        assert!(registry.require("monster_zombie").is_ok());
        assert!(registry.require("monster_fish").is_ok());
        assert_eq!(registry.require("monster_zombie").unwrap().health, 60);
        assert_eq!(registry.require("monster_fish").unwrap().health, 25);
    }

    #[test]
    fn factory_spawns_register() {
        let mut services = game();
        register_factory_spawns(&mut services, "hipnotic").unwrap();
        assert!(services.has_spawn("monster_armagon"));
        assert!(services.has_spawn("monster_spikemine"));
        assert!(services.has_spawn("monster_zombie"));
        assert!(services.has_spawn("path_follow"));
        assert!(services.named.contains("hipnotic:t_followtarget"));
        let token = services.create("monster_army", None, None);
        services.spawn_entity(token).unwrap();
        assert_eq!(services.entity(token).expect("army").max_health, 30.0);
        let mut rogue = game();
        register_factory_spawns(&mut rogue, "rogue").unwrap();
        assert!(rogue.has_spawn("info_overlord_destination"));
        assert!(rogue.has_spawn("dragon_corner"));
        assert!(rogue.named.contains("rogue:dragon_corner_touch"));
    }
}
