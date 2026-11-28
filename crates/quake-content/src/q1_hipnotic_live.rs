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
use crate::q1_mission_weapons::{velocity_angles, HipnoticLaserProfile, HIPNOTIC_LASER};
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

fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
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
    let body = game
        .entity(actor)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(
        game,
        "weapon",
        &format!("{model}|{frame}|{punch}"),
        Some(actor),
        body,
    );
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
    finish_hipnotic(
        game,
        actor,
        state,
        0.1,
        if paired { 1 } else { 4 },
        "progs/v_laserg.mdl",
        -1.0,
    )
}

/// `laserTouch`: entity hits damage, world hits ricochet.
fn laser_touch(
    game: &mut Q1EntityServices,
    laser: u64,
    other: u64,
    normal: Option<[f64; 3]>,
) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(laser) {
        actor.owner = None;
        actor.count += 1.0;
    }
    // Sky removal (`host.contents`) is a trace/content seam remainder.
    let count = game.entity(laser).map(|e| e.count).unwrap_or(0.0);
    let activator = game.entity(laser).and_then(|e| e.activator);
    let origin = game
        .entity(laser)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let movedir = game
        .entity(laser)
        .map(|e| e.movedir)
        .unwrap_or([0.0, 0.0, 0.0]);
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
    let movedir = game
        .entity(laser)
        .map(|e| e.movedir)
        .unwrap_or([0.0, 0.0, 0.0]);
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
        actor.max_health = 5.0;
        actor.delay = delay;
        actor.touch = Some("hipnotic:proximity-touch".to_string());
        actor.die = Some("hipnotic:proximity-arm-explosion".to_string());
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, roll];
        actor.bounds_min = [-1.0, -1.0, -1.0];
        actor.bounds_max = [1.0, 1.0, 1.0];
    }
    game.set_health(mine, 5.0);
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
    let origin = game
        .entity(mine)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "effect", "explosion", Some(mine), origin);
    // spriteExplosion spawn is a host/media seam remainder.
    game.remove(mine)
}

fn arm_proximity_explosion(
    game: &mut Q1EntityServices,
    mine: u64,
    delay: f64,
) -> Result<(), String> {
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
    let origin = game
        .entity(mine)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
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

/// `proximityWatch` (`ProximityBomb` in `quakec_hipnotic/weapons.qc`):
/// scans within 140u and verifies line-of-sight (`traceline(..., TRUE, self)`)
/// before arming a 0.5s detonation.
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
    let origin = game
        .entity(mine)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let targets: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
    for other in targets.iter().rev() {
        if *other == mine {
            continue;
        }
        let Some(entity) = game.entity(*other) else {
            continue;
        };
        if entity.solid == "none" {
            continue;
        }
        let target_origin = entity.origin;
        let center = vadd(
            target_origin,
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
        let los = game.trace(origin, target_origin, Some(mine), false);
        if los.fraction != 1.0 && los.actor != Some(*other) {
            continue;
        }
        emit(game, "sound", "hipweap/proxwarn.wav", Some(mine), origin);
        return arm_proximity_explosion(game, mine, 0.5);
    }
    game.schedule(mine, 0.25, "hipnotic:proximity-watch");
    Ok(())
}

// --- Hipnotic mjolnir (hammer) ---

fn consume_mjolnir_cells(game: &mut Q1EntityServices, owner: u64, amount: i32, origin: [f64; 3]) {
    if amount <= 0 {
        return;
    }
    let has_field = game
        .entity(owner)
        .map(|e| e.fields.contains_key("inv:q1:ammo/cells"))
        .unwrap_or(false);
    if has_field {
        let current = crate::q1_spawns2::inv_count(game, owner, "q1:ammo/cells");
        let next = (current - amount).max(0);
        if let Some(actor) = game.entity_mut(owner) {
            actor
                .fields
                .insert("inv:q1:ammo/cells".to_string(), format!("{next}"));
        }
    }
    emit(
        game,
        "inventory-consume",
        &format!("q1:ammo/cells:{amount}"),
        Some(owner),
        origin,
    );
}

/// `fireHipnoticMjolnir`: schedules the hammer strike 0.3s out.
pub fn fire_hipnotic_mjolnir(
    game: &mut Q1EntityServices,
    players: &MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    let strike = game.create("hipnotic_hammer_strike", None, None);
    let cells = players.count("q1:ammo/cells").max(0);
    if let Some(a) = game.entity_mut(strike) {
        a.owner = Some(actor);
        a.mangle = state.view_angles;
        a.projectile_weapon = Some(state.weapon.clone());
    }
    set_mission_number(game, strike, "hipnotic:has_view_angles", 1.0);
    set_mission_number(
        game,
        strike,
        "hipnotic:water_level",
        state.water_level as f64,
    );
    set_mission_number(game, strike, "hipnotic:cells", cells as f64);
    game.schedule(strike, 0.3, "hipnotic:hammer-strike");
    state.continuous_firing = false;
    state.weapon_animation_at = game.time;
    state.weapon_animation_base = crate::q1_missiles::mjolnir_anim_base(cells as usize);
    finish_hipnotic(game, actor, state, 0.8, 1, "progs/v_hammer.mdl", 0.0)
}

/// `hammerStrike` (`HIP_FireMjolnir` + `HIP_FireMjolnirLightning` in
/// `quakec_hipnotic/weapons.qc`):
/// - Forward 32u trace; if unobstructed and `cells >= 15`, trace 50u down.
/// - If `0.3 < drop.fraction < 1.0`: underwater (`waterlevel > 1`) discharges
///   all cells for `35 * cells` radius damage; otherwise consumes 15 cells and
///   spawns the Mjolnir floor lightning base (`attack_finished = time + 1.5`).
/// - Otherwise melee hit deals 50 damage (70 to `monster_zombie`), wall impact
///   plays `hipweap/mjoltink.wav`, air whiff plays `knight/sword1.wav`
///   (`attack_finished = time + 0.4`).
fn hammer_strike(game: &mut Q1EntityServices, strike: u64) -> Result<(), String> {
    let owner = game.entity(strike).and_then(|e| e.owner);
    let owner_origin = owner.and_then(|o| game.entity(o).map(|e| e.origin));
    let (Some(owner), Some(owner_origin)) = (owner, owner_origin) else {
        return game.remove(strike);
    };
    if game.host.health_of(owner) <= 0.0 {
        return game.remove(strike);
    }

    let view_angles = if game
        .entity(strike)
        .map(|e| e.number("hipnotic:has_view_angles") != 0.0)
        .unwrap_or(false)
    {
        game.entity(strike).map(|e| e.mangle).unwrap_or([0.0; 3])
    } else {
        game.entity(owner)
            .map(|e| {
                if vlen(e.mangle) > 0.0 {
                    e.mangle
                } else {
                    e.angles
                }
            })
            .unwrap_or([0.0; 3])
    };
    let weapon = game
        .entity(strike)
        .and_then(|e| e.projectile_weapon.clone())
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| "hipnotic:mjolnir".to_string());
    let cells = if game
        .entity(owner)
        .map(|e| e.fields.contains_key("inv:q1:ammo/cells"))
        .unwrap_or(false)
    {
        crate::q1_spawns2::inv_count(game, owner, "q1:ammo/cells").max(0)
    } else {
        game.entity(strike)
            .map(|e| e.number("hipnotic:cells") as i32)
            .unwrap_or(0)
            .max(0)
    };
    let water_level = if game
        .entity(owner)
        .map(|e| e.fields.contains_key("waterlevel") || e.fields.contains_key("water_level"))
        .unwrap_or(false)
    {
        game.entity(owner)
            .map(|e| {
                if e.fields.contains_key("waterlevel") {
                    e.number("waterlevel") as i32
                } else {
                    e.number("water_level") as i32
                }
            })
            .unwrap_or(0)
    } else {
        game.entity(strike)
            .map(|e| e.number("hipnotic:water_level") as i32)
            .unwrap_or(0)
    };

    let (forward, _, up) = basis(view_angles);
    let source = vadd(owner_origin, [0.0, 0.0, 16.0]);
    let forward_end = vadd(source, vscale(forward, 32.0));
    let mut trace = game.trace(source, forward_end, Some(owner), true);
    let now = game.time;

    if trace.fraction == 1.0 && cells >= 15 {
        let drop_end = vsub(forward_end, vscale(up, 50.0));
        let drop_trace = game.trace(forward_end, drop_end, Some(owner), true);
        if drop_trace.fraction > 0.3 && drop_trace.fraction < 1.0 {
            if water_level > 1 {
                consume_mjolnir_cells(game, owner, cells, owner_origin);
                game.radius_damage(
                    owner,
                    Some(owner),
                    f(35.0 * cells as f64),
                    None,
                    "hipnotic:mjolnir-discharge",
                )?;
            } else {
                consume_mjolnir_cells(game, owner, 15, owner_origin);
                let base_origin = vadd(drop_trace.end, vscale(drop_trace.normal, 0.125));
                spawn_hipnotic_hammer_base_angled(game, owner, base_origin, view_angles, &weapon);
            }
            let finished = f(now + weapon_attack_delay(1.5));
            if let Some(a) = game.entity_mut(owner) {
                a.attack_finished = finished;
            }
            if let Some(a) = game.entity_mut(strike) {
                a.attack_finished = finished;
            }
            return game.remove(strike);
        }
        trace = drop_trace;
    }

    let org = vsub(trace.end, vscale(forward, 4.0));
    let hit_damageable = trace
        .actor
        .and_then(|t| game.entity(t).map(|e| (t, e.damageable)))
        .filter(|(_, damageable)| *damageable)
        .map(|(t, _)| t);
    if let Some(target) = hit_damageable {
        let damage = if game.classname(target) == "monster_zombie" {
            70.0
        } else {
            50.0
        };
        if let Some(t) = game.entity_mut(target) {
            t.fields.insert("axhitme".to_string(), "1".to_string());
        }
        emit(game, "effect", "blood", Some(target), org);
        game.damage(target, owner, Some(owner), damage, &weapon)?;
    } else if trace.fraction != 1.0 {
        emit(game, "sound", "hipweap/mjoltink.wav", Some(owner), org);
        emit(game, "effect", "gunshot", Some(owner), org);
    } else {
        emit(
            game,
            "sound",
            "knight/sword1.wav",
            Some(owner),
            owner_origin,
        );
    }

    let finished = f(now + weapon_attack_delay(0.4));
    if let Some(a) = game.entity_mut(owner) {
        a.attack_finished = finished;
    }
    if let Some(a) = game.entity_mut(strike) {
        a.attack_finished = finished;
    }
    game.remove(strike)
}

/// `spawnHipnoticHammerBase` with full view angles (including pitch in `movedir`).
pub fn spawn_hipnotic_hammer_base_angled(
    game: &mut Q1EntityServices,
    actor: u64,
    origin: [f64; 3],
    view_angles: [f64; 3],
    weapon: &str,
) -> u64 {
    let base = game.create("hipnotic_mjolnir_base", None, None);
    let (forward, _, _) = basis(view_angles);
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
            a.mangle = [0.0, view_angles[1], 0.0];
            a.origin = origin;
        }
        game.schedule(bolt, 0.0, "hipnotic:hammer-lightning");
    }
    base
}

/// `spawnHipnoticHammerBase`: mjolnir base + 4 lightning bolts.
pub fn spawn_hipnotic_hammer_base(
    game: &mut Q1EntityServices,
    actor: u64,
    origin: [f64; 3],
    view_yaw: f64,
    weapon: &str,
) -> u64 {
    spawn_hipnotic_hammer_base_angled(game, actor, origin, [0.0, view_yaw, 0.0], weapon)
}

/// Lightning search target: closest live enemy within 350 of `origin`.
/// The LOS visibility gate (`trace.fraction === 1`) is a trace seam.
fn hammer_scan(
    game: &mut Q1EntityServices,
    origin: [f64; 3],
    activator: u64,
    bolt: u64,
) -> Option<u64> {
    let struck: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| {
            (e.classname == "hipnotic_mjolnir_lightning"
                || e.classname == "hipnotic_tesla_lightning")
                && e.count == 1.0
        })
        .filter_map(|e| mission_ref(game, e.token, "hipnotic:enemy"))
        .collect();
    let mut best: Option<(f64, u64)> = None;
    for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if token == activator {
            continue;
        }
        let Some(e) = game.entity(token) else {
            continue;
        };
        if game.host.health_of(token) <= 0.0 || (e.movement_flags & 128) != 0 {
            continue;
        }
        if !(game.host.is_player(token) || (e.movement_flags & 32) != 0) {
            continue;
        }
        if struck.contains(&token) {
            continue;
        }
        let target_origin = e.origin;
        let dist = vlen(vsub(target_origin, origin));
        if dist >= 350.0 {
            continue;
        }
        let los = game.trace(origin, target_origin, Some(activator), false);
        if los.fraction != 1.0 && los.actor != Some(token) {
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
    let origin = game
        .entity(base_token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let old_count = game.entity(bolt).map(|e| e.count).unwrap_or(0.0);
    if old_count == 0.0 {
        let target = hammer_scan(game, origin, activator.unwrap(), bolt);
        match target {
            None => {
                let mangle = game
                    .entity(bolt)
                    .map(|e| e.mangle)
                    .unwrap_or([0.0, 0.0, 0.0]);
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
    let target_origin = game.entity(target).map(|e| e.origin).unwrap_or(origin);
    let los = game.trace(origin, target_origin, Some(activator.unwrap()), false);
    if los.fraction != 1.0 && los.actor != Some(target) {
        if let Some(a) = game.entity_mut(bolt) {
            a.count = 0.0;
        }
        game.schedule(bolt, 0.1, "hipnotic:hammer-lightning");
        return Ok(());
    }
    emit(game, "beam", "lightning2", Some(bolt), origin);
    let base_damage = if old_count == 0.0 { 80.0 } else { 30.0 };
    let movedir = game
        .entity(base_token)
        .map(|e| e.movedir)
        .unwrap_or([0.0, 0.0, 0.0]);
    let facing = if vlen(movedir) == 0.0 || vdot(vnorm(vsub(target_origin, origin)), movedir) > 0.3
    {
        1.0
    } else {
        0.5
    };
    let damage = f(base_damage * facing);
    let weapon = game
        .entity(bolt)
        .and_then(|e| e.projectile_weapon.clone())
        .unwrap_or_else(|| "hipnotic:mjolnir".to_string());
    // `HIP_HammerDamage` (`quakec_hipnotic/weapons.qc:222-268`):
    // 3-lane ±16u trace skipping wetsuit-protected targets.
    let mut lane = vnorm(vsub(target_origin, origin));
    lane = [f(-lane[1] * 16.0), f(-lane[1] * 16.0), 0.0];
    let offsets = [[0.0, 0.0, 0.0], lane, [f(-lane[0]), f(-lane[1]), 0.0]];
    let mut struck_targets: Vec<u64> = Vec::new();
    let has_wetsuit = |g: &Q1EntityServices, t: u64| -> bool {
        g.entity(t)
            .map(|e| {
                e.number("powerup:hipnotic:wetsuit") > g.time
                    || e.number("wetsuit_finished") > g.time
            })
            .unwrap_or(false)
    };
    for off in offsets {
        let p1 = vadd(origin, off);
        let p2 = vadd(target_origin, off);
        let tr = game.trace(p1, p2, Some(bolt), true);
        if let Some(hit) = tr.actor {
            if hit == activator.unwrap() || struck_targets.contains(&hit) {
                continue;
            }
            if game.can_take_damage(hit) && !has_wetsuit(game, hit) {
                struck_targets.push(hit);
                emit(game, "particles", "225", Some(hit), tr.end);
                game.damage(hit, activator.unwrap(), activator, damage, &weapon)?;
            }
        }
    }
    if struck_targets.is_empty() && game.can_take_damage(target) && !has_wetsuit(game, target) {
        emit(game, "particles", "225", Some(target), target_origin);
        game.damage(target, activator.unwrap(), activator, damage, &weapon)?;
    }
    game.schedule(bolt, 0.2, "hipnotic:hammer-lightning");
    Ok(())
}

// --- Registration (`registerHipnoticWeaponCallbacks`) ---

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

pub fn register_hipnotic_laser_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut touch = Q1CallbackHandlers::none();
    touch.touch = Some(Arc::new(laser_touch));
    register_named(game, "hipnotic:laser-touch", touch)?;
    let mut think = Q1CallbackHandlers::none();
    think.action = Some(Arc::new(laser_think));
    register_named(game, "hipnotic:laser-think", think)?;
    // The TS `trajectory` lane has no Q1CallbackHandlers home in this crate.
    Ok(())
}

pub fn register_hipnotic_hammer_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut strike = Q1CallbackHandlers::none();
    strike.action = Some(Arc::new(hammer_strike));
    register_named(game, "hipnotic:hammer-strike", strike)?;
    let mut bolt = Q1CallbackHandlers::none();
    bolt.action = Some(Arc::new(hammer_lightning));
    register_named(game, "hipnotic:hammer-lightning", bolt)?;
    Ok(())
}

pub fn register_hipnotic_weapon_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    register_hipnotic_laser_callbacks(game)?;
    let mut touch = Q1CallbackHandlers::none();
    touch.touch = Some(Arc::new(|game, token, other, _normal| {
        proximity_touch(game, token, other)
    }));
    register_named(game, "hipnotic:proximity-touch", touch)?;
    let mut watch = Q1CallbackHandlers::none();
    watch.action = Some(Arc::new(proximity_watch));
    register_named(game, "hipnotic:proximity-watch", watch)?;
    let mut explode = Q1CallbackHandlers::none();
    explode.action = Some(Arc::new(proximity_explode));
    register_named(game, "hipnotic:proximity-explode", explode)?;
    let mut arm = Q1CallbackHandlers::none();
    arm.die = Some(Arc::new(|game, token, _attacker| {
        arm_proximity_explosion(game, token, 0.1)
    }));
    register_named(game, "hipnotic:proximity-arm-explosion", arm)?;
    register_hipnotic_hammer_callbacks(game)
}

/// One-call composition for the whole Hipnotic weapon set.
/// Mirrors TS `registerHipnoticWeapons`: hipnotic callbacks plus the
/// hipnotic `registerWeaponDefinitions` leg (sibling
/// `q1_mission_weapons::register_weapon_definitions`).
pub fn register_hipnotic_weapons(game: &mut Q1EntityServices) -> Result<(), String> {
    register_hipnotic_weapon_callbacks(game)?;
    crate::q1_mission_weapons::register_weapon_definitions(game, "hipnotic")
}

// --- Mission-pack arsenal (missionpacks/arsenal.ts) ---
//
// `MissionPackArsenal` + `registerMissionPackArsenal`: pack player state,
// horn charmer, impulse routing and the pack registration composition.
// The `fire`/`animate`/`registerWeaponDefinitions` legs live in
// `crate::q1_mission_weapons` (`fire_mission_weapon`,
// `missionpack_animate_live`, `register_weapon_definitions`) and are
// reused here; this module owns the Hipnotic projectile callbacks and
// the arsenal composition that wires them with pickup rules, items and
// (rogue) toss/grapple layers.

/// Live `MissionPackArsenal` (arsenal.ts): pack player state plus the
/// horn charmer. The TS `game` reference is split into the `game`
/// argument the crate's live functions take.
pub struct MissionPackArsenal {
    pub pack: String,
    pub players: MissionPackPlayers,
    charmer: Option<u64>,
}

impl MissionPackArsenal {
    /// `hornCharmer` getter.
    pub fn horn_charmer(&self) -> Option<u64> {
        self.charmer
    }

    /// `impulse(actor, impulse)`: missing player returns `false`;
    /// rogue 20/21 tosses first, else combos + weapon impulse.
    /// Delegates to `arsenal_impulse_live` (shared live kernel) so the
    /// combo and selection semantics stay single-sourced.
    pub fn impulse(&self, game: &mut Q1EntityServices, actor: u64, impulse: i32) -> bool {
        if !game.contains(actor) {
            return false;
        }
        crate::q1_mission_weapons::arsenal_impulse_live(game, actor, &self.pack, impulse)
    }

    /// `horn(item, player)`: charmer save/restore around `useTargets`.
    pub fn horn(
        &mut self,
        game: &mut Q1EntityServices,
        item: u64,
        player: u64,
    ) -> Result<(), String> {
        let previous = self.charmer;
        self.charmer = Some(player);
        let result = game.use_targets(item, Some(player));
        self.charmer = previous;
        result
    }
}

/// `registerMissionPackArsenal`: construct + register the pack arsenal.
/// Hipnotic registers laser/proximity/hammer callbacks plus weapon
/// definitions; rogue registers lava/multi/plasma callbacks, toss
/// callbacks, grapple and weapon definitions. Both packs register
/// pickup rules, player driver callbacks and mission items (powerup,
/// sphere, combos and horn are self-wired in `register_mission_items`;
/// the horn charmer swap lives on the arsenal).
pub fn register_mission_pack_arsenal(
    game: &mut Q1EntityServices,
    pack: &str,
) -> Result<MissionPackArsenal, String> {
    if pack != "hipnotic" && pack != "rogue" {
        return Err(format!("Unknown Q1 mission pack: {pack}"));
    }
    let mut players = MissionPackPlayers::new(pack);
    players.attach(
        &crate::q1_mission_weapons::MISSION_WEAPONS
            .iter()
            .map(|weapon| weapon.id)
            .collect::<Vec<_>>(),
    );
    crate::q1_mp_player::register_missionpack_player_live(game, pack)?;
    let _ = crate::q1_missionpack_live::register_missionpack_pickup_rules(game, pack);
    if pack == "hipnotic" {
        register_hipnotic_weapons(game)?;
    } else {
        crate::q1_rogue_live::register_rogue_weapon_callbacks(game)?;
        crate::q1_backpack::register_rogue_toss_callbacks(game)?;
        if !game.named.contains("rogue:grapple-reset") {
            crate::q1_missionpack_live::register_missionpack_live(game)?;
        }
        crate::q1_mission_weapons::register_weapon_definitions(game, pack)?;
    }
    crate::q1_boss_live::register_mission_items(game, pack)?;
    Ok(MissionPackArsenal {
        pack: pack.to_string(),
        players,
        charmer: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct CombatTestHost {
        players: Vec<u64>,
        healths: Mutex<HashMap<u64, f64>>,
        damages: Mutex<Vec<(u64, f64, String)>>,
        events: Mutex<Vec<Q1HostEvent>>,
    }

    impl CombatTestHost {
        fn new(players: Vec<u64>, healths: Vec<(u64, f64)>) -> Self {
            Self {
                players,
                healths: Mutex::new(healths.into_iter().collect()),
                damages: Mutex::new(Vec::new()),
                events: Mutex::new(Vec::new()),
            }
        }
    }

    impl Q1FoundationHost for CombatTestHost {
        fn is_player(&self, token: u64) -> bool {
            self.players.contains(&token)
        }

        fn health_of(&self, token: u64) -> f64 {
            *self.healths.lock().unwrap().get(&token).unwrap_or(&0.0)
        }

        fn emit(&self, event: &Q1HostEvent) {
            self.events.lock().unwrap().push(event.clone());
        }

        fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
            true
        }

        fn damage(
            &self,
            target: u64,
            _inflictor: u64,
            _attacker: Option<u64>,
            amount: f64,
            death_type: &str,
        ) -> Result<(), String> {
            self.damages
                .lock()
                .unwrap()
                .push((target, amount, death_type.to_string()));
            Ok(())
        }
    }

    #[test]
    fn mjolnir_melee_deals_50_to_ogre_and_70_to_zombie() {
        let host = Arc::new(CombatTestHost::new(
            vec![1],
            vec![(1, 100.0), (2, 200.0), (3, 60.0)],
        ));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_hipnotic_weapon_callbacks(&mut game).expect("callbacks");

        let player = game.create("player", None, None);
        if let Some(p) = game.entity_mut(player) {
            p.origin = [0.0, 0.0, 24.0];
        }
        let ogre = game.create("monster_ogre", None, None);
        if let Some(m) = game.entity_mut(ogre) {
            m.origin = [24.0, 0.0, 24.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.solid = "slidebox".to_string();
            m.damageable = true;
            m.movement_flags = 32;
        }
        let zombie = game.create("monster_zombie", None, None);
        if let Some(z) = game.entity_mut(zombie) {
            z.origin = [-24.0, 0.0, 24.0];
            z.bounds_min = [-16.0, -16.0, -24.0];
            z.bounds_max = [16.0, 16.0, 40.0];
            z.solid = "slidebox".to_string();
            z.damageable = true;
            z.movement_flags = 32;
        }

        let players = MissionPackPlayers::new("hipnotic");
        let mut state = PackPlayerState::new("hipnotic:mjolnir");
        state.view_angles = [0.0, 0.0, 0.0];
        assert!(fire_hipnotic_mjolnir(
            &mut game, &players, player, &mut state
        ));
        game.step_time(0.35).expect("melee ogre");

        state.view_angles = [0.0, 180.0, 0.0];
        assert!(fire_hipnotic_mjolnir(
            &mut game, &players, player, &mut state
        ));
        game.step_time(0.75).expect("melee zombie");

        let damages = host.damages.lock().unwrap().clone();
        assert_eq!(damages[0].0, ogre);
        assert_eq!(damages[0].1, 50.0);
        assert_eq!(damages[1].0, zombie);
        assert_eq!(damages[1].1, 70.0);
        assert_eq!(game.entity(zombie).map(|e| e.number("axhitme")), Some(1.0));
    }

    #[test]
    fn mjolnir_floor_slam_spawns_chain_lightning_and_underwater_discharges() {
        let host = Arc::new(CombatTestHost::new(
            vec![1],
            vec![(1, 100.0), (3, 200.0), (4, 200.0)],
        ));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_hipnotic_weapon_callbacks(&mut game).expect("callbacks");

        let player = game.create("player", None, None);
        if let Some(p) = game.entity_mut(player) {
            p.origin = [0.0, 0.0, 24.0];
            p.damageable = true;
            p.fields
                .insert("inv:q1:ammo/cells".to_string(), "30".to_string());
        }
        // Floor at z = 0 (drop from z = 40 to z = -10 hits at fraction = 0.8 in (0.3, 1.0)).
        let floor = game.create("func_wall", None, None);
        if let Some(f) = game.entity_mut(floor) {
            f.solid = "bsp".to_string();
            f.bounds_min = [-500.0, -500.0, -16.0];
            f.bounds_max = [500.0, 500.0, 0.0];
        }
        // Visible nearby enemy at x = 160.
        let visible_enemy = game.create("monster_knight", None, None);
        if let Some(m) = game.entity_mut(visible_enemy) {
            m.origin = [160.0, 0.0, 24.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.solid = "slidebox".to_string();
            m.damageable = true;
            m.movement_flags = 32;
        }
        // Occluded enemy behind a wall on the -X side.
        let hidden_enemy = game.create("monster_knight", None, None);
        if let Some(m) = game.entity_mut(hidden_enemy) {
            m.origin = [-160.0, 0.0, 24.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.solid = "slidebox".to_string();
            m.damageable = true;
            m.movement_flags = 32;
        }
        let wall = game.create("func_wall", None, None);
        if let Some(w) = game.entity_mut(wall) {
            w.solid = "bsp".to_string();
            w.bounds_min = [-90.0, -100.0, 0.0];
            w.bounds_max = [-70.0, 100.0, 100.0];
        }

        let players = MissionPackPlayers::new("hipnotic");
        let mut state = PackPlayerState::new("hipnotic:mjolnir");
        state.view_angles = [0.0, 0.0, 0.0];
        assert!(fire_hipnotic_mjolnir(
            &mut game, &players, player, &mut state
        ));
        game.step_time(0.35)
            .expect("floor slam spawns base and bolts");
        game.step_time(0.36).expect("bolts fire on next frame pass");

        // 15 cells consumed -> 15 remaining; visible enemy struck for 80, hidden enemy skipped.
        assert_eq!(
            crate::q1_spawns2::inv_count(&game, player, "q1:ammo/cells"),
            15
        );
        let damages = host.damages.lock().unwrap().clone();
        assert!(damages
            .iter()
            .any(|(t, dmg, _)| *t == visible_enemy && *dmg == 80.0));
        assert!(!damages.iter().any(|(t, _, _)| *t == hidden_enemy));

        // Now submerge player (`water_level = 2`) with remaining 15 cells -> 35 * 15 = 525 discharge.
        host.damages.lock().unwrap().clear();
        state.water_level = 2;
        assert!(fire_hipnotic_mjolnir(
            &mut game, &players, player, &mut state
        ));
        game.step_time(0.75).expect("underwater discharge");
        assert_eq!(
            crate::q1_spawns2::inv_count(&game, player, "q1:ammo/cells"),
            0
        );
        let discharge_damages = host.damages.lock().unwrap().clone();
        assert!(discharge_damages
            .iter()
            .any(|(_, _, kind)| kind == "hipnotic:mjolnir-discharge"));
    }

    #[test]
    fn proximity_mine_has_health_5_and_requires_los_to_arm() {
        let host = Arc::new(CombatTestHost::new(vec![1], vec![(1, 100.0), (2, 100.0)]));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_hipnotic_weapon_callbacks(&mut game).expect("callbacks");

        let player = game.create("player", None, None);
        if let Some(p) = game.entity_mut(player) {
            p.origin = [0.0, 0.0, 0.0];
        }
        let enemy = game.create("monster_ogre", None, None);
        if let Some(e) = game.entity_mut(enemy) {
            e.origin = [100.0, 0.0, 0.0];
            e.bounds_min = [-16.0, -16.0, -24.0];
            e.bounds_max = [16.0, 16.0, 40.0];
            e.solid = "slidebox".to_string();
            e.movement_flags = 32;
        }
        // Solid wall blocking LOS between mine (0,0,0) and enemy (100,0,0).
        let wall = game.create("func_wall", None, None);
        if let Some(w) = game.entity_mut(wall) {
            w.solid = "bsp".to_string();
            w.bounds_min = [40.0, -64.0, -64.0];
            w.bounds_max = [60.0, 64.0, 64.0];
        }

        let mine = launch_hipnotic_proximity(&mut game, player, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(game.health(mine), 5.0);
        assert_eq!(game.entity(mine).map(|e| e.max_health), Some(5.0));

        // Watch runs at t = 2.0: wall blocks LOS, so mine must NOT arm.
        game.step_time(2.05).expect("blocked watch");
        assert_eq!(
            game.entity(mine).map(|e| e.number("hipnotic:detonating")),
            Some(0.0)
        );

        // Remove wall and run next watch tick -> mine arms and emits proxwarn.wav.
        game.remove(wall).expect("remove wall");
        game.step_time(2.35).expect("clear watch");
        assert_eq!(
            game.entity(mine).map(|e| e.number("hipnotic:detonating")),
            Some(1.0)
        );
        assert!(host
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "sound" && e.detail == "hipweap/proxwarn.wav"));
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct WetsuitHost(Mutex<Vec<(u64, f64)>>);
    impl Q1FoundationHost for WetsuitHost {
        fn is_player(&self, token: u64) -> bool {
            token == 1
        }
        fn health_of(&self, _: u64) -> f64 {
            100.0
        }
        fn emit(&self, _: &Q1HostEvent) {}
        fn damage(
            &self,
            target: u64,
            _: u64,
            _: Option<u64>,
            amount: f64,
            _: &str,
        ) -> Result<(), String> {
            self.0.lock().unwrap().push((target, amount));
            Ok(())
        }
    }

    #[test]
    fn mjolnir_base_uses_full_pitch_and_skips_wetsuit_targets() {
        let host = Arc::new(WetsuitHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_hipnotic_weapon_callbacks(&mut game).unwrap();
        let player = game.create("player", None, None);
        let base = spawn_hipnotic_hammer_base_angled(
            &mut game,
            player,
            [0.0, 0.0, 0.0],
            [-45.0, 0.0, 0.0],
            "hipnotic:mjolnir",
        );
        assert!(game.entity(base).unwrap().movedir[2] > 0.5);

        let wetsuit_target = game.create("monster_knight", None, None);
        if let Some(m) = game.entity_mut(wetsuit_target) {
            m.origin = [100.0, 0.0, 0.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.solid = "slidebox".to_string();
            m.damageable = true;
            m.movement_flags = 32;
            m.fields
                .insert("powerup:hipnotic:wetsuit".to_string(), "30".to_string());
        }
        game.step_time(0.05).unwrap();
        assert!(host.0.lock().unwrap().is_empty());
    }
}
