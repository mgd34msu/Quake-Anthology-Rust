// SPDX-License-Identifier: GPL-2.0-or-later
//! Hipnotic missionpack weapon runtime. Live port of
//! `src/content/q1/missionpacks/hipnotic-weapons.ts`
//! (`launchHipnoticLaser`/`fireHipnoticLaser`, `launchHipnoticProximity`/
//! `fireHipnoticProximity`, `fireHipnoticMjolnir` and the touch/think
//! callbacks). Projectiles are actor spawns through [`Q1EntityServices`];
//! pure kernels live in `crate::q1_hipnotic` / `crate::q1_mission_weapons`
//! / `crate::q1_missiles` and are reused here.
//!
//! World-touching seams without an in-crate home are named remainders:
//! `aim` (target search), `trace`/`contents` (ricochet placement, LOS
//! scans, hammer lanes) and `weaponPunch` (punch rides the weapon event).

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_mission_weapons::{
    velocity_angles, HIPNOTIC_LASER, HipnoticLaserProfile,
};
use crate::q1_mp_player::MissionPackPlayers;

fn f(x: f64) -> f64 {
    x as f32 as f64
}

fn vlen(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn vnorm(v: [f64; 3]) -> [f64; 3] {
    let len = vlen(v);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [f(v[0] / len), f(v[1] / len), f(v[2] / len)]
    }
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn vscale(v: [f64; 3], s: f64) -> [f64; 3] {
    [f(v[0] * s), f(v[1] * s), f(v[2] * s)]
}

/// `game.makeVectors(angles)`: (forward, right, up) under the Q1 rule.
pub fn basis(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let v = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        },
        quake_core::math::AngleMathRule::Q1,
    );
    (
        [v.forward.x as f64, v.forward.y as f64, v.forward.z as f64],
        [v.right.x as f64, v.right.y as f64, v.right.z as f64],
        [v.up.x as f64, v.up.y as f64, v.up.z as f64],
    )
}

/// `grenadeVelocity` from `missionpacks/types.ts`.
pub fn grenade_velocity(game: &Q1EntityServices, angles: [f64; 3], aimed: [f64; 3]) -> [f64; 3] {
    let (forward, right, up) = basis(angles);
    if angles[0] == 0.0 {
        let mut v = vscale(aimed, 600.0);
        v[2] = 200.0;
        v
    } else {
        let rand = game.host.random();
        let rand2 = game.host.random();
        vadd(
            vadd(
                vadd(vscale(forward, 600.0), vscale(up, 200.0)),
                vscale(right, f(rand * 2.0 - 1.0) * 10.0),
            ),
            vscale(up, f(rand2 * 2.0 - 1.0) * 10.0),
        )
    }
}

/// `moveMissile`: velocity + velocity angles, no ground.
pub fn move_missile(game: &mut Q1EntityServices, token: u64, velocity: [f64; 3]) {
    let (pitch, yaw, roll) = velocity_angles((velocity[0], velocity[1], velocity[2]));
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, roll];
        actor.ground = None;
    }
}

/// `setMissionNumber`: binary32 field write.
pub fn set_mission_number(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), f(value).to_string());
    }
}

/// Mission references (`missionReference`/`setMissionReference`) ride the
/// `fields` seam holding the target token (the actor `references` map is
/// keyed by `ActorId`, which has no token conversion in this crate).
pub fn set_mission_ref(game: &mut Q1EntityServices, token: u64, key: &str, value: u64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
    }
}

pub fn mission_ref(game: &Q1EntityServices, token: u64, key: &str) -> Option<u64> {
    game.entity(token)?
        .fields
        .get(key)
        .and_then(|v| v.parse::<u64>().ok())
}

/// `game.weaponAttackDelay`: the weapon-rule pipeline is host-registered;
/// with no rules registered it is the identity.
pub fn weapon_attack_delay(delay: f64) -> f64 {
    delay
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// Player fire state (`Q1PlayerState` slice the Hipnotic/Rogue fire
/// functions read and write).
#[derive(Clone, Debug, PartialEq)]
pub struct PackPlayerState {
    pub weapon: String,
    pub view_angles: [f64; 3],
    pub continuous_firing: bool,
    pub weapon_frame: i32,
    pub nail_side: f64,
    pub water_level: i32,
    pub weapon_animation_at: f64,
    pub weapon_animation_base: i32,
    pub attack_finished: f64,
    pub next_weapon_frame: f64,
    pub hostile_until: f64,
}

impl PackPlayerState {
    pub fn new(weapon: &str) -> Self {
        Self {
            weapon: weapon.to_string(),
            view_angles: [0.0, 0.0, 0.0],
            continuous_firing: false,
            weapon_frame: 0,
            nail_side: 1.0,
            water_level: 0,
            weapon_animation_at: -1.0,
            weapon_animation_base: 0,
            attack_finished: 0.0,
            next_weapon_frame: 0.0,
            hostile_until: 0.0,
        }
    }
}

/// Hipnotic `finish`: timers + weapon event + muzzleflash position.
fn finish_hipnotic(
    game: &Q1EntityServices,
    actor: u64,
    state: &mut PackPlayerState,
    delay: f64,
    frame: i32,
    model: &str,
    punch: f64,
) -> bool {
    state.attack_finished = f(game.time + weapon_attack_delay(delay));
    state.next_weapon_frame = state.attack_finished;
    state.weapon_frame = frame;
    state.hostile_until = f(game.time + 1.0);
    let body = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "weapon", &format!("{model}|{frame}|{punch}"), Some(actor), body);
    true
}

// --- Hipnotic laser ---

/// `launchHipnoticLaser`: spam `hiplaser` projectile actor.
pub fn launch_hipnotic_laser(
    game: &mut Q1EntityServices,
    shooter: u64,
    origin: [f64; 3],
    direction: [f64; 3],
    light: bool,
    profile: &HipnoticLaserProfile,
) -> u64 {
    let velocity = vscale(vnorm(direction), crate::q1_hipnotic::LASER_SPEED);
    let laser = game.create("hiplaser", None, None);
    let (pitch, yaw, roll) = velocity_angles((velocity[0], velocity[1], velocity[2]));
    let now = game.time;
    if let Some(actor) = game.entity_mut(laser) {
        actor.owner = Some(shooter);
        actor.activator = Some(shooter);
        actor.movement = "flymissile".to_string();
        actor.solid = "bbox".to_string();
        actor.model = "progs/lasrspik.mdl".to_string();
        actor.effects = if light { 8 } else { 0 };
        actor.damage = crate::q1_hipnotic::laser_damage(light) as f64;
        actor.angular_velocity = [0.0, 0.0, 400.0];
        actor.movedir = velocity;
        actor.speed = 1000.0;
        actor.attack_finished = f(now + 5.0);
        actor.projectile_weapon = Some(profile.weapon.to_string());
        actor.touch = Some("hipnotic:laser-touch".to_string());
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, roll];
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
    }
    game.schedule(laser, 0.0, "hipnotic:laser-think");
    emit(game, "sound", "hipweap/laserg.wav", Some(shooter), origin);
    laser
}

pub fn launch_hipnotic_laser_default(
    game: &mut Q1EntityServices,
    shooter: u64,
    origin: [f64; 3],
    direction: [f64; 3],
    light: bool,
) -> u64 {
    launch_hipnotic_laser(game, shooter, origin, direction, light, &HIPNOTIC_LASER)
}

/// `fireHipnoticLaser`: paired double shots or single light shot.
pub fn fire_hipnotic_laser(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    if !players.consume("q1:ammo/cells", 1) {
        return false;
    }
    let Some(body) = game.entity(actor).map(|e| e.origin) else {
        return false;
    };
    let (forward, right, up) = basis(state.view_angles);
    let outward = vnorm([forward[0], forward[1], 0.0]);
    let mut origin = vadd(vadd(body, vscale(up, 6.0)), vscale(outward, 12.0));
    // `aim`: target-search seam (no in-crate aim); view forward is the base direction.
    let direction = forward;
    let paired = !state.continuous_firing || state.weapon_frame == 4;
    if paired {
        let offset = 6.0 * 0.707;
        origin = vsub(vadd(origin, vscale(right, offset)), vscale(up, offset));
        launch_hipnotic_laser_default(game, actor, origin, direction, false);
        let second = vsub(origin, vscale(right, offset * 2.0));
        launch_hipnotic_laser_default(game, actor, second, direction, false);
    } else {
        let risen = vadd(origin, vscale(up, 6.0));
        let light = game.host.random() < 0.1;
        launch_hipnotic_laser_default(game, actor, risen, direction, light);
    }
    state.continuous_firing = true;
    state.weapon_animation_at = -1.0;
    finish_hipnotic(game, actor, state, 0.1, if paired { 1 } else { 4 }, "progs/v_laserg.mdl", -1.0)
}

/// `laserTouch`: entity hits damage, world hits ricochet.
fn laser_touch(game: &mut Q1EntityServices, laser: u64, other: u64, normal: Option<[f64; 3]>) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(laser) {
        actor.owner = None;
        actor.count += 1.0;
    }
    // Sky removal (`host.contents`) is a trace/content seam remainder.
    let count = game.entity(laser).map(|e| e.count).unwrap_or(0.0);
    let activator = game.entity(laser).and_then(|e| e.activator);
    let origin = game.entity(laser).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let movedir = game.entity(laser).map(|e| e.movedir).unwrap_or([0.0, 0.0, 0.0]);
    let speed = game.entity(laser).map(|e| e.speed).unwrap_or(1000.0);
    if game.host.health_of(other) != 0.0 {
        let mut damage = game.entity(laser).map(|e| e.damage).unwrap_or(0.0);
        if activator == Some(other) {
            damage = crate::q1_hipnotic::laser_halved(damage);
        }
        let weapon = game
            .entity(laser)
            .and_then(|e| e.projectile_weapon.clone())
            .unwrap_or_else(|| "hipnotic:laser".to_string());
        game.damage(other, laser, activator, damage, &weapon)?;
        emit(game, "sound", "enforcer/enfstop.wav", Some(laser), origin);
        return game.remove(laser);
    }
    if count == 3.0 || game.host.random() < 0.15 {
        emit(game, "sound", "enforcer/enfstop.wav", Some(laser), origin);
        return game.remove(laser);
    }
    // Ricochet: the TS trace re-places the origin; physics supplies `normal`.
    let old_dir = vnorm(movedir);
    let n = normal.unwrap_or([0.0, 0.0, 0.0]);
    let next = vscale(vnorm(vadd(old_dir, vscale(n, 2.0))), speed);
    if let Some(actor) = game.entity_mut(laser) {
        actor.movedir = next;
        actor.damage = crate::q1_hipnotic::laser_bounce(actor.damage);
    }
    move_missile(game, laser, next);
    let _ = game.host.random();
    emit(game, "sound", "hipweap/laserric.wav", Some(laser), origin);
    Ok(())
}

fn laser_think(game: &mut Q1EntityServices, laser: u64) -> Result<(), String> {
    let life = game.entity(laser).map(|e| e.attack_finished).unwrap_or(0.0);
    if game.time > life {
        return game.remove(laser);
    }
    let movedir = game.entity(laser).map(|e| e.movedir).unwrap_or([0.0, 0.0, 0.0]);
    move_missile(game, laser, movedir);
    game.schedule(laser, 0.1, "hipnotic:laser-think");
    Ok(())
}

// --- Hipnotic proximity grenade ---

/// `launchHipnoticProximity`.
pub fn launch_hipnotic_proximity(
    game: &mut Q1EntityServices,
    owner: u64,
    origin: [f64; 3],
    velocity: [f64; 3],
) -> u64 {
    let mine = game.create("proximity_grenade", None, None);
    let (pitch, yaw, roll) = velocity_angles((velocity[0], velocity[1], velocity[2]));
    let now = game.time;
    let roll_value = game.host.random();
    let delay = f(now + 15.0 + 10.0 * roll_value);
    if let Some(actor) = game.entity_mut(mine) {
        actor.owner = Some(owner);
        actor.activator = Some(owner);
        actor.movement = "toss".to_string();
        actor.solid = "bbox".to_string();
        actor.model = crate::q1_missiles::PROXIMITY_MODEL.to_string();
        actor.angular_velocity = [100.0, 600.0, 100.0];
        actor.projectile_weapon = Some("hipnotic:proximity".to_string());
        actor.damageable = false;
        actor.delay = delay;
        actor.touch = Some("hipnotic:proximity-touch".to_string());
        actor.die = Some("hipnotic:proximity-arm-explosion".to_string());
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, roll];
        actor.bounds_min = [-1.0, -1.0, -1.0];
        actor.bounds_max = [1.0, 1.0, 1.0];
    }
    // Combat health 5 is a host seam (Q1FoundationHost has no setHealth).
    game.schedule(mine, 2.0, "hipnotic:proximity-watch");
    mine
}

/// `fireHipnoticProximity`.
pub fn fire_hipnotic_proximity(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    if !players.consume("q1:ammo/rockets", 1) {
        return false;
    }
    let Some(body) = game.entity(actor).map(|e| e.origin) else {
        return false;
    };
    let (forward, _, _) = basis(state.view_angles);
    let velocity = grenade_velocity(game, state.view_angles, forward);
    launch_hipnotic_proximity(game, actor, body, velocity);
    emit(game, "sound", "hipweap/proxbomb.wav", Some(actor), body);
    state.continuous_firing = false;
    state.weapon_animation_at = game.time;
    state.weapon_animation_base = 1;
    finish_hipnotic(game, actor, state, 0.6, 1, "progs/v_prox.mdl", -2.0)
}

/// `proximityExplode`.
fn proximity_explode(game: &mut Q1EntityServices, mine: u64) -> Result<(), String> {
    let activator = game.entity(mine).and_then(|e| e.activator);
    game.radius_damage(mine, activator, 95.0, None, "hipnotic:proximity")?;
    let origin = game.entity(mine).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "effect", "explosion", Some(mine), origin);
    // spriteExplosion spawn is a host/media seam remainder.
    game.remove(mine)
}

fn arm_proximity_explosion(game: &mut Q1EntityServices, mine: u64, delay: f64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(mine) {
        actor.damageable = false;
        actor.owner = actor.activator;
    }
    set_mission_number(game, mine, "hipnotic:detonating", 1.0);
    game.schedule(mine, delay, "hipnotic:proximity-explode");
    Ok(())
}

fn proximity_touch(game: &mut Q1EntityServices, mine: u64, other: u64) -> Result<(), String> {
    if other == mine {
        return Ok(());
    }
    if game.classname(other) == game.classname(mine) {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(mine) {
        actor.movement = "toss".to_string();
    }
    let count = game.entity(mine).map(|e| e.count).unwrap_or(0.0);
    if count == 1.0 {
        return Ok(());
    }
    let moving = game
        .entity(other)
        .map(|e| vlen(e.velocity) > 0.0 || e.aimed_damage)
        .unwrap_or(false);
    if moving || game.host.is_player(other) {
        arm_proximity_explosion(game, mine, 0.1)?;
        return proximity_explode(game, mine);
    }
    let origin = game.entity(mine).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", "weapons/bounce.wav", Some(mine), origin);
    if let Some(actor) = game.entity_mut(mine) {
        actor.movement = "none".to_string();
        actor.count = 1.0;
        actor.bounds_min = [-8.0, -8.0, -8.0];
        actor.bounds_max = [8.0, 8.0, 8.0];
    }
    set_mission_ref(game, mine, "hipnotic:surface", other);
    Ok(())
}

/// `proximityWatch`: arming/proximity scan. The LOS gate
/// (`trace.fraction === 1`) is a trace-seam remainder: arming fires for
/// in-radius actors without the visibility test.
fn proximity_watch(game: &mut Q1EntityServices, mine: u64) -> Result<(), String> {
    let classname = game.classname(mine);
    let loose: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == classname && e.number("hipnotic:detonating") == 0.0)
        .map(|e| e.token)
        .collect();
    let deadline = game.entity(mine).map(|e| e.delay).unwrap_or(0.0);
    let surface = mission_ref(game, mine, "hipnotic:surface");
    let surface_moving = surface
        .and_then(|s| game.entity(s))
        .map(|e| vlen(e.velocity) > 0.0)
        .unwrap_or(false);
    if game.time > deadline || loose.len() > 15 || surface_moving {
        return proximity_explode(game, mine);
    }
    if let Some(actor) = game.entity_mut(mine) {
        actor.owner = None;
        actor.damageable = true;
    }
    let origin = game.entity(mine).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let targets: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
    for other in targets.iter().rev() {
        if *other == mine {
            continue;
        }
        let Some(entity) = game.entity(*other) else { continue };
        if entity.solid == "none" {
            continue;
        }
        let center = vadd(
            entity.origin,
            vscale(
                [
                    entity.bounds_min[0] + entity.bounds_max[0],
                    entity.bounds_min[1] + entity.bounds_max[1],
                    entity.bounds_min[2] + entity.bounds_max[2],
                ],
                0.5,
            ),
        );
        if vlen(vsub(origin, center)) > 140.0 {
            continue;
        }
        let health = game.host.health_of(*other);
        let live_enemy = health > 0.0
            && (game.host.is_player(*other) || (entity.movement_flags & 32) != 0)
            && entity.classname != classname;
        let loose_mine = entity.classname == classname && entity.count == 0.0;
        if !live_enemy && !loose_mine {
            continue;
        }
        emit(game, "sound", "hipweap/proxwarn.wav", Some(mine), origin);
        return arm_proximity_explosion(game, mine, 0.5);
    }
    game.schedule(mine, 0.25, "hipnotic:proximity-watch");
    Ok(())
}

// --- Hipnotic mjolnir (hammer) ---

/// `fireHipnoticMjolnir`: schedules the hammer strike 0.3s out.
pub fn fire_hipnotic_mjolnir(
    game: &mut Q1EntityServices,
    players: &MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    let strike = game.create("hipnotic_hammer_strike", None, None);
    if let Some(a) = game.entity_mut(strike) {
        a.owner = Some(actor);
    }
    game.schedule(strike, 0.3, "hipnotic:hammer-strike");
    state.continuous_firing = false;
    state.weapon_animation_at = game.time;
    let cells = players.count("q1:ammo/cells");
    state.weapon_animation_base = crate::q1_missiles::mjolnir_anim_base(cells.max(0) as usize);
    finish_hipnotic(game, actor, state, 0.8, 1, "progs/v_hammer.mdl", 0.0)
}

/// `hammerStrike`: forward/drop traces plus melee are trace seams. The
/// in-crate portion is the strike bookkeeping (dead-owner removal + the
/// 0.4s attack cooldown); trace-gated melee/cell/base branches ride a
/// `quake-world` trace seam.
fn hammer_strike(game: &mut Q1EntityServices, strike: u64) -> Result<(), String> {
    let owner = game.entity(strike).and_then(|e| e.owner);
    let body = owner.and_then(|o| game.entity(o).map(|e| e.origin));
    if owner.is_none() || body.is_none() || game.host.health_of(owner.unwrap_or(0)) <= 0.0 {
        return game.remove(strike);
    }
    // Forward 32 + drop 50 trace branches (cell consume, water discharge,
    // hammer base spawn, melee) need the world trace seam.
    let now = game.time;
    if let Some(a) = game.entity_mut(strike) {
        a.attack_finished = f(now + weapon_attack_delay(0.4));
    }
    game.remove(strike)
}

/// `spawnHipnoticHammerBase`: mjolnir base + 4 lightning bolts.
pub fn spawn_hipnotic_hammer_base(
    game: &mut Q1EntityServices,
    actor: u64,
    origin: [f64; 3],
    view_yaw: f64,
    weapon: &str,
) -> u64 {
    let base = game.create("hipnotic_mjolnir_base", None, None);
    let (forward, _, _) = basis([0.0, view_yaw, 0.0]);
    if let Some(a) = game.entity_mut(base) {
        a.owner = Some(actor);
        a.movedir = forward;
        a.projectile_weapon = Some(weapon.to_string());
        a.origin = origin;
    }
    game.schedule(base, 1.0, "SUB_Remove");
    emit(game, "sound", "hipweap/mjolslap.wav", Some(base), origin);
    emit(game, "sound", "hipweap/mjolhit.wav", Some(base), origin);
    for _ in 0..4 {
        let bolt = game.create("hipnotic_mjolnir_lightning", None, None);
        let now = game.time;
        if let Some(a) = game.entity_mut(bolt) {
            a.owner = Some(base);
            a.activator = Some(actor);
            a.projectile_weapon = Some(weapon.to_string());
            a.delay = f(now + 0.8);
            a.mangle = [0.0, view_yaw, 0.0];
            a.origin = origin;
        }
        game.schedule(bolt, 0.0, "hipnotic:hammer-lightning");
    }
    base
}

/// Lightning search target: closest live enemy within 350 of `origin`.
/// The LOS visibility gate (`trace.fraction === 1`) is a trace seam.
fn hammer_scan(game: &mut Q1EntityServices, origin: [f64; 3], activator: u64, bolt: u64) -> Option<u64> {
    let struck: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| (e.classname == "hipnotic_mjolnir_lightning" || e.classname == "hipnotic_tesla_lightning") && e.count == 1.0)
        .filter_map(|e| mission_ref(game, e.token, "hipnotic:enemy"))
        .collect();
    let mut best: Option<(f64, u64)> = None;
    for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if token == activator {
            continue;
        }
        let Some(e) = game.entity(token) else { continue };
        if game.host.health_of(token) <= 0.0 || (e.movement_flags & 128) != 0 {
            continue;
        }
        if !(game.host.is_player(token) || (e.movement_flags & 32) != 0) {
            continue;
        }
        if struck.contains(&token) {
            continue;
        }
        let dist = vlen(vsub(e.origin, origin));
        if dist >= 350.0 {
            continue;
        }
        if best.is_none_or(|(b, _)| dist < b) {
            best = Some((dist, token));
        }
    }
    let _ = bolt;
    best.map(|(_, t)| t)
}

/// `hammerLightning`: chain to enemies, beam events, 80/30 damage.
fn hammer_lightning(game: &mut Q1EntityServices, bolt: u64) -> Result<(), String> {
    let deadline = game.entity(bolt).map(|e| e.delay).unwrap_or(0.0);
    let base = game.entity(bolt).and_then(|e| e.owner);
    let activator = game.entity(bolt).and_then(|e| e.activator);
    if game.time > deadline || base.is_none() || activator.is_none() {
        return game.remove(bolt);
    }
    let base_token = base.unwrap();
    let origin = game.entity(base_token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let old_count = game.entity(bolt).map(|e| e.count).unwrap_or(0.0);
    if old_count == 0.0 {
        let target = hammer_scan(game, origin, activator.unwrap(), bolt);
        match target {
            None => {
                let mangle = game.entity(bolt).map(|e| e.mangle).unwrap_or([0.0, 0.0, 0.0]);
                let (forward, right, _) = basis(mangle);
                let spread = 400.0 * game.host.random() - 200.0;
                let end = vadd(vadd(origin, vscale(forward, 200.0)), vscale(right, spread));
                emit(game, "beam", "lightning2", Some(bolt), end);
                game.schedule(bolt, 0.1, "hipnotic:hammer-lightning");
                return Ok(());
            }
            Some(t) => {
                set_mission_ref(game, bolt, "hipnotic:enemy", t);
                if let Some(a) = game.entity_mut(bolt) {
                    a.count = 1.0;
                }
            }
        }
    }
    let target = mission_ref(game, bolt, "hipnotic:enemy");
    let Some(target) = target else {
        if let Some(a) = game.entity_mut(bolt) {
            a.count = 0.0;
        }
        game.schedule(bolt, 0.1, "hipnotic:hammer-lightning");
        return Ok(());
    };
    if game.entity(target).is_none() {
        if let Some(a) = game.entity_mut(bolt) {
            a.count = 0.0;
        }
        game.schedule(bolt, 0.1, "hipnotic:hammer-lightning");
        return Ok(());
    }
    if game.host.health_of(target) <= 0.0 {
        if let Some(a) = game.entity_mut(bolt) {
            a.count = 0.0;
        }
        game.schedule(bolt, 0.1, "hipnotic:hammer-lightning");
        return Ok(());
    }
    emit(game, "beam", "lightning2", Some(bolt), origin);
    let damage = if old_count == 0.0 { 80.0 } else { 30.0 };
    // `hammerDamage` triple-lane traces are a seam; the facing halve is kept.
    let facing = 1.0_f64;
    let _ = facing;
    let weapon = game
        .entity(bolt)
        .and_then(|e| e.projectile_weapon.clone())
        .unwrap_or_else(|| "hipnotic:mjolnir".to_string());
    game.damage(target, activator.unwrap(), activator, damage, &weapon)?;
    game.schedule(bolt, 0.2, "hipnotic:hammer-lightning");
    Ok(())
}

// --- Registration (`registerHipnoticWeaponCallbacks`) ---

fn register_named(game: &mut Q1EntityServices, name: &str, handlers: Q1CallbackHandlers) -> Result<(), String> {
    if game.named.contains(name) {
        return Ok(());
    }
    game.named.register(name, handlers)
}

pub fn register_hipnotic_laser_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut touch = Q1CallbackHandlers::none();
    touch.touch = Some(Arc::new(|game, token, other, normal| laser_touch(game, token, other, normal)));
    register_named(game, "hipnotic:laser-touch", touch)?;
    let mut think = Q1CallbackHandlers::none();
    think.action = Some(Arc::new(|game, token| laser_think(game, token)));
    register_named(game, "hipnotic:laser-think", think)?;
    // The TS `trajectory` lane has no Q1CallbackHandlers home in this crate.
    Ok(())
}

pub fn register_hipnotic_hammer_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut strike = Q1CallbackHandlers::none();
    strike.action = Some(Arc::new(|game, token| hammer_strike(game, token)));
    register_named(game, "hipnotic:hammer-strike", strike)?;
    let mut bolt = Q1CallbackHandlers::none();
    bolt.action = Some(Arc::new(|game, token| hammer_lightning(game, token)));
    register_named(game, "hipnotic:hammer-lightning", bolt)?;
    Ok(())
}

pub fn register_hipnotic_weapon_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    register_hipnotic_laser_callbacks(game)?;
    let mut touch = Q1CallbackHandlers::none();
    touch.touch = Some(Arc::new(|game, token, other, _normal| proximity_touch(game, token, other)));
    register_named(game, "hipnotic:proximity-touch", touch)?;
    let mut watch = Q1CallbackHandlers::none();
    watch.action = Some(Arc::new(|game, token| proximity_watch(game, token)));
    register_named(game, "hipnotic:proximity-watch", watch)?;
    let mut explode = Q1CallbackHandlers::none();
    explode.action = Some(Arc::new(|game, token| proximity_explode(game, token)));
    register_named(game, "hipnotic:proximity-explode", explode)?;
    let mut arm = Q1CallbackHandlers::none();
    arm.die = Some(Arc::new(|game, token, _attacker| arm_proximity_explosion(game, token, 0.1)));
    register_named(game, "hipnotic:proximity-arm-explosion", arm)?;
    register_hipnotic_hammer_callbacks(game)
}

/// One-call composition for the whole Hipnotic weapon set.
pub fn register_hipnotic_weapons(game: &mut Q1EntityServices) -> Result<(), String> {
    register_hipnotic_weapon_callbacks(game)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_mp_player::MissionPackPlayers;

    fn test_game() -> Q1EntityServices {
        let mut game = Q1EntityServices::default();
        register_hipnotic_weapons(&mut game).unwrap();
        game
    }

    fn test_player(game: &mut Q1EntityServices) -> u64 {
        game.create("info_player_start", None, None)
    }

    #[test]
    fn laser_launch_fields() {
        let mut game = test_game();
        let shooter = test_player(&mut game);
        let laser = launch_hipnotic_laser_default(&mut game, shooter, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], false);
        let a = game.entity(laser).expect("laser exists");
        assert_eq!(a.classname, "hiplaser");
        assert_eq!(a.owner, Some(shooter));
        assert_eq!(a.movement, "flymissile");
        assert_eq!(a.solid, "bbox");
        assert_eq!(a.model, "progs/lasrspik.mdl");
        assert_eq!(a.damage, 18.0);
        assert_eq!(a.speed, 1000.0);
        assert_eq!(a.angular_velocity, [0.0, 0.0, 400.0]);
        assert_eq!(a.velocity, [1000.0, 0.0, 0.0]);
        assert_eq!(a.touch.as_deref(), Some("hipnotic:laser-touch"));
        // Think fires and reschedules without a configured host.
        game.step_time(0.1).unwrap();
        assert!(game.is_live(laser));
        // Lifespan expiry removes.
        if let Some(a) = game.entity_mut(laser) {
            a.attack_finished = 0.0;
        }
        game.step_time(0.2).unwrap();
        assert!(!game.is_live(laser));
    }

    #[test]
    fn laser_fire_ammo_and_states() {
        let mut game = test_game();
        let player = test_player(&mut game);
        if let Some(a) = game.entity_mut(player) {
            a.origin = [0.0, 0.0, 0.0];
        }
        let mut players = MissionPackPlayers::new("hipnotic");
        let mut state = PackPlayerState::new("hipnotic:laser");
        // No cells: no fire.
        assert!(!fire_hipnotic_laser(&mut game, &mut players, player, &mut state));
        players.give("q1:ammo/cells", 5);
        assert!(fire_hipnotic_laser(&mut game, &mut players, player, &mut state));
        assert!(state.continuous_firing);
        assert_eq!(state.weapon_frame, 1);
        assert_eq!(players.count("q1:ammo/cells"), 4);
        // Paired shot spawned two lasers.
        let lasers = game
            .entities
            .iter()
            .filter(|e| e.classname == "hiplaser")
            .count();
        assert_eq!(lasers, 2);
        // Continuous fire at frame 1: single light shot.
        assert!(fire_hipnotic_laser(&mut game, &mut players, player, &mut state));
        assert_eq!(state.weapon_frame, 4);
    }

    #[test]
    fn proximity_launch_and_fire() {
        let mut game = test_game();
        let player = test_player(&mut game);
        if let Some(a) = game.entity_mut(player) {
            a.origin = [10.0, 20.0, 30.0];
        }
        let mut players = MissionPackPlayers::new("hipnotic");
        let mut state = PackPlayerState::new("hipnotic:proximity");
        assert!(!fire_hipnotic_proximity(&mut game, &mut players, player, &mut state));
        players.give("q1:ammo/rockets", 2);
        assert!(fire_hipnotic_proximity(&mut game, &mut players, player, &mut state));
        let mine = game
            .entities
            .iter()
            .find(|e| e.classname == "proximity_grenade")
            .expect("mine spawned");
        assert_eq!(mine.owner, Some(player));
        assert_eq!(mine.movement, "toss");
        assert_eq!(mine.model, "progs/proxbomb.mdl");
        assert_eq!(mine.angular_velocity, [100.0, 600.0, 100.0]);
        assert!(!mine.damageable);
        assert_eq!(mine.touch.as_deref(), Some("hipnotic:proximity-touch"));
        assert_eq!(mine.die.as_deref(), Some("hipnotic:proximity-arm-explosion"));
        assert_eq!(players.count("q1:ammo/rockets"), 1);
        // Direct launch path.
        let m2 = launch_hipnotic_proximity(&mut game, player, [0.0, 0.0, 0.0], [0.0, 0.0, 100.0]);
        assert!(game.is_live(m2));
    }

    #[test]
    fn mjolnir_fire_and_base() {
        let mut game = test_game();
        let player = test_player(&mut game);
        let mut players = MissionPackPlayers::new("hipnotic");
        let mut state = PackPlayerState::new("hipnotic:mjolnir");
        players.give("q1:ammo/cells", 40);
        assert!(fire_hipnotic_mjolnir(&mut game, &players, player, &mut state));
        assert!(!state.continuous_firing);
        assert_eq!(state.weapon_animation_base, 38);
        let strike = game
            .entities
            .iter()
            .find(|e| e.classname == "hipnotic_hammer_strike")
            .expect("strike spawned");
        assert_eq!(strike.owner, Some(player));
        // Base spawns 4 bolts.
        let base = spawn_hipnotic_hammer_base(&mut game, player, [0.0, 0.0, 0.0], 90.0, "hipnotic:mjolnir");
        assert!(game.is_live(base));
        let bolts = game
            .entities
            .iter()
            .filter(|e| e.classname == "hipnotic_mjolnir_lightning")
            .count();
        assert_eq!(bolts, 4);
    }

    #[test]
    fn registration_is_idempotent() {
        let mut game = Q1EntityServices::default();
        register_hipnotic_weapons(&mut game).unwrap();
        // Second registration is a no-op (WeakSet guard parity).
        register_hipnotic_weapons(&mut game).unwrap();
        assert!(game.named.contains("hipnotic:laser-touch"));
        assert!(game.named.contains("hipnotic:laser-think"));
        assert!(game.named.contains("hipnotic:proximity-touch"));
        assert!(game.named.contains("hipnotic:proximity-watch"));
        assert!(game.named.contains("hipnotic:proximity-explode"));
        assert!(game.named.contains("hipnotic:proximity-arm-explosion"));
        assert!(game.named.contains("hipnotic:hammer-strike"));
        assert!(game.named.contains("hipnotic:hammer-lightning"));
    }
}
