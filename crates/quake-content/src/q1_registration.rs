// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_registration;` to lib.rs (orchestrator step).
//! Q1 foundation registration: the `spawnMapActor` classname table and
//! the named-callback registrations of
//! `src/content/q1/foundation/spawns.ts` plus the constructor core of
//! `entity-services.ts`. Mover classnames (doors/buttons/plats) and
//! pickup classnames delegate field setup here but leave their callback
//! names to the sibling workers; the mover/pickup/weapon domains wire
//! theirs through `domain_registrars` / spawn hooks.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1ActionFn, Q1EntityServices, Q1HostEvent};
use quake_contracts::math::{Vec3, MutableVec3};
use quake_core::math::{angle_vectors_rule_into, AngleMathRule};

fn f(value: f64) -> f64 {
    crate::q1_entity::f(value)
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
}

/// `vectors(angles).forward` under the Q1 angle rule.
pub fn forward(angles: [f64; 3]) -> [f64; 3] {
    let angles = Vec3 {
        x: angles[0] as f32,
        y: angles[1] as f32,
        z: angles[2] as f32,
    };
    let mut forward = MutableVec3 { x: 0.0, y: 0.0, z: 0.0 };
    let mut right = MutableVec3 { x: 0.0, y: 0.0, z: 0.0 };
    let mut up = MutableVec3 { x: 0.0, y: 0.0, z: 0.0 };
    angle_vectors_rule_into(&mut forward, &mut right, &mut up, angles, AngleMathRule::Q1);
    [forward.x as f64, forward.y as f64, forward.z as f64]
}

/// `moveDirection` (TS `entity.ts`): y -1 up, y -2 down, else forward.
pub fn movedir_of(angles: [f64; 3]) -> [f64; 3] {
    let hint = crate::q1_vectors::move_hint(angles);
    crate::q1_vectors::move_direction(hint, forward(angles))
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn is_pickup(classname: &str) -> bool {
    const PICKUPS: [&str; 13] = [
        "item_health",
        "item_armor1",
        "item_armor2",
        "item_armorInv",
        "item_weapon",
        "item_backpack",
        "item_key1",
        "item_key2",
        "item_artifact_invulnerability",
        "item_artifact_envirosuit",
        "item_artifact_invisibility",
        "item_artifact_super_damage",
        "item_artifact_invulnerability",
    ];
    if PICKUPS.contains(&classname) {
        return true;
    }
    matches!(
        classname,
        "weapon_axe"
            | "weapon_shotgun"
            | "weapon_supershotgun"
            | "weapon_nailgun"
            | "weapon_supernailgun"
            | "weapon_grenadelauncher"
            | "weapon_rocketlauncher"
            | "weapon_lightning"
    )
}

fn init_trigger(game: &mut Q1EntityServices, token: u64) {
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    let movedir = if angles == [0.0, 0.0, 0.0] {
        [0.0, 0.0, 0.0]
    } else {
        movedir_of(angles)
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.movedir = movedir;
        actor.angles = [0.0, 0.0, 0.0];
        actor.solid = "trigger".to_string();
        actor.movement = "none".to_string();
        actor.model = String::new();
    }
}

fn timer_interval(game: &Q1EntityServices, token: u64) -> f64 {
    let (wait, random) = game
        .entity(token)
        .map(|e| (e.wait, e.number("random")))
        .unwrap_or((0.0, 0.0));
    let jitter = if random > 0.0 { game.host.random() * random } else { 0.0 };
    (wait + jitter).max(0.05)
}

/// spawn_tfog: teleport fog puff that plays its sound on think.
pub fn spawn_teleport_fog(game: &mut Q1EntityServices, origin: [f64; 3]) -> u64 {
    let fog = game.create("teleport_fog", None, None);
    if let Some(actor) = game.entity_mut(fog) {
        actor.classname = String::new();
    }
    game.set_origin(fog, origin);
    game.schedule(fog, 0.2, "play_teleport");
    emit(game, "effect", "teleport", None, origin);
    fog
}

/// spawn_tdeath: lethal volume left on a teleport destination.
pub fn spawn_teledeath(game: &mut Q1EntityServices, origin: [f64; 3], owner: u64) -> u64 {
    let death = game.create("teledeath", None, None);
    if let Some(actor) = game.entity_mut(death) {
        actor.solid = "trigger".to_string();
        actor.owner = Some(owner);
        actor.touch = Some("tdeath_touch".to_string());
    }
    game.set_origin(death, origin);
    game.schedule(death, 0.2, "SUB_Remove");
    game.force_retouch = 2;
    death
}

fn multi_fire(game: &mut Q1EntityServices, token: u64, activator: Option<u64>) -> Result<(), String> {
    let (secret, sounds, next_think, max_health, wait, message, map_ok, rerelease) = match game.entity(token) {
        Some(actor) => (
            actor.classname == "trigger_secret",
            actor.sounds,
            actor.next_think,
            actor.max_health,
            actor.wait,
            actor.message.clone(),
            game.map_name == "e2m3",
            game.edition_rerelease,
        ),
        None => return Ok(()),
    };
    if next_think > game.time || !game.is_live(token) {
        return Ok(());
    }
    let sound = match sounds {
        1.0 => "misc/secret.wav",
        2.0 => "misc/talk.wav",
        3.0 => "misc/trigger1.wav",
        _ => "",
    };
    if secret {
        let Some(who) = activator else { return Ok(()) };
        if !game.host.is_player(who) {
            return Ok(());
        }
        game.found_secrets += 1;
        let (total, found) = (game.total_secrets, game.found_secrets);
        emit(game, "secret", &format!("{found}/{total}"), Some(token), [0.0, 0.0, 0.0]);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = activator;
        actor.damageable = false;
    }
    if !sound.is_empty() {
        emit(game, "sound", sound, Some(token), [0.0, 0.0, 0.0]);
    }
    game.use_targets(token, activator)?;
    if !game.is_live(token) {
        return Ok(());
    }
    if rerelease && map_ok && message == "$map_dopefish" {
        if let Some(who) = activator {
            if game.host.is_player(who) {
                emit(game, "achievement", "ACH_FIND_DOPEFISH", Some(who), [0.0, 0.0, 0.0]);
            }
        }
    }
    if wait > 0.0 {
        game.schedule(token, wait, "multi_wait");
    } else {
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = None;
        }
        game.schedule(token, 0.1, "SUB_Remove");
    }
    let _ = max_health;
    Ok(())
}

fn counter_use(game: &mut Q1EntityServices, token: u64, activator: Option<u64>) -> Result<(), String> {
    let (mut count, spawnflags) = match game.entity(token) {
        Some(actor) => (actor.count, actor.spawnflags),
        None => return Ok(()),
    };
    count -= 1.0;
    if let Some(actor) = game.entity_mut(token) {
        actor.count = count;
    }
    if count < 0.0 {
        return Ok(());
    }
    if (spawnflags as i32 & 1) == 0 {
        let text = if count >= 4.0 {
            "$qc_more_go"
        } else if count == 3.0 {
            "$qc_three_more"
        } else if count == 2.0 {
            "$qc_two_more"
        } else if count == 1.0 {
            "$qc_one_more"
        } else {
            "$qc_sequence_completed"
        };
        if let Some(who) = activator {
            if game.host.is_player(who) {
                emit(game, "message", text, Some(who), [0.0, 0.0, 0.0]);
            }
        }
    }
    if count == 0.0 {
        game.use_targets(token, activator)?;
        game.schedule(token, 0.1, "SUB_Remove");
    }
    Ok(())
}

fn teleport_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    let (target, targetname, next_think, spawnflags, ignore) = match game.entity(token) {
        Some(actor) => (
            actor.target.clone(),
            actor.targetname.clone(),
            actor.next_think,
            actor.spawnflags,
            actor.fields.contains_key("teleport.ignoreTargetname"),
        ),
        None => return Ok(()),
    };
    if !targetname.is_empty() && next_think < game.time && !ignore {
        return Ok(());
    }
    let player = game.host.is_player(other);
    if (spawnflags as i32 & 1) != 0 && !player {
        return Ok(());
    }
    if game.host.health_of(other) <= 0.0 {
        return Ok(());
    }
    let target_token = match game.find(&target).first().copied() {
        Some(found) => found,
        None => return Err("could not find teleport target".to_string()),
    };
    let origin = game.entity(other).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    game.use_targets(token, Some(other))?;
    spawn_teleport_fog(game, origin);
    let destination = game.entity(target_token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let mangle = game.entity(target_token).map(|e| e.mangle).unwrap_or([0.0, 0.0, 0.0]);
    spawn_teleport_fog(game, add(destination, scale(forward(mangle), 32.0)));
    spawn_teledeath(game, destination, other);
    game.host.move_body(other, destination)?;
    if player {
        emit(game, "teleport", "player", Some(other), destination);
    }
    Ok(())
}

fn changelevel_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let map = game.entity(token).map(|e| e.text("map")).unwrap_or_default();
    if map.is_empty() {
        return Err("changelevel trigger has no map".to_string());
    }
    game.use_targets(token, Some(other))?;
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
        actor.activator = Some(other);
    }
    game.schedule(token, 0.1, "execute_changelevel");
    Ok(())
}

fn activate_coop(game: &mut Q1EntityServices, token: u64, activator: Option<u64>) -> Result<(), String> {
    if !game.is_live(token) {
        return Ok(());
    }
    for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if game.classname(token) == "info_player_coop" {
            if let Some(actor) = game.entity_mut(token) {
                actor.activated = true;
            }
        }
    }
    game.use_targets(token, activator)?;
    if game.is_live(token) {
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = None;
        }
        game.schedule(token, 0.1, "SUB_Remove");
    }
    Ok(())
}

/// The foundation callback set: constructor core (`entity-services.ts`)
/// plus `registerSpawnCallbacks` (`spawns.ts`). Mover/pickup/weapon
/// domains register theirs alongside via `domain_registrars`.
pub fn register_foundation_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut remove = Q1CallbackHandlers::none();
    remove.action = Some(Arc::new(|game, token| {
        game.remove(token)?;
        Ok(())
    }));
    remove.touch = Some(Arc::new(|game, token, _other, _normal| {
        game.remove(token)?;
        Ok(())
    }));
    game.named.register("SUB_Remove", remove)?;
    let mut explosion = Q1CallbackHandlers::none();
    explosion.action = Some(Arc::new(|game, token| {
        let remove = match game.entity(token) {
            Some(actor) => {
                let frame = actor.frame + 1;
                frame >= 6
            }
            None => return Ok(()),
        };
        if let Some(actor) = game.entity_mut(token) {
            actor.frame += 1;
        }
        if remove {
            game.remove(token)?;
        } else {
            game.schedule(token, 0.1, "base:explosion_frame");
        }
        Ok(())
    }));
    game.named.register("base:explosion_frame", explosion)?;
    let mut null = Q1CallbackHandlers::none();
    null.action = Some(Arc::new(|_game, _token| Ok(())));
    game.named.register("SUB_Null", null)?;
    let mut delay_think = Q1CallbackHandlers::none();
    delay_think.action = Some(Arc::new(|game, token| {
        let activator = game.entity(token).and_then(|e| e.activator);
        game.use_targets(token, activator)?;
        game.remove(token)?;
        Ok(())
    }));
    game.named.register("DelayThink", delay_think)?;

    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, _activator| {
        let noise = game.entity(token).map(|e| e.text("noise")).unwrap_or_default();
        if !noise.is_empty() {
            emit(game, "sound", &noise, Some(token), [0.0, 0.0, 0.0]);
        }
        Ok(())
    }));
    game.named.register("speaker_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, _activator| {
        let activated = game.entity(token).map(|e| !e.activated).unwrap_or(false);
        if let Some(actor) = game.entity_mut(token) {
            actor.activated = activated;
        }
        if activated {
            let interval = timer_interval(game, token);
            game.schedule(token, interval, "timer_fire");
        } else {
            game.cancel(token);
        }
        Ok(())
    }));
    game.named.register("timer_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let activated = game.entity(token).map(|e| e.activated).unwrap_or(false);
        if !activated {
            return Ok(());
        }
        game.use_targets(token, Some(token))?;
        if game.is_live(token) && game.entity(token).map(|e| e.activated).unwrap_or(false) {
            let interval = timer_interval(game, token);
            game.schedule(token, interval, "timer_fire");
        }
        Ok(())
    }));
    game.named.register("timer_fire", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, activator| {
        if let Some(actor) = game.entity_mut(token) {
            actor.activator = activator;
        }
        let wait = game.entity(token).map(|e| e.wait.max(0.0)).unwrap_or(0.0);
        game.schedule(token, wait, "delay_fire");
        Ok(())
    }));
    game.named.register("delay_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let activator = game.entity(token).and_then(|e| e.activator);
        game.use_targets(token, activator)?;
        Ok(())
    }));
    game.named.register("delay_fire", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, _token, _other, activator| {
        if let Some(who) = activator {
            game.host.clear_powerups(who)?;
        }
        Ok(())
    }));
    game.named.register("remove_powerups_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        game.use_targets(token, None)?;
        if game.is_live(token) {
            game.remove(token)?;
        }
        Ok(())
    }));
    game.named.register("always_fire", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, _activator| {
        let online = game.entity(token).map(|e| e.solid == "bsp").unwrap_or(false);
        if let Some(actor) = game.entity_mut(token) {
            if online {
                actor.solid = "none".to_string();
                actor.model = String::new();
            } else {
                actor.solid = "bsp".to_string();
                actor.model = actor.original_model.clone();
            }
        }
        Ok(())
    }));
    game.named.register("static_use", handler)?;
    let bob_top: Q1ActionFn = Arc::new(|game: &mut Q1EntityServices, token: u64| -> Result<(), String> {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "top".to_string();
        }
        let wait = game.entity(token).map(|e| e.number("wait")).unwrap_or(0.0);
        if wait > 0.0 {
            game.schedule(token, wait, "bob_down");
        } else {
            let (pos1, speed) = game.entity(token).map(|e| (e.pos1, e.speed)).unwrap_or(([0.0; 3], 0.0));
            game.calc_move(token, pos1, speed, "bob_bottom")?;
        }
        Ok(())
    });
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(bob_top.clone());
    game.named.register("bob_top", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let (pos1, speed) = game.entity(token).map(|e| (e.pos1, e.speed)).unwrap_or(([0.0; 3], 0.0));
        game.calc_move(token, pos1, speed, "bob_bottom")?;
        Ok(())
    }));
    game.named.register("bob_down", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "bottom".to_string();
        }
        let wait = game.entity(token).map(|e| e.number("wait")).unwrap_or(0.0);
        if wait > 0.0 {
            game.schedule(token, wait, "bob_up");
        } else {
            let (pos2, speed) = game.entity(token).map(|e| (e.pos2, e.speed)).unwrap_or(([0.0; 3], 0.0));
            game.calc_move(token, pos2, speed, "bob_top")?;
        }
        Ok(())
    }));
    game.named.register("bob_bottom", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let (pos2, speed) = game.entity(token).map(|e| (e.pos2, e.speed)).unwrap_or(([0.0; 3], 0.0));
        game.calc_move(token, pos2, speed, "bob_top")?;
        Ok(())
    }));
    game.named.register("bob_up", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| {
        if game.host.health_of(other) <= 0.0 && game.classname(other) != "grenade" {
            return Ok(());
        }
        if game.entity(token).map(|e| !e.activated).unwrap_or(false) {
            let target_name = game.entity(token).map(|e| e.target.clone()).unwrap_or_default();
            let Some(target) = game.find(&target_name).first().copied() else {
                return Ok(());
            };
            let (origin, bounds_min, bounds_max) = game
                .entity(token)
                .map(|e| (e.origin, e.bounds_min, e.bounds_max))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let center = scale(add(add(origin, bounds_min), add(origin, bounds_max)), 0.5);
            let dest = game.entity(target).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            let height = dest[2] - center[2];
            let gravity = game.gravity;
            if height <= 0.0 || gravity <= 0.0 {
                return Ok(());
            }
            let time = (height / (0.5 * gravity)).sqrt();
            let dx = dest[0] - center[0];
            let dy = dest[1] - center[1];
            let distance = (dx * dx + dy * dy).sqrt();
            let launch = [
                if distance == 0.0 { 0.0 } else { dx / time },
                if distance == 0.0 { 0.0 } else { dy / time },
                time * gravity,
            ];
            if let Some(actor) = game.entity_mut(token) {
                actor.pos1 = launch;
                actor.activated = true;
            }
        }
        let velocity = game.entity(token).map(|e| e.pos1).unwrap_or([0.0, 0.0, 0.0]);
        if let Some(actor) = game.entity_mut(other) {
            actor.velocity = velocity;
        }
        Ok(())
    }));
    game.named.register("q3_push_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, activator| activate_coop(game, token, activator)));
    game.named.register("activate_coop_spawns_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| {
        if game.host.is_player(other) {
            activate_coop(game, token, Some(other))?;
        }
        Ok(())
    }));
    game.named.register("activate_coop_spawns_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, activator| multi_fire(game, token, activator)));
    game.named.register("multi_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.die = Some(Arc::new(|game, token, attacker| multi_fire(game, token, attacker)));
    game.named.register("multi_killed", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| {
        if !game.host.is_player(other) {
            return Ok(());
        }
        let movedir = game.entity(token).map(|e| e.movedir).unwrap_or([0.0, 0.0, 0.0]);
        let angles = game.entity(other).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
        if dot(forward(angles), movedir) < 0.0 {
            return Ok(());
        }
        multi_fire(game, token, Some(other))
    }));
    game.named.register("multi_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let max_health = game.entity(token).map(|e| e.max_health).unwrap_or(0.0);
        if max_health > 0.0 {
            if let Some(actor) = game.entity_mut(token) {
                actor.damageable = true;
                actor.solid = "bbox".to_string();
            }
        }
        Ok(())
    }));
    game.named.register("multi_wait", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, activator| counter_use(game, token, activator)));
    game.named.register("counter_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, _activator| {
        game.force_retouch = 2;
        game.schedule(token, 0.2, "SUB_Null");
        Ok(())
    }));
    game.named.register("teleport_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| teleport_touch(game, token, other)));
    game.named.register("teleport_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let index = (game.host.random() * 5.0).floor().clamp(0.0, 4.0) as u64;
        emit(game, "sound", &format!("misc/r_tele{}.wav", index + 1), Some(token), [0.0, 0.0, 0.0]);
        game.remove(token)?;
        Ok(())
    }));
    game.named.register("play_teleport", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, victim, _normal| {
        let owner = game.entity(token).and_then(|e| e.owner);
        let Some(owner) = owner else { return Ok(()) };
        if victim == owner {
            return Ok(());
        }
        let classname = game.classname(token);
        let damage = if game.host.is_player(victim) {
            if !game.host.is_player(owner) {
                game.damage(owner, token, Some(token), 50000.0, &classname)?;
                return Ok(());
            }
            50000.0
        } else {
            game.host.health_of(victim)
        };
        if damage != 0.0 {
            game.damage(victim, token, Some(token), 50000.0, &classname)?;
        }
        Ok(())
    }));
    game.named.register("tdeath_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, _activator| {
        let (style, flag) = match game.entity_mut(token) {
            Some(actor) => {
                actor.spawnflags = f(actor.spawnflags + if (actor.spawnflags as i32 & 1) == 0 { 1.0 } else { -1.0 });
                (actor.number("style"), (actor.spawnflags as i32 & 1) != 0)
            }
            None => return Ok(()),
        };
        emit(game, "lightstyle", &format!("{style}:{}", if flag { "a" } else { "m" }), Some(token), [0.0, 0.0, 0.0]);
        Ok(())
    }));
    game.named.register("light_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.die = Some(Arc::new(|game, token, attacker| {
        if let Some(actor) = game.entity_mut(token) {
            actor.classname = "explo_box".to_string();
            actor.damageable = false;
            actor.activator = attacker;
        }
        game.schedule(token, 0.3, "barrel_explode");
        Ok(())
    }));
    game.named.register("barrel_die", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let activator = game.entity(token).and_then(|e| e.activator);
        game.radius_damage(token, activator, 160.0, None, "")?;
        let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "sound", "weapons/r_exp3.wav", Some(token), origin);
        emit(game, "effect", "explosion", Some(token), add(origin, [0.0, 0.0, 32.0]));
        game.remove(token)?;
        Ok(())
    }));
    game.named.register("barrel_explode", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, _activator| {
        if let Some(actor) = game.entity_mut(token) {
            actor.frame = 1 - actor.frame;
        }
        Ok(())
    }));
    game.named.register("func_wall_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.use_ = Some(Arc::new(|game, token, _other, activator| game.use_targets(token, activator)));
    game.named.register("trigger_relay_use", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| changelevel_touch(game, token, other)));
    game.named.register("changelevel_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        let (map, activator) = game
            .entity(token)
            .map(|e| (e.text("map"), e.activator))
            .unwrap_or_default();
        emit(game, "intermission", &map, activator, [0.0, 0.0, 0.0]);
        Ok(())
    }));
    game.named.register("execute_changelevel", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| {
        if game.entity(token).map(|e| e.solid != "trigger").unwrap_or(false) {
            return Ok(());
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
        }
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(5.0);
        game.damage(other, token, Some(token), damage, "trigger")?;
        game.schedule(token, 1.0, "hurt_on");
        Ok(())
    }));
    game.named.register("hurt_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "trigger".to_string();
        }
        Ok(())
    }));
    game.named.register("hurt_on", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| {
        let (movedir, speed, spawnflags) = game
            .entity(token)
            .map(|e| (e.movedir, e.speed, e.spawnflags))
            .unwrap_or(([0.0, 0.0, 0.0], 1000.0, 0.0));
        if game.host.health_of(other) > 0.0 || game.classname(other) == "grenade" {
            if let Some(actor) = game.entity_mut(other) {
                actor.velocity = scale(movedir, speed * 10.0);
            }
        }
        if (spawnflags as i32 & 1) != 0 {
            game.remove(token)?;
        }
        Ok(())
    }));
    game.named.register("push_touch", handler)?;
    let mut handler = Q1CallbackHandlers::none();
    handler.touch = Some(Arc::new(|game, token, other, _normal| {
        let (targetname, target) = match game.entity(token) {
            Some(actor) => (actor.targetname.clone(), actor.target.clone()),
            None => return Ok(()),
        };
        let Some(monster) = game.entity(other) else { return Ok(()) };
        let (has_species, monster_path, has_enemy) = (
            monster.monster_species.is_none(),
            monster.monster_path.clone(),
            monster.monster_enemy.is_some(),
        );
        if has_species || monster_path != targetname || has_enemy {
            return Ok(());
        }
        let next = game.path_goal(&target);
        let (name, pause) = match next {
            Some(_) => (target.clone(), 0.0),
            None => (String::new(), f(game.time) + 999999.0),
        };
        if let Some(actor) = game.entity_mut(other) {
            actor.monster_path = name;
            actor.monster_pause_until = pause;
        }
        if next.is_none() {
            if let Some(end) = game.entity(other).and_then(|e| e.path_end.clone()) {
                let handler = game.named.action_handler(&end)?;
                handler(game, other)?;
            }
        } else {
            let from = game.entity(other).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            let to = game.entity(next.unwrap()).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            let yaw = crate::q1_types::yaw_for(sub(to, from));
            if let Some(actor) = game.entity_mut(other) {
                actor.ideal_yaw = yaw;
            }
        }
        Ok(())
    }));
    game.named.register("movetarget_touch", handler)?;
    Ok(())
}

fn spawn_multi(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    init_trigger(game, token);
    let (classname, spawnflags, sounds, max_health) = game
        .entity(token)
        .map(|e| (e.classname.clone(), e.spawnflags, e.sounds, e.max_health))
        .unwrap_or_default();
    let secret = classname == "trigger_secret";
    let once = secret || classname == "trigger_once";
    let mut wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
    if once {
        wait = -1.0;
    } else if wait == 0.0 {
        wait = 0.2;
    }
    if secret {
        game.total_secrets += 1;
        if game.entity(token).map(|e| e.message.is_empty()).unwrap_or(false) {
            if let Some(actor) = game.entity_mut(token) {
                actor.message = "$qc_found_secret".to_string();
            }
        }
        if sounds == 0.0 {
            if let Some(actor) = game.entity_mut(token) {
                actor.sounds = 1.0;
            }
        }
    }
    let _ = sounds;
    if let Some(actor) = game.entity_mut(token) {
        actor.wait = wait;
        actor.use_ = Some("multi_use".to_string());
    }
    if max_health > 0.0 {
        if (spawnflags as i32 & 1) != 0 {
            return Err("health and notouch do not make sense".to_string());
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.damageable = true;
            actor.solid = "bbox".to_string();
            actor.die = Some("multi_killed".to_string());
        }
    } else if (spawnflags as i32 & 1) == 0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = Some("multi_touch".to_string());
        }
    }
    Ok(())
}

fn spawn_light(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (classname, targetname, style, spawnflags) = match game.entity(token) {
        Some(actor) => (
            actor.classname.clone(),
            actor.targetname.clone(),
            actor.number("style"),
            actor.spawnflags,
        ),
        None => return Ok(()),
    };
    if classname == "light" && targetname.is_empty() {
        game.remove(token)?;
        return Ok(());
    }
    if style >= 32.0 && classname != "light_fluorospark" {
        if let Some(actor) = game.entity_mut(token) {
            actor.use_ = Some("light_use".to_string());
        }
        emit(
            game,
            "lightstyle",
            &format!("{style}:{}", if (spawnflags as i32 & 1) != 0 { "a" } else { "m" }),
            Some(token),
            [0.0, 0.0, 0.0],
        );
    }
    if classname == "light_fluoro" || classname == "light_fluorospark" {
        let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        emit(
            game,
            "ambient",
            if classname == "light_fluoro" { "ambience/fl_hum1.wav" } else { "ambience/buzz1.wav" },
            Some(token),
            origin,
        );
    }
    Ok(())
}

fn spawn_barrel(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let explobox2 = game.classname(token) == "misc_explobox2";
    if let Some(actor) = game.entity_mut(token) {
        actor.model = if explobox2 { "maps/b_exbox2.bsp".to_string() } else { "maps/b_explob.bsp".to_string() };
        actor.solid = "bbox".to_string();
        actor.movement = "none".to_string();
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.die = Some("barrel_die".to_string());
    }
    game.set_bounds(token, [0.0, 0.0, 0.0], [32.0, 32.0, if explobox2 { 32.0 } else { 64.0 }]);
    let start = match game.entity(token) {
        Some(actor) => add(actor.origin, [0.0, 0.0, 2.0]),
        None => return Ok(()),
    };
    game.set_origin(token, start);
    if let Ok(land) = game.host.ground_at(start) {
        if land != start {
            game.set_origin(token, land);
            if let Some(actor) = game.entity_mut(token) {
                actor.movement_flags |= 512;
            }
            if f(start[2] - land[2]) > 250.0 {
                game.remove(token)?;
            }
        }
    }
    Ok(())
}

fn spawn_mover(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    if !game.mover_spawn_hooks.is_empty() {
        let hook = game.mover_spawn_hooks[0].clone();
        return hook(game, token);
    }
    // Pure-field half of the TS mover spawns (movers.ts), using sibling
    // kernels read-only; dynamics live in the mover domain.
    match classname.as_str() {
        "func_door" => {
            let (spawnflags, speed, wait, damage) = game
                .entity(token)
                .map(|e| (e.spawnflags, e.speed, e.wait, e.damage))
                .unwrap_or((0.0, 0.0, 0.0, 0.0));
            let (speed, wait, damage) =
                crate::q1_doors::door_defaults(spawnflags as i32, speed, wait, damage);
            let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
            let movedir = movedir_of(angles);
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = movedir;
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.speed = speed;
                actor.wait = wait;
                actor.damage = damage;
                if (spawnflags as i32 & 24) != 0 {
                    actor.wait = -1.0;
                }
                actor.pos1 = origin;
                actor.use_ = Some("door_use".to_string());
                actor.touch = Some("door_touch".to_string());
                actor.die = Some("door_killed".to_string());
                actor.blocked = Some("door_blocked".to_string());
            }
        }
        "func_button" => {
            let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
            let movedir = movedir_of(angles);
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                if actor.speed == 0.0 {
                    actor.speed = 40.0;
                }
                if actor.wait == 0.0 {
                    actor.wait = 1.0;
                }
                actor.movedir = movedir;
                actor.angles = [0.0, 0.0, 0.0];
                actor.pos1 = actor.origin;
                actor.use_ = Some("button_use".to_string());
                if actor.max_health > 0.0 {
                    actor.damageable = true;
                    actor.die = Some("button_killed".to_string());
                } else {
                    actor.touch = Some("button_touch".to_string());
                }
            }
        }
        "func_door_secret" => {
            let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.mangle = angles;
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.speed = 50.0;
                if actor.wait == 0.0 {
                    actor.wait = 5.0;
                }
                if actor.damage == 0.0 {
                    actor.damage = 2.0;
                }
                actor.pos1 = actor.origin;
                if actor.sounds == 0.0 {
                    actor.sounds = 3.0;
                }
                actor.use_ = Some("fd_secret_use".to_string());
                actor.pain = Some("fd_secret_use".to_string());
                actor.die = Some("fd_secret_use".to_string());
                actor.blocked = Some("fd_secret_blocked".to_string());
                actor.touch = Some("fd_secret_touch".to_string());
            }
        }
        "func_plat" => {
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            let bounds = game
                .entity(token)
                .map(|e| (e.bounds_max[2] - e.bounds_min[2]))
                .unwrap_or(0.0);
            let height = game.entity(token).map(|e| e.number("height")).unwrap_or(0.0);
            let drop = if height != 0.0 { height } else { bounds - 8.0 };
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                if actor.speed == 0.0 {
                    actor.speed = 150.0;
                }
                actor.pos1 = origin;
                actor.pos2 = sub(origin, [0.0, 0.0, drop]);
                actor.angles = [0.0, 0.0, 0.0];
                actor.blocked = Some("plat_crush".to_string());
                actor.use_ = Some("plat_use".to_string());
                actor.activated = actor.targetname.is_empty();
                actor.state = if actor.activated { "bottom".to_string() } else { "up".to_string() };
            }
            if game.entity(token).map(|e| e.activated).unwrap_or(false) {
                let pos2 = game.entity(token).map(|e| e.pos2).unwrap_or([0.0, 0.0, 0.0]);
                game.set_origin(token, pos2);
            }
            let trigger = game.create("plat_trigger", None, None);
            if let Some(actor) = game.entity_mut(trigger) {
                actor.solid = "trigger".to_string();
                actor.use_ = Some("plat_use".to_string());
            }
        }
        _ => {}
    }
    Ok(())
}

/// `spawnMapActor` (TS `spawns.ts`): tries pickups first, then the
/// foundation table; unknown classnames raise `UnknownQ1SpawnError`.
pub fn spawn_map_actor(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    if is_pickup(&classname) {
        if !game.pickup_spawn_hooks.is_empty() {
            let hook = game.pickup_spawn_hooks[0].clone();
            return hook(game, token);
        }
        return Err(format!(
            "{classname} spawn is owned by the pickups worker: no pickup spawn hook registered"
        ));
    }
    match classname.as_str() {
        "worldspawn" => {
            game.world_token = Some(token);
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
            }
            let styles = [
                "m",
                "mmnmmommommnonmmonqnmmo",
                "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
                "mmmmmaaaaammmmmaaaaaabcdefgabcdefg",
                "mamamamamama",
                "jklmnopqrstuvwxyzyxwvutsrqponmlkj",
                "nmonqnmomnmomomno",
                "mmmaaaabcdefgmmmmaaaammmaamm",
                "mmmaaammmaaammmabcdefaaaammmmabcdefmmmaaaa",
                "aaaaaaaazzzzzzzz",
                "mmamammmmammamamaaamammma",
                "abcdefghijklmnopqrrqponmlkjihgfedcba",
            ];
            for (style, pattern) in styles.iter().enumerate() {
                emit(game, "lightstyle", &format!("{style}:{pattern}"), Some(token), [0.0, 0.0, 0.0]);
            }
            Ok(())
        }
        "func_door" | "func_button" | "func_door_secret" | "func_plat" => spawn_mover(game, token),
        "func_wall" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.angles = [0.0, 0.0, 0.0];
                actor.use_ = Some("func_wall_use".to_string());
            }
            Ok(())
        }
        "trigger_once" | "trigger_multiple" | "trigger_secret" => spawn_multi(game, token),
        "trigger_activate_coop_spawns" => {
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("activate_coop_spawns_use".to_string());
                let flag = actor.spawnflags;
                if (flag as i32 & 1) == 0 {
                    actor.touch = Some("activate_coop_spawns_touch".to_string());
                }
            }
            Ok(())
        }
        "trigger_counter" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = String::new();
                if actor.count == 0.0 {
                    actor.count = 2.0;
                }
                actor.use_ = Some("counter_use".to_string());
            }
            Ok(())
        }
        "trigger_relay" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("trigger_relay_use".to_string());
            }
            Ok(())
        }
        "trigger_teleport" => {
            init_trigger(game, token);
            if game.entity(token).map(|e| e.target.is_empty()).unwrap_or(true) {
                return Err("trigger_teleport has no target".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("teleport_use".to_string());
                actor.touch = Some("teleport_touch".to_string());
            }
            Ok(())
        }
        "trigger_changelevel" => {
            init_trigger(game, token);
            if game.entity(token).map(|e| e.text("map").is_empty()).unwrap_or(true) {
                return Err("changelevel trigger has no map".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("changelevel_touch".to_string());
            }
            Ok(())
        }
        "trigger_hurt" => {
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                if actor.damage == 0.0 {
                    actor.damage = 5.0;
                }
                actor.touch = Some("hurt_touch".to_string());
            }
            Ok(())
        }
        "trigger_push" => {
            init_trigger(game, token);
            let targeted = game.entity(token).map(|e| !e.target.is_empty()).unwrap_or(false);
            if targeted {
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some("q3_push_touch".to_string());
                }
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                if actor.speed == 0.0 {
                    actor.speed = 1000.0;
                }
                actor.touch = Some("push_touch".to_string());
            }
            Ok(())
        }
        "misc_teleporter_dest" => {
            let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.mangle = angles;
                actor.angles = [0.0, 0.0, 0.0];
            }
            Ok(())
        }
        "target_speaker" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("speaker_use".to_string());
            }
            if game.entity(token).map(|e| (e.spawnflags as i32 & 1) != 0 && !e.text("noise").is_empty()).unwrap_or(false) {
                let (noise, origin) = game
                    .entity(token)
                    .map(|e| (e.text("noise"), e.origin))
                    .unwrap_or_default();
                emit(game, "ambient", &noise, Some(token), origin);
            }
            Ok(())
        }
        "target_relay" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("trigger_relay_use".to_string());
            }
            Ok(())
        }
        "target_delay" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("delay_use".to_string());
            }
            Ok(())
        }
        "target_remove_powerups" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("remove_powerups_use".to_string());
            }
            Ok(())
        }
        "func_timer" => {
            if let Some(actor) = game.entity_mut(token) {
                if actor.wait == 0.0 {
                    actor.wait = 1.0;
                }
                actor.activated = true;
                actor.use_ = Some("timer_use".to_string());
            }
            let interval = timer_interval(game, token);
            game.schedule(token, interval, "timer_fire");
            Ok(())
        }
        "trigger_always" => {
            let delay = game.entity(token).map(|e| if e.delay > 0.0 { e.delay } else { 0.1 }).unwrap_or(0.1);
            game.schedule(token, delay, "always_fire");
            Ok(())
        }
        "func_static" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.use_ = Some("static_use".to_string());
            }
            Ok(())
        }
        "func_bobbing" => {
            let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
            let movedir = if angles == [0.0, 0.0, 0.0] {
                [0.0, 0.0, 1.0]
            } else {
                movedir_of(angles)
            };
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.movedir = movedir;
                actor.angles = [0.0, 0.0, 0.0];
                actor.pos1 = actor.origin;
                let height = actor.number("height");
                let height = if height == 0.0 { 32.0 } else { height };
                actor.pos2 = add(actor.origin, scale(actor.movedir, height));
                let speed = actor.number("speed");
                let divisor = if speed == 0.0 { 4.0 } else { speed };
                actor.speed = (2.0 * height) / divisor.max(0.1);
                actor.state = "up".to_string();
            }
            let (pos2, speed) = game.entity(token).map(|e| (e.pos2, e.speed)).unwrap_or(([0.0, 0.0, 0.0], 0.0));
            game.calc_move(token, pos2, speed, "bob_top")
        }
        "misc_portal_surface" | "misc_portal_camera" => Ok(()),
        "info_teleport_destination" => {
            let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.mangle = angles;
                actor.angles = [0.0, 0.0, 0.0];
            }
            game.set_origin(token, add(origin, [0.0, 0.0, 27.0]));
            if game.entity(token).map(|e| e.targetname.is_empty()).unwrap_or(true) {
                return Err("teleport destination has no targetname".to_string());
            }
            Ok(())
        }
        "testplayerstart" | "info_player_start" | "info_player_coop" | "info_player_deathmatch"
        | "info_player_start2" | "info_intermission" | "info_notnull" | "target_location"
        | "target_position" | "info_null" | "info_player_intermission" | "info_player_team1"
        | "info_player_team2" | "info_player_single" | "info_spectator" | "info_camp" | "info_podium" => {
            Ok(())
        }
        "misc_model" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = actor.text("model");
            }
            Ok(())
        }
        "path_corner" => {
            if game.entity(token).map(|e| e.targetname.is_empty()).unwrap_or(true) {
                return Err("monster_movetarget has no targetname".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
                actor.touch = Some("movetarget_touch".to_string());
            }
            game.set_bounds(token, [-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]);
            Ok(())
        }
        "light" | "light_fluoro" | "light_fluorospark" => spawn_light(game, token),
        "ambient_comp_hum" | "ambient_drone" => {
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
            emit(
                game,
                "ambient",
                if classname == "ambient_comp_hum" { "ambience/comp1.wav" } else { "ambience/drone6.wav" },
                Some(token),
                origin,
            );
            Ok(())
        }
        "misc_explobox" | "misc_explobox2" => spawn_barrel(game, token),
        other => {
            let ordinal = game.entity(token).and_then(|e| e.source_ordinal);
            Err(Q1EntityServices::unknown_spawn_error(other, ordinal))
        }
    }
}

#[cfg(test)]
mod q1_registration_tests {
    use super::*;
    use crate::q1_entity_services::{NullQ1Host, Q1FoundationHost, Q1HostEvent};
    use std::sync::Mutex;

    struct RecordHost {
        events: Mutex<Vec<Q1HostEvent>>,
        players: Mutex<Vec<u64>>,
        health: Mutex<std::collections::HashMap<u64, f64>>,
        visible: bool,
        ground: Option<[f64; 3]>,
    }

    impl RecordHost {
        fn new() -> RecordHost {
            RecordHost {
                events: Mutex::new(Vec::new()),
                players: Mutex::new(Vec::new()),
                health: Mutex::new(std::collections::HashMap::new()),
                visible: true,
                ground: None,
            }
        }
    }

    impl Q1FoundationHost for RecordHost {
        fn emit(&self, event: &Q1HostEvent) {
            self.events.lock().unwrap().push(event.clone());
        }
        fn is_player(&self, token: u64) -> bool {
            self.players.lock().unwrap().contains(&token)
        }
        fn health_of(&self, token: u64) -> f64 {
            self.health.lock().unwrap().get(&token).copied().unwrap_or(100.0)
        }
        fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
            self.visible
        }
        fn ground_at(&self, from: [f64; 3]) -> Result<[f64; 3], String> {
            Ok(self.ground.unwrap_or(from))
        }
        fn move_body(&self, _token: u64, origin: [f64; 3]) -> Result<(), String> {
            self.events.lock().unwrap().push(Q1HostEvent {
                kind: "move_body".to_string(),
                detail: format!("{origin:?}"),
                token: Some(_token),
                at: origin,
            });
            Ok(())
        }
    }

    fn foundation(host: Arc<RecordHost>) -> Q1EntityServices {
        let mut services = Q1EntityServices::with_host(host);
        register_foundation_callbacks(&mut services).unwrap();
        services
    }

    #[test]
    fn spawn_by_classname_covers_foundation_table() {
        use quake_formats::parse_q1_entities;
        let mut services = foundation(Arc::new(RecordHost::new()));
        let raw = concat!(
            "{\"classname\" \"worldspawn\"}",
            "{\"classname\" \"trigger_multiple\" \"targetname\" \"a\" \"target\" \"b\"}",
            "{\"classname\" \"func_timer\" \"wait\" \"2\"}",
            "{\"classname\" \"trigger_counter\" \"target\" \"c\"}",
            "{\"classname\" \"trigger_relay\" \"target\" \"b\"}",
            "{\"classname\" \"light\" \"targetname\" \"lamp\"}",
            "{\"classname\" \"info_null\"}",
            "{\"classname\" \"path_corner\" \"targetname\" \"corner1\"}",
            "{\"classname\" \"func_door\"}",
            "{\"classname\" \"misc_explobox\" \"origin\" \"0 0 10\"}",
            "{\"classname\" \"target_delay\"}"
        );
        let parsed = parse_q1_entities(raw).unwrap();
        let mut tokens = Vec::new();
        for (ordinal, source) in parsed.iter().enumerate() {
            let classname = quake_formats::q1_entity_value(source, "classname").unwrap().to_string();
            let token = services.create(&classname, Some(source), Some(ordinal));
            services.spawn_entity(token).unwrap();
            tokens.push(token);
        }
        assert_eq!(services.world_token, Some(tokens[0]));
        assert_eq!(services.entity(tokens[1]).unwrap().use_.as_deref(), Some("multi_use"));
        assert_eq!(services.entity(tokens[1]).unwrap().touch.as_deref(), Some("multi_touch"));
        assert!(services.entity(tokens[2]).unwrap().activated);
        assert_eq!(services.entity(tokens[3]).unwrap().use_.as_deref(), Some("counter_use"));
        assert_eq!(services.entity(tokens[4]).unwrap().use_.as_deref(), Some("trigger_relay_use"));
        assert_eq!(services.entity(tokens[6]).unwrap().classname, "info_null");
        assert_eq!(services.entity(tokens[7]).unwrap().touch.as_deref(), Some("movetarget_touch"));
        assert_eq!(services.entity(tokens[8]).unwrap().solid, "bsp");
        assert_eq!(services.entity(tokens[9]).unwrap().die.as_deref(), Some("barrel_die"));
        assert_eq!(services.entity(tokens[10]).unwrap().use_.as_deref(), Some("delay_use"));
        // Timer scheduled a fire one interval out.
        assert_eq!(services.pending_thinks(), 1);
    }

    #[test]
    fn think_and_touch_dispatch_through_names() {
        use quake_formats::parse_q1_entities;
        let host = Arc::new(RecordHost::new());
        let mut services = foundation(host.clone());
        let raw = concat!(
            "{\"classname\" \"func_timer\" \"wait\" \"0.5\" \"target\" \"marked\"}",
            "{\"classname\" \"info_null\" \"targetname\" \"marked\"}"
        );
        let parsed = parse_q1_entities(raw).unwrap();
        let timer = services.create("func_timer", Some(&parsed[0]), Some(0));
        services.spawn_entity(timer).unwrap();
        let marked = services.create("info_null", Some(&parsed[1]), Some(1));
        services.spawn_entity(marked).unwrap();
        // register a think+touch handler on the timer after spawn
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = actor.frame.saturating_add(other as i32);
            }
            Ok(())
        }));
        services.named.register("probe_touch", handlers).unwrap();
        services.entity_mut(timer).unwrap().touch = Some("probe_touch".to_string());
        services.dispatch_touch(timer, marked, None).unwrap();
        assert_eq!(services.entity(timer).unwrap().frame, marked as i32);
        // hurt path: hurt_touch is registered by foundation callbacks.
        services.step_time(0.4).unwrap();
        assert!(services.is_live(timer));
        services.step_time(0.5).unwrap();
        // timer_fire ran use_targets toward "marked".
        assert!(services.is_live(timer));
        assert!(services.is_live(marked));
        let _ = host;
    }

    #[test]
    fn unknown_and_pickup_routing() {
        let mut services = foundation(Arc::new(RecordHost::new()));
        let pickup = services.create("item_health", None, None);
        assert_eq!(
            services.spawn_entity(pickup).unwrap_err(),
            "item_health spawn is owned by the pickups worker: no pickup spawn hook registered"
        );
        let nohook = services.create("func_monster", None, None);
        assert_eq!(
            services.spawn_entity(nohook).unwrap_err(),
            "Q1 official spawn not yet implemented: func_monster at source entity null"
        );
        let _ = &NullQ1Host;
    }
}
