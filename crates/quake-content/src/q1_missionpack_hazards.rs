// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Hipnotic hazard kernels and live layer. Pure core of
//! `src/content/q1/missionpacks/world/hipnotic-hazards.ts`: the kernels
//! above, plus the live `isStruckByMjolnir` / `registerHipnoticHazards`
//! port (spike-mine, lightning, tesla/wrath, gravity-well). Trace,
//! particle, and damage delivery stay host-bound.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_hazards::{hazard_speed, skill_damage};
use crate::q1_registration::forward;

/// Scan gate: flag 128 excludes (e.g. flying/trigger bodies).
pub fn scan_excluded(movement_flags: u32) -> bool {
    movement_flags & 128 != 0
}

/// Scan gate (`scan` in `hipnotic-hazards.ts`): players always pass;
/// non-players pass only when monster inclusion is requested AND the
/// monster flag (32) is set. All other non-players are skipped.
pub fn scan_monster_gate(is_player: bool, include_monsters: bool, movement_flags: u32) -> bool {
    is_player || (include_monsters && movement_flags & 32 != 0)
}

/// Lightning side-offset magnitude per unit of Y delta (16).
/// Mjolnir strike gate (`isStruckByMjolnir`): lightning entity
/// with count 1 targeting the actor.
/// Dormant spikemine removed in deathmatch (`registerDormantSpikemine`).
pub fn spikemine_removed(deathmatch: i32) -> bool {
    deathmatch != 0
}
/// Spikemine dormant bounds.
pub const SPIKEMINE_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);

pub fn mjolnir_struck(classname: &str, count: i32, targets_actor: bool) -> bool {
    matches!(
        classname,
        "hipnotic_mjolnir_lightning" | "hipnotic_tesla_lightning"
    ) && count == 1
        && targets_actor
}

pub const LIGHTNING_SIDE: f64 = 16.0;
/// Lightning spark particles: color 225, count = damage * 4, z 100.
pub const LIGHTNING_COLOR: i32 = 225;
pub const LIGHTNING_COUNT_SCALE: f64 = 4.0;
pub const LIGHTNING_Z: f64 = 100.0;

/// Spike-mine target lead (target origin + 10 z).
pub const MINE_LEAD_Z: f64 = 10.0;
/// Spike-mine home speed: skill * 50 + (in front ? 50 : 150).
pub fn mine_speed(skill: i32, in_front: bool) -> f64 {
    skill as f64 * 50.0 + if in_front { 50.0 } else { 150.0 }
}

/// Spike-mine in-front dot gate (> 0.3).
pub const MINE_FRONT_DOT: f64 = 0.3;
/// Spike-mine re-search delay (search_time = time + 1.3).
pub const MINE_SEARCH_DELAY: f64 = 1.3;

/// Lightning bolt segmentation: length / 30, fractional trim (rem - 1) * 15.
pub fn bolt_trim(distance: f64) -> (f64, f64) {
    let segments = distance / 30.0;
    let remainder = segments - segments.floor();
    if remainder > 0.0 {
        let trim = (remainder - 1.0) * 15.0;
        (trim, -trim)
    } else {
        (0.0, 0.0)
    }
}

/// Tesla think delays.
pub const TESLA_IDLE: f64 = 0.25;
pub const TESLA_AFTER_FIRE: f64 = 1.0;
pub const TESLA_SETTLE: f64 = 0.2;
pub const TESLA_DONE: f64 = 0.1;
/// Tesla pull range slack (+10 on the number("distance") trace check).
pub const TESLA_RANGE_SLACK: f64 = 10.0;

// ---------------------------------------------------------------------------
// Live layer over `Q1EntityServices` (see `q1_base_live` /
// `q1_missionpack_world_live`). Host remainders are named per site.
// ---------------------------------------------------------------------------

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn sound(game: &Q1EntityServices, token: u64, path: &str) {
    let at = origin_of(game, token);
    emit(game, "sound", path, Some(token), at);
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

fn vec_field(game: &Q1EntityServices, token: u64, key: &str) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.vector(key))
        .unwrap_or([0.0, 0.0, 0.0])
}

fn set_vec(game: &mut Q1EntityServices, token: u64, key: &str, value: [f64; 3]) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(
            key.to_string(),
            format!("{} {} {}", f(value[0]), f(value[1]), f(value[2])),
        );
    }
}

fn later(game: &mut Q1EntityServices, token: u64, delay: f64, name: &str) {
    game.schedule(token, delay, name);
}

fn spawnflags_of(game: &Q1EntityServices, token: u64) -> i32 {
    game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0)
}

fn origin_of(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
}

// Token refs ride the `fields` seam: the actor `references` map is keyed
// by `ActorId`, which has no token conversion in this crate (cf.
// `q1_hipnotic_live::set_mission_ref`).
fn get_ref(game: &Q1EntityServices, token: u64, key: &str) -> Option<u64> {
    game.entity(token)?
        .fields
        .get(key)
        .and_then(|v| v.parse::<u64>().ok())
}

fn set_ref(game: &mut Q1EntityServices, token: u64, key: &str, value: Option<u64>) {
    if let Some(actor) = game.entity_mut(token) {
        match value {
            Some(v) => {
                actor.fields.insert(key.to_string(), v.to_string());
            }
            None => {
                actor.fields.remove(key);
            }
        }
    }
}

/// `game.powerupExpires`: expiry time from the actor's powerup ledger.
fn powerup_expires(game: &Q1EntityServices, actor: u64, powerup: &str) -> f64 {
    game.entity(actor)
        .map(|e| e.number(&format!("powerup:{powerup}")))
        .unwrap_or(0.0)
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

fn vlen(a: [f64; 3]) -> f64 {
    f((a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt())
}

fn vnormalize(a: [f64; 3]) -> [f64; 3] {
    let l = vlen(a);
    if l == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, f(1.0 / l))
    }
}

fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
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

/// Live `isStruckByMjolnir` (`hipnotic-hazards.ts`): any lightning
/// entity with count 1 targeting the actor. The classname/count gate
/// reuses the [`mjolnir_struck`] kernel.
pub fn is_struck_by_mjolnir(game: &Q1EntityServices, actor: u64) -> bool {
    game.entities.iter().any(|entity| {
        entity.count == 1.0
            && mjolnir_struck(
                &entity.classname,
                entity.count as i32,
                get_ref(game, entity.token, "hipnotic:enemy") == Some(actor),
            )
    })
}

/// `visible` (`hipnotic-hazards.ts`): point trace from the hazard's
/// view offset to the target's view height. The TS
/// `!(trace.inOpen && trace.inWater)` world-contents clause has no
/// in-crate home (no map geometry is installed) and is dropped.
fn visible(game: &Q1EntityServices, entity_token: u64, actor: u64) -> bool {
    let Some((body_origin, _, _, _, _)) = game.body_state(actor) else {
        return false;
    };
    let view_z = if game.host.is_player(actor) {
        22.0
    } else {
        game.entity(actor)
            .map(|e| e.vector("view_ofs")[2])
            .unwrap_or(0.0)
    };
    let start = vadd(
        origin_of(game, entity_token),
        vec_field(game, entity_token, "view_ofs"),
    );
    let end = vadd(body_origin, [0.0, 0.0, view_z]);
    game.trace(start, end, Some(entity_token), false).fraction == 1.0
}

/// `scan` (`hipnotic-hazards.ts`): reverse-edict live-actor scan.
/// Flag gates reuse [`scan_excluded`] / [`scan_monster_gate`].
fn scan(
    game: &Q1EntityServices,
    entity_token: u64,
    radius: f64,
    include_monsters: bool,
) -> Vec<u64> {
    let origin = origin_of(game, entity_token);
    let mut found = Vec::new();
    let tokens: Vec<u64> = game.entities.iter().rev().map(|e| e.token).collect();
    for token in tokens {
        let Some(target) = game.entity(token) else {
            continue;
        };
        let flags = target.movement_flags as u32;
        if scan_excluded(flags) {
            continue;
        }
        if !scan_monster_gate(game.host.is_player(token), include_monsters, flags) {
            continue;
        }
        let center = vadd(
            target.origin,
            vscale(vadd(target.bounds_min, target.bounds_max), 0.5),
        );
        if vlen(vsub(center, origin)) > radius {
            continue;
        }
        if game.health(token) <= 0.0 {
            continue;
        }
        if !visible(game, entity_token, token) {
            continue;
        }
        found.push(token);
    }
    found
}

/// `lightningDamage` (`hipnotic-hazards.ts`): three offset lanes,
/// deduped, wetsuit-immune, particle bursts + direct damage.
fn lightning_damage(
    game: &mut Q1EntityServices,
    entity_token: u64,
    start: [f64; 3],
    end: [f64; 3],
    from: Option<u64>,
    amount: f64,
) -> Result<(), String> {
    let inflictor = match from.or(game.world_token) {
        Some(inflictor) => inflictor,
        None => return Err("Lightning damage requires worldspawn".to_string()),
    };
    let raw_delta = vsub(end, start);
    let delta_len = vlen(raw_delta);
    let delta = if delta_len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(raw_delta, f(1.0 / delta_len))
    };
    let side = [
        f(-delta[1] * LIGHTNING_SIDE),
        f(-delta[1] * LIGHTNING_SIDE),
        0.0,
    ];
    let mut hit: Vec<u64> = Vec::new();
    for offset in [[0.0, 0.0, 0.0], side, vscale(side, -1.0)] {
        let lane_start = vadd(start, offset);
        let lane_end = vadd(end, offset);
        let trace = game.trace(lane_start, lane_end, Some(entity_token), true);
        let Some(actor) = trace.actor else { continue };
        if hit.contains(&actor) {
            continue;
        }
        hit.push(actor);
        if !game.can_take_damage(actor) || powerup_expires(game, actor, "hipnotic:wetsuit") != 0.0 {
            continue;
        }
        emit(
            game,
            "particles",
            &format!("{}:{}", LIGHTNING_COLOR, f(amount * LIGHTNING_COUNT_SCALE)),
            Some(entity_token),
            trace.end,
        );
        game.damage(actor, inflictor, from, amount, "electric")?;
    }
    Ok(())
}

/// `mineExplode` (`hipnotic-hazards.ts`).
fn mine_explode(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    game.radius_damage(token, Some(token), 110.0, None, "")?;
    let origin = origin_of(game, token);
    sound(game, token, "weapons/r_exp3.wav");
    emit(game, "effect", "explosion", Some(token), origin);
    sound(game, token, "misc/null.wav");
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = [0.0, 0.0, 0.0];
        actor.touch = None;
        actor.model = "progs/s_explod.spr".to_string();
        actor.solid = "none".to_string();
        actor.frame = 0;
    }
    game.link(token);
    later(game, token, 0.1, "base:explosion_frame");
    Ok(())
}

/// `mineHome` (`hipnotic-hazards.ts`).
fn mine_home(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.frame = (actor.frame + 1) % 9;
    }
    later(game, token, 0.2, "hip:mine_home");
    if num(game, token, "search_time") < game.time {
        let mine_origin = origin_of(game, token);
        let mut distance = 2000.0;
        let mut selected: Option<u64> = None;
        for actor in scan(game, token, 2000.0, false) {
            let Some(target_origin) = game.entity(actor).map(|e| e.origin) else {
                continue;
            };
            let next = vlen(vsub(target_origin, mine_origin));
            if next < distance {
                distance = next;
                selected = Some(actor);
            }
        }
        if selected.is_some() {
            sound(game, token, "hipitems/spikmine.wav");
        }
        set_ref(game, token, "enemy", selected);
        set_num(game, token, "search_time", game.time + MINE_SEARCH_DELAY);
    }
    let enemy = get_ref(game, token, "enemy");
    let target_origin = enemy.and_then(|e| game.entity(e).map(|a| a.origin));
    let Some(target_origin) = target_origin else {
        sound(game, token, "misc/null.wav");
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = [0.0, 0.0, 0.0];
        }
        return Ok(());
    };
    let mine_origin = origin_of(game, token);
    let mine_angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    let direction = vnormalize(vsub(
        vadd(target_origin, [0.0, 0.0, MINE_LEAD_Z]),
        mine_origin,
    ));
    let in_front = vdot(
        vnormalize(vsub(target_origin, mine_origin)),
        forward(mine_angles),
    ) > MINE_FRONT_DOT;
    let speed = mine_speed(game.skill, in_front);
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = vscale(direction, speed);
    }
    Ok(())
}

/// `lightningThink` (`hipnotic-hazards.ts`). The TS `checkClient` PVS
/// gate has no in-crate home; the beam emits unconditionally (cf. the
/// Mjolnir `hammerLightning` precedent).
fn lightning_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game.time > game.entity(token).map(|e| e.delay).unwrap_or(0.0) {
        return game.remove(token);
    }
    let start = origin_of(game, token);
    let end = vec_field(game, token, "oldorigin");
    emit(game, "beam", "lightning2", Some(token), end);
    let lastvictim = get_ref(game, token, "lastvictim");
    let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
    lightning_damage(game, token, start, end, lastvictim, damage)?;
    later(game, token, 0.1, "hip:lightning_bolt");
    Ok(())
}

/// `lightningUse` (`hipnotic-hazards.ts`): sound/pause gate, target or
/// forward-trace endpoint, `bolt_trim` segmentation, then a persistent
/// bolt or direct damage.
fn lightning_use(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game.time >= num(game, token, "pausetime") {
        let path = if (spawnflags_of(game, token) & 2) != 0 {
            "weapons/lstart.wav"
        } else {
            "weapons/lhit.wav"
        };
        sound(game, token, path);
        if game.classname(token) == "trap_lightning_triggered" {
            set_num(game, token, "pausetime", game.time + 0.1);
        }
    }
    let mut start = origin_of(game, token);
    let target = game
        .entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    let mut end: [f64; 3];
    if !target.is_empty() {
        let enemy = get_ref(game, token, "enemy");
        let enemy_token = enemy
            .filter(|id| game.entity(*id).is_some())
            .or(game.world_token);
        let Some(enemy_tok) = enemy_token else {
            return Err("Lightning requires worldspawn".to_string());
        };
        end = origin_of(game, enemy_tok);
    } else {
        let angles = game
            .entity(token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]);
        let movedir = forward(angles);
        if let Some(actor) = game.entity_mut(token) {
            actor.movedir = movedir;
        }
        let dest = vadd(start, vscale(movedir, 600.0));
        end = game.trace(start, dest, Some(token), false).end;
    }
    let direction = vnormalize(vsub(end, start));
    let distance = vlen(vsub(end, start)) / 30.0;
    let (start_trim, end_trim) = bolt_trim(distance);
    start = vadd(start, vscale(direction, start_trim));
    end = vadd(end, vscale(direction, end_trim));
    if num(game, token, "duration") > 0.1 {
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
        let duration = num(game, token, "duration");
        let bolt = game.create("hipnotic_lightning", None, None);
        game.set_origin(bolt, start);
        set_vec(game, bolt, "oldorigin", end);
        set_ref(game, bolt, "lastvictim", Some(token));
        let time = game.time;
        if let Some(actor) = game.entity_mut(bolt) {
            actor.damage = damage;
            actor.delay = f(time + duration);
        }
        return lightning_think(game, bolt);
    }
    emit(game, "beam", "lightning2", Some(token), end);
    let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
    lightning_damage(game, token, start, end, Some(token), damage)
}

/// `teslaScan` (`hipnotic-hazards.ts`): distance scan, Mjolnir-struck
/// filter, `count`-limited.
fn tesla_scan(game: &Q1EntityServices, token: u64) -> Vec<u64> {
    let distance = num(game, token, "distance");
    let include_monsters = (spawnflags_of(game, token) & 1) != 0;
    let want = game.entity(token).map(|e| e.count).unwrap_or(0.0);
    let mut targets = Vec::new();
    for actor in scan(game, token, distance, include_monsters) {
        if is_struck_by_mjolnir(game, actor) {
            continue;
        }
        targets.push(actor);
        if targets.len() as f64 == want {
            break;
        }
    }
    targets
}

/// `teslaBolt` (`hipnotic-hazards.ts`): re-arm the owner's attack
/// state, beam + damage while the target holds, else remove.
fn tesla_bolt(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    if let Some(o) = owner {
        set_num(game, o, "attack_state", 2.0);
    }
    let enemy = get_ref(game, token, "hipnotic:enemy");
    let target_origin = enemy.and_then(|e| game.body_state(e).map(|(o, _, _, _, _)| o));
    let Some(target_origin) = target_origin else {
        return game.remove(token);
    };
    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
    if game.time > delay {
        return game.remove(token);
    }
    let start = origin_of(game, token);
    let trace = game.trace(start, target_origin, Some(token), false);
    let enemy_ok = enemy.map(|e| game.health(e) > 0.0).unwrap_or(false);
    let distance = num(game, token, "distance");
    if trace.fraction != 1.0
        || !enemy_ok
        || vlen(vsub(start, target_origin)) > f(distance + TESLA_RANGE_SLACK)
    {
        return game.remove(token);
    }
    emit(game, "beam", "lightning2", Some(token), trace.end);
    let lastvictim = get_ref(game, token, "lastvictim");
    let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
    lightning_damage(game, token, start, trace.end, lastvictim, damage)?;
    later(game, token, 0.1, "hip:tesla_bolt");
    Ok(())
}

/// `teslaThink` (`hipnotic-hazards.ts`): hazard-gated attack state
/// machine. Delays reuse [`TESLA_IDLE`] / [`TESLA_AFTER_FIRE`] /
/// [`TESLA_SETTLE`] / [`TESLA_DONE`].
fn tesla_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if num(game, token, "hazard_state") == 0.0 {
        later(game, token, TESLA_IDLE, "hip:tesla_think");
        return Ok(());
    }
    let state = num(game, token, "attack_state");
    if state == 0.0 {
        if !tesla_scan(game, token).is_empty() {
            if game.entity(token).map(|e| e.wait).unwrap_or(0.0) > 0.0 {
                sound(game, token, "misc/tesla.wav");
            }
            set_num(game, token, "attack_state", 1.0);
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            later(game, token, wait, "hip:tesla_think");
            return Ok(());
        }
        let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
        if delay > 0.0 && game.time > num(game, token, "search_time") {
            set_num(game, token, "attack_state", 3.0);
        }
        later(game, token, TESLA_IDLE, "hip:tesla_think");
        return Ok(());
    }
    if state == 1.0 {
        let origin = origin_of(game, token);
        let deathtype = text(game, token, "deathtype");
        let lastvictim = get_ref(game, token, "lastvictim");
        let duration = num(game, token, "duration");
        let distance = num(game, token, "distance");
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
        for actor in tesla_scan(game, token) {
            sound(game, token, "hipweap/mjolhit.wav");
            let bolt = game.create("hipnotic_tesla_lightning", None, None);
            let time = game.time;
            if let Some(a) = game.entity_mut(bolt) {
                a.count = 1.0;
                a.owner = Some(token);
                a.damage = damage;
                a.delay = f(time + if duration > 0.0 { duration } else { 9999.0 });
            }
            set_text(game, bolt, "deathtype", &deathtype);
            set_ref(game, bolt, "hipnotic:enemy", Some(actor));
            set_ref(game, bolt, "lastvictim", lastvictim);
            set_num(game, bolt, "distance", distance);
            game.set_origin(bolt, origin);
            later(game, bolt, 0.0, "hip:tesla_bolt");
        }
        set_num(game, token, "attack_state", 2.0);
        later(game, token, TESLA_AFTER_FIRE, "hip:tesla_think");
        return Ok(());
    }
    if state == 2.0 {
        set_num(game, token, "attack_state", 3.0);
        later(game, token, TESLA_SETTLE, "hip:tesla_think");
        return Ok(());
    }
    set_num(game, token, "attack_state", 0.0);
    if game.classname(token) == "trap_gods_wrath" {
        game.cancel(token);
    } else {
        later(game, token, TESLA_DONE, "hip:tesla_think");
    }
    Ok(())
}

/// Live `registerHipnoticHazards` (`hipnotic-hazards.ts`): spike-mine,
/// lightning, tesla/wrath, and gravity-well registration over
/// `Q1EntityServices` (named + spawns, in TS order).
pub fn register_hipnotic_hazards(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:mine_home", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(mine_home));
        h
    })?;
    register_named(game, "hip:mine_first", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            set_num(game, token, "search_time", 0.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.damageable = true;
                actor.aimed_damage = true;
                actor.use_ = Some("hip:mine_use".to_string());
            }
            later(game, token, 0.1, "hip:mine_home");
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:mine_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            if let Some(a) = activator {
                if game.host.is_player(a) && powerup_expires(game, a, "invisibility") <= game.time {
                    set_ref(game, token, "enemy", Some(a));
                    later(game, token, 0.1, "hip:mine_home");
                }
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:mine_explode", {
        let mut h = Q1CallbackHandlers::none();
        h.die = Some(Arc::new(|game, token, attacker| {
            if let Some(actor) = game.entity_mut(token) {
                actor.damageable = false;
            }
            if let Some(world) = game.world_token {
                let found = num(game, world, "killedMonsters") + 1.0;
                set_num(game, world, "killedMonsters", found);
                let total = num(game, world, "totalMonsters");
                emit(
                    game,
                    "monster-killed",
                    &format!("{}:{}", f(total), f(found)),
                    Some(token),
                    origin_of(game, token),
                );
            }
            game.use_targets(token, attacker)?;
            mine_explode(game, token)
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if game.health(token) > 0.0 {
                if [
                    "trap_spike_mine",
                    "missile",
                    "grenade",
                    "hiplaser",
                    "proximity_grenade",
                ]
                .contains(&game.host.classname_of(other).as_str())
                {
                    return Ok(());
                }
                let amount = f(game.health(token) + 10.0);
                game.damage(token, token, Some(token), amount, "")?;
            }
            mine_explode(game, token)
        }));
        h
    })?;
    set_spawn(
        game,
        "trap_spike_mine",
        Arc::new(|game, token| {
            set_text(game, token, "deathtype", "$qc_suicide_mine");
            if spikemine_removed(game.deathmatch) {
                return game.remove(token);
            }
            let max_health = if game.skill <= 1 { 200.0 } else { 400.0 };
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/spikmine.mdl".to_string();
                actor.solid = "bbox".to_string();
                actor.movement = "flymissile".to_string();
                actor.angular_velocity = [-50.0, 100.0, 150.0];
                actor.max_health = max_health;
                actor.frame = 0;
                actor.movement_flags |= 32;
                actor.touch = Some("hip:mine_explode".to_string());
                actor.die = Some("hip:mine_explode".to_string());
            }
            game.set_health(token, max_health);
            if let Some(world) = game.world_token {
                set_num(
                    game,
                    world,
                    "totalMonsters",
                    num(game, world, "totalMonsters") + 1.0,
                );
            }
            later(game, token, 0.2, "hip:mine_first");
            Ok(())
        }),
    )?;
    register_named(game, "hip:lightning_bolt", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(lightning_think));
        h
    })?;
    register_named(game, "hip:lightning_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            lightning_use(game, token)
        }));
        h
    })?;
    register_named(game, "hip:hazard_switch", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let next = 1.0 - num(game, token, "hazard_state");
            set_num(game, token, "hazard_state", next);
            if next == 1.0 {
                let think = game.entity(token).and_then(|e| e.think.clone());
                if let Some(think) = think {
                    let at = num(game, token, "huntingcharmer");
                    later(game, token, f(at - game.time), &think);
                }
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:lightning_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if num(game, token, "hazard_state") != 0.0 {
                lightning_use(game, token)?;
            }
            if num(game, token, "cnt") == 0.0 {
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                let spawnflags = spawnflags_of(game, token);
                let mut delay = if (spawnflags & 1) != 0 {
                    f(wait * game.host.random())
                } else {
                    wait
                };
                let duration = num(game, token, "duration");
                set_num(game, token, "cnt", 1.0);
                set_num(game, token, "t_length", game.time + duration - 0.1);
                set_num(
                    game,
                    token,
                    "pausetime",
                    f((game.time + duration - 0.1).max(game.time + 0.3)),
                );
                delay = delay.max(duration);
                set_num(game, token, "t_width", game.time + delay);
            }
            if game.time >= num(game, token, "t_length") {
                set_num(game, token, "cnt", 0.0);
                let tw = num(game, token, "t_width");
                later(game, token, tw - game.time, "hip:lightning_think");
            } else {
                later(game, token, 0.2, "hip:lightning_think");
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:lightning_first", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let target = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            if !target.is_empty() {
                let enemy = game.find(&target).into_iter().next();
                set_ref(game, token, "enemy", enemy);
            }
            if game.classname(token) == "trap_lightning_triggered" {
                game.cancel(token);
                return Ok(());
            }
            let hunting = num(game, token, "huntingcharmer");
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            let ltime = num(game, token, "ltime");
            later(
                game,
                token,
                f(hunting + wait + ltime - game.time),
                "hip:lightning_think",
            );
            Ok(())
        }));
        h
    })?;
    for classname in [
        "trap_lightning",
        "trap_lightning_triggered",
        "trap_lightning_switched",
    ] {
        set_spawn(
            game,
            classname,
            Arc::new(move |game, token| {
                set_text(game, token, "deathtype", "$qc_suicide_electrocuted");
                if let Some(actor) = game.entity_mut(token) {
                    if actor.wait == 0.0 {
                        actor.wait = 1.0;
                    }
                    if actor.damage == 0.0 {
                        actor.damage = 30.0;
                    }
                    actor.use_ = Some(if classname == "trap_lightning_switched" {
                        "hip:hazard_switch".to_string()
                    } else {
                        "hip:lightning_use".to_string()
                    });
                }
                if num(game, token, "duration") == 0.0 {
                    set_num(game, token, "duration", 0.1);
                }
                set_num(game, token, "cnt", 0.0);
                let hazard = if classname == "trap_lightning" {
                    1.0
                } else {
                    num(game, token, "state")
                };
                set_num(game, token, "hazard_state", hazard);
                set_num(game, token, "huntingcharmer", num(game, token, "nextthink"));
                later(game, token, 0.25, "hip:lightning_first");
                Ok(())
            }),
        )?;
    }
    register_named(game, "hip:tesla_bolt", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(tesla_bolt));
        h
    })?;
    register_named(game, "hip:tesla_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(tesla_think));
        h
    })?;
    register_named(game, "hip:wrath_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            if num(game, token, "attack_state") != 0.0 {
                return Ok(());
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            set_num(game, token, "search_time", game.time + delay);
            set_ref(game, token, "lastvictim", activator);
            tesla_think(game, token)
        }));
        h
    })?;
    for classname in ["trap_tesla_coil", "trap_gods_wrath"] {
        set_spawn(
            game,
            classname,
            Arc::new(move |game, token| {
                let wrath = classname == "trap_gods_wrath";
                set_text(
                    game,
                    token,
                    "deathtype",
                    if wrath {
                        "$qc_suicide_wrath"
                    } else {
                        "$qc_suicide_electrocuted"
                    },
                );
                let skill = game.skill;
                if let Some(actor) = game.entity_mut(token) {
                    if actor.wait == 0.0 {
                        actor.wait = 2.0;
                    }
                    if actor.damage == 0.0 {
                        actor.damage = skill_damage(skill) as f64;
                    }
                    if actor.delay == 0.0 {
                        actor.delay = if wrath { 5.0 } else { -1.0 };
                    }
                    actor.use_ = Some("hip:hazard_switch".to_string());
                }
                if num(game, token, "duration") == 0.0 {
                    set_num(game, token, "duration", -1.0);
                }
                if num(game, token, "distance") == 0.0 {
                    set_num(game, token, "distance", 600.0);
                }
                set_num(game, token, "hazard_state", num(game, token, "state"));
                set_num(game, token, "attack_state", 0.0);
                set_ref(game, token, "lastvictim", None);
                later(game, token, game.host.random(), "hip:tesla_think");
                if wrath {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.wait = 0.0;
                        actor.use_ = Some("hip:wrath_use".to_string());
                    }
                    set_num(game, token, "hazard_state", 1.0);
                    game.cancel(token);
                }
                Ok(())
            }),
        )?;
    }
    register_named(game, "hip:gravity_well", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            set_num(game, token, "ltime", game.time);
            let well_origin = origin_of(game, token);
            let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
            let spawnflags = spawnflags_of(game, token);
            for actor in tesla_scan(game, token) {
                let Some((o, _a, v, _min, _max)) = game.body_state(actor) else {
                    continue;
                };
                let wet = (spawnflags & 2) != 0
                    && powerup_expires(game, actor, "hipnotic:wetsuit") > game.time;
                let pull = vscale(vnormalize(vsub(well_origin, o)), hazard_speed(speed, wet));
                if let Some(a) = game.entity_mut(actor) {
                    a.velocity = vadd(v, pull);
                }
                emit(game, "bodies-write", "gravity-velocity", Some(actor), o);
            }
            later(game, token, 0.1, "hip:gravity_well");
            Ok(())
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0) > game.time {
                return Ok(());
            }
            if !game.can_take_damage(other) {
                return Ok(());
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            game.damage(other, token, Some(token), damage, "")?;
            let now = game.time;
            if let Some(a) = game.entity_mut(token) {
                a.attack_finished = f(now + 0.2);
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(
        game,
        "trap_gravity_well",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
                actor.movement = "none".to_string();
                if actor.damage == 0.0 {
                    actor.damage = 10000.0;
                }
                if actor.speed == 0.0 {
                    actor.speed = 210.0;
                }
                actor.touch = Some("hip:gravity_well".to_string());
            }
            if num(game, token, "distance") == 0.0 {
                set_num(game, token, "distance", 600.0);
            }
            game.set_bounds(token, [-16.0, -16.0, -16.0], [16.0, 16.0, 16.0]);
            set_num(game, token, "ltime", game.time);
            later(game, token, 0.1, "hip:gravity_well");
            Ok(())
        }),
    )?;
    Ok(())
}
