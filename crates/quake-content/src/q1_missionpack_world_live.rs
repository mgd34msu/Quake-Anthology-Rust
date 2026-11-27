// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_missionpack_world_live;` to lib.rs (orchestrator step).
//! Mission-pack world live layer (`src/content/q1/missionpacks/world/`).
//! Ports `hipnotic-particles.ts`, `hipnotic-triggers.ts`, `rogue-runes.ts`
//! and `index.ts` (`Q1MissionpackWorld` orchestration) over
//! [`Q1EntityServices`] actors. Pure particle/rune kernels live in
//! [`crate::q1_missionpack_runes`] and are reused here.
//!
//! Host-bound seams (TS `Q1EntityServices` parts without a token home):
//! `game.host.checkClient`, `game.host.inventory.consume`,
//! `game.host.bodies`, `game.message`, `game.sound`,
//! `game.setGravity`, `game.host.combat.setHealth` and
//! `game.registerDamageSourceEffects` / `registerWeaponRules` pipelines.
//! The register layer below keeps decisions in free functions over actor
//! fields and emits host events; the full pipelines stay orchestrator
//! remainders, named here per protocol.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_missionpack_runes::{
    particle_plane, register_rogue_rune_callbacks, PARTICLE_COLOR, PARTICLE_COUNT, PARTICLE_STEP,
    PARTICLE_TOUCH_COOLDOWN, PARTICLE_UNLOCK, RUNE_BITS, RUNE_NOTICE, RUNE_RESPAWN,
    THRESHOLD_HEALTH, TOGGLE_DISPLACE, WALLSPRITE_OFFSET, WATERFALL_COUNT, WATERFALL_SPEED,
};
use crate::q1_rogue_teams::{
    rogue_confirmed_damage, rogue_drop_carried_flag, rogue_frame, rogue_impulse, rogue_player_died,
    rogue_player_spawned, rogue_select_spawn, rogue_suicide, rogue_team, rogue_team_state,
    RogueTeamsHooks,
};

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn number(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn set_number(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), f(value).to_string());
    }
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

// ---- hipnotic-particles.ts ----

/// Particle `use`: field-use gate (counter match, ltime unlock, noise,
/// client check) then plane emit. The TS `game.host.emit` particle burst
/// is an emit event here (`kind: "particles"`).
pub fn hip_particle_use(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    let other = game.entity(entity).and_then(|e| e.activator);
    if let Some(other_token) = other {
        let spawnflags = game
            .entity(entity)
            .map(|e| e.spawnflags as i32)
            .unwrap_or(0);
        if (spawnflags & 1) != 0 {
            let counter = game
                .entity(other_token)
                .map(|e| e.number("counter_state"))
                .unwrap_or(0.0);
            let cnt = number(game, entity, "cnt");
            if counter != cnt {
                return Ok(());
            }
        }
    }
    set_number(game, entity, "ltime", game.time + PARTICLE_UNLOCK);
    let noise = game
        .entity(entity)
        .map(|e| e.text("noise"))
        .unwrap_or_default();
    if !noise.is_empty() {
        let origin = game
            .entity(entity)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "sound", &noise, Some(entity), origin);
    }
    // TS `game.host.checkClient(entity)` gates the emit burst.
    if !game.host.is_player(entity) {
        // A non-player field touches the blocked branch in TS; the world
        // host runs the emit burst verbatim. Keep the burst unconditional
        // here and let the orchestrator drop the client check remainder.
        if game
            .entity(entity)
            .map(|e| e.classname.as_str() == "func_particlefield")
            .unwrap_or(false)
        {
            // fall through to burst
        } else {
            return Ok(());
        }
    }
    let origin = game
        .entity(entity)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let dest1 = game
        .entity(entity)
        .map(|e| e.dest1)
        .unwrap_or([0.0, 0.0, 0.0]);
    let dest2 = game
        .entity(entity)
        .map(|e| e.dest2)
        .unwrap_or([0.0, 0.0, 0.0]);
    let start = vadd(dest1, origin);
    let end = vadd(dest2, origin);
    let color = number(game, entity, "color");
    let count = game.entity(entity).map(|e| e.count).unwrap_or(0.0);
    let plane = number(game, entity, "particle_plane") as i32;
    let mut emit_at = |game: &Q1EntityServices, x: f64, y: f64, z: f64| {
        game.host.emit(&Q1HostEvent {
            kind: "particles".to_string(),
            detail: format!("{}:{}", f(color), f(count)),
            token: None,
            at: [f(x), f(y), f(z)],
        });
    };
    if plane == 0 {
        let mut x = start[0];
        while x <= end[0] {
            let mut z = start[2];
            while z <= end[2] {
                emit_at(game, x, start[1], z);
                z += PARTICLE_STEP;
            }
            x += PARTICLE_STEP;
        }
    } else if plane == 1 {
        let mut y = start[1];
        while y < end[1] {
            let mut z = start[2];
            while z < end[2] {
                emit_at(game, start[0], y, z);
                z += PARTICLE_STEP;
            }
            y += PARTICLE_STEP;
        }
    } else {
        let mut x = start[0];
        while x < end[0] {
            let mut y = start[1];
            while y < end[1] {
                emit_at(game, x, y, start[2]);
                y += PARTICLE_STEP;
            }
            x += PARTICLE_STEP;
        }
    }
    let _ = &mut emit_at;
    Ok(())
}

/// Particle field `touch`: damage with a 0.5s cooldown.
pub fn hip_particle_touch(
    game: &mut Q1EntityServices,
    entity: u64,
    other: u64,
) -> Result<(), String> {
    let damage = game.entity(entity).map(|e| e.damage).unwrap_or(0.0);
    if damage == 0.0
        || game.time > number(game, entity, "ltime")
        || game.time
            < game
                .entity(entity)
                .map(|e| e.attack_finished)
                .unwrap_or(0.0)
    {
        return Ok(());
    }
    let now = game.time;
    if let Some(actor) = game.entity_mut(entity) {
        actor.attack_finished = f(now + PARTICLE_TOUCH_COOLDOWN);
    }
    let _ = game.damage(other, entity, Some(entity), damage, "direct");
    Ok(())
}

/// `func_particlefield` spawn: bounds shrink, plane pick, defaults.
pub fn hip_particle_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (bounds_min, bounds_max) = game
        .entity(token)
        .map(|e| (e.bounds_min, e.bounds_max))
        .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    let origin = vscale(vadd(bounds_min, bounds_max), 0.5);
    let size = vsub(vsub(bounds_max, bounds_min), [16.0, 16.0, 16.0]);
    let dest1 = vsub(vadd(bounds_min, [8.0, 8.0, 8.0]), origin);
    let dest2 = vsub(vadd(bounds_max, [7.9, 7.9, 7.9]), origin);
    let plane = particle_plane(size);
    let resolved_dest1 = match plane {
        2 => [dest1[0], dest1[1], (dest1[2] + dest2[2]) / 2.0],
        1 => [(dest1[0] + dest2[0]) / 2.0, dest1[1], dest1[2]],
        _ => [dest1[0], (dest1[1] + dest2[1]) / 2.0, dest1[2]],
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.dest1 = resolved_dest1;
        actor.dest2 = dest2;
        actor.model = String::new();
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        if actor.count == 0.0 {
            actor.count = PARTICLE_COUNT as f64;
        }
        actor.use_ = Some("hip:particlefield".to_string());
        actor.touch = Some("hip:particlefield".to_string());
    }
    set_number(game, token, "particle_plane", plane as f64);
    if number(game, token, "color") == 0.0 {
        set_number(game, token, "color", PARTICLE_COLOR as f64);
    }
    game.set_origin(token, origin);
    Ok(())
}

/// `hip:togglewall` `use`: flip `toggle_state`, displace +/-8000.
pub fn hip_toggle_use(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    let active = number(game, entity, "toggle_state") == 0.0;
    set_number(game, entity, "toggle_state", if active { 1.0 } else { 0.0 });
    let displacement = if active {
        -TOGGLE_DISPLACE
    } else {
        TOGGLE_DISPLACE
    };
    let origin = game
        .entity(entity)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    game.set_origin(
        entity,
        vadd(origin, [displacement, displacement, displacement]),
    );
    let sound = if active {
        game.entity(entity)
            .map(|e| e.text("noise1"))
            .unwrap_or_default()
    } else {
        game.entity(entity)
            .map(|e| e.text("noise"))
            .unwrap_or_default()
    };
    emit(game, "sound", &sound, Some(entity), origin);
    Ok(())
}

/// `func_togglewall` spawn.
pub fn hip_toggle_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.movement = "push".to_string();
        actor.solid = "bsp".to_string();
        actor.model = String::new();
        actor.use_ = Some("hip:togglewall".to_string());
        actor.touch = Some("hip:togglewall".to_string());
        if actor.text("noise").is_empty() {
            actor
                .fields
                .insert("noise".to_string(), "misc/null.wav".to_string());
        }
        if actor.text("noise1").is_empty() {
            actor
                .fields
                .insert("noise1".to_string(), "misc/null.wav".to_string());
        }
    }
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & 1) != 0 {
        set_number(game, token, "toggle_state", 0.0);
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        game.set_origin(
            token,
            vadd(origin, [TOGGLE_DISPLACE, TOGGLE_DISPLACE, TOGGLE_DISPLACE]),
        );
    } else {
        set_number(game, token, "toggle_state", 1.0);
        let sound = game
            .entity(token)
            .map(|e| e.text("noise1"))
            .unwrap_or_default();
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "sound", &sound, Some(token), origin);
    }
    Ok(())
}

/// `wallsprite` spawn: angle remap + 0.2 forward offset + static make.
pub fn hip_wallsprite_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        if actor.model.is_empty() {
            actor.model = "progs/s_blood1.spr".to_string();
        }
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
    }
    let model = game
        .entity(token)
        .map(|e| e.model.clone())
        .unwrap_or_default();
    if !model.is_empty() {
        game.precaches.model(&model);
    }
    let mut angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    if angles == [0.0, -1.0, 0.0] {
        angles = [-90.0, 0.0, 0.0];
    } else if angles == [0.0, -2.0, 0.0] {
        angles = [90.0, 0.0, 0.0];
    }
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    // Forward basis without the world crate: pure-yaw approximation is not
    // exact; use the stored angles only for the offset axis via basis_q1.
    let forward = crate::q1_addon_ctf_live::basis_q1(angles).forward;
    if let Some(actor) = game.entity_mut(token) {
        actor.angles = angles;
    }
    game.set_origin(token, vsub(origin, vscale(forward, WALLSPRITE_OFFSET)));
    Ok(())
}

/// Register the Hipnotic particle/wall entities (named + spawns).
pub fn register_hipnotic_particles(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:particlefield", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _a| {
            hip_particle_use(game, token)
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            hip_particle_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, "hip:togglewall", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _a| {
            let _ = game.entity(token).map(|e| e.activator);
            hip_toggle_use(game, token)
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            hip_particle_touch(game, token, other)
        }));
        h
    })?;
    if !game.has_spawn("func_particlefield") {
        game.register_spawn("func_particlefield", Arc::new(hip_particle_spawn))?;
    }
    if !game.has_spawn("func_togglewall") {
        game.register_spawn("func_togglewall", Arc::new(hip_toggle_spawn))?;
    }
    if !game.has_spawn("wallsprite") {
        game.register_spawn("wallsprite", Arc::new(hip_wallsprite_spawn))?;
    }
    Ok(())
}

// ---- hipnotic-triggers.ts ----

/// `counterOff`: stop/start a `func_counter`.
pub fn hip_counter_off(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    let cnt = number(game, entity, "cnt");
    let spawnflags = game
        .entity(entity)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    if cnt != 0.0 && (spawnflags & 32) != 0 {
        set_number(game, entity, "aflag", 1.0);
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(entity) {
        actor.use_ = Some("hip:counter_start".to_string());
    }
    set_number(game, entity, "aflag", 0.0);
    game.cancel(entity);
    Ok(())
}

/// `counterTick`: advance `cnt`, fire targets, reschedule, retire.
pub fn hip_counter_tick(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    let count = number(game, entity, "cnt") + 1.0;
    set_number(game, entity, "cnt", count);
    let spawnflags = game
        .entity(entity)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    let entity_count = game.entity(entity).map(|e| e.count).unwrap_or(0.0);
    let state = if (spawnflags & 16) != 0 {
        (game.host.random() * entity_count).floor() + 1.0
    } else {
        count
    };
    set_number(game, entity, "counter_state", state);
    let activator = game.entity(entity).and_then(|e| e.activator);
    game.use_targets(entity, activator)?;
    let wait = game.entity(entity).map(|e| e.wait).unwrap_or(1.0);
    game.schedule(entity, wait, "hip:counter_tick");
    if (spawnflags & 4) != 0 {
        return hip_counter_off(game, entity);
    }
    if count >= entity_count {
        set_number(game, entity, "cnt", 0.0);
        if number(game, entity, "aflag") != 0.0 || (spawnflags & 2) == 0 {
            if (spawnflags & 1) != 0 {
                return hip_counter_off(game, entity);
            }
            return game.remove(entity);
        }
    }
    Ok(())
}

/// `counterStart`: bind stop handler, reset on 8, delay or tick.
pub fn hip_counter_start(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    let spawnflags = game
        .entity(entity)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    set_number(game, entity, "aflag", 0.0);
    if let Some(actor) = game.entity_mut(entity) {
        actor.use_ = if (spawnflags & 1) != 0 {
            Some("hip:counter_stop".to_string())
        } else {
            None
        };
    }
    if (spawnflags & 8) != 0 {
        set_number(game, entity, "cnt", 0.0);
        set_number(game, entity, "counter_state", 0.0);
    }
    let delay = game.entity(entity).map(|e| e.delay).unwrap_or(0.0);
    if delay != 0.0 {
        game.schedule(entity, delay, "hip:counter_tick");
        Ok(())
    } else {
        hip_counter_tick(game, entity)
    }
}

/// `onCount`: fire targets when the counter state matches.
pub fn hip_on_count(
    game: &mut Q1EntityServices,
    entity: u64,
    other: Option<u64>,
) -> Result<(), String> {
    let count = other
        .and_then(|token| game.entity(token))
        .filter(|e| e.classname == "func_counter")
        .map(|e| e.number("counter_state"))
        .unwrap_or(0.0);
    let want = game.entity(entity).map(|e| e.count).unwrap_or(0.0);
    if count == want {
        game.use_targets(entity, other)
    } else {
        Ok(())
    }
}

/// `useKey` (trigger_usekey): gold/silver key consume. The inventory
/// consume + denied message + door sounds are host events here.
pub fn hip_use_key(
    game: &mut Q1EntityServices,
    entity: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    let Some(actor_token) = activator else {
        return Ok(());
    };
    if !game.host.is_player(actor_token) {
        return Ok(());
    }
    let attack_finished = game
        .entity(entity)
        .map(|e| e.attack_finished)
        .unwrap_or(0.0);
    if attack_finished > game.time {
        return Ok(());
    }
    let now = game.time;
    if let Some(actor) = game.entity_mut(entity) {
        actor.attack_finished = f(now + 2.0);
    }
    let spawnflags = game
        .entity(entity)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    let gold = (spawnflags & 1) != 0;
    let key = if gold { "q1:key/gold" } else { "q1:key/silver" };
    let lock_key = if gold {
        crate::q1_doors::LockKey::Gold
    } else {
        crate::q1_doors::LockKey::Silver
    };
    let world_wt = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("worldtype"))
        .unwrap_or(0.0);
    let (has_authored_wt, authored_wt, custom_msg, origin) = game
        .entity(entity)
        .map(|e| {
            (
                e.fields.contains_key("worldtype"),
                e.number("worldtype"),
                e.message.clone(),
                e.origin,
            )
        })
        .unwrap_or((false, 0.0, String::new(), [0.0, 0.0, 0.0]));
    let world_type =
        crate::q1_doors::entity_world_type(has_authored_wt, authored_wt, world_wt) as i32;
    let has_key = crate::q1_spawns2::inv_count(game, actor_token, key) > 0;
    if !has_key {
        let msg = if !custom_msg.is_empty() {
            custom_msg
        } else {
            crate::q1_doors::key_need_message(lock_key, world_type)
        };
        emit(game, "message", &msg, Some(actor_token), origin);
        emit(
            game,
            "sound",
            crate::q1_doors::key_try_sound(world_type),
            Some(entity),
            origin,
        );
        return Ok(());
    }
    crate::q1_spawns2::inv_give(game, actor_token, key, -1);
    emit(
        game,
        "inventory-consume",
        &format!("{}:{}", key, actor_token),
        Some(entity),
        origin,
    );
    emit(
        game,
        "sound",
        crate::q1_doors::key_use_sound(world_type),
        Some(entity),
        origin,
    );
    game.use_targets(entity, activator)?;
    if game.is_live(entity) {
        game.remove(entity)?;
    }
    Ok(())
}

/// `trigger_remove` touch: hide other (non-player/monster gate) then remove.
pub fn hip_remove_touch(
    game: &mut Q1EntityServices,
    entity: u64,
    other: u64,
) -> Result<(), String> {
    let spawnflags = game
        .entity(entity)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    let is_player = game.host.is_player(other);
    let classname = game
        .entity(other)
        .map(|e| e.classname.clone())
        .unwrap_or_default();
    if (is_player && (spawnflags & 2) == 0)
        || (classname.starts_with("monster_") && (spawnflags & 1) == 0)
    {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(other) {
        actor.touch = None;
        actor.model = String::new();
    }
    game.remove(entity)
}

/// Waterfall touch: add `movedir` plus spawnflag-jittered x/y velocity.
pub fn hip_waterfall_touch(
    game: &mut Q1EntityServices,
    entity: u64,
    other: u64,
) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let movedir = game
        .entity(entity)
        .map(|e| e.movedir)
        .unwrap_or([0.0, 0.0, 0.0]);
    let count = game.entity(entity).map(|e| e.count).unwrap_or(0.0);
    let roll_x = game.host.random();
    let roll_y = game.host.random();
    if let Some(actor) = game.entity_mut(other) {
        let jitter_x = count * (roll_x - 0.5);
        let jitter_y = count * (roll_y - 0.5);
        actor.velocity = [
            f(actor.velocity[0] + movedir[0] + jitter_x),
            f(actor.velocity[1] + movedir[1] + jitter_y),
            f(actor.velocity[2] + movedir[2]),
        ];
    }
    emit(
        game,
        "bodies-write",
        "waterfall-velocity",
        Some(other),
        [0.0, 0.0, 0.0],
    );
    Ok(())
}

/// Damage-threshold `die`: heal to max, hide, fire, unhide, remove.
pub fn hip_threshold_die(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    let max_health = game
        .entity(entity)
        .map(|e| e.max_health)
        .unwrap_or(THRESHOLD_HEALTH);
    emit(
        game,
        "combat-set-health",
        &format!("{}", f(max_health)),
        Some(entity),
        [0.0, 0.0, 0.0],
    );
    if let Some(actor) = game.entity_mut(entity) {
        actor.damageable = false;
    }
    let spawnflags = game
        .entity(entity)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    let _ = game.use_targets(entity, None);
    if let Some(actor) = game.entity_mut(entity) {
        actor.damageable = true;
    }
    if (spawnflags & 1) == 0 {
        return game.remove(entity);
    }
    Ok(())
}

/// Register Hipnotic triggers (named + spawns).
pub fn register_hipnotic_triggers(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:counter_tick", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_counter_tick));
        h
    })?;
    register_named(game, "hip:counter_start", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.activator = activator;
            }
            hip_counter_start(game, token)
        }));
        h.action = Some(Arc::new(hip_counter_start));
        h
    })?;
    register_named(game, "hip:counter_stop", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _a| {
            hip_counter_off(game, token)
        }));
        h
    })?;
    register_named(game, "hip:oncount", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, other, _a| {
            hip_on_count(
                game,
                token,
                other.or_else(|| game.entity(token).and_then(|e| e.activator)),
            )
        }));
        h
    })?;
    register_named(game, "hip:key", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            hip_use_key(game, token, activator)
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            hip_use_key(game, token, Some(other))
        }));
        h
    })?;
    register_named(game, "hip:remove_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            hip_remove_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, "hip:set_gravity", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if game.host.is_player(other) {
                let gravity = number(game, token, "gravity");
                let value = if gravity == -1.0 { 1.0 } else { gravity };
                emit(
                    game,
                    "set-gravity",
                    &format!("{}", f(value)),
                    Some(other),
                    [0.0, 0.0, 0.0],
                );
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:decoy_trigger", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if game
                .entity(other)
                .map(|e| e.classname.as_str() == "monster_decoy")
                .unwrap_or(false)
            {
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = None;
                }
                game.schedule(token, 0.1, "SUB_Remove");
                return game.use_targets(token, Some(other));
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:waterfall", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            hip_waterfall_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, "hip:threshold_pain", {
        let mut h = Q1CallbackHandlers::none();
        h.pain = Some(Arc::new(|game, token, _attacker, _damage| {
            let max_health = game
                .entity(token)
                .map(|e| e.max_health)
                .unwrap_or(THRESHOLD_HEALTH);
            emit(
                game,
                "combat-set-health",
                &format!("{}", f(max_health)),
                Some(token),
                [0.0, 0.0, 0.0],
            );
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:threshold_die", {
        let mut h = Q1CallbackHandlers::none();
        h.die = Some(Arc::new(|game, token, _attacker| {
            hip_threshold_die(game, token)
        }));
        h
    })?;
    register_named(game, "hip:breakaway", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _a| game.remove(token)));
        h
    })?;

    if !game.has_spawn("func_counter") {
        game.register_spawn(
            "func_counter",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    if actor.wait == 0.0 {
                        actor.wait = 1.0;
                    }
                    actor.count = actor.count.floor();
                    if actor.count <= 0.0 {
                        actor.count = 10.0;
                    }
                    actor.use_ = Some("hip:counter_start".to_string());
                }
                set_number(game, token, "cnt", 0.0);
                set_number(game, token, "counter_state", 0.0);
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                if (spawnflags & 64) != 0 {
                    game.schedule(token, 0.1, "hip:counter_start");
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("func_oncount") {
        game.register_spawn(
            "func_oncount",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = actor.count.floor();
                    if actor.count <= 0.0 {
                        actor.count = 1.0;
                    }
                    actor.use_ = Some("hip:oncount".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_usekey") {
        game.register_spawn(
            "trigger_usekey",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "trigger".to_string();
                    actor.use_ = Some("hip:key".to_string());
                    actor.touch = Some("hip:key".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_remove") {
        game.register_spawn(
            "trigger_remove",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "trigger".to_string();
                    actor.touch = Some("hip:remove_touch".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_setgravity") {
        game.register_spawn(
            "trigger_setgravity",
            Arc::new(|game, token| {
                let gravity = number(game, token, "gravity");
                set_number(
                    game,
                    token,
                    "gravity",
                    if gravity == 0.0 {
                        -1.0
                    } else {
                        (gravity - 1.0) / 100.0
                    },
                );
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "trigger".to_string();
                    actor.touch = Some("hip:set_gravity".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_command") {
        game.register_spawn(
            "trigger_command",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some("hip:oncount".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_decoy_use") {
        game.register_spawn(
            "trigger_decoy_use",
            Arc::new(|game, token| {
                if game.deathmatch != 0 {
                    return game.remove(token);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "trigger".to_string();
                    actor.touch = Some("hip:decoy_trigger".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_waterfall") {
        game.register_spawn(
            "trigger_waterfall",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    if actor.count == 0.0 {
                        actor.count = WATERFALL_COUNT;
                    }
                    let speed = if actor.speed == 0.0 {
                        WATERFALL_SPEED
                    } else {
                        actor.speed
                    };
                    actor.movedir = vscale(actor.movedir, speed);
                    actor.solid = "trigger".to_string();
                    actor.touch = Some("hip:waterfall".to_string());
                }
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("trigger_damagethreshold") {
        game.register_spawn(
            "trigger_damagethreshold",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "bsp".to_string();
                    let spawnflags = actor.spawnflags as i32;
                    if (spawnflags & 2) != 0 {
                        actor.model = String::new();
                    }
                    if actor.max_health == 0.0 {
                        actor.max_health = THRESHOLD_HEALTH;
                    }
                    actor.damageable = true;
                    actor.pain = Some("hip:threshold_pain".to_string());
                    actor.die = Some("hip:threshold_die".to_string());
                }
                let max_health = game
                    .entity(token)
                    .map(|e| e.max_health)
                    .unwrap_or(THRESHOLD_HEALTH);
                emit(
                    game,
                    "combat-set-health",
                    &format!("{}", f(max_health)),
                    Some(token),
                    [0.0, 0.0, 0.0],
                );
                Ok(())
            }),
        )?;
    }
    if !game.has_spawn("func_breakawaywall") {
        game.register_spawn(
            "func_breakawaywall",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "bsp".to_string();
                    actor.use_ = Some("hip:breakaway".to_string());
                    actor.angles = [0.0, 0.0, 0.0];
                }
                Ok(())
            }),
        )?;
    }
    Ok(())
}

// ---- rogue-runes.ts ----

/// Rogue rune carrier state (per-player).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RuneState {
    pub rune: i32,
    pub notice: f64,
    pub earth_noise: f64,
    pub black_noise: f64,
    pub hell_noise: f64,
    pub regeneration: f64,
}

/// `RogueRunes` live state. The TS persists per-player state through
/// `registerStateExtension`; here the map is the state and
/// [`RogueRunes::capture`] / [`RogueRunes::restore`] are its wire form
/// for the orchestrator checkpoint.
/// The TS `gamecfg` closure (`hooks.gamecfg ?? (() => 0)`) is snapshotted
/// here at composition: [`RogueRunes::frame`] gates the spawner on
/// `(gamecfg & 1)`.
#[derive(Clone, Debug, Default)]
pub struct RogueRunes {
    pub players: HashMap<u64, RuneState>,
    pub gamecfg: i32,
}

impl RogueRunes {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
            gamecfg: 0,
        }
    }

    fn state(&mut self, actor: u64) -> RuneState {
        *self.players.entry(actor).or_default()
    }

    /// Checkpoint capture: `token rune notice earth black hell regen` lines.
    pub fn capture(&self) -> String {
        let mut tokens: Vec<u64> = self.players.keys().copied().collect();
        tokens.sort_unstable();
        let mut out = String::new();
        for token in tokens {
            let s = self.players[&token];
            out.push_str(&format!(
                "{} {} {} {} {} {} {}\n",
                token,
                s.rune,
                f(s.notice),
                f(s.earth_noise),
                f(s.black_noise),
                f(s.hell_noise),
                f(s.regeneration)
            ));
        }
        out
    }

    /// Checkpoint restore. Returns an error on malformed lines.
    pub fn restore(&mut self, wire: &str) -> Result<(), String> {
        self.players.clear();
        for line in wire.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() != 7 {
                return Err("rogue:runes checkpoint line malformed".to_string());
            }
            let token: u64 = parts[0]
                .parse()
                .map_err(|_| "rogue:runes token".to_string())?;
            let rune: i32 = parts[1]
                .parse()
                .map_err(|_| "rogue:runes rune".to_string())?;
            let mut nums = [0.0f64; 5];
            for (i, raw) in parts[2..].iter().enumerate() {
                nums[i] = raw.parse().map_err(|_| "rogue:runes number".to_string())?;
            }
            self.players.insert(
                token,
                RuneState {
                    rune,
                    notice: nums[0],
                    earth_noise: nums[1],
                    black_noise: nums[2],
                    hell_noise: nums[3],
                    regeneration: nums[4],
                },
            );
        }
        Ok(())
    }

    /// Drop runes at the victim body origin; clear the carrier.
    pub fn drop(&mut self, game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
        let body = game.entity(actor).map(|e| e.origin);
        let Some(origin) = body else { return Ok(()) };
        let rune = self.state(actor).rune;
        for bit in RUNE_BITS {
            if (rune & bit) != 0 {
                let item = game.create("rogue_rune", None, None);
                let velocity = rune_velocity(game);
                if let Some(entity) = game.entity_mut(item) {
                    entity.fields.insert("rune".to_string(), bit.to_string());
                    entity.movement_flags = 256;
                    entity.solid = "trigger".to_string();
                    entity.movement = "toss".to_string();
                    entity.model = rune_model(bit);
                    entity.origin = origin;
                    entity.velocity = velocity;
                    entity.bounds_min = [-16.0, -16.0, 0.0];
                    entity.bounds_max = [16.0, 16.0, 56.0];
                    entity.touch = Some("rogue:rune_touch".to_string());
                }
                game.schedule(item, RUNE_RESPAWN, "rogue:rune_respawn");
                game.link(item);
            }
        }
        self.players.entry(actor).or_default().rune = 0;
        Ok(())
    }

    /// `frame`: deathmatch rune spawner (once) + regeneration heal.
    pub fn frame(&mut self, game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
        if game.deathmatch != 0 && (self.gamecfg & 1) != 0 {
            let world = game.world_token;
            if let Some(world_token) = world {
                if number(game, world_token, "rogue:runes_spawned") == 0.0 {
                    set_number(game, world_token, "rogue:runes_spawned", 1.0);
                    let spawner = game.create("rogue_rune_spawner", None, None);
                    game.schedule(spawner, 0.1, "rogue:rune_spawn");
                }
            }
        }
        let state = self.state(actor);
        if (state.rune & 8) == 0 || state.regeneration >= game.time {
            return Ok(());
        }
        let health = game.health(actor);
        if health >= 100.0 {
            return Ok(());
        }
        let at = game
            .entity(actor)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "sound", "runes/end4.wav", Some(actor), at);
        game.set_health(actor, f((health + 5.0).min(100.0)));
        self.players.entry(actor).or_default().regeneration = f(game.time + 1.0);
        Ok(())
    }

    /// Strength rune quad bonus (`damage`).
    pub fn damage(&mut self, actor: u64, amount: f64) -> f64 {
        if (self.state(actor).rune & 2) != 0 {
            f(f(amount) * 2.0)
        } else {
            amount
        }
    }

    /// Resistance rune armor split (`resistance`).
    pub fn resistance(&mut self, game: &Q1EntityServices, actor: u64, amount: f64) -> f64 {
        let state = self.state(actor);
        if (state.rune & 1) == 0 {
            return amount;
        }
        if state.earth_noise < game.time {
            let at = game
                .entity(actor)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(game, "sound", "runes/end1.wav", Some(actor), at);
            self.players.entry(actor).or_default().earth_noise = f(game.time + 1.0);
        }
        f(amount / 2.0)
    }

    /// Strength attack sound throttle.
    pub fn attack_sound(&mut self, game: &Q1EntityServices, actor: u64) -> Result<(), String> {
        let state = self.state(actor);
        if (state.rune & 2) != 0 && state.black_noise < game.time {
            let at = game
                .entity(actor)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(game, "sound", "runes/end2.wav", Some(actor), at);
            self.players.entry(actor).or_default().black_noise = f(game.time + 1.0);
        }
        Ok(())
    }

    /// Haste refill delay (`attackDelay`).
    pub fn attack_delay(&mut self, game: &Q1EntityServices, actor: u64, delay: f64) -> f64 {
        let state = self.state(actor);
        if (state.rune & 4) == 0 {
            return delay;
        }
        if state.hell_noise < game.time {
            let at = game
                .entity(actor)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(game, "sound", "runes/end3.wav", Some(actor), at);
            self.players.entry(actor).or_default().hell_noise = f(game.time + 1.0);
        }
        f(f(delay * 2.0) / 3.0)
    }

    /// Regeneration held.
    pub fn has_regeneration(&mut self, actor: u64) -> bool {
        (self.state(actor).rune & 8) != 0
    }

    /// Rune touch: grant or throttled already-have notice.
    pub fn touch(
        &mut self,
        game: &mut Q1EntityServices,
        item: u64,
        other: u64,
    ) -> Result<(), String> {
        if !game.host.is_player(other) {
            return Ok(());
        }
        if game.health(other) <= 0.0 {
            return Ok(());
        }
        let state = self.state(other);
        if state.rune != 0 {
            if state.notice < game.time {
                emit(
                    game,
                    "message",
                    "$qc_already_have_rune",
                    Some(other),
                    [0.0, 0.0, 0.0],
                );
            }
            // TS sets `notice = time + 5` unconditionally in this branch.
            self.players.entry(other).or_default().notice = f(game.time + RUNE_NOTICE);
            return Ok(());
        }
        let rune = number(game, item, "rune") as i32;
        // TS ORs the item bit then reads the held `state.rune` for the text.
        let held = {
            let entry = self.players.entry(other).or_default();
            entry.rune |= rune;
            entry.rune
        };
        let at = game
            .entity(other)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "sound", "weapons/pkup.wav", Some(other), at);
        let text = if (held & 1) != 0 {
            "$qc_rune_resistance"
        } else if (held & 2) != 0 {
            "$qc_rune_strength"
        } else if (held & 4) != 0 {
            "$qc_rune_haste"
        } else {
            "$qc_rune_regeneration"
        };
        emit(game, "message", text, Some(other), [0.0, 0.0, 0.0]);
        game.remove(item)
    }

    /// Rune respawn think: relaunch from the rotating spawn point.
    pub fn respawn(&mut self, game: &mut Q1EntityServices, item: u64) -> Result<(), String> {
        let origin = rune_spawn_point(game)?;
        let velocity = rune_velocity(game);
        if let Some(actor) = game.entity_mut(item) {
            actor.origin = origin;
            actor.velocity = velocity;
        }
        game.link(item);
        game.schedule(item, RUNE_RESPAWN, "rogue:rune_respawn");
        Ok(())
    }

    /// Rune spawner action: remove self, drop all four runes.
    pub fn spawn_all(&mut self, game: &mut Q1EntityServices, spawner: u64) -> Result<(), String> {
        game.remove(spawner)?;
        for bit in RUNE_BITS {
            let origin = rune_spawn_point(game)?;
            let item = game.create("rogue_rune", None, None);
            let velocity = rune_velocity(game);
            if let Some(entity) = game.entity_mut(item) {
                entity.fields.insert("rune".to_string(), bit.to_string());
                entity.movement_flags = 256;
                entity.solid = "trigger".to_string();
                entity.movement = "toss".to_string();
                entity.model = rune_model(bit);
                entity.origin = origin;
                entity.velocity = velocity;
                entity.bounds_min = [-16.0, -16.0, 0.0];
                entity.bounds_max = [16.0, 16.0, 56.0];
                entity.touch = Some("rogue:rune_touch".to_string());
            }
            game.schedule(item, RUNE_RESPAWN, "rogue:rune_respawn");
            game.link(item);
        }
        Ok(())
    }
}

/// Rune model by bit (`progs/end{1..4}.mdl`).
pub fn rune_model(bit: i32) -> String {
    if (bit & 1) != 0 {
        "progs/end1.mdl".to_string()
    } else if (bit & 2) != 0 {
        "progs/end2.mdl".to_string()
    } else if (bit & 4) != 0 {
        "progs/end3.mdl".to_string()
    } else {
        "progs/end4.mdl".to_string()
    }
}

/// Rune toss velocity.
pub fn rune_velocity(game: &Q1EntityServices) -> [f64; 3] {
    [
        f(-300.0 + game.host.random() * 600.0),
        f(-300.0 + game.host.random() * 600.0),
        300.0,
    ]
}

/// Rotating `info_player_deathmatch` spawn point (world `rogue:rune_spawn_spot`).
/// Matches TS `spawnPoint`: live `info_player_deathmatch` points in
/// `game.entities` order, advance past the stored previous point, write
/// the next point back, and return its origin. The TS stores the next
/// `ActorId` in world `references`; the in-crate actor table exposes no
/// token-to-`ActorId` resolution, so the spot stays a world field seam
/// holding the next point token (same first-call / wraparound rules).
pub fn rune_spawn_point(game: &mut Q1EntityServices) -> Result<[f64; 3], String> {
    let world = game
        .world_token
        .ok_or_else(|| "Rune spawn requires worldspawn".to_string())?;
    let mut points: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "info_player_deathmatch")
        .map(|e| e.token)
        .collect();
    points.retain(|&token| game.is_live(token));
    if points.is_empty() {
        return Err("Rogue runes require an info_player_deathmatch spawn".to_string());
    }
    let previous = game
        .entity(world)
        .and_then(|e| e.fields.get("rogue:rune_spawn_spot"))
        .and_then(|v| v.parse::<u64>().ok());
    let next = match previous.and_then(|token| points.iter().position(|&p| p == token)) {
        Some(index) => points[(index + 1) % points.len()],
        None => points[0],
    };
    if let Some(actor) = game.entity_mut(world) {
        actor
            .fields
            .insert("rogue:rune_spawn_spot".to_string(), next.to_string());
    }
    let origin = game
        .entity(next)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    Ok(origin)
}

/// Legacy Rogue rune registration, kept so existing callers/tests that
/// cannot name the shared session keep compiling. It only delegates to
/// the session-aware composition when the rune names are not already
/// installed, so duplicate names never both run (first registration
/// wins). The live path is [`MissionpackWorld::with_hooks`], which
/// composes `q1_missionpack_runes::register_rogue_rune_callbacks` over
/// the world's one shared `Arc<Mutex<RogueRunes>>` session; a legacy
/// call that runs first binds its handlers to its own orphan session,
/// so orchestrators must compose the world session below instead of
/// calling this entry point in the same `Q1EntityServices`.
/// The damage-source effects (`rogue:runes` afterQuad/afterArmor) stay
/// orchestrator-wired through `q1_combat`, and the rune weapon rules
/// (`rogue:runes` beforeFire/attackDelay) have no stateful seam (see the
/// module docs); the [`RogueRunes`] kernels are unchanged.
pub fn register_rogue_runes(game: &mut Q1EntityServices) -> Result<(), String> {
    if game.named.contains("rogue:rune_respawn") {
        return Ok(());
    }
    register_rogue_rune_callbacks(game, Arc::new(Mutex::new(RogueRunes::new())))
}

// ---- index.ts (`Q1MissionpackWorld`) + `MissionpackWorldHooks` ----

/// `MissionpackWorldHooks` (`world/index.ts`): session hooks the world
/// orchestrator delegates to (charmer, decoy, finale, gamecfg, team colors,
/// frags, disconnect, player frame/name). Defaults are `None` / no-op; the
/// orchestrator injects the live bindings.
#[derive(Clone, Debug, Default)]
pub struct MissionpackWorldHooks {
    pub charmer: Option<u64>,
    pub gamecfg: i32,
    pub team_color: Option<i32>,
}

pub trait MissionpackWorldHooksSeams {
    fn gamecfg(&self) -> i32;
    fn team_color(&self, actor: u64) -> i32;
    fn add_frags(&self, actor: u64, delta: i32);
}

impl MissionpackWorldHooksSeams for MissionpackWorldHooks {
    fn gamecfg(&self) -> i32 {
        self.gamecfg
    }
    fn team_color(&self, _actor: u64) -> i32 {
        self.team_color.unwrap_or(0)
    }
    fn add_frags(&self, _actor: u64, _delta: i32) {}
}

/// `RogueTeams` (`world/rogue-teams.ts`): real `savedTeam` / `impulse` /
/// `suicide` / `selectSpawn` via `q1_rogue_teams` (the canonical
/// `RogueTeams` home); this struct is the compatibility shim
/// `q1_combat` reads (`team`) plus a mirrored `team_of` map synced from
/// the canonical `rogue_team_state` `steam` field on every delegated
/// `suicide` / `impulse`. `suicides` is retained for construction
/// compatibility but no longer consulted.
pub struct RogueTeams {
    pub team_of: HashMap<u64, i32>,
    pub suicides: HashMap<u64, i32>,
    pub gamecfg: i32,
}

impl Default for RogueTeams {
    fn default() -> Self {
        Self::new()
    }
}

impl RogueTeams {
    pub fn new() -> Self {
        Self {
            team_of: HashMap::new(),
            suicides: HashMap::new(),
            gamecfg: 0,
        }
    }

    pub fn team(&self, actor: u64) -> i32 {
        self.team_of.get(&actor).copied().unwrap_or(0)
    }

    pub fn set_team(&mut self, actor: u64, team: i32) {
        self.team_of.insert(actor, team);
    }

    fn sync_team(&mut self, game: &mut Q1EntityServices, actor: u64, hooks: &RogueTeamsHooks) {
        if let Ok(state) = rogue_team_state(game, hooks, actor) {
            let steam = number(game, state, "steam") as i32;
            self.team_of.insert(actor, steam);
        }
    }

    /// `suicide`: delegates to `q1_rogue_teams::rogue_suicide` (refuses the
    /// fifth suicide, `$qc_suicided_too_much`). The team-color value hook
    /// has no `fn` pointer home (`MissionpackWorldHooks::team_color` is a
    /// value), so the bridged hooks leave it `None`; canonical color
    /// fallbacks apply and an `Err` refuses the suicide.
    pub fn suicide(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
        hooks: &MissionpackWorldHooks,
    ) -> bool {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        let ok = rogue_suicide(game, &teams_hooks, actor).unwrap_or(false);
        self.sync_team(game, actor, &teams_hooks);
        ok
    }

    /// `impulse`: delegates to `q1_rogue_teams::rogue_impulse` (impulse 23
    /// flag status). TS `RogueTeams.impulse` only handles 23; impulse 20/21
    /// in rogue is the backpack toss (`arsenal.ts`), not team select.
    /// `Err` (missing shared hooks) maps to `false`.
    pub fn impulse(&mut self, game: &mut Q1EntityServices, actor: u64, impulse: i32) -> bool {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: self.gamecfg,
            ..Default::default()
        };
        let ok = rogue_impulse(game, &teams_hooks, actor, impulse).unwrap_or(false);
        if ok {
            self.sync_team(game, actor, &teams_hooks);
        }
        ok
    }

    /// `playerSpawned`: delegates to `q1_rogue_teams::rogue_player_spawned`
    /// (timers, legal-color skip, else assign). Like `suicide`, the bridged
    /// hooks carry only `gamecfg`; missing shared color/score hooks surface
    /// as the canonical `Err` (TS throws).
    pub fn player_spawned(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
        hooks: &MissionpackWorldHooks,
    ) -> Result<(), String> {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        rogue_player_spawned(game, &teams_hooks, actor)?;
        self.sync_team(game, actor, &teams_hooks);
        Ok(())
    }

    /// `selectSpawn`: delegates to `q1_rogue_teams::rogue_select_spawn`.
    pub fn select_spawn(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
        hooks: &MissionpackWorldHooks,
    ) -> Result<Option<u64>, String> {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        let picked = rogue_select_spawn(game, &teams_hooks, actor)?;
        self.sync_team(game, actor, &teams_hooks);
        Ok(picked)
    }

    /// `confirmedDamage`: delegates to `q1_rogue_teams::rogue_confirmed_damage`.
    /// No `steam` write, so no mirror sync (`sync_team` would create state).
    pub fn confirmed_damage(
        &mut self,
        game: &mut Q1EntityServices,
        target: u64,
        attacker: Option<u64>,
        hooks: &MissionpackWorldHooks,
    ) -> Result<(), String> {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        rogue_confirmed_damage(game, &teams_hooks, target, attacker)
    }

    /// `playerDied`: delegates to `q1_rogue_teams::rogue_player_died`.
    /// `MissionpackWorld::player_died` has no attacker slot, so callers
    /// needing assist credit use this with the real `attacker`.
    pub fn player_died(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
        attacker: Option<u64>,
        hooks: &MissionpackWorldHooks,
    ) -> Result<(), String> {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        rogue_player_died(game, &teams_hooks, actor, attacker)?;
        self.sync_team(game, actor, &teams_hooks);
        Ok(())
    }

    /// `dropCarriedFlag`: delegates to `q1_rogue_teams::rogue_drop_carried_flag`.
    /// No `steam` write, so no mirror sync.
    pub fn drop_carried_flag(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
        hooks: &MissionpackWorldHooks,
    ) -> Result<(), String> {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        rogue_drop_carried_flag(game, &teams_hooks, actor)
    }

    /// `frame` (team enforcement): delegates to `q1_rogue_teams::rogue_frame`.
    pub fn frame(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
        hooks: &MissionpackWorldHooks,
    ) -> Result<(), String> {
        let teams_hooks = RogueTeamsHooks {
            gamecfg: hooks.gamecfg,
            ..Default::default()
        };
        rogue_frame(game, &teams_hooks, actor)?;
        self.sync_team(game, actor, &teams_hooks);
        Ok(())
    }
}

/// Mission-pack world orchestration over the live tokens.
/// Mirrors `Q1MissionpackWorld` in `world/index.ts`: Hipnotic registers
/// the world set; Rogue registers plus runes/teams/tag sessions.
/// The rogue rune session is one shared `Arc<Mutex<RogueRunes>>`: the
/// same session the `rogue:rune_*` named handlers close over and the
/// session methods below lock, matching the TS single `RogueRunes`.
pub struct MissionpackWorld {
    pub pack: String,
    pub runes: Arc<Mutex<RogueRunes>>,
    /// Rogue-only sessions keyed by token.
    pub team_of: HashMap<u64, i32>,
    pub tag_score: HashMap<u64, i32>,
    pub teams: RogueTeams,
    pub hooks: MissionpackWorldHooks,
}

impl MissionpackWorld {
    /// Construct and register the pack set on `game`.
    pub fn new(game: &mut Q1EntityServices, pack: &str) -> Result<Self, String> {
        Self::with_hooks(game, pack, MissionpackWorldHooks::default())
    }

    pub fn with_hooks(
        game: &mut Q1EntityServices,
        pack: &str,
        hooks: MissionpackWorldHooks,
    ) -> Result<Self, String> {
        let mut session = RogueRunes::new();
        session.gamecfg = hooks.gamecfg;
        let runes = Arc::new(Mutex::new(session));
        let mut teams = RogueTeams::new();
        teams.gamecfg = hooks.gamecfg;
        if pack == "hipnotic" {
            register_hipnotic_triggers(game)?;
            register_hipnotic_particles(game)?;
        } else if !game.named.contains("rogue:rune_respawn") {
            register_rogue_rune_callbacks(game, Arc::clone(&runes))?;
        }
        Ok(Self {
            pack: pack.to_string(),
            runes,
            team_of: HashMap::new(),
            tag_score: HashMap::new(),
            teams,
            hooks,
        })
    }

    /// `playerDied`: teams (TS order: `teams.playerDied` then `runes.drop`).
    /// This shape has no attacker slot, so assists run as `None`; callers
    /// needing the real attacker use [`RogueTeams::player_died`] directly.
    pub fn player_died(&mut self, game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
        if self.pack == "rogue" {
            let hooks = self.hooks.clone();
            self.teams.player_died(game, actor, None, &hooks)?;
            if let Some(team) = self.teams.team_of.get(&actor).copied() {
                let _ = self.team_of.insert(actor, team);
            }
        }
        let mut runes = self.runes.lock().unwrap();
        RogueRunes::drop(&mut runes, game, actor)
    }

    /// `runeDamage`: quad bonus wrapper.
    pub fn rune_damage(&mut self, actor: u64, amount: f64) -> f64 {
        if self.pack != "rogue" {
            return amount;
        }
        self.runes.lock().unwrap().damage(actor, amount)
    }

    /// `runeResistance`: armor wrapper.
    pub fn rune_resistance(&mut self, game: &Q1EntityServices, actor: u64, amount: f64) -> f64 {
        if self.pack != "rogue" {
            return amount;
        }
        self.runes.lock().unwrap().resistance(game, actor, amount)
    }

    /// `hasRegenerationRune`.
    pub fn has_regeneration(&mut self, actor: u64) -> bool {
        self.pack == "rogue" && self.runes.lock().unwrap().has_regeneration(actor)
    }

    /// `runeAttackDelay`: haste wrapper (weapon allowlist stays orchestrator).
    pub fn rune_attack_delay(&mut self, game: &Q1EntityServices, actor: u64, delay: f64) -> f64 {
        if self.pack != "rogue" {
            return delay;
        }
        self.runes.lock().unwrap().attack_delay(game, actor, delay)
    }

    /// `runeAttackSound`: strength sound wrapper.
    pub fn rune_attack_sound(&mut self, game: &Q1EntityServices, actor: u64) -> Result<(), String> {
        if self.pack != "rogue" {
            return Ok(());
        }
        self.runes.lock().unwrap().attack_sound(game, actor)
    }

    /// `savedTeam`: rogue team or 0 (reads `RogueTeams` then the legacy map).
    pub fn saved_team(&self, actor: u64) -> i32 {
        if self.pack == "rogue" {
            let from_teams = self.teams.team(actor);
            if from_teams != 0 {
                return from_teams;
            }
        }
        self.team_of.get(&actor).copied().unwrap_or(0)
    }

    /// Live `savedTeam`: canonical `rogue_team` read over `&mut game`,
    /// mirrored into both maps. `saved_team` (`&self`) cannot take `game`,
    /// so it stays the `q1_combat`-compatible shim read.
    pub fn saved_team_live(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
    ) -> Result<i32, String> {
        if self.pack != "rogue" {
            return Ok(self.team_of.get(&actor).copied().unwrap_or(0));
        }
        let teams_hooks = RogueTeamsHooks {
            gamecfg: self.hooks.gamecfg,
            ..Default::default()
        };
        let team = rogue_team(game, &teams_hooks, Some(actor))?;
        self.teams.set_team(actor, team);
        let _ = self.team_of.insert(actor, team);
        Ok(team)
    }

    /// `suicide`: real `RogueTeams.suicide` (hipnotic always `true`).
    pub fn suicide(&mut self, game: &mut Q1EntityServices, actor: u64) -> bool {
        if self.pack == "hipnotic" {
            return true;
        }
        self.teams.suicide(game, actor, &self.hooks.clone())
    }

    /// `impulse`: team select via `RogueTeams.impulse`.
    pub fn impulse(&mut self, game: &mut Q1EntityServices, actor: u64, impulse: i32) -> bool {
        if self.pack != "rogue" {
            return false;
        }
        let ok = self.teams.impulse(game, actor, impulse);
        if ok {
            if let Some(team) = self.teams.team_of.get(&actor).copied() {
                let _ = self.team_of.insert(actor, team);
            }
        }
        ok
    }

    /// `tagScore`: rogue tag or 1.
    pub fn tag_score(&self, victim: u64, _attacker: u64) -> i32 {
        self.tag_score.get(&victim).copied().unwrap_or(1)
    }

    /// `playerSpawned`: team spawn setup (rogue only).
    pub fn player_spawned(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
    ) -> Result<(), String> {
        if self.pack != "rogue" {
            return Ok(());
        }
        let hooks = self.hooks.clone();
        self.teams.player_spawned(game, actor, &hooks)?;
        if let Some(team) = self.teams.team_of.get(&actor).copied() {
            let _ = self.team_of.insert(actor, team);
        }
        Ok(())
    }

    /// `dropCarriedFlag`: drop the carried flag (rogue only).
    pub fn drop_carried_flag(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
    ) -> Result<(), String> {
        if self.pack != "rogue" {
            return Ok(());
        }
        let hooks = self.hooks.clone();
        self.teams.drop_carried_flag(game, actor, &hooks)
    }

    /// `selectSpawn`: team spawn pick (rogue only).
    pub fn select_spawn(
        &mut self,
        game: &mut Q1EntityServices,
        actor: u64,
    ) -> Result<Option<u64>, String> {
        if self.pack != "rogue" {
            return Ok(None);
        }
        let hooks = self.hooks.clone();
        let picked = self.teams.select_spawn(game, actor, &hooks)?;
        if let Some(team) = self.teams.team_of.get(&actor).copied() {
            let _ = self.team_of.insert(actor, team);
        }
        Ok(picked)
    }

    /// `confirmedDamage`: hurt-carrier mark (rogue only).
    pub fn confirmed_damage(
        &mut self,
        game: &mut Q1EntityServices,
        target: u64,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        if self.pack != "rogue" {
            return Ok(());
        }
        let hooks = self.hooks.clone();
        self.teams.confirmed_damage(game, target, attacker, &hooks)
    }

    /// `afterPhysics` (TS order: `teams.frame` then `runes.frame`, rogue only).
    pub fn after_physics(&mut self, game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
        if self.pack == "rogue" {
            let hooks = self.hooks.clone();
            self.teams.frame(game, actor, &hooks)?;
            if let Some(team) = self.teams.team_of.get(&actor).copied() {
                let _ = self.team_of.insert(actor, team);
            }
            return self.runes.lock().unwrap().frame(game, actor);
        }
        Ok(())
    }
}

/// `registerMissionpackWorld` composition.
pub fn register_missionpack_world(
    game: &mut Q1EntityServices,
    pack: &str,
) -> Result<MissionpackWorld, String> {
    MissionpackWorld::new(game, pack)
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct KeyHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for KeyHost {
        fn is_player(&self, token: u64) -> bool {
            token == 2
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
    }

    #[test]
    fn hip_use_key_checks_worldtype_ownership_and_removes_on_unlock() {
        let host = Arc::new(KeyHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        game.entity_mut(world)
            .unwrap()
            .fields
            .insert("worldtype".to_string(), "2".to_string());
        let player = game.create("player", None, None);
        let trig = game.create("trigger_usekey", None, None);
        game.entity_mut(trig).unwrap().spawnflags = 1.0; // Gold key

        // Without key: emits base try sound & need gold keycard, stays live.
        hip_use_key(&mut game, trig, Some(player)).unwrap();
        assert!(game.is_live(trig));
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "sound" && e.detail == "doors/basetry.wav"));

        // With gold key after debounce: emits baseuse.wav, consumes key, removes trigger.
        game.time = 3.0;
        crate::q1_spawns2::inv_give(&mut game, player, "q1:key/gold", 1);
        hip_use_key(&mut game, trig, Some(player)).unwrap();
        assert!(!game.is_live(trig));
        assert_eq!(
            crate::q1_spawns2::inv_count(&game, player, "q1:key/gold"),
            0
        );
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "sound" && e.detail == "doors/baseuse.wav"));
    }
}
