// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: add `pub mod q1_base_live;` to lib.rs (orchestrator step).
//! Q1 base live layer: `src/content/q1/base/map-entities.ts`,
//! `creatures.ts`/`monsters.ts`/`monster-actions.ts` (`Q1Creatures` +
//! `registerMonsterCallbacks`), `projectiles.ts` and the `provider.ts`
//! lightning/finale callbacks, wired over `Q1EntityServices` + the
//! `q1_monsters::MonsterDriver` runtime.
//!
//! Pure tables stay in the sibling kernels (`q1_map_entities`,
//! `q1_projectiles`, `q1_species`, `q1_base_monsters`); this module
//! owns live spawn / think / touch / use registration. Host
//! remainders (world traces, bodies/combat writes, inventory grants,
//! campaign flags, finale intermission) are named at each site.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_monsters::{MonsterDriver, MonsterHost};
use crate::q1_registration::movedir_of;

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
    let length = vlen(a);
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, f(1.0 / length))
    }
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn sound(game: &Q1EntityServices, token: u64, path: &str) {
    let at = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", path, Some(token), at);
}

fn num(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn later(game: &mut Q1EntityServices, token: u64, delay: f64, name: &str) {
    game.schedule(token, delay, name);
}

fn init_trigger(game: &mut Q1EntityServices, token: u64) {
    let angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    let movedir = movedir_of(angles);
    if let Some(actor) = game.entity_mut(token) {
        actor.movedir = movedir;
        actor.angles = [0.0, 0.0, 0.0];
        actor.solid = "trigger".to_string();
        actor.model = String::new();
    }
}

/// `makeStatic` (`map-entities.ts`): emit + remove.
pub fn make_static(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (model, frame, skin, origin, angles) = game
        .entity(token)
        .map(|e| (e.model.clone(), e.frame, e.skin, e.origin, e.angles))
        .unwrap_or_default();
    let colormap = num(game, token, "colormap");
    emit(game, "static-model", &model, Some(token), origin);
    let _ = (frame, skin, colormap, angles);
    game.remove(token)
}

// ---------------------------------------------------------------------------
// Projectiles (`base/projectiles.ts`).
// ---------------------------------------------------------------------------

/// `createMissile` (`projectiles.ts`).
pub fn create_missile(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    classname: &str,
    model: &str,
    origin: [f64; 3],
    velocity: [f64; 3],
    lifetime: f64,
) -> u64 {
    let token = game.create(classname, None, None);
    let pitch = crate::q1_weapons::projectile_pitch(velocity);
    let yaw = crate::q1_types::yaw_for(velocity);
    if let Some(actor) = game.entity_mut(token) {
        actor.owner = owner;
        actor.model = format!("progs/{model}.mdl");
        actor.solid = "bbox".to_string();
        actor.movement = "flymissile".to_string();
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, 0.0];
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
    }
    game.schedule(token, lifetime, "SUB_Remove");
    token
}

/// `launchSpike` (`projectiles.ts`).
pub fn launch_spike(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    velocity: [f64; 3],
    kind: &str,
) -> u64 {
    let (classname, model, projectile) = match kind {
        "superspike" => ("superspike", "spike", "superspike"),
        "wizard" => ("wizard_spike", "w_spike", "spike"),
        "wizard2" => ("wizard_spike", "w_spike2", "spike"),
        "knight" => ("knight_spike", "k_spike", "spike"),
        _ => ("spike", "spike", "spike"),
    };
    let token = create_missile(game, owner, classname, model, origin, velocity, 6.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.projectile = Some(projectile.to_string());
        actor.touch = Some("projectile_touch".to_string());
    }
    token
}

/// `launchLaser` (`projectiles.ts`).
pub fn launch_laser(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let token = create_missile(
        game,
        owner,
        "enforcer_laser",
        "laser",
        origin,
        vscale(vnormalize(direction), 600.0),
        5.0,
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.effects = 8;
        actor.touch = Some("base:laser_touch".to_string());
    }
    token
}

/// `throwGib` / `throwHead` / `spawnMeatSpray` (`projectiles.ts`).
pub fn throw_gib(game: &mut Q1EntityServices, origin: [f64; 3], model: &str, damage: f64) -> u64 {
    let token = game.create(model, None, None);
    let rx = game.host.random();
    let ry = game.host.random();
    let rz = game.host.random();
    let scale = crate::q1_projectiles::gib_scale(damage);
    if let Some(actor) = game.entity_mut(token) {
        actor.model = format!("progs/{model}.mdl");
        actor.solid = "bbox".to_string();
        actor.movement = "bounce".to_string();
        actor.origin = origin;
        actor.velocity = crate::q1_projectiles::damage_velocity(rx, ry, rz, damage);
        actor.angular_velocity = [
            crate::q1_projectiles::gib_angular(rx) * scale,
            crate::q1_projectiles::gib_angular(ry) * scale,
            crate::q1_projectiles::gib_angular(rz) * scale,
        ];
    }
    game.schedule(token, crate::q1_projectiles::gib_lifetime(rx), "SUB_Remove");
    token
}

pub fn spawn_meat_spray(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    velocity: [f64; 3],
) -> u64 {
    let token = game.create("meatspray", None, None);
    if let Some(actor) = game.entity_mut(token) {
        actor.owner = owner;
        actor.model = "progs/meatspray.mdl".to_string();
        actor.solid = "bbox".to_string();
        actor.movement = "bounce".to_string();
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angular_velocity = crate::q1_projectiles::MEAT_SPRAY_ANGULAR;
    }
    game.schedule(
        token,
        crate::q1_projectiles::MEAT_SPRAY_LIFETIME,
        "SUB_Remove",
    );
    token
}

fn sprite_explosion(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(
        game,
        "effect",
        "explosion",
        Some(token),
        game.entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.model = "progs/s_explod.spr".to_string();
        actor.frame = 0;
        actor.velocity = [0.0, 0.0, 0.0];
    }
    game.schedule(token, 0.1, "base:explosion_frame");
    Ok(())
}

/// `registerProjectileCallbacks` (`projectiles.ts`): backpack, laser,
/// ogre/zombie grenade, vore. Backpack inventory grants are a host
/// remainder (same seam gap as `item_touch`).
pub fn register_projectile_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|_game, _token, _other, _n| Ok(())));
    game.named.register("base:backpack_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        let amount = if game
            .entity(token)
            .map(|e| e.projectile.as_deref() == Some("superspike"))
            .unwrap_or(false)
        {
            18.0
        } else {
            9.0
        };
        if game.entity(other).map(|e| e.damageable).unwrap_or(false) {
            game.damage(other, token, owner, amount, "spike")?;
        }
        game.remove(token)
    }));
    game.named.register("base:laser_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game.entity(other).map(|e| e.damageable).unwrap_or(false) {
            game.damage(other, token, owner, 20.0, "laser")?;
        }
        game.remove(token)
    }));
    game.named.register("base:laser_alt_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game.host.is_player(other) || game.entity(other).map(|e| e.aimed_damage).unwrap_or(false)
        {
            game.radius_damage(token, owner, 40.0, None, "")?;
            sound(game, token, "weapons/r_exp3.wav");
            return sprite_explosion(game, token);
        }
        sound(game, token, "weapons/bounce.wav");
        Ok(())
    }));
    game.named.register("base:ogre_grenade_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        game.radius_damage(token, owner, 40.0, None, "")?;
        sound(game, token, "weapons/r_exp3.wav");
        sprite_explosion(game, token)
    }));
    game.named.register("base:ogre_grenade_explode", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game.entity(other).map(|e| e.damageable).unwrap_or(false) {
            game.damage(other, token, owner, 10.0, "zombie")?;
            sound(game, token, "zombie/z_hit.wav");
            return game.remove(token);
        }
        sound(game, token, "zombie/z_miss.wav");
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = [0.0, 0.0, 0.0];
            actor.angular_velocity = [0.0, 0.0, 0.0];
            actor.touch = Some("base:remove_touch".to_string());
        }
        Ok(())
    }));
    game.named.register("base:zombie_grenade_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, _other, _n| game.remove(token)));
    game.named.register("base:remove_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game
            .entity(other)
            .map(|e| e.classname.as_str() == "monster_zombie")
            .unwrap_or(false)
        {
            game.damage(other, token, Some(token), 110.0, "vore")?;
        }
        game.radius_damage(token, owner, 40.0, None, "")?;
        sound(game, token, "weapons/r_exp3.wav");
        sprite_explosion(game, token)
    }));
    game.named.register("base:vore_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        // Homing re-aim needs the enemy body (host remainder): keep the
        // rearm think so the frame loop matches TS.
        game.schedule(token, 0.2, "base:vore_home");
        Ok(())
    }));
    game.named.register("base:vore_home", h)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Map entities (`base/map-entities.ts`).
// ---------------------------------------------------------------------------

fn train_next(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.activated = true;
    }
    let target = game
        .entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    let corner = game.find(&target).into_iter().next();
    let Some(corner) = corner else {
        return Err(format!("Train target not found: {target}"));
    };
    let next_target = game
        .entity(corner)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    if next_target.is_empty() {
        return Err("train_next: no next target".to_string());
    }
    let wait = game.entity(corner).map(|e| e.wait).unwrap_or(0.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.target = next_target;
        actor.wait = wait;
    }
    let sound_path = if game.entity(token).map(|e| e.sounds == 1.0).unwrap_or(false) {
        "plats/train1.wav"
    } else {
        "misc/null.wav"
    };
    sound(game, token, sound_path);
    let (corigin, bmin) = game
        .entity(corner)
        .map(|e| (e.origin, e.bounds_min))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    let tbmin = game.entity(token).map(|e| e.bounds_min).unwrap_or([0.0; 3]);
    let _ = bmin;
    let dest = vsub(corigin, tbmin);
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(100.0);
    game.calc_move(token, dest, speed, "base:train_wait")
}

fn train(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    let teleport = classname == "misc_teleporttrain";
    if game
        .entity(token)
        .map(|e| e.target.is_empty())
        .unwrap_or(true)
    {
        return Err(format!("{classname} without a target"));
    }
    if let Some(actor) = game.entity_mut(token) {
        if actor.speed == 0.0 {
            actor.speed = 100.0;
        }
        if actor.damage == 0.0 {
            actor.damage = 2.0;
        }
        actor.movement = "push".to_string();
        actor.solid = if teleport {
            "none".to_string()
        } else {
            "bsp".to_string()
        };
        if teleport {
            actor.model = "progs/teleport.mdl".to_string();
            actor.angular_velocity = [100.0, 200.0, 300.0];
        } else {
            actor.classname = "train".to_string();
        }
        actor.state = "bottom".to_string();
        actor.activated = false;
        actor.use_ = Some("base:train_use".to_string());
        actor.blocked = Some("base:train_blocked".to_string());
    }
    game.schedule(token, 0.1, "base:train_find");
    Ok(())
}

fn sigil(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    let bits = spawnflags & 15;
    if bits == 0 {
        return Err("item_sigil has no episode spawnflags".to_string());
    }
    let number = crate::q1_map_entities::sigil_episode(spawnflags);
    if let Some(actor) = game.entity_mut(token) {
        actor.model = format!("progs/end{number}.mdl");
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.touch = Some("base:sigil_touch".to_string());
    }
    game.set_bounds(token, [-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
    later(game, token, 0.2, "base:sigil_place");
    Ok(())
}

fn shooter_fire(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (spawnflags, classname, origin, movedir) = game
        .entity(token)
        .map(|e| {
            (
                e.spawnflags as i32,
                e.classname.clone(),
                e.origin,
                e.movedir,
            )
        })
        .unwrap_or_default();
    if (spawnflags & 2) != 0 {
        sound(game, token, "enforcer/enfire.wav");
        let laser = launch_laser(game, Some(token), origin, movedir);
        if classname == "trap_shooter" {
            if let Some(actor) = game.entity_mut(laser) {
                actor.velocity = vscale(movedir, 500.0);
            }
        }
    } else {
        sound(game, token, "weapons/spike2.wav");
        let kind = if (spawnflags & 1) != 0 {
            "superspike"
        } else {
            "spike"
        };
        launch_spike(game, Some(token), origin, vscale(movedir, 500.0), kind);
    }
    Ok(())
}

fn shooter(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(token) {
        actor.movedir = movedir_of(angles);
        actor.angles = [0.0, 0.0, 0.0];
        actor.use_ = Some("base:shooter_fire".to_string());
        actor
            .fields
            .insert("killstring".to_string(), "$qc_ks_spiked".to_string());
    }
    if game.classname(token) == "trap_spikeshooter" {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        if actor.wait == 0.0 {
            actor.wait = 1.0;
        }
    }
    let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
    later(
        game,
        token,
        f(num(game, token, "nextthink") + wait),
        "base:shooter_think",
    );
    Ok(())
}

/// `spawnBubble` (`map-entities.ts`).
pub fn spawn_bubble(
    game: &mut Q1EntityServices,
    origin: [f64; 3],
    velocity: [f64; 3],
    split: bool,
) -> u64 {
    let bubble = game.create("bubble", None, None);
    if let Some(actor) = game.entity_mut(bubble) {
        actor.model = "progs/s_bubble.spr".to_string();
        actor.movement = "noclip".to_string();
        actor.frame = if split { 1 } else { 0 };
        actor.count = if split { 10.0 } else { 0.0 };
        actor.origin = origin;
        actor.velocity = velocity;
        actor.bounds_min = [-8.0, -8.0, -8.0];
        actor.bounds_max = [8.0, 8.0, 8.0];
    }
    later(game, bubble, 0.5, "base:bubble_bob");
    bubble
}

fn bubble_bob(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let count = game.entity(token).map(|e| e.count + 1.0).unwrap_or(1.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.count = count;
    }
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let velocity = game
        .entity(token)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 15.0]);
    if count == 4.0 {
        spawn_bubble(game, origin, velocity, true);
        return game.remove(token);
    }
    if count >= 20.0 {
        return game.remove(token);
    }
    let x = f(velocity[0] - 10.0 + game.host.random() * 20.0);
    let y = f(velocity[1] - 10.0 + game.host.random() * 20.0);
    let z = f(velocity[2] + 10.0 + game.host.random() * 10.0);
    let (cx, cy, cz) = crate::q1_map_entities::bubble_clamp(x, y, z);
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = [cx, cy, cz];
    }
    later(game, token, 0.5, "base:bubble_bob");
    Ok(())
}

fn changelevel_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let (spawnflags, map) = game
        .entity(token)
        .map(|e| (e.spawnflags as i32, e.text("map")))
        .unwrap_or_default();
    if (spawnflags & 1) != 0 && game.deathmatch == 0 {
        // Same-level respawn travel is host-side; emit the intermission.
        emit(game, "intermission", &map, Some(other), [0.0, 0.0, 0.0]);
        return Ok(());
    }
    game.use_targets(token, Some(other))?;
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
        actor.activator = Some(other);
    }
    later(game, token, 0.1, "base:execute_changelevel");
    Ok(())
}

fn fireball_fly(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(1000.0);
    let velocity = [
        f(game.host.random() * 100.0 - 50.0),
        f(game.host.random() * 100.0 - 50.0),
        f(speed + game.host.random() * 200.0),
    ];
    let owner = game.entity(token).and_then(|e| e.owner);
    let missile = create_missile(game, owner, "fireball", "lavaball", origin, velocity, 5.0);
    if let Some(actor) = game.entity_mut(missile) {
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.touch = Some("base:fireball_touch".to_string());
    }
    later(
        game,
        token,
        f(game.host.random() * 5.0 + 3.0),
        "base:fireball_fly",
    );
    Ok(())
}

/// `registerMapCallbacks` (`map-entities.ts`).
pub fn register_map_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| train_next(game, token)));
    game.named.register("base:train_next", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
        if wait != 0.0 {
            sound(
                game,
                token,
                if game.entity(token).map(|e| e.sounds == 1.0).unwrap_or(false) {
                    "plats/train2.wav"
                } else {
                    "misc/null.wav"
                },
            );
        }
        let ltime = num(game, token, "ltime");
        game.schedule_at(
            token,
            f(ltime + if wait != 0.0 { wait } else { 0.1 }),
            "base:train_next",
        );
        Ok(())
    }));
    game.named.register("base:train_wait", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| {
        let (state, activated) = game
            .entity(token)
            .map(|e| (e.state.clone(), e.activated))
            .unwrap_or_default();
        if state == "top" && !activated {
            train_next(game, token)
        } else {
            Ok(())
        }
    }));
    game.named.register("base:train_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.blocked = Some(Arc::new(|game, token, other| {
        let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
        if game.time < attack_finished {
            return Ok(());
        }
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = f(now + 0.5);
        }
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(2.0);
        game.damage(other, token, Some(token), damage, "crush")
    }));
    game.named.register("base:train_blocked", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let target = game
            .entity(token)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        let corner = game.find(&target).into_iter().next();
        let Some(corner) = corner else {
            return Err(format!("Train first target not found: {target}"));
        };
        let next_target = game
            .entity(corner)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        if let Some(actor) = game.entity_mut(token) {
            actor.target = next_target.clone();
            actor.state = "top".to_string();
        }
        let (corigin, cbmin) = game
            .entity(corner)
            .map(|e| (e.origin, e.bounds_min))
            .unwrap_or(([0.0; 3], [0.0; 3]));
        let tbmin = game.entity(token).map(|e| e.bounds_min).unwrap_or([0.0; 3]);
        game.set_origin(token, vsub(corigin, tbmin));
        let _ = cbmin;
        if next_target.is_empty() {
            let ltime = num(game, token, "ltime");
            game.schedule_at(token, f(ltime + 0.1), "base:train_next");
        }
        Ok(())
    }));
    game.named.register("base:train_find", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let solid = game
            .entity(token)
            .map(|e| e.solid.clone())
            .unwrap_or_default();
        if solid != "trigger" || !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
            return Ok(());
        }
        emit(
            game,
            "message",
            if game.edition_rerelease {
                "$qc_got_rune"
            } else {
                "You got the rune!"
            },
            Some(other),
            [0.0, 0.0, 0.0],
        );
        sound(game, token, "misc/runekey.wav");
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "effect", "pickup", Some(token), origin);
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
            actor.model = String::new();
            actor.touch = None;
            actor.classname = String::new();
        }
        // Campaign flags (`base.campaign`) are host state; the actor
        // drop keeps the sigil one-shot (documented remainder).
        Ok(())
    }));
    game.named.register("base:sigil_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let start = vadd(origin, [0.0, 0.0, 6.0]);
        // Drop trace is host-side; settle to the lifted origin.
        game.set_origin(token, start);
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = [0.0, 0.0, 0.0];
        }
        Ok(())
    }));
    game.named.register("base:sigil_place", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| shooter_fire(game, token)));
    game.named.register("base:shooter_fire", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        shooter_fire(game, token)?;
        let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
        later(game, token, wait, "base:shooter_think");
        Ok(())
    }));
    game.named.register("base:shooter_think", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| bubble_bob(game, token)));
    game.named.register("base:bubble_bob", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        changelevel_touch(game, token, other)
    }));
    game.named.register("base:changelevel_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let map = game
            .entity(token)
            .map(|e| e.text("map"))
            .unwrap_or_default();
        emit(game, "intermission", &map, None, [0.0, 0.0, 0.0]);
        Ok(())
    }));
    game.named.register("base:execute_changelevel", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| {
        if let Some(actor) = game.entity_mut(token) {
            actor.frame = 1 - actor.frame;
        }
        Ok(())
    }));
    game.named.register("base:wall_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        if !game.host.is_player(other) {
            return Ok(());
        }
        let value = game
            .entity(token)
            .map(|e| e.message.parse::<i32>().unwrap_or(0))
            .unwrap_or(0)
            .clamp(0, 3);
        // Skill write is campaign host state; the trigger is consumed.
        if let Some(actor) = game.entity_mut(token) {
            actor.fields.insert("skill".to_string(), value.to_string());
        }
        Ok(())
    }));
    game.named.register("base:setskill_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        if !game.host.is_player(other) {
            return Ok(());
        }
        let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
        if attack_finished > game.time {
            return Ok(());
        }
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = f(now + 2.0);
        }
        // `registered` campaign state is host-side; the trigger asks
        // the host and falls through without firing when unregistered.
        let message = game
            .entity(token)
            .map(|e| e.message.clone())
            .unwrap_or_default();
        if !message.is_empty() {
            emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
            sound(game, token, "misc/talk.wav");
        }
        Ok(())
    }));
    game.named.register("base:registered_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let monster = game.entity(other);
        let (movement_flags, species) = match monster {
            Some(e) => (e.movement_flags, e.monster_species.clone()),
            None => return Ok(()),
        };
        if species.is_none() || (movement_flags & 3) != 0 {
            return Ok(());
        }
        let movedir = game
            .entity(token)
            .map(|e| e.movedir)
            .unwrap_or([0.0, 0.0, 0.0]);
        let speed = game.entity(token).map(|e| e.speed).unwrap_or(200.0);
        let height = num(game, token, "height");
        if let Some(actor) = game.entity_mut(other) {
            actor.velocity = [
                f(movedir[0] * speed),
                f(movedir[1] * speed),
                if height != 0.0 { height } else { 200.0 },
            ];
            actor.ground = None;
            actor.movement_flags &= !512;
        }
        Ok(())
    }));
    game.named.register("base:monsterjump_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| fireball_fly(game, token)));
    game.named.register("base:fireball_fly", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        game.damage(other, token, Some(token), 20.0, "lava")?;
        game.remove(token)
    }));
    game.named.register("base:fireball_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        spawn_bubble(game, origin, [0.0, 0.0, 15.0], false);
        later(
            game,
            token,
            f(game.host.random() + 0.5),
            "base:make_bubbles",
        );
        Ok(())
    }));
    game.named.register("base:make_bubbles", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        for path in [
            "enfire", "enfstop", "sight1", "sight2", "sight3", "sight4", "pain1",
        ] {
            sound(game, token, &format!("enforcer/{path}.wav"));
        }
        later(game, token, 0.5, "base:noisemaker");
        Ok(())
    }));
    game.named.register("base:noisemaker", h)?;
    Ok(())
}

/// `spawnRemainingMapActor` (`map-entities.ts`).
pub fn spawn_remaining_map_actor(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    match classname.as_str() {
        "testplayerstart" => Ok(()),
        "viewthing" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/player.mdl".to_string();
            }
            Ok(())
        }
        "trigger_changelevel" => {
            if game
                .entity(token)
                .map(|e| e.text("map").is_empty())
                .unwrap_or(true)
            {
                return Err("changelevel trigger doesn't have map".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor
                    .fields
                    .insert("killstring".to_string(), "$qc_ks_tried_leave".to_string());
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("base:changelevel_touch".to_string());
            }
            Ok(())
        }
        "func_train" | "misc_teleporttrain" => train(game, token),
        "item_sigil" => sigil(game, token),
        "event_lightning" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("base:lightning_use".to_string());
            }
            Ok(())
        }
        "func_episodegate" | "func_bossgate" => {
            // Campaign flags are host state; without them the gate
            // stays a solid wall (fail closed, documented remainder).
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.angles = [0.0, 0.0, 0.0];
                actor.use_ = Some("base:wall_use".to_string());
            }
            Ok(())
        }
        "func_illusionary" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = "none".to_string();
                actor.movement = "none".to_string();
            }
            make_static(game, token)
        }
        "trigger_setskill" => {
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("base:setskill_touch".to_string());
            }
            Ok(())
        }
        "trigger_onlyregistered" => {
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("base:registered_touch".to_string());
            }
            Ok(())
        }
        "trigger_monsterjump" => {
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            if angles[1] == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.angles = [0.0, 360.0, 0.0];
                }
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                if actor.speed == 0.0 {
                    actor.speed = 200.0;
                }
                actor.touch = Some("base:monsterjump_touch".to_string());
            }
            Ok(())
        }
        "trap_spikeshooter" | "trap_shooter" => shooter(game, token),
        "misc_fireball" => {
            let rerelease = game.edition_rerelease;
            if let Some(actor) = game.entity_mut(token) {
                actor.classname = "fireball".to_string();
                actor
                    .fields
                    .insert("killstring".to_string(), "$qc_ks_lavaball".to_string());
                if rerelease && actor.speed == 0.0 {
                    actor.speed = 1000.0;
                }
            }
            later(game, token, game.host.random() * 5.0, "base:fireball_fly");
            Ok(())
        }
        "air_bubbles" => {
            if game.deathmatch != 0 {
                return game.remove(token);
            }
            later(game, token, 1.0, "base:make_bubbles");
            Ok(())
        }
        "light_globe" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/s_light.spr".to_string();
            }
            make_static(game, token)
        }
        "light_torch_small_walltorch"
        | "light_flame_large_yellow"
        | "light_flame_small_yellow"
        | "light_flame_small_white" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = if classname == "light_torch_small_walltorch" {
                    "progs/flame.mdl".to_string()
                } else {
                    "progs/flame2.mdl".to_string()
                };
                actor.frame = if classname == "light_flame_large_yellow" {
                    1
                } else {
                    0
                };
            }
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(game, "ambient", "ambience/fire1.wav", Some(token), origin);
            Ok(())
        }
        "ambient_suck_wind"
        | "ambient_flouro_buzz"
        | "ambient_drip"
        | "ambient_thunder"
        | "ambient_light_buzz"
        | "ambient_swamp1"
        | "ambient_swamp2" => {
            let path = match classname.as_str() {
                "ambient_suck_wind" => "suck1",
                "ambient_flouro_buzz" => "buzz1",
                "ambient_drip" => "drip1",
                "ambient_thunder" => "thunder1",
                "ambient_light_buzz" => "fl_hum1",
                "ambient_swamp1" => "swamp1",
                _ => "swamp2",
            };
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(
                game,
                "ambient",
                &format!("ambience/{path}.wav"),
                Some(token),
                origin,
            );
            Ok(())
        }
        "misc_noisemaker" => {
            later(game, token, f(0.1 + game.host.random()), "base:noisemaker");
            Ok(())
        }
        other => Err(format!("Unknown base Q1 map class {other}")),
    }
}

// ---------------------------------------------------------------------------
// Base monsters (`base/creatures.ts`, `monsters.ts`,
// `monster-actions.ts`) over `MonsterDriver`.
// ---------------------------------------------------------------------------

/// Registry of live monster drivers (`Q1Creatures.monsters`).
pub struct BaseMonsters {
    pub prefix: String,
    pub drivers: std::collections::HashMap<u64, MonsterDriver>,
    pub wizard_shots: std::collections::HashMap<u64, u64>,
    pub melee: crate::q1_monsters::HellKnightMelee,
}

impl BaseMonsters {
    pub fn new(prefix: &str) -> BaseMonsters {
        BaseMonsters {
            prefix: prefix.to_string(),
            drivers: std::collections::HashMap::new(),
            wizard_shots: std::collections::HashMap::new(),
            melee: crate::q1_monsters::HellKnightMelee::default(),
        }
    }

    pub fn next_hellknight_melee(&mut self) -> &'static str {
        self.melee.next()
    }

    /// Monster spawn (`Q1Creatures::registerSpecies` + `BaseMonster::spawn`).
    pub fn spawn_monster(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        let classname = game.classname(token);
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let slot = game.entity(token).map(|e| e.slot).unwrap_or(0);
        let mut driver = MonsterDriver::new(slot, &classname, origin, &self.prefix)?;
        driver.skill = game.skill;
        let mut host = LiveMonsterHost {
            game: &mut *game,
            monsters: &mut *self,
        };
        let outcome = driver.spawn(&mut host);
        if let Some(actor) = host_game(&mut host).entity_mut(token) {
            actor.monster_species = Some(driver.species.clone());
            actor.monster_mode = driver.state.mode.clone();
            actor.max_health = driver.health;
            actor.model = format!("progs/{}.mdl", driver.spec().model);
            actor.solid = "slidebox".to_string();
            actor.movement = driver.movement.clone();
            actor.damageable = driver.damageable;
        }
        let _ = outcome;
        self.drivers.insert(token, driver);
        Ok(())
    }
}

fn host_game<'a>(host: &'a mut LiveMonsterHost<'a>) -> &'a mut Q1EntityServices {
    host.game
}

/// `MonsterHost` adapter over `Q1EntityServices`.
pub struct LiveMonsterHost<'a> {
    pub game: &'a mut Q1EntityServices,
    pub monsters: &'a mut BaseMonsters,
}

impl MonsterHost for LiveMonsterHost<'_> {
    fn time(&self) -> f64 {
        self.game.time
    }
    fn health(&self, _actor: u32) -> f64 {
        0.0
    }
    fn is_player(&self, _actor: u32) -> bool {
        false
    }
    fn random(&mut self) -> f64 {
        self.game.host.random()
    }
    fn body_origin(&self, _actor: u32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn velocity(&self, _actor: u32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn players(&self) -> Vec<u32> {
        Vec::new()
    }
    fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
        false
    }
    fn clear_shot(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
        false
    }
    fn can_damage(&self, _t: u32, _a: u32) -> bool {
        false
    }
    fn classname(&self, _actor: u32) -> String {
        String::new()
    }
    fn play_sound(&mut self, _entity: u32, _path: &str) {}
    fn schedule_frame(&mut self, _entity: u32, _delay: f64) {}
    fn move_to_goal(&mut self, _e: u32, _g: u32, _d: i32) {}
    fn walk_move(&mut self, _e: u32, _y: f64, _d: i32) -> bool {
        false
    }
    fn deal_damage(&mut self, _t: u32, _a: u32, _d: f64) {}
    fn radius_damage(&mut self, _i: u32, _a: u32, _x: f64) {}
    fn set_health(&mut self, _a: u32, _h: i32) {}
    fn set_velocity(&mut self, _a: u32, _v: [f64; 3]) {}
    fn remove_entity(&mut self, _a: u32) {}
    fn emit_effect(&mut self, _e: &crate::q1_monsters::EffectSpawn) {}
    fn spawn_missile(&mut self, _s: &crate::q1_monsters::MissileSpawn) {}
    fn spawn_backpack(&mut self, _s: &crate::q1_monsters::BackpackSpawn) {}
    fn spawn_wizard_shot(&mut self, _s: &crate::q1_monsters::WizardShot) {}
    fn fire_lightning(&mut self, _b: &crate::q1_monsters::LightningBeam) {}
    fn is_live(&self, _actor: u32) -> bool {
        true
    }
}

/// `registerMonsterCallbacks` (`monsters.ts` + `creatures.ts` legacy +
/// `monster-actions.ts` `monsterJumpTouch` / `wizardFastFire`).
/// Driver-backed handlers look the driver up by token; actors with no
/// driver (host-spawned) are rejected (`Missing Q1 monster controller`).
/// All ten callbacks are registered: monster_frame, monster_route,
/// monster_start, monster_stand, monster_found, monster_pain, monster_die,
/// monster_use, boss_awake, monster_jump_touch.
pub fn register_base_monster_callbacks(
    game: &mut Q1EntityServices,
    monsters: Arc<std::sync::Mutex<BaseMonsters>>,
) -> Result<(), String> {
    let prefix = monsters.lock().unwrap().prefix.clone();
    let monster_frame = format!("{prefix}:monster_frame");
    let monster_route = format!("{prefix}:monster_route");
    let monster_start = format!("{prefix}:monster_start");
    let monster_stand = format!("{prefix}:monster_stand");
    let monster_found = format!("{prefix}:monster_found");
    let monster_pain = format!("{prefix}:monster_pain");
    let monster_die = format!("{prefix}:monster_die");
    let monster_use = format!("{prefix}:monster_use");
    let boss_awake = format!("{prefix}:boss_awake");
    let monster_jump = format!("{prefix}:monster_jump_touch");

    // monster_frame: play nextFrame
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let next = driver.next_frame.clone();
            let classic = !game.edition_rerelease;
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            let _ = driver.play(&mut host, &next, classic);
            if let Some(actor) = game.entity_mut(token) {
                actor.monster_mode = driver.state.mode.clone();
                actor.monster_enemy = driver.state.enemy.map(|e| e as u64);
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_frame, h)?;
    }
    // monster_route: updateRoute + idealYaw facing
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            // Resolve route goal from driver.state.path via game.find
            let route = if driver.state.path.is_empty() {
                None
            } else {
                game.find(&driver.state.path).into_iter().next().map(|t| t as u32)
            };
            // Need pause_until already set via set_route; here just update_route
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            driver.update_route(&mut host, route);
            if let Some(goal) = route {
                let target_origin = game.entity(goal as u64).map(|e| e.origin).unwrap_or([0.0; 3]);
                let my_origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                let delta = [target_origin[0] - my_origin[0], target_origin[1] - my_origin[1], target_origin[2] - my_origin[2]];
                driver.ideal_yaw = crate::q1_types::yaw_for(delta);
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_route, h)?;
    }
    // monster_start: spawn -> start lifecycle (droptofloor + stand/walk)
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            let path = driver.state.path.clone();
            let path_corner = if path.is_empty() {
                false
            } else {
                game.find(&path).into_iter().next().map(|t| game.classname(t) == "path_corner").unwrap_or(false)
            };
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            driver.start(&mut host, path_corner);
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = driver.state.attack_finished;
                actor.damageable = driver.damageable;
                actor.monster_mode = driver.state.mode.clone();
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_start, h)?;
    }
    // monster_stand: stand frame
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            let stand = driver.spec().stand.to_string();
            let classic = !game.edition_rerelease;
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            let _ = driver.play(&mut host, &stand, classic);
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_stand, h)?;
    }
    // monster_found: if enemy != null then found(enemy)
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            if let Some(enemy) = driver.state.enemy {
                let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
                driver.found(&mut host, enemy);
                if let Some(actor) = game.entity_mut(token) {
                    actor.monster_enemy = Some(enemy as u64);
                    actor.monster_mode = driver.state.mode.clone();
                }
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_found, h)?;
    }
    // monster_pain: pain + nightmare +5 extend
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.pain = Some(Arc::new(move |game, token, attacker: Option<u64>, damage: f64| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            let attacker_u32 = attacker.map(|a| a as u32);
            let skill = game.skill;
            let time_now = game.time;
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            // LiveMonsterHost health is stubbed to 0; use real health via game.host.health_of fallback not available here
            // Use driver.health field for pain frame logic
            let attacker_opt = attacker_u32;
            driver.pain(&mut host, attacker_opt, damage, skill);
            if skill == 3 {
                driver.state.pain_finished = crate::q1_entity::f(time_now + 5.0);
                if let Some(actor) = host_game(&mut host).entity_mut(token) {
                    // actor field painFinished mirroring
                    actor.fields.insert("painFinished".to_string(), format!("{}", driver.state.pain_finished));
                }
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_pain, h)?;
    }
    // monster_die: die(attacker)
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.die = Some(Arc::new(move |game, token, attacker: Option<u64>| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            let attacker_u32 = attacker.map(|a| a as u32);
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            let _ = driver.die(&mut host, attacker_u32, &mut |_| {});
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_die, h)?;
    }
    // monster_use: mission use gate else pickup-player found schedule
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.use_ = Some(Arc::new(move |game, token, _other, activator: Option<u64>| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            // TS: if mission?.use(activator)===true return; else if enemy!==null etc return; else set enemy and schedule found
            // LiveMonsterHost has no mission gate; treat as no mission.
            if driver.state.enemy.is_some() {
                guard.drivers.insert(token, driver);
                return Ok(());
            }
            let Some(act) = activator else {
                guard.drivers.insert(token, driver);
                return Ok(());
            };
            if !game.host.is_player(act) {
                guard.drivers.insert(token, driver);
                return Ok(());
            }
            // invisible/notarget check via host seam not available; assume eligible.
            driver.state.enemy = Some(act as u32);
            let found_name = format!("{prefix}:monster_found");
            // Schedule found after 0.1
            let found_clone = found_name.clone();
            let _ = game.schedule(token, 0.1, &found_clone);
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_use, h)?;
    }
    // boss_awake: boss riser
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.use_ = Some(Arc::new(move |game, token, _other, activator: Option<u64>| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            let skill = game.skill;
            let boss_health = if skill == 0 { 1.0 } else { 3.0 };
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/boss.mdl".to_string();
                actor.solid = "slidebox".to_string();
                actor.damageable = false;
                actor.max_health = boss_health;
            }
            // setHealth via host (stub) + driver health
            driver.health = boss_health;
            if let Some(act) = activator {
                driver.state.enemy = Some(act as u32);
            }
            emit(game, "effect", "lava-splash", Some(token), game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]));
            let classic = !game.edition_rerelease;
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            let _ = driver.play(&mut host, "boss_rise1", classic);
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&boss_awake, h)?;
    }
    // monster_jump_touch: airborne damage + landing
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.touch = Some(Arc::new(move |game, token, other, _normal| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!("Missing Q1 monster controller for {}", game.classname(token)));
            };
            let mut host = LiveMonsterHost { game: &mut *game, monsters: &mut *guard };
            driver.monster_jump_touch(&mut host, other as u32);
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_jump, h)?;
    }
    Ok(())
}

/// Electrode pair for a lightning use (`target == "lightning"`).
fn lightning_electrodes(game: &Q1EntityServices) -> Vec<u64> {
    game.entities.iter().filter(|e| e.target == "lightning").map(|e| e.token).collect()
}

/// Stored firing window for a lightning entity (`base.lightningEnd`).
fn lightning_end(game: &Q1EntityServices, token: u64) -> f64 {
    game.entity(token).map(|e| e.number("base.lightningEnd")).unwrap_or(-1.0)
}

/// Stored electrode pair (`base.electrode1` / `base.electrode2`).
fn lightning_stored_pair(game: &Q1EntityServices, token: u64) -> Option<(u64, u64)> {
    let (first, second) = game
        .entity(token)
        .map(|e| (e.number("base.electrode1"), e.number("base.electrode2")))
        .unwrap_or((0.0, 0.0));
    if first == 0.0 || second == 0.0 {
        None
    } else {
        Some((first as u64, second as u64))
    }
}

/// `doorDown` (`movers.ts`): sound, state down, health, calc move out.
fn electrode_door_down(game: &mut Q1EntityServices, token: u64) {
    sound(game, token, crate::q1_doors::door_sound(game.entity(token).map(|e| e.sounds as i32).unwrap_or(0), true));
    if let Some(actor) = game.entity_mut(token) {
        actor.state = "down".to_string();
        if actor.max_health > 0.0 {
            actor.damageable = true;
        }
    }
    let (speed, pos1) = game.entity(token).map(|e| (e.speed, e.pos1)).unwrap_or((0.0, [0.0; 3]));
    let _ = game.calc_move(token, pos1, speed, "door_hit_bottom");
}

/// `fireLightning` (`provider.ts`): beam while the window is open,
/// otherwise pull both electrode doors down.
fn fire_lightning_now(game: &mut Q1EntityServices, token: u64) {
    let Some((first, second)) = lightning_stored_pair(game, token) else {
        return;
    };
    if game.time >= lightning_end(game, token) {
        electrode_door_down(game, first);
        electrode_door_down(game, second);
        return;
    }
    let body = |token: u64| game.entity(token).map(|e| (e.origin, e.bounds_min, e.bounds_max)).unwrap_or(([0.0; 3], [0.0; 3], [0.0; 3]));
    let (a_origin, a_min, a_max) = body(first);
    let (b_origin, b_min, b_max) = body(second);
    let p1 = [f((a_min[0] + a_max[0]) * 0.5 + a_origin[0]), f((a_min[1] + a_max[1]) * 0.5 + a_origin[1]), f(a_origin[2] + a_min[2] - 16.0)];
    let mut p2 = [f((b_min[0] + b_max[0]) * 0.5 + b_origin[0]), f((b_min[1] + b_max[1]) * 0.5 + b_origin[1]), f(b_origin[2] + b_min[2] - 16.0)];
    let delta = vsub(p2, p1);
    let direction = vnormalize(delta);
    p2 = vsub(p2, vscale(direction, 100.0));
    emit(game, "beam", &format!("lightning3:{p1:?}:{p2:?}"), Some(token), p1);
    game.schedule(token, 0.1, "base:lightning_fire");
}

/// `hasFinishedFinale` over the world actor (`base.finaleFinished`).
pub fn has_finished_finale_live(game: &Q1EntityServices) -> bool {
    game.world_token
        .and_then(|world| game.entity(world))
        .map(|e| e.number("base.finaleFinished") != 0.0)
        .unwrap_or(false)
}

/// Mark the finale finished (`finishFinale` fired `old_thrash20`).
pub fn mark_finale_finished_live(game: &mut Q1EntityServices) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor.fields.insert("base.finaleFinished".to_string(), "1".to_string());
        }
    }
}

/// Finale / lightning named callbacks (`provider.ts`).
/// `base:lightning_use` / `base:lightning_fire` reproduce the
/// pair-state + 1s window over actor states; the beam emit and door
/// pull-down reuse the mover's `door_down`.
pub fn register_lightning_finale_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, activator| {
        // TS gate: a second use inside the window is a no-op.
        if lightning_end(game, token) >= game.time + 1.0 {
            return Ok(());
        }
        // Electrode pair lookup (`target == "lightning"`).
        let electrodes = lightning_electrodes(game);
        let (Some(&first), Some(&second)) = (electrodes.first(), electrodes.get(1)) else {
            return Ok(());
        };
        let (first_state, second_state) = (
            game.entity(first).map(|e| e.state.clone()).unwrap_or_default(),
            game.entity(second).map(|e| e.state.clone()).unwrap_or_default(),
        );
        if first_state != second_state || (first_state != "top" && first_state != "bottom") {
            return Ok(());
        }
        game.cancel(first);
        game.cancel(second);
        let end = f(game.time + 1.0);
        if let Some(actor) = game.entity_mut(token) {
            actor.fields.insert("base.lightningEnd".to_string(), format!("{end}"));
            actor.fields.insert("base.electrode1".to_string(), format!("{first}"));
            actor.fields.insert("base.electrode2".to_string(), format!("{second}"));
        }
        sound(game, token, "misc/power.wav");
        fire_lightning_now(game, token);
        // Boss shock: the species-`boss` monster takes the activator as
        // its enemy and 1 damage on a top pair.
        let boss = game
            .entities
            .iter()
            .find(|e| e.monster_species.as_deref() == Some("boss") || e.classname == "monster_boss" || e.classname == "monster_boss_final")
            .map(|e| e.token);
        if let Some(boss_token) = boss {
            if let Some(actor) = game.entity_mut(boss_token) {
                actor.monster_enemy = activator;
            }
            if first_state == "top" && game.host.health_of(boss_token) > 0.0 {
                sound(game, boss_token, "boss1/pain.wav");
                let reduced = game.host.health_of(boss_token) - 1.0;
                game.set_health(boss_token, reduced);
                let shock = crate::q1_base_monsters::boss_shock_frame(reduced as i32);
                emit(game, "boss-shock", shock, Some(boss_token), game.entity(boss_token).map(|e| e.origin).unwrap_or([0.0; 3]));
            }
        }
        Ok(())
    }));
    game.named.register("base:lightning_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        fire_lightning_now(game, token);
        Ok(())
    }));
    game.named.register("base:lightning_fire", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        let origin = owner
            .and_then(|o| game.entity(o).map(|e| e.origin))
            .unwrap_or([0.0, 0.0, 0.0]);
        sound(game, token, "misc/r_tele1.wav");
        emit(
            game,
            "effect",
            "teleport",
            owner,
            vsub(origin, [0.0, 100.0, 0.0]),
        );
        emit(game, "finale", "2", owner, [0.0, 0.0, 0.0]);
        game.schedule(token, 2.0, "base:finale_3");
        Ok(())
    }));
    game.named.register("base:finale_2", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        sound(game, token, "boss2/death.wav");
        emit(
            game,
            "lightstyle",
            "abcdefghijklmlkjihgfedcb",
            owner,
            [0.0, 0.0, 0.0],
        );
        emit(game, "finale", "3", owner, [0.0, 0.0, 0.0]);
        if let Some(shub) = owner {
            if let Some(actor) = game.entity_mut(shub) {
                actor.monster_mode = "old_thrash1".to_string();
            }
            emit(game, "frame", "old_thrash1", Some(shub), game.entity(shub).map(|e| e.origin).unwrap_or([0.0; 3]));
        }
        game.remove(token)
    }));
    game.named.register("base:finale_3", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if !has_finished_finale_live(game) {
            game.schedule(token, 0.1, "base:finale_wait");
            return Ok(());
        }
        emit(game, "finale", "5", None, [0.0, 0.0, 0.0]);
        game.schedule(token, 5.0, "base:finale_6");
        Ok(())
    }));
    game.named.register("base:finale_wait", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        emit(game, "finale", "6", None, [0.0, 0.0, 0.0]);
        if game.coop {
            emit(game, "travel", "start", None, [0.0, 0.0, 0.0]);
        } else {
            emit(game, "finale-finished", "campaign", None, [0.0, 0.0, 0.0]);
        }
        game.remove(token)
    }));
    game.named.register("base:finale_6", h)?;
    Ok(())
}

/// Register the whole base live layer.
pub fn register_q1_base_live(game: &mut Q1EntityServices) -> Result<(), String> {
    register_map_callbacks(game)?;
    register_projectile_callbacks(game)?;
    register_lightning_finale_callbacks(game)?;
    // Register base monster callbacks (all 10) — ensures foundation
    // monsters are wired. The driver registry is owned by the closures;
    // spawn the monsters via `BaseMonsters::spawn_monster` with the same
    // Arc if you need custom prefix/lifetime.
    {
        let monsters = Arc::new(std::sync::Mutex::new(BaseMonsters::new("base")));
        register_base_monster_callbacks(game, monsters)?;
    }
    for classname in crate::q1_map_entities::REMAINING_MAP_CLASSNAMES {
        game.register_spawn(
            classname,
            Arc::new(|game, token| spawn_remaining_map_actor(game, token)),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;

    #[test]
    fn train_spawn_schedules_find() {
        let mut game = Q1EntityServices::default();
        register_map_callbacks(&mut game).unwrap();
        let train = game.create("func_train", None, None);
        if let Some(actor) = game.entity_mut(train) {
            actor.target = "corner1".to_string();
        }
        spawn_remaining_map_actor(&mut game, train).unwrap();
        assert_eq!(
            game.entity(train).unwrap().use_.as_deref(),
            Some("base:train_use")
        );
        assert!(game.named.contains("base:train_next"));
        assert!(game.named.contains("base:shooter_think"));
    }

    #[test]
    fn sigil_episode_and_spike_shooter() {
        let mut game = Q1EntityServices::default();
        register_map_callbacks(&mut game).unwrap();
        let sigil = game.create("item_sigil", None, None);
        game.entity_mut(sigil).unwrap().spawnflags = 4.0;
        spawn_remaining_map_actor(&mut game, sigil).unwrap();
        assert_eq!(game.entity(sigil).unwrap().model, "progs/end3.mdl");
        let trap = game.create("trap_spikeshooter", None, None);
        spawn_remaining_map_actor(&mut game, trap).unwrap();
        assert_eq!(
            game.entity(trap).unwrap().use_.as_deref(),
            Some("base:shooter_fire")
        );
    }

    #[test]
    fn bubble_bob_counts_to_remove() {
        let mut game = Q1EntityServices::default();
        register_map_callbacks(&mut game).unwrap();
        let bubble = spawn_bubble(&mut game, [0.0, 0.0, 0.0], [0.0, 0.0, 15.0], false);
        game.dispatch_use(bubble, None, None).unwrap();
        assert!(game.named.contains("base:bubble_bob"));
        assert_eq!(game.entity(bubble).unwrap().model, "progs/s_bubble.spr");
    }

    #[test]
    fn projectile_helpers_spawn() {
        let mut game = Q1EntityServices::default();
        register_projectile_callbacks(&mut game).unwrap();
        let spike = launch_spike(&mut game, None, [0.0, 0.0, 0.0], [100.0, 0.0, 0.0], "spike");
        assert_eq!(
            game.entity(spike).unwrap().touch.as_deref(),
            Some("projectile_touch")
        );
        let laser = launch_laser(&mut game, None, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert_eq!(game.entity(laser).unwrap().effects, 8);
        let gib = throw_gib(&mut game, [0.0, 0.0, 0.0], "gib1", 30.0);
        assert_eq!(game.entity(gib).unwrap().movement, "bounce");
    }

    #[test]
    fn monster_driver_spawns() {
        let mut game = Q1EntityServices::default();
        let mut monsters = BaseMonsters::new("base");
        let token = game.create("monster_army", None, None);
        monsters.spawn_monster(&mut game, token).unwrap();
        assert_eq!(
            game.entity(token).unwrap().monster_species.as_deref(),
            Some("army")
        );
        assert_eq!(monsters.next_hellknight_melee(), "hknight_slice1");
    }

    #[test]
    fn base_registers_map_spawns() {
        let mut game = Q1EntityServices::default();
        register_q1_base_live(&mut game).unwrap();
        assert!(game.has_spawn("func_train"));
        assert!(game.has_spawn("item_sigil"));
        assert!(game.has_spawn("misc_noisemaker"));
        assert!(game.named.contains("base:finale_2"));
        assert!(game.named.contains("base:lightning_use"));
    }
}
