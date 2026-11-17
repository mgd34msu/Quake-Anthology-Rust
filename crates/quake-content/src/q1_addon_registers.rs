// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_registers;` to lib.rs (orchestrator step).
//! Q1 addon live registers: `src/content/q1/addons/{base-triggers,brushes,
//! corpses,effects,field-triggers,lights,rope,triggers}.ts` (`index.ts`
//! `registerQ1CampaignAddons` composition). Each `register_addon_*` mirrors
//! one TS `registerAddon*` over `Q1EntityServices` actors, using the
//! `q1_addon_kernels` / `q1_addon_triggers` pure kernels and the foundation
//! spawns from `crate::q1_registration`. Signatures take `(game, program)`
//! where TS takes `Q1AddonContext` (`context.game` + `context.program`).
//!
//! Host-bound seams (see TASKS.md re-audit: implement in-crate against trait
//! seams, name the remainder): TS `game.host.bodies`/`combat`/`actors`,
//! `game.host.trace`, `game.precache*`, `game.sound/effect/message/link`,
//! player words/references, and `base.campaign` flags have no token
//! equivalent in this crate. They map to actor fields
//! (`origin`/`velocity`/`bounds`/`ground`/`owner`), `game.host.*` queries,
//! `game.precaches`, host `emit` events (`sound`/`ambient`/`lightstyle`/
//! `static-model`/`particles`/`message`/`music`/`cutscene`/`fog`/
//! `lightning`/`colored-explosion`/`alpha`/`door-relay`/`heal`/`powerup`/
//! `skill`), and world-actor `campaign_flags` field (default 0). Frame
//! ticks mark `addon.frameTick` (see `Q1AddonContext`) and schedule one
//! frame out so `step_time`/frame phases both drive them; `frameTime`
//! reads `game.frame_seconds`. Door movement, heal/powerup combat writes,
//! and world traces stay host remainders emitted as events.

use std::sync::Arc;

use crate::q1_addon_commands::{mg3_rune_count, BLOODY_ACTIVE, BLOODY_DISCOVERED, BLOODY_NEWGAME};
use crate::q1_addon_context::{Q1AddonContext, FRAME_TICK_FIELD};
use crate::q1_addon_kernels::{
    addon_light_style as kernel_light_style, AMBIENTS, BOB_BLOCKED_COOLDOWN, BOB_DEST_Z, BOB_WAIT,
    CORPSE_POSES, FOG_DEFAULT_DENSITY, FOG_TRIGGER_DELAY, HURT_DAMAGE, HURT_WAIT, MULTIPLE_WAIT,
    PUSH_SPEED, SHAKE_DAMAGE, SHAKE_WAIT, TOSS_CASCADE_CAP, TOSS_MOVEDIR_Z, TOSS_SPEED,
};
use crate::q1_addon_triggers::{
    bn_relay_ok, counter_message as kernel_counter_message, rune_gate, MESSAGE_ALL,
};
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_registration::{movedir_of, spawn_map_actor, spawn_teledeath};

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

fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
}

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

fn text(game: &Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn vec_field(game: &Q1EntityServices, token: u64, key: &str) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.vector(key))
        .unwrap_or([0.0, 0.0, 0.0])
}

fn set_num(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor
            .fields
            .insert(key.to_string(), format!("{}", f(value)));
    }
}

fn set_vec(game: &mut Q1EntityServices, token: u64, key: &str, value: [f64; 3]) {
    if let Some(actor) = game.entity_mut(token) {
        Q1AddonContext::set_vector(actor, key, value);
    }
}

fn set_text(game: &mut Q1EntityServices, token: u64, key: &str, value: &str) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
    }
}

fn is_player(game: &Q1EntityServices, token: u64) -> bool {
    game.host.is_player(token)
}

fn is_monster(game: &Q1EntityServices, token: u64) -> bool {
    game.entity(token)
        .map(|e| e.is_monster() || e.classname.starts_with("monster_"))
        .unwrap_or(false)
}

fn health(game: &Q1EntityServices, token: u64) -> f64 {
    game.host.health_of(token)
}

fn campaign_flags(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|token| game.entity(token))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0)
}

/// `removedOutsideCoop` (`Q1AddonContext`): coop inhibits `131072`, solo
/// removes on `32768`. Removes the actor when its bit is set.
fn removed_outside_coop(game: &mut Q1EntityServices, token: u64, inhibit_coop: bool) -> bool {
    let coop = game.coop;
    Q1AddonContext::removed_outside_coop(game, token, coop, inhibit_coop)
}

/// `removedForRunes`: MG3 removes on the `262144 * 2^runeCount` bit.
fn removed_for_runes(game: &mut Q1EntityServices, token: u64, program: &str) -> bool {
    let flags = campaign_flags(game);
    Q1AddonContext::removed_for_runes(game, token, program, flags)
}

fn init_trigger(game: &mut Q1EntityServices, token: u64) {
    Q1AddonContext::init_trigger(game, token);
}

/// `makeStatic` (`base/map-entities.ts`): emit `static-model`, remove.
fn make_static(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (model, frame, origin) = match game.entity(token) {
        Some(actor) => (actor.model.clone(), actor.frame, actor.origin),
        None => return Ok(()),
    };
    emit(
        game,
        "static-model",
        &format!("{model}|{frame}"),
        Some(token),
        origin,
    );
    game.remove(token)
}

/// Frame interval for tick scheduling: `frame_seconds`, or one 60Hz frame
/// when the host has not set it (avoids zero-delay `step_time` loops).
fn frame_interval(game: &Q1EntityServices) -> f64 {
    if game.frame_seconds > 0.0 {
        game.frame_seconds
    } else {
        f(0.016)
    }
}

/// `addFrameTick`: mark the actor field and schedule one frame out so both
/// `Q1AddonContext::frame` and `step_time` phases drive the tick.
fn frame_tick_add(game: &mut Q1EntityServices, token: u64, name: &str) {
    Q1AddonContext::mark_frame_tick(game, token, name);
    let interval = frame_interval(game);
    game.schedule(token, interval, name);
}

/// `removeFrameTick`: clear the marker and cancel pending thinks.
fn frame_tick_remove(game: &mut Q1EntityServices, token: u64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.remove(FRAME_TICK_FIELD);
    }
    game.cancel(token);
}

/// `alpha`: set the field and emit the alpha host event.
fn set_alpha(game: &mut Q1EntityServices, token: u64, alpha: f64) {
    set_num(game, token, "alpha", alpha);
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "alpha", &format!("{}", f(alpha)), Some(token), origin);
}

/// Register a spawn handler, replacing any existing one (`registerSpawn` /
/// `replaceSpawn` both end at the game table; the fallback table in
/// `spawn_map_actor` is reached only when no spawner is registered).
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

fn broadcast(game: &Q1EntityServices, text: &str) {
    let players: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| game.host.is_player(e.token))
        .map(|e| e.token)
        .collect();
    for token in players {
        emit(game, "message", text, Some(token), [0.0, 0.0, 0.0]);
    }
}

/// TS `addonLightStyle` (`lights.ts`): letter for a ramp fraction.
pub fn addon_light_style(fraction: f64, full_range: bool) -> String {
    kernel_light_style(fraction, full_range).to_string()
}

// ---- base-triggers.ts: registerAddonBaseTriggers ----

fn base_grounded(game: &Q1EntityServices, program: &str, token: u64, other: Option<u64>) -> bool {
    if program != "mg3" {
        return true;
    }
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & 64) == 0 {
        return true;
    }
    // TS `game.host.bodies.read(other)` ground check; `None` reads as ungrounded.
    match other {
        None => false,
        Some(other) => game.entity(other).and_then(|e| e.ground).is_some(),
    }
}

/// `multiple` spawn core (`base-triggers.ts`).
fn base_multiple(
    game: &mut Q1EntityServices,
    program: &str,
    prefix: &str,
    token: u64,
) -> Result<(), String> {
    if removed_outside_coop(game, token, true) || removed_for_runes(game, token, program) {
        return Ok(());
    }
    set_text(game, token, "netname", "trigger_multiple");
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & 2) != 0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.spawnflags = f(f(actor.spawnflags) - 2.0);
            actor.use_ = Some(format!("{prefix}activate_multi"));
        }
        return Ok(());
    }
    let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
    if wait == 0.0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.wait = MULTIPLE_WAIT;
        }
    }
    init_trigger(game, token);
    if !game.is_live(token) {
        return Ok(());
    }
    let max_health = game.entity(token).map(|e| e.max_health).unwrap_or(0.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.use_ = Some(format!("{prefix}multi_use"));
    }
    if max_health != 0.0 {
        if (spawnflags & 1) != 0 {
            return Err("health and notouch don't make sense".to_string());
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.damageable = true;
            actor.solid = "bbox".to_string();
            actor.die = Some(format!("{prefix}multi_killed"));
        }
    } else if (spawnflags & 1) == 0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = Some(format!("{prefix}multi_touch"));
        }
    }
    Ok(())
}

/// Register the base trigger layer (`registerAddonBaseTriggers`).
pub fn register_addon_base_triggers(
    game: &mut Q1EntityServices,
    program: &str,
) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:trigger:");
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        let pfx = prefix.clone();
        handlers.touch = Some(Arc::new(move |game, token, other, normal| {
            if !base_grounded(game, &prog, token, Some(other)) {
                return Ok(());
            }
            let _ = &pfx;
            let handler = game.named.touch_handler("multi_touch")?;
            handler(game, token, other, normal)
        }));
        game.named
            .register(&format!("{prefix}multi_touch"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        // TS gates `multi_use` on `other`, not the activator.
        handlers.use_ = Some(Arc::new(move |game, token, other, activator| {
            if !base_grounded(game, &prog, token, other) {
                return Ok(());
            }
            let handler = game.named.use_handler("multi_use")?;
            handler(game, token, other, activator)
        }));
        game.named
            .register(&format!("{prefix}multi_use"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        handlers.die = Some(Arc::new(move |game, token, attacker| {
            if !base_grounded(game, &prog, token, attacker) {
                return Ok(());
            }
            let handler = game.named.die_handler("multi_killed")?;
            handler(game, token, attacker)
        }));
        game.named
            .register(&format!("{prefix}multi_killed"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        let pfx = prefix.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            base_multiple(game, &prog, &pfx, token)
        }));
        game.named
            .register(&format!("{prefix}activate_multi"), handlers)?;
    }
    for classname in ["trigger_multiple", "trigger_once", "trigger_secret"] {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            let classname = game.classname(token);
            if classname != "trigger_multiple" {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = -1.0;
                }
            }
            if classname == "trigger_secret" {
                game.total_secrets += 1;
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                let message_empty = game
                    .entity(token)
                    .map(|e| e.message.is_empty())
                    .unwrap_or(false);
                if (&prog != "mg3" || (spawnflags & 128) == 0) && message_empty {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.message = "$qc_found_secret".to_string();
                    }
                }
                let sounds = game.entity(token).map(|e| e.sounds).unwrap_or(0.0);
                if sounds == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.sounds = 1.0;
                    }
                }
            }
            base_multiple(game, &prog, &pfx, token)?;
            if classname == "trigger_once" {
                set_text(game, token, "netname", "trigger_once");
            }
            Ok(())
        });
        set_spawn(game, classname, handler)?;
    }
    for classname in ["trigger_teleport", "trigger_relay"] {
        let prog = program.clone();
        let is_relay = classname == "trigger_relay";
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, is_relay) || removed_for_runes(game, token, &prog)
            {
                return Ok(());
            }
            let classname = game.classname(token);
            spawn_map_actor(game, token)?;
            if classname != "trigger_teleport" || !game.is_live(token) {
                return Ok(());
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 4) != 0 {
                set_text(game, token, "teleport.ignoreTargetname", "1");
            }
            let targetname = game
                .entity(token)
                .map(|e| e.targetname.clone())
                .unwrap_or_default();
            if &prog == "mg3" && (spawnflags & 8) != 0 && !targetname.is_empty() {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some("mg3:teleport_activate".to_string());
                    actor.touch = None;
                }
            }
            Ok(())
        });
        set_spawn(game, classname, handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("teleport_use".to_string());
                actor.touch = Some("teleport_touch".to_string());
            }
            Ok(())
        }));
        game.named.register("mg3:teleport_activate", handlers)?;
    }
    // TS delegates to `spawnRemainingMapActor` (base `map-entities.ts`) for
    // the onlyregistered/monsterjump/setskill rows; the in-crate foundation
    // table has no rows for them, so `spawn_map_actor` raises the named
    // unknown-spawn error. Routing stays live; the world host owns the rows.
    for classname in [
        "trigger_onlyregistered",
        "trigger_monsterjump",
        "trigger_setskill",
    ] {
        let prog = program.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            spawn_map_actor(game, token)
        });
        set_spawn(game, classname, handler)?;
    }
    Ok(())
}

// ---- corpses.ts: registerAddonCorpses ----

/// Register corpses and ambients (`registerAddonCorpses`).
pub fn register_addon_corpses(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let program = program.to_string();
    {
        let prog = program.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if &prog == "mg3"
                && (removed_outside_coop(game, token, true)
                    || removed_for_runes(game, token, &prog))
            {
                return Ok(());
            }
            let style = game.entity(token).map(|e| e.number("style")).unwrap_or(0.0) as usize;
            let pose = match CORPSE_POSES.get(style) {
                Some(pose) => *pose,
                None => return Err("misc_corpse with invalid style".to_string()),
            };
            if let Some(actor) = game.entity_mut(token) {
                actor.model = format!("progs/{}.mdl", pose.0);
                actor.frame = pose.1 as i32;
                actor.solid = "none".to_string();
                actor.movement = "none".to_string();
            }
            Ok(())
        });
        set_spawn(game, "misc_corpse", handler)?;
    }
    for (classname, sound, volume) in AMBIENTS {
        let sound = sound.to_string();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let path = format!("ambience/{sound}.wav");
            game.precaches.sound(&path);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            // Volume/attenuation ride in `detail` (`path|volume|attenuation`);
            // the foundation family emits the path alone.
            emit(
                game,
                "ambient",
                &format!("{path}|{volume}|3"),
                Some(token),
                origin,
            );
            let _ = volume;
            let _ = &sound;
            make_static(game, token)
        });
        set_spawn(game, classname, handler)?;
    }
    let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
        let path = text(game, token, "noise");
        if path.is_empty() {
            return game.remove(token);
        }
        game.precaches.sound(&path);
        // TS: `entity.number("volume") || 0.5`, `entity.delay || 3`
        // (typed `delay`, and an explicit zero falls back).
        let volume = num(game, token, "volume");
        let volume = if volume == 0.0 { 0.5 } else { volume };
        let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
        let attenuation = if delay == 0.0 { 3.0 } else { delay };
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(
            game,
            "ambient",
            &format!("{path}|{volume}|{attenuation}"),
            Some(token),
            origin,
        );
        make_static(game, token)
    });
    set_spawn(game, "ambient_generic", handler)?;
    Ok(())
}

// ---- lights.ts: registerAddonLights ----

fn light_ambient(game: &Q1EntityServices, token: u64, path: &str, volume: f64, attenuation: f64) {
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(
        game,
        "ambient",
        &format!("{path}|{volume}|{attenuation}"),
        Some(token),
        origin,
    );
}

/// Register addon lights (`registerAddonLights`).
pub fn register_addon_lights(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:light:");
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let coop = game.coop;
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if coop && (spawnflags & 1) != 0 {
                game.remove(token)?;
            }
            Ok(())
        });
        set_spawn(game, "dynamiclight", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let tick = format!("{prefix}ramp_tick");
        let tick_inner = tick.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let owner = game.entity(token).and_then(|e| e.owner);
            let Some(owner) = owner else {
                frame_tick_remove(game, token);
                return Ok(());
            };
            let state = num(game, token, "ramp.state") as i32;
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            let delta = f(game.frame_seconds * delay);
            let cnt = num(game, token, "cnt");
            let fraction = f(cnt
                + if state == 3 {
                    f(-delta)
                } else if state == 1 {
                    delta
                } else {
                    0.0
                });
            let style = num(game, owner, "style");
            let full_range =
                (game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0) & 1) != 0;
            let pattern = addon_light_style(fraction, full_range);
            emit(
                game,
                "lightstyle",
                &format!("{style}:{pattern}"),
                Some(owner),
                [0.0, 0.0, 0.0],
            );
            set_num(game, token, "cnt", fraction);
            if fraction >= 1.0 {
                set_num(game, token, "cnt", 1.0);
                set_num(game, token, "ramp.state", 2.0);
                frame_tick_remove(game, token);
            } else if fraction <= 0.0 {
                set_num(game, token, "cnt", 0.0);
                set_num(game, token, "ramp.state", 0.0);
                frame_tick_remove(game, token);
            } else {
                frame_tick_add(game, token, &tick_inner);
            }
            Ok(())
        }));
        game.named.register(&tick, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let tick = format!("{prefix}ramp_tick");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let state = num(game, token, "ramp.state") as i32;
            let next = crate::q1_addon_kernels::ramp_use(state);
            set_num(game, token, "ramp.state", next as f64);
            if state == 0 || state == 2 {
                frame_tick_add(game, token, &tick);
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}ramp_use"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let pfx = prefix.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let (target, targetname) = match game.entity(token) {
                Some(actor) => (actor.target.clone(), actor.targetname.clone()),
                None => return Ok(()),
            };
            if target.is_empty() || targetname.is_empty() {
                return Err("target_lightramp requires target and targetname".to_string());
            }
            let found = game.find(&target);
            let Some(owner) = found.first().copied() else {
                return Err("target_lightramp has an unmatched target".to_string());
            };
            let off = (game.entity(owner).map(|e| e.spawnflags as i32).unwrap_or(0) & 1) != 0;
            set_num(game, token, "ramp.state", if off { 0.0 } else { 2.0 });
            set_num(game, token, "cnt", if off { 0.0 } else { 1.0 });
            if let Some(actor) = game.entity_mut(token) {
                actor.owner = Some(owner);
                actor.think = Some("SUB_Null".to_string());
                actor.use_ = Some(format!("{pfx}ramp_use"));
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}ramp_init"), handlers)?;
    }
    {
        let init = format!("{prefix}ramp_init");
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            let inverted = f(1.0 / if delay == 0.0 { 1.0 } else { delay });
            if let Some(actor) = game.entity_mut(token) {
                actor.delay = inverted;
            }
            game.schedule(token, 0.1, &init.clone());
            Ok(())
        });
        set_spawn(game, "target_lightramp", handler)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let targetname = game
                .entity(token)
                .map(|e| e.targetname.clone())
                .unwrap_or_default();
            if targetname.is_empty() {
                return game.remove(token);
            }
            let style = num(game, token, "style");
            if style < 32.0 {
                return Ok(());
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 2) != 0 {
                emit(
                    game,
                    "lightstyle",
                    &format!("{style}:{targetname}"),
                    Some(token),
                    [0.0, 0.0, 0.0],
                );
                return game.remove(token);
            }
            let pattern = if (spawnflags & 1) != 0 { "a" } else { "m" };
            emit(
                game,
                "lightstyle",
                &format!("{style}:{pattern}"),
                Some(token),
                [0.0, 0.0, 0.0],
            );
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("light_use".to_string());
            }
            Ok(())
        });
        set_spawn(game, "light", handler)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if num(game, token, "style") == 0.0 {
                set_num(game, token, "style", 10.0);
            }
            light_ambient(game, token, "ambience/buzz1.wav", 0.5, 3.0);
            Ok(())
        });
        set_spawn(game, "light_fluorospark", handler)?;
    }
    for classname in [
        "light_torch_small_walltorch",
        "light_flame_large_yellow",
        "light_flame_small_yellow",
        "light_flame_small_white",
    ] {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let classname = game.classname(token);
            let model = if classname == "light_torch_small_walltorch" {
                "progs/flame.mdl"
            } else {
                "progs/flame2.mdl"
            };
            if let Some(actor) = game.entity_mut(token) {
                actor.model = model.to_string();
            }
            game.precaches.model(model);
            if classname == "light_flame_large_yellow" {
                if let Some(actor) = game.entity_mut(token) {
                    actor.frame = 1;
                }
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 4) != 0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.angles = [180.0, 0.0, 0.0];
                }
            }
            game.precaches.sound("ambience/fire1.wav");
            light_ambient(game, token, "ambience/fire1.wav", 0.5, 3.0);
            make_static(game, token)
        });
        set_spawn(game, classname, handler)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/flame3.mdl".to_string();
            }
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            set_alpha(game, token, 0.6);
            let second = game.create("gas_flame", None, None);
            if let Some(actor) = game.entity_mut(second) {
                actor.model = "progs/flame3.mdl".to_string();
                actor.frame = 1;
            }
            game.set_origin(second, origin);
            set_alpha(game, second, 0.4);
            Ok(())
        });
        set_spawn(game, "light_flame_gas", handler)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            game.precaches.model("progs/candle.mdl");
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/candle.mdl".to_string();
            }
            make_static(game, token)
        });
        set_spawn(game, "light_candle", handler)?;
    }
    Ok(())
}

// ---- rope.ts: registerAddonRopes ----

fn rope_next(game: &Q1EntityServices, token: u64) -> Option<u64> {
    let text = text(game, token, "rope.chain");
    if text.is_empty() {
        return None;
    }
    text.parse::<u64>().ok().filter(|next| game.contains(*next))
}

fn rope_set_next(game: &mut Q1EntityServices, token: u64, next: Option<u64>) {
    match next {
        Some(next) => set_text(game, token, "rope.chain", &next.to_string()),
        None => {
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.remove("rope.chain");
            }
        }
    }
}

/// Register ropes (`registerAddonRopes`). The TS tick traces 2048 up/down
/// (`host.trace`); the crate host has no trace, so the up extent is the
/// stored `oldorigin` + 2048 and the down extent is `ground_at` (dropping
/// to the stored origin when the host fails closed). Segment models,
/// chain links, bounds, and frame math are exact.
pub fn register_addon_ropes(game: &mut Q1EntityServices, _program: &str) -> Result<(), String> {
    let tick = "mg3:rope:tick".to_string();
    {
        let tick_inner = tick.clone();
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            let oldorigin = vec_field(game, token, "oldorigin");
            let top = vadd(oldorigin, [0.0, 0.0, 2048.0]);
            let bottom = match game.host.ground_at(oldorigin) {
                Ok(ground) => ground,
                Err(_) => oldorigin,
            };
            // Down extent already equals `bottom`; length follows the TS math.
            let segments = (vlen(vsub(bottom, top)) / 32.0).floor() as i64;
            let models = if segments <= 0 {
                0usize
            } else {
                crate::q1_addon_kernels::rope_models(vlen(vsub(bottom, top)))
            };
            let mut count = game.entity(token).map(|e| e.count).unwrap_or(0.0) as i64;
            while (models as i64) < count {
                let first = rope_next(game, token);
                let following = first.and_then(|head| rope_next(game, head));
                if let Some(head) = first {
                    if game.classname(head) == "misc_rope_segment" {
                        game.remove(head)?;
                    }
                }
                rope_set_next(game, token, following);
                count -= 1;
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count as f64;
                }
            }
            while (models as i64) > count {
                let segment = game.create("misc_rope_segment", None, None);
                let skin = game.entity(token).map(|e| e.skin).unwrap_or(0);
                if let Some(actor) = game.entity_mut(segment) {
                    actor.model = "progs/ropex.mdl".to_string();
                    actor.frame = 3;
                    actor.skin = skin;
                    actor.solid = "none".to_string();
                    actor.damageable = false;
                    actor.movement = "none".to_string();
                }
                game.set_bounds(token, [-4.0, -4.0, 0.0], [4.0, 4.0, 128.0]);
                let next = rope_next(game, token);
                rope_set_next(game, segment, next);
                rope_set_next(game, token, Some(segment));
                count += 1;
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count as f64;
                }
            }
            let mut segment = rope_next(game, token);
            let mut position = bottom;
            let total = models as i64;
            let mut left = segments;
            for _index in 0..total {
                let Some(current) = segment else {
                    return Err("misc_rope lost its source segment chain".to_string());
                };
                game.set_origin(current, position);
                position = vadd(position, [0.0, 0.0, 128.0]);
                segment = rope_next(game, current);
                left -= 4;
            }
            game.set_origin(token, position);
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = left as i32;
            }
            game.set_bounds(
                token,
                [-4.0, -4.0, 0.0],
                [4.0, 4.0, 32.0 * (left as f64 + 1.0)],
            );
            frame_tick_add(game, token, &tick_inner);
            Ok(())
        }));
        game.named.register(&tick, handlers)?;
    }
    {
        let tick_inner = tick.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let skin = num(game, token, "skin") as i32;
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/ropex.mdl".to_string();
                actor.skin = skin;
                actor.count = 0.0;
                actor.solid = "none".to_string();
                actor.damageable = false;
                actor.movement = "none".to_string();
            }
            set_vec(game, token, "oldorigin", origin);
            game.set_bounds(token, [-4.0, -4.0, 0.0], [4.0, 4.0, 32.0]);
            frame_tick_add(game, token, &tick_inner);
            Ok(())
        });
        set_spawn(game, "misc_rope", handler)?;
    }
    Ok(())
}

// ---- field-triggers.ts: registerAddonFieldTriggers ----

/// Register field triggers (`registerAddonFieldTriggers`). The TS
/// `combat.canTakeDamage` read has no token equivalent; damage proceeds
/// for live actors and the host sink decides. `isMonster` reads
/// `monster_species`/classname, `in_shelter`/`fly_sound` ride actor fields
/// (`movement_flags` bit `32768`, `fly_sound` word).
pub fn register_addon_field_triggers(
    game: &mut Q1EntityServices,
    program: &str,
) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:field:");
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
            }
            game.cancel(token);
            Ok(())
        }));
        game.named.register(&format!("{prefix}hurt_on"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let hurt_on = format!("{prefix}hurt_on");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let state = num(game, token, "state");
            set_num(game, token, "state", 1.0 - state);
            Ok(())
        }));
        // `use` is set above; `touch` needs the same names. TS registers one
        // entry with both families; the crate registry merges via two
        // handler fields before the single `register` below.
        let use_handlers = handlers.use_.take();
        let mut combined = Q1CallbackHandlers::none();
        combined.use_ = use_handlers;
        let hurt_on_inner = hurt_on.clone();
        combined.touch = Some(Arc::new(move |game, token, other, _normal| {
            if num(game, token, "state") != 0.0 {
                return Ok(());
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 8) != 0 && !is_monster(game, other) {
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "none".to_string();
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(HURT_DAMAGE);
            game.damage(other, token, Some(token), damage, "trigger")?;
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(HURT_WAIT);
            game.schedule(token, wait, &hurt_on_inner.clone());
            Ok(())
        }));
        game.named.register(&format!("{prefix}hurt"), combined)?;
    }
    {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            init_trigger(game, token);
            if !game.is_live(token) {
                return Ok(());
            }
            set_text(game, token, "netname", "trigger_hurt");
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            if damage == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.damage = HURT_DAMAGE;
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = HURT_WAIT;
                }
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) != 0 {
                set_num(game, token, "state", 1.0);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some(format!("{pfx}hurt"));
                actor.use_ = Some(format!("{pfx}hurt"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_hurt", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        let prog_inner = prog.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let _ = &prog;
            let is_trigger = game
                .entity(token)
                .map(|e| e.solid == "trigger")
                .unwrap_or(false);
            if is_trigger {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "none".to_string();
                }
            } else {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "trigger".to_string();
                }
                game.force_retouch = 1;
            }
            Ok(())
        }));
        let use_handlers = handlers.use_.take();
        let mut combined = Q1CallbackHandlers::none();
        combined.use_ = use_handlers;
        combined.touch = Some(Arc::new(move |game, token, other, _normal| {
            let other_actor = match game.entity(other) {
                Some(actor) => actor,
                None => return Ok(()),
            };
            let other_velocity = other_actor.velocity;
            let other_ground = other_actor.ground;
            let other_classname = other_actor.classname.clone();
            let movedir = game
                .entity(token)
                .map(|e| e.movedir)
                .unwrap_or([0.0, 0.0, 0.0]);
            let mut speed = game.entity(token).map(|e| e.speed).unwrap_or(PUSH_SPEED);
            if speed == 0.0 {
                speed = PUSH_SPEED;
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            let delta = vscale(movedir, f(speed * 10.0));
            let velocity = if (spawnflags & 2) != 0 {
                vadd(other_velocity, vscale(delta, game.frame_seconds))
            } else {
                delta
            };
            let player = is_player(game, other);
            if &prog_inner != "mg3" && game.entities.iter().any(|e| e.classname == "horde_manager")
            {
                if let Some(actor) = game.entity_mut(other) {
                    actor.spawnflags =
                        f(f(actor.spawnflags) - (actor.spawnflags as i32 & 4) as f64);
                }
                if !player {
                    if other_classname == "item_artifact_invulnerability"
                        || other_classname == "item_artifact_super_damage"
                    {
                        if let Some(actor) = game.entity_mut(other) {
                            actor.velocity = velocity;
                        }
                    }
                    return Ok(());
                }
            }
            if health(game, other) > 0.0 || other_classname == "grenade" {
                let sheltered = match game.entity(other) {
                    Some(actor) if actor.monster_species.is_some() => {
                        (actor.movement_flags & 32768) != 0
                    }
                    _ => num(game, other, "in_shelter") != 0.0,
                };
                if sheltered {
                    return Ok(());
                }
                let jump = &prog_inner == "mg3" && (spawnflags & 16) != 0;
                if jump && other_ground.is_none() {
                    return Ok(());
                }
                let monster = is_monster(game, other);
                if let Some(actor) = game.entity_mut(other) {
                    actor.velocity = velocity;
                    if monster {
                        actor.ground = None;
                        actor.movement_flags &= !512;
                    } else if let Some(ground) = other_ground {
                        actor.ground = Some(ground);
                    }
                }
                if player {
                    let fly_sound = num(game, other, "fly_sound");
                    if fly_sound < game.time {
                        set_num(
                            game,
                            other,
                            "fly_sound",
                            f(game.time + if jump { 0.5 } else { 1.5 }),
                        );
                        let path = if jump {
                            "weapons/sgun1.wav"
                        } else if &prog_inner == "mg3" && (spawnflags & 8) != 0 {
                            "player/inh2o.wav"
                        } else {
                            "ambience/windfly.wav"
                        };
                        let origin = game
                            .entity(other)
                            .map(|e| e.origin)
                            .unwrap_or([0.0, 0.0, 0.0]);
                        emit(game, "sound", path, Some(other), origin);
                    }
                }
                let _ = player;
            }
            if (spawnflags & 1) != 0 {
                game.remove(token)?;
            }
            Ok(())
        }));
        game.named.register(&format!("{prefix}push"), combined)?;
    }
    {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if &prog == "mg3" {
                let angles = game
                    .entity(token)
                    .map(|e| e.angles)
                    .unwrap_or([0.0, 0.0, 0.0]);
                let direction = vec_field(game, token, "movedir");
                if vlen(angles) == 0.0 && vlen(direction) == 0.0 {
                    set_vec(game, token, "movedir", [1.0, 0.0, 0.0]);
                } else if vlen(direction) != 0.0 {
                    set_vec(game, token, "movedir", vnormalize(direction));
                }
            }
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            init_trigger(game, token);
            if !game.is_live(token) {
                return Ok(());
            }
            if &prog == "mg3" {
                let has_movedir = game
                    .entity(token)
                    .map(|e| e.fields.contains_key("movedir"))
                    .unwrap_or(false);
                if has_movedir {
                    let direction = vec_field(game, token, "movedir");
                    if let Some(actor) = game.entity_mut(token) {
                        actor.movedir = direction;
                    }
                }
            }
            set_text(game, token, "netname", "trigger_push");
            let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
            if speed == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.speed = PUSH_SPEED;
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some(format!("{pfx}push"));
                actor.use_ = Some(format!("{pfx}push"));
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 4) != 0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "none".to_string();
                }
            }
            Ok(())
        });
        set_spawn(game, "trigger_push", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
            if health(game, other) <= 0.0 && game.classname(other) != "grenade" {
                return Ok(());
            }
            let body_origin = game
                .entity(other)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let pos1 = game
                .entity(token)
                .map(|e| e.pos1)
                .unwrap_or([0.0, 0.0, 0.0]);
            let pos2 = game
                .entity(token)
                .map(|e| e.pos2)
                .unwrap_or([0.0, 0.0, 0.0]);
            let sheltered = vdot(vsub(body_origin, pos1), pos2) >= 0.0;
            // Monster/self path sets `movementFlags`; player path sets the
            // `in_shelter` word. Both ride the actor in this crate.
            if game
                .entity(other)
                .map(|e| e.monster_species.is_some())
                .unwrap_or(false)
            {
                if let Some(actor) = game.entity_mut(other) {
                    if sheltered {
                        actor.movement_flags |= 32768;
                    } else {
                        actor.movement_flags &= !32768;
                    }
                }
            } else {
                set_num(game, other, "in_shelter", if sheltered { 1.0 } else { 0.0 });
            }
            Ok(())
        }));
        game.named.register(&format!("{prefix}shelter"), handlers)?;
    }
    {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            init_trigger(game, token);
            if !game.is_live(token) {
                return Ok(());
            }
            let (min, max) = game
                .entity(token)
                .map(|e| (e.bounds_min, e.bounds_max))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let size = vsub(max, min);
            let pos1 = vadd(min, vscale(size, 0.5));
            if let Some(actor) = game.entity_mut(token) {
                actor.pos1 = pos1;
            }
            let mut pos2 = if size[0] < size[1] {
                if size[0] < size[2] {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 1.0]
                }
            } else if size[1] < size[2] {
                [0.0, 1.0, 0.0]
            } else {
                [0.0, 0.0, 1.0]
            };
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) != 0 {
                pos2 = vscale(pos2, -1.0);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.pos2 = pos2;
                actor.touch = Some(format!("{pfx}shelter"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_shelter_portal", handler)?;
    }
    Ok(())
}

// ---- effects.ts: registerAddonEffects ----

fn random_symmetric(game: &Q1EntityServices) -> f64 {
    f(game.host.random() * 2.0 - 1.0)
}

fn players_of(game: &Q1EntityServices) -> Vec<u64> {
    game.entities
        .iter()
        .filter(|e| game.host.is_player(e.token))
        .map(|e| e.token)
        .collect()
}

fn effect_sound(game: &Q1EntityServices, token: u64, path: &str) {
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", path, Some(token), origin);
}

/// Register addon effects (`registerAddonEffects`). Lightning damage uses a
/// point trace in TS; the crate host has no trace, so `trace.end` is the
/// target origin and damage applies directly.
pub fn register_addon_effects(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:fx:");
    {
        let mut handlers = Q1CallbackHandlers::none();
        let shake = format!("{prefix}shake");
        let shake_inner = shake.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let intermission = game
                .entity(token)
                .map(|e| e.text("intermission"))
                .unwrap_or_default();
            let _ = intermission;
            // `game.intermission` has no crate equivalent; shake runs when
            // the world token has no `intermission` field set.
            let end = num(game, token, "storednextthink");
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(SHAKE_WAIT);
            let start = f(end - wait);
            if game.time > end {
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                if (spawnflags & 1) == 0 {
                    let noise1 = text(game, token, "noise1");
                    if !noise1.is_empty() {
                        effect_sound(game, token, &noise1);
                    }
                }
                for player in players_of(game) {
                    emit(game, "view-roll", "0", Some(player), [0.0, 0.0, 0.0]);
                }
                return Ok(());
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(SHAKE_DAMAGE);
            let intensity = f(damage
                * if game.time < delay {
                    (game.time - start) / (wait / 3.0)
                } else {
                    1.0
                });
            for player in players_of(game) {
                let angles = [
                    f(game.host.random() * intensity),
                    f(random_symmetric(game) * intensity),
                    f(game.host.random() * intensity),
                ];
                emit(
                    game,
                    "punch-angle",
                    &format!("{} {} {}", angles[0], angles[1], angles[2]),
                    Some(player),
                    [0.0, 0.0, 0.0],
                );
            }
            game.schedule(token, 0.05, &shake_inner.clone());
            Ok(())
        }));
        let shake_use = shake.clone();
        let shake_use_inner = shake_use.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(SHAKE_WAIT);
            set_num(game, token, "storednextthink", f(game.time + wait));
            let delay = f(game.time + wait / 3.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.delay = delay;
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) == 0 {
                let noise = text(game, token, "noise");
                if !noise.is_empty() {
                    effect_sound(game, token, &noise);
                }
            }
            game.schedule(token, 0.05, &shake_use_inner.clone());
            Ok(())
        }));
        game.named.register(&shake, handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = SHAKE_WAIT;
                }
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            if damage == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.damage = SHAKE_DAMAGE;
                }
            }
            set_text(game, token, "noise", "misc/quake.wav");
            set_text(game, token, "noise1", "misc/quakeend.wav");
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}shake"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_screenshake", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let noise = text(game, token, "noise");
            if !noise.is_empty() {
                effect_sound(game, token, &noise);
            }
            Ok(())
        }));
        game.named.register(&format!("{prefix}sound"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let noise = text(game, token, "noise");
            if noise.is_empty() {
                return game.remove(token);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}sound"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_sound", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
            let target_name = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            let targets = game.find(&target_name);
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            let noise = text(game, token, "noise");
            let volume = num(game, token, "volume");
            let style = num(game, token, "style");
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            let color = crate::q1_addon_kernels::lightning_color(&prog == "mg3");
            let chosen = if (spawnflags & 1) != 0 && !targets.is_empty() {
                (targets.len() as f64 * game.host.random()).floor() as usize
            } else {
                usize::MAX
            };
            for (index, target) in targets.iter().enumerate() {
                if chosen != usize::MAX && chosen != index {
                    continue;
                }
                let reverse = (spawnflags & 2) != 0;
                let start = if reverse {
                    game.entity(*target)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0])
                } else {
                    game.entity(token)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0])
                };
                let end = if reverse {
                    game.entity(token)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0])
                } else {
                    game.entity(*target)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0])
                };
                if &prog != "mg3" || (spawnflags & 16) == 0 {
                    emit(
                        game,
                        "sound",
                        &format!("{noise}|{volume}|1"),
                        Some(*target),
                        end,
                    );
                }
                let lightning_style = if style == 1.0 {
                    1
                } else if style == 2.0 {
                    2
                } else {
                    3
                };
                emit(
                    game,
                    "lightning",
                    &format!("{lightning_style}|{}|{}|{}", start[0], start[1], start[2]),
                    Some(*target),
                    end,
                );
                if damage != 0.0 {
                    // `damageLightning` trace offsets collapse to the target:
                    // emit the particle burst and damage the target directly.
                    let count = crate::q1_addon_kernels::lightning_count(damage as i64);
                    emit(
                        game,
                        "particles",
                        &format!("{color}|{count}"),
                        Some(*target),
                        end,
                    );
                    game.damage(*target, token, Some(token), damage, "trigger_lightning")?;
                }
                let target_target = game
                    .entity(*target)
                    .map(|e| e.target.clone())
                    .unwrap_or_default();
                if (spawnflags & 4) != 0 || target_target.is_empty() {
                    continue;
                }
                game.use_targets(*target, activator)?;
                if (spawnflags & 8) == 0 && game.is_live(*target) {
                    let delay = game.entity(*target).map(|e| e.delay).unwrap_or(0.0);
                    if let Some(actor) = game.entity_mut(*target) {
                        actor.delay = f(delay + 0.2);
                    }
                    game.use_targets(*target, activator)?;
                    if let Some(actor) = game.entity_mut(*target) {
                        actor.delay = delay;
                    }
                }
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}lightning"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let noise = text(game, token, "noise");
            if noise.is_empty() {
                set_text(game, token, "noise", "misc/power.wav");
            }
            if num(game, token, "volume") == 0.0 {
                set_num(game, token, "volume", 1.0);
            }
            if &pfx == "mg3:fx:" {
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                if (spawnflags & 16) != 0 {
                    set_num(game, token, "volume", 0.0);
                }
            }
            // Correct the mg3 flag check: prefix carries the program.
            if pfx.starts_with("mg3:") {
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                if (spawnflags & 16) != 0 {
                    set_num(game, token, "volume", 0.0);
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}lightning"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_lightning", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let fade_targets = format!("{prefix}fade_targets");
        let fade_targets_inner = fade_targets.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let target = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            let targets = game.find(&target);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(1.0);
            let frame_seconds = game.frame_seconds;
            let activated = game.entity(token).map(|e| e.activated).unwrap_or(false);
            let mut count = 0i32;
            if !activated {
                for target in &targets {
                    set_alpha(game, *target, 1.0);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.activated = true;
                }
            }
            for target in &targets {
                if health(game, *target) <= 0.0 {
                    let alpha = num(game, *target, "alpha");
                    if alpha > 0.0 {
                        set_alpha(game, *target, f(alpha - frame_seconds / delay));
                        count += 1;
                    } else {
                        game.remove(*target)?;
                    }
                }
            }
            if count > 0 {
                let interval = frame_interval(game);
                game.schedule(token, interval, &fade_targets_inner.clone());
            } else {
                game.remove(token)?;
            }
            Ok(())
        }));
        game.named.register(&fade_targets, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let fade_targets = format!("{prefix}fade_targets");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let target = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(1.0);
            let manager = game.create("fade_manager", None, None);
            if let Some(actor) = game.entity_mut(manager) {
                actor.target = target;
                actor.delay = delay;
            }
            let interval = frame_interval(game);
            game.schedule(manager, interval, &fade_targets.clone());
            Ok(())
        }));
        game.named.register(&format!("{prefix}fade"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 1.0;
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}fade"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_fade", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let target = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            let targets = game.find(&target);
            for target in targets {
                let frozen = num(game, target, "is_frozen") == 1.0;
                if !frozen {
                    let next_think = game.entity(target).map(|e| e.next_think).unwrap_or(-1.0);
                    let think = game.entity(target).map(|e| e.think.clone()).unwrap_or(None);
                    let damageable = game.entity(target).map(|e| e.damageable).unwrap_or(false);
                    set_num(game, target, "storednextthink", next_think);
                    set_text(
                        game,
                        target,
                        "addon.storedthink",
                        think.as_deref().unwrap_or(""),
                    );
                    set_num(
                        game,
                        target,
                        "addon.frozenDamageable",
                        if damageable { 1.0 } else { 0.0 },
                    );
                    if let Some(actor) = game.entity_mut(target) {
                        actor.damageable = false;
                        actor.think = Some("SUB_Null".to_string());
                    }
                    game.cancel(target);
                    set_num(game, target, "is_frozen", 1.0);
                } else {
                    let name = text(game, target, "addon.storedthink");
                    let due = num(game, target, "storednextthink");
                    if name.is_empty() {
                        if let Some(actor) = game.entity_mut(target) {
                            actor.think = None;
                        }
                    } else {
                        if let Some(actor) = game.entity_mut(target) {
                            actor.think = Some(name.clone());
                        }
                    }
                    if !name.is_empty() && due >= 0.0 {
                        game.schedule(target, f(due - game.time), &name.clone());
                    }
                    set_num(game, target, "storednextthink", -1.0);
                    set_num(game, target, "is_frozen", 0.0);
                    let damageable = num(game, target, "addon.frozenDamageable") != 0.0;
                    if let Some(actor) = game.entity_mut(target) {
                        actor.damageable = damageable;
                    }
                }
            }
            Ok(())
        }));
        game.named.register(&format!("{prefix}freeze"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}freeze"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_freeze", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let embers = format!("{prefix}embers");
        let embers_inner = embers.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let velocity = game
                .entity(token)
                .map(|e| e.velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            let size = vec_field(game, token, "size");
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let up = f(game.host.random() * 2.0 + 2.0);
            let direction = [
                f(random_symmetric(game) * velocity[0]),
                f(random_symmetric(game) * velocity[1]),
                f(up * velocity[2]),
            ];
            let particle_origin = [
                f(origin[0] + size[0] * random_symmetric(game)),
                f(origin[1] + size[1] * random_symmetric(game)),
                origin[2],
            ];
            emit(
                game,
                "particles",
                &format!("234|2|{}|{}|{}", direction[0], direction[1], direction[2]),
                None,
                particle_origin,
            );
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.05);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.1);
            game.schedule(
                token,
                f(wait + delay * game.host.random()),
                &embers_inner.clone(),
            );
            Ok(())
        }));
        game.named.register(&embers, handlers)?;
    }
    for classname in ["particle_embers", "particle_embers_tall"] {
        let embers = format!("{prefix}embers");
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let tall = classname == "particle_embers_tall";
            if vlen(vec_field(game, token, "size")) == 0.0 {
                set_vec(
                    game,
                    token,
                    "size",
                    if tall {
                        [40.0, 40.0, 0.0]
                    } else {
                        [128.0, 128.0, 0.0]
                    },
                );
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.05;
                }
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 0.1;
                }
            }
            let velocity = game
                .entity(token)
                .map(|e| e.velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            if vlen(velocity) == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.velocity = [1.0, 1.0, if tall { 2.0 } else { 1.0 }];
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.05);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.1);
            game.schedule(token, f(wait + delay * game.host.random()), &embers.clone());
            Ok(())
        });
        set_spawn(game, classname, handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let prog = program.clone();
        let tele = format!("{prefix}tele");
        let tele_inner = tele.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let direction = vnormalize([
                f(random_symmetric(game) * 10.0),
                f(random_symmetric(game) * 10.0),
                f(random_symmetric(game) * 5.0),
            ]);
            let distance = if &prog == "mg3" {
                num(game, token, "distance")
            } else {
                64.0
            };
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            // TS direction: `vscale(direction, distance * -0.125)`.
            let drift = vscale(direction, f(distance * -0.125));
            emit(
                game,
                "particles",
                &format!("3|3|{}|{}|{}", drift[0], drift[1], drift[2]),
                None,
                vadd(origin, vscale(direction, distance)),
            );
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.1);
            game.schedule(
                token,
                f(wait + delay * game.host.random()),
                &tele_inner.clone(),
            );
            Ok(())
        }));
        game.named.register(&tele, handlers)?;
    }
    {
        let tele = format!("{prefix}tele");
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 0.1;
                }
            }
            if num(game, token, "distance") == 0.0 {
                set_num(game, token, "distance", 64.0);
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.1);
            game.schedule(token, f(wait + delay * game.host.random()), &tele.clone());
            Ok(())
        });
        set_spawn(game, "particle_tele", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let fountain = format!("{prefix}fountain");
        let fountain_inner = fountain.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let velocity = game
                .entity(token)
                .map(|e| e.velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let direction = [
                f(random_symmetric(game) * velocity[0]),
                f(random_symmetric(game) * velocity[1]),
                velocity[2],
            ];
            emit(
                game,
                "particles",
                &format!("13|2|{}|{}|{}", direction[0], direction[1], direction[2]),
                None,
                origin,
            );
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.05);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.1);
            game.schedule(
                token,
                f(wait + delay * game.host.random()),
                &fountain_inner.clone(),
            );
            Ok(())
        }));
        let fountain_use = fountain.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            game.schedule(token, 0.1, &fountain_use.clone());
            Ok(())
        }));
        game.named.register(&fountain, handlers)?;
    }
    {
        let fountain = format!("{prefix}fountain");
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.05;
                }
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 0.1;
                }
            }
            let velocity = game
                .entity(token)
                .map(|e| e.velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            if vlen(velocity) == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.velocity = [1.0, 1.0, 6.0];
                }
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) != 0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(fountain.clone());
                }
                return Ok(());
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.05);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.1);
            game.schedule(
                token,
                f(wait + delay * game.host.random()),
                &fountain.clone(),
            );
            Ok(())
        });
        set_spawn(game, "particle_tele_fountain", handler)?;
    }
    Ok(())
}

// ---- effects.ts: registerAddonFog ----

fn fog_info(game: &mut Q1EntityServices, token: u64, field: &str) -> Option<u64> {
    let name = text(game, token, field);
    if name.is_empty() {
        return None;
    }
    let found = game.find(&name);
    let source = found.first().copied()?;
    if game.classname(source) == "info_fog" {
        Some(source)
    } else {
        None
    }
}

fn fog_set(game: &mut Q1EntityServices, player: u64, density: f64, color: [f64; 3], duration: f64) {
    set_num(game, player, "fog_density", density);
    set_num(game, player, "fog_color_x", color[0]);
    set_num(game, player, "fog_color_y", color[1]);
    set_num(game, player, "fog_color_z", color[2]);
    emit(
        game,
        "fog",
        &format!(
            "{density}|{}|{}|{}|{duration}",
            color[0], color[1], color[2]
        ),
        Some(player),
        [0.0, 0.0, 0.0],
    );
}

fn fog_push(game: &mut Q1EntityServices, token: u64, player: u64, duration: f64) -> bool {
    let Some(source) = fog_info(game, token, "fog_info_entity") else {
        return false;
    };
    let density = num(game, source, "fog_density");
    let color = vec_field(game, source, "fog_color");
    let spawnflags = game
        .entity(source)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    if density != 0.0 || vlen(color) != 0.0 || (spawnflags & 1) != 0 {
        fog_set(game, player, density, color, duration);
    }
    true
}

fn fog_activate(game: &mut Q1EntityServices, token: u64, player: Option<u64>) {
    let Some(player) = player else {
        return;
    };
    if !is_player(game, player) {
        return;
    }
    let previous = text(game, player, "fog.active")
        .parse::<u64>()
        .ok()
        .unwrap_or(0);
    if previous != 0 && previous == token {
        return;
    }
    if let Some(actor) = game.entity_mut(player) {
        actor
            .fields
            .insert("fog.active".to_string(), token.to_string());
    }
    let delay = game
        .entity(token)
        .map(|e| e.delay)
        .unwrap_or(FOG_TRIGGER_DELAY);
    fog_push(game, token, player, delay);
}

/// Register fog (`registerAddonFog`, second export of `effects.ts`).
/// Player fog words ride actor fields (`fog_density`/`fog_color_*`/
/// `fog.active` token).
pub fn register_addon_fog(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:fog:");
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
            fog_activate(game, token, Some(other));
            Ok(())
        }));
        let touch_handlers = handlers.touch.take();
        let mut combined = Q1CallbackHandlers::none();
        combined.touch = touch_handlers;
        combined.use_ = Some(Arc::new(move |game, token, other, _activator| {
            fog_activate(game, token, other);
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}activate"), combined)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if num(game, token, "fog_density") == 0.0 {
                set_num(game, token, "fog_density", FOG_DEFAULT_DENSITY);
            } else {
                let color = vec_field(game, token, "fog_color");
                if color[0] > 1.0 || color[1] > 1.0 || color[2] > 1.0 {
                    set_vec(game, token, "fog_color", vscale(color, f(1.0 / 255.0)));
                }
            }
            Ok(())
        });
        set_spawn(game, "info_fog", handler)?;
    }
    {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if game.coop || game.deathmatch != 0 {
                return game.remove(token);
            }
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = FOG_TRIGGER_DELAY;
                }
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}activate"));
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) == 0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(format!("{pfx}activate"));
                }
            }
            Ok(())
        });
        set_spawn(game, "trigger_fog", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(move |game, token, player, _normal| {
            if !is_player(game, player) {
                return Ok(());
            }
            let (min, max, origin) = game
                .entity(token)
                .map(|e| (e.bounds_min, e.bounds_max, e.origin))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let _ = origin;
            let body_origin = game
                .entity(player)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let size = vsub(max, min);
            let position = vsub(body_origin, min);
            let axis = num(game, token, "style") as i32;
            let axis_size = if axis == 0 {
                size[0]
            } else if axis == 1 {
                size[1]
            } else {
                size[2]
            };
            let axis_pos = if axis == 0 {
                position[0]
            } else if axis == 1 {
                position[1]
            } else {
                position[2]
            };
            let tween = crate::q1_addon_kernels::fog_tween(axis_pos, axis_size);
            let first = fog_info(game, token, "fog_info_entity");
            let second = game
                .entity(token)
                .map(|e| e.text("target"))
                .unwrap_or_default();
            let second_source = if second.is_empty() {
                None
            } else {
                game.find(&second)
                    .first()
                    .copied()
                    .filter(|source| game.classname(*source) == "info_fog")
            };
            let first_density = first
                .map(|source| num(game, source, "fog_density"))
                .unwrap_or(0.0);
            let second_density = second_source
                .map(|source| num(game, source, "fog_density"))
                .unwrap_or(0.0);
            let density = f((1.0 - tween) * first_density + tween * second_density);
            let first_color = first
                .map(|source| vec_field(game, source, "fog_color"))
                .unwrap_or([0.0, 0.0, 0.0]);
            let second_color = second_source
                .map(|source| vec_field(game, source, "fog_color"))
                .unwrap_or([0.0, 0.0, 0.0]);
            let color = vadd(
                vscale(first_color, f(1.0 - tween)),
                vscale(second_color, tween),
            );
            fog_set(game, player, density, color, 0.0);
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}transition"), handlers)?;
    }
    {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if game.coop || game.deathmatch != 0 {
                return game.remove(token);
            }
            let axis = num(game, token, "style") as i32;
            if axis != 0 && axis != 1 && axis != 2 {
                return Err("Invalid style for trigger_fog_transition".to_string());
            }
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some(format!("{pfx}transition"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_fog_transition", handler)?;
    }
    Ok(())
}

// ---- brushes.ts: registerAddonBrushes ----

fn brush_push(game: &mut Q1EntityServices, token: u64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "bsp".to_string();
        actor.movement = "push".to_string();
    }
}

fn bob_position(game: &mut Q1EntityServices, token: u64, angle: f64) -> [f64; 3] {
    // TS `entity.count` is the typed field the spawn seeds with
    // `360 * delay`; the fields word would restart the phase at zero.
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
    let next = f(f(count + angle) % 360.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.count = next;
    }
    let radians = next * (std::f64::consts::PI * 2.0 / 360.0);
    let dest = vec_field(game, token, "dest");
    let dest2 = vec_field(game, token, "dest2");
    let sin = f(radians.sin());
    let cos = f(radians.cos());
    vadd(vscale(dest, sin), vscale(dest2, cos))
}

fn mod_angle(value: f64) -> f64 {
    if value > 360.0 {
        f(value - ((value - 360.0) / 360.0).ceil() * 360.0)
    } else if value < 0.0 {
        f(value + (-value / 360.0).ceil() * 360.0)
    } else {
        value
    }
}

fn rotate_by(game: &mut Q1EntityServices, token: u64, scale: f64) {
    let angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    let angular = game
        .entity(token)
        .map(|e| e.angular_velocity)
        .unwrap_or([0.0, 0.0, 0.0]);
    let delta = f(game.frame_seconds * scale);
    let next = vadd(angles, vscale(angular, delta));
    // Faithful ModAngles: negative-z adjustment is skipped (source bug).
    let fixed = [
        mod_angle(next[0]),
        mod_angle(next[1]),
        if next[2] > 360.0 {
            mod_angle(next[2])
        } else {
            next[2]
        },
    ];
    if let Some(actor) = game.entity_mut(token) {
        actor.angles = fixed;
    }
}

/// Register brushes (`registerAddonBrushes`). `game.link` has no crate
/// equivalent (actors are always linked); `setHealth` writes the `health`
/// field + `max_health`; `distance`/`dest`/`pos2`/`avelocity` ride actor
/// fields/vectors.
pub fn register_addon_brushes(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:brush:");
    {
        let mut handlers = Q1CallbackHandlers::none();
        let bob_tick = format!("{prefix}bob_tick");
        let bob_tick_inner = bob_tick.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let angular = game
                .entity(token)
                .map(|e| e.angular_velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            let position = bob_position(game, token, f(angular[0] * game.frame_seconds));
            game.set_origin(token, position);
            frame_tick_add(game, token, &bob_tick_inner.clone());
            Ok(())
        }));
        game.named.register(&bob_tick, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let bob_think = format!("{prefix}bob_think");
        let bob_think_inner = bob_think.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let angular = game
                .entity(token)
                .map(|e| e.angular_velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            let position = bob_position(game, token, f(angular[0] * 0.05));
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = vscale(vsub(position, origin), 20.0);
            }
            let ltime = num(game, token, "ltime");
            game.schedule_at(token, f(ltime + 0.05), &bob_think_inner.clone());
            Ok(())
        }));
        game.named.register(&bob_think, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let bob_tick = format!("{prefix}bob_tick");
        let bob_think = format!("{prefix}bob_think");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let solid = game
                .entity(token)
                .map(|e| e.solid != "none")
                .unwrap_or(false);
            let activated = game.entity(token).map(|e| e.activated).unwrap_or(false);
            if activated {
                if solid {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.velocity = [0.0, 0.0, 0.0];
                    }
                    game.cancel(token);
                } else {
                    frame_tick_remove(game, token);
                }
            } else if solid {
                let handler = game.named.action_handler(&bob_think.clone())?;
                handler(game, token)?;
            } else {
                frame_tick_add(game, token, &bob_tick.clone());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.activated = !activated;
            }
            Ok(())
        }));
        game.named.register(&format!("{prefix}bob_use"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.blocked = Some(Arc::new(move |game, token, other| {
            let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if attack_finished > game.time {
                return Ok(());
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(1.0);
            game.damage(other, token, Some(token), damage, "func_bob")?;
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = f(now + BOB_BLOCKED_COOLDOWN);
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}bob_blocked"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if vlen(vec_field(game, token, "dest")) == 0.0 {
                set_vec(game, token, "dest", [0.0, 0.0, BOB_DEST_Z]);
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = BOB_WAIT;
                }
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            if damage == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.damage = 1.0;
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(BOB_WAIT);
            if let Some(actor) = game.entity_mut(token) {
                actor.angular_velocity = [f(360.0 / wait), 0.0, 0.0];
                actor.count = f(360.0 * actor.delay);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}bob_use"));
                actor.blocked = Some(format!("{pfx}bob_blocked"));
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            let is_none_solid = (spawnflags & 1) != 0;
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = if is_none_solid {
                    "none".to_string()
                } else {
                    "bsp".to_string()
                };
                actor.movement = if is_none_solid {
                    "none".to_string()
                } else {
                    "push".to_string()
                };
            }
            if (spawnflags & 2) != 0 {
                let handler = game.named.use_handler(&format!("{pfx}bob_use"))?;
                handler(game, token, None, None)?;
            }
            Ok(())
        });
        set_spawn(game, "func_bob", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let toss_think = format!("{prefix}toss_think");
        let toss_think_inner = toss_think.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let velocity = game
                .entity(token)
                .map(|e| e.velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            if vlen(velocity) < 0.01 {
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                let oldorigin = vec_field(game, token, "oldorigin");
                let origin = game
                    .entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                if (spawnflags & 2) != 0
                    && ((spawnflags & 8) == 0 || vlen(vsub(oldorigin, origin)) > 64.0)
                {
                    return game.remove(token);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.velocity = [0.0, 0.0, 0.0];
                }
                brush_push(game, token);
                return Ok(());
            }
            game.schedule(token, 0.5, &toss_think_inner.clone());
            Ok(())
        }));
        game.named.register(&toss_think, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let toss_think = format!("{prefix}toss_think");
        handlers.action = Some(Arc::new(move |game, token| {
            let (min, movedir) = game
                .entity(token)
                .map(|e| (e.bounds_min, e.movedir))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bbox".to_string();
                actor.movement = if (spawnflags & 4) != 0 {
                    "toss".to_string()
                } else {
                    "bounce".to_string()
                };
                actor.velocity = movedir;
            }
            game.set_bounds(
                token,
                vadd(min, [4.0, 4.0, 0.0]),
                game.entity(token)
                    .map(|e| e.bounds_max)
                    .unwrap_or([0.0, 0.0, 0.0]),
            );
            let noise = text(game, token, "noise");
            if !noise.is_empty() {
                effect_sound(game, token, &noise);
            }
            game.schedule(token, 0.25, &toss_think.clone());
            Ok(())
        }));
        game.named.register(&format!("{prefix}toss"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let toss = format!("{prefix}toss");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = None;
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay != 0.0 {
                let ltime = num(game, token, "ltime");
                game.schedule_at(token, f(ltime + delay), &toss.clone());
            } else {
                let handler = game.named.action_handler(&toss.clone())?;
                handler(game, token)?;
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}toss_use"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            let (min, max) = game
                .entity(token)
                .map(|e| (e.bounds_min, e.bounds_max))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let position = vscale(vadd(min, max), 0.5);
            let targetname = game
                .entity(token)
                .map(|e| e.targetname.clone())
                .unwrap_or_default();
            let mut nearest = TOSS_CASCADE_CAP;
            let candidates: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| e.text("netname") == "_toss_origin" && e.targetname == targetname)
                .map(|e| e.token)
                .collect();
            for other in candidates {
                let (other_min, other_max, other_speed) = game
                    .entity(other)
                    .map(|e| (e.bounds_min, e.bounds_max, e.speed))
                    .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0));
                let other_center = vscale(vadd(other_min, other_max), 0.5);
                let candidate = f(vlen(vsub(position, other_center)) / other_speed);
                if candidate < nearest {
                    nearest = candidate;
                }
            }
            if nearest < TOSS_CASCADE_CAP {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = nearest;
                }
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}toss_cascade"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            brush_push(game, token);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            set_vec(game, token, "oldorigin", origin);
            let movedir_field = vec_field(game, token, "movedir");
            let mut movedir = if vlen(movedir_field) == 0.0 {
                [0.0, 0.0, TOSS_MOVEDIR_Z]
            } else {
                movedir_field
            };
            let variance = vec_field(game, token, "dest");
            if vlen(variance) != 0.0 {
                movedir = vadd(
                    movedir,
                    [
                        f((game.host.random() * 2.0 - 1.0) * variance[0]),
                        f((game.host.random() * 2.0 - 1.0) * variance[1]),
                        f((game.host.random() * 2.0 - 1.0) * variance[2]),
                    ],
                );
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = movedir;
                actor.use_ = Some(format!("{pfx}toss_use"));
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) != 0 {
                set_text(game, token, "netname", "_toss_origin");
                let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
                if speed == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.speed = TOSS_SPEED;
                    }
                }
                return Ok(());
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                let ltime = num(game, token, "ltime");
                game.schedule_at(token, f(ltime + 0.2), &format!("{pfx}toss_cascade"));
            }
            Ok(())
        });
        set_spawn(game, "func_toss", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = None;
                actor.solid = "none".to_string();
                actor.movement = "toss".to_string();
                actor.velocity = actor.movedir;
            }
            Ok(())
        }));
        game.named.register(&format!("{prefix}shatter"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            brush_push(game, token);
            let (origin, min, max) = game
                .entity(token)
                .map(|e| (e.origin, e.bounds_min, e.bounds_max))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let pos1 = vadd(origin, vscale(vadd(min, max), 0.5));
            if let Some(actor) = game.entity_mut(token) {
                actor.pos1 = pos1;
            }
            let mut pos2 = vec_field(game, token, "pos2");
            if vlen(pos2) == 0.0 {
                pos2 = vsub(origin, [0.0, 0.0, 100.0]);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.pos2 = pos2;
            }
            let difference = vsub(pos1, pos2);
            let distance = vlen(difference);
            let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
            let speed_base = if speed == 0.0 { TOSS_SPEED } else { speed };
            let scaled = f(f(speed_base * 10000.0) / f(distance * distance));
            if let Some(actor) = game.entity_mut(token) {
                actor.speed = scaled;
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 10.0;
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(10.0);
            let movedir = vadd(
                vscale(vnormalize(difference), scaled),
                [
                    f((game.host.random() * 2.0 - 1.0) * wait),
                    f((game.host.random() * 2.0 - 1.0) * wait),
                    f((game.host.random() * 2.0 - 1.0) * wait),
                ],
            );
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = movedir;
                actor.use_ = Some(format!("{pfx}shatter"));
            }
            Ok(())
        });
        set_spawn(game, "func_shatter", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let debris_fade = format!("{prefix}debris_fade");
        let debris_fade_inner = debris_fade.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.1);
            let alpha = num(game, token, "alpha");
            let next = f(alpha - f(f(1.0 / wait) * game.frame_seconds));
            set_alpha(game, token, next);
            if next < 0.0 {
                set_alpha(game, token, 1.0);
                let oldorigin = vec_field(game, token, "oldorigin");
                game.set_origin(token, oldorigin);
                let debris_velocity = [
                    f((game.host.random() * 2.0 - 1.0) * 8.0),
                    f((game.host.random() * 2.0 - 1.0) * 8.0),
                    0.0,
                ];
                if let Some(actor) = game.entity_mut(token) {
                    actor.movement = "toss".to_string();
                    actor.velocity = debris_velocity;
                }
                let delay = game.entity(token).map(|e| e.delay).unwrap_or(1.5);
                game.schedule(token, delay, &debris_fade_inner.clone());
            } else {
                game.schedule(token, 0.01, &debris_fade_inner.clone());
            }
            Ok(())
        }));
        game.named.register(&debris_fade, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let debris_fade = format!("{prefix}debris_fade");
        handlers.action = Some(Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = None;
                actor.solid = "none".to_string();
                actor.movement = "toss".to_string();
            }
            set_alpha(game, token, 1.0);
            let velocity = game
                .entity(token)
                .map(|e| e.velocity)
                .unwrap_or([0.0, 0.0, 0.0]);
            let wake_velocity = [
                f((game.host.random() * 2.0 - 1.0) * 8.0),
                f((game.host.random() * 2.0 - 1.0) * 8.0),
                velocity[2],
            ];
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = wake_velocity;
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(1.5);
            game.schedule(token, delay, &debris_fade.clone());
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}debris_wake"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let debris_wake = format!("{prefix}debris_wake");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let ltime = num(game, token, "ltime");
            game.schedule_at(token, f(ltime + game.host.random()), &debris_wake.clone());
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}debris_wait"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            brush_push(game, token);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            set_vec(game, token, "oldorigin", origin);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 1.5;
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.1;
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = [0.0, 0.0, TOSS_MOVEDIR_Z];
                actor.use_ = Some(format!("{pfx}debris_wait"));
            }
            set_alpha(game, token, 1.0);
            Ok(())
        });
        set_spawn(game, "func_debris", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            let (min, max) = game
                .entity(token)
                .map(|e| (e.bounds_min, e.bounds_max))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            let position = vscale(vadd(min, max), 0.5);
            if let Some(actor) = game.entity_mut(token) {
                actor.model = String::new();
            }
            game.set_origin(token, position);
            game.radius_damage(token, Some(token), 160.0, None, "func_explode")?;
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(game, "sound", "weapons/r_exp3.wav", Some(token), origin);
            emit(game, "effect", "explosion", Some(token), position);
            let activator = game.entity(token).and_then(|e| e.activator);
            game.use_targets(token, activator)?;
            game.remove(token)
        }));
        game.named.register(&format!("{prefix}explode"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let explode = format!("{prefix}explode");
        handlers.die = Some(Arc::new(move |game, token, attacker| {
            if let Some(actor) = game.entity_mut(token) {
                actor.damageable = false;
                actor.activator = attacker;
            }
            let ltime = num(game, token, "ltime");
            game.schedule_at(token, f(ltime + 0.15), &explode.clone());
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}explode_die"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            brush_push(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.angles = [0.0, 0.0, 0.0];
            }
            set_num(game, token, "health", 20.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.max_health = 20.0;
                actor.damageable = true;
                actor.aimed_damage = true;
                actor.die = Some(format!("{pfx}explode_die"));
            }
            Ok(())
        });
        set_spawn(game, "func_explode", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.activated = !actor.activated;
                actor.attack_finished = 0.0;
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}hurt_use"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
            let activated = game.entity(token).map(|e| e.activated).unwrap_or(false);
            if !activated {
                return Ok(());
            }
            let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if attack_finished > game.time {
                return Ok(());
            }
            if health(game, other) <= 0.0 {
                return Ok(());
            }
            if !is_player(game, other) && !is_monster(game, other) {
                return Ok(());
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(10.0);
            let world = game.world_token.unwrap_or(token);
            game.damage(other, token, Some(world), damage, "func_hurt")?;
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.2);
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = f(now + wait);
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}hurt_touch"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            brush_push(game, token);
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            if damage == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.damage = 10.0;
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.2;
                }
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if let Some(actor) = game.entity_mut(token) {
                actor.activated = (spawnflags & 1) != 0;
                actor.use_ = Some(format!("{pfx}hurt_use"));
                actor.touch = Some(format!("{pfx}hurt_touch"));
            }
            Ok(())
        });
        set_spawn(game, "func_hurt", handler)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("func_wall_use".to_string());
            }
            brush_push(game, token);
            Ok(())
        });
        set_spawn(game, "func_fade", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let model_loop = format!("{prefix}model_loop");
        let model_loop_inner = model_loop.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let cnt = num(game, token, "cnt") as i32;
            let count = game.entity(token).map(|e| e.count as i32).unwrap_or(0);
            if let Some(actor) = game.entity_mut(token) {
                actor.frame += 1;
                if actor.frame == cnt {
                    actor.frame = count;
                }
            }
            game.schedule(token, 0.1, &model_loop_inner.clone());
            Ok(())
        }));
        game.named.register(&model_loop, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let model_once = format!("{prefix}model_once");
        let model_once_inner = model_once.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let cnt = num(game, token, "cnt") as i32;
            let frame = match game.entity_mut(token) {
                Some(actor) => {
                    actor.frame += 1;
                    actor.frame
                }
                None => return Ok(()),
            };
            if frame < cnt {
                game.schedule(token, 0.1, &model_once_inner.clone());
            }
            Ok(())
        }));
        game.named.register(&model_once, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let model_once = format!("{prefix}model_once");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = actor.count as i32;
            }
            game.schedule(token, 0.1, &model_once.clone());
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}model_use_once"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let model_loop = format!("{prefix}model_loop");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if let Some(actor) = game.entity_mut(token) {
                actor.spawnflags =
                    f(f(actor.spawnflags) + if (spawnflags & 4) != 0 { -4.0 } else { 4.0 });
            }
            let after = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (after & 4) == 0 {
                let handler = game.named.action_handler(&model_loop.clone())?;
                handler(game, token)?;
            } else {
                game.cancel(token);
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}model_use_loop"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let model = game
                .entity(token)
                .map(|e| e.model.clone())
                .unwrap_or_default();
            if model.is_empty() {
                return Err("misc_model requires a model".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = actor.number("frame") as i32;
                actor.solid = "none".to_string();
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags).unwrap_or(0.0) as i32;
            if spawnflags == 0 {
                return Ok(());
            }
            let cnt = num(game, token, "cnt") as i32;
            let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
            let targetname = game
                .entity(token)
                .map(|e| e.targetname.clone())
                .unwrap_or_default();
            if cnt < frame || targetname.is_empty() {
                return Err("misc_model requires a valid frame range and targetname".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.count = actor.frame as f64;
            }
            if (spawnflags & 2) != 0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}model_use_once"));
                }
            } else if (spawnflags & 5) != 0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}model_use_loop"));
                    actor.spawnflags = ((actor.spawnflags as i32) ^ 4) as f64;
                }
                let handler = game.named.use_handler(&format!("{pfx}model_use_loop"))?;
                handler(game, token, None, None)?;
            }
            Ok(())
        });
        set_spawn(game, "misc_model", handler)?;
    }
    {
        let handler: crate::q1_entity_services::Q1SpawnFn =
            Arc::new(move |game, token| game.remove(token));
        set_spawn(game, "info_rotate_axis", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let rotate_tick = format!("{prefix}rotate_tick");
        let rotate_tick_inner = rotate_tick.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            rotate_by(game, token, 1.0);
            frame_tick_add(game, token, &rotate_tick_inner.clone());
            Ok(())
        }));
        game.named.register(&rotate_tick, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let rotate_tick = format!("{prefix}rotate_tick");
        let rotate_tween = format!("{prefix}rotate_tween");
        handlers.action = Some(Arc::new(move |game, token| {
            // TS `entity.speed` is typed (spawn seeds it to 1 when on).
            let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
            let distance = num(game, token, "distance");
            let next = f(speed + f(distance * game.frame_seconds)).clamp(0.0, 1.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.speed = next;
            }
            if next == 0.0 {
                set_num(game, token, "rotate.state", 0.0);
                frame_tick_remove(game, token);
            } else if next == 1.0 {
                set_num(game, token, "rotate.state", 2.0);
                // TS rewrites the frame-tick name to `rotate_tick`; the
                // `step_time` phase also needs the think re-armed.
                frame_tick_add(game, token, &rotate_tick.clone());
                rotate_by(game, token, 1.0);
            } else {
                rotate_by(game, token, next);
                // TS frame ticks persist in the context list; re-arm the
                // one-shot `step_time` think so the tween keeps running.
                frame_tick_add(game, token, &rotate_tween.clone());
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}rotate_tween"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let rotate_tick = format!("{prefix}rotate_tick");
        let rotate_tween = format!("{prefix}rotate_tween");
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let state = num(game, token, "rotate.state") as i32;
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay <= 0.0 {
                set_num(
                    game,
                    token,
                    "rotate.state",
                    if state == 0 { 2.0 } else { 0.0 },
                );
                if state == 0 {
                    frame_tick_add(game, token, &rotate_tick.clone());
                } else {
                    frame_tick_remove(game, token);
                }
            } else {
                set_num(
                    game,
                    token,
                    "rotate.state",
                    if state == 0 || state == 3 { 1.0 } else { 3.0 },
                );
                let distance = num(game, token, "distance");
                set_num(
                    game,
                    token,
                    "distance",
                    f(distance.abs() * if state == 0 || state == 3 { 1.0 } else { -1.0 }),
                );
                // TS rewrites the frame-tick field and only `addFrameTick`s
                // from state 0 (running ticks are already listed). Marking
                // via `frame_tick_add` covers the field for the frame phase
                // and re-arms the `step_time` think under the tween name,
                // so a mid-rotation reversal actually engages the tween.
                frame_tick_add(game, token, &rotate_tween.clone());
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}rotate_use"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            let mut angular = vec_field(game, token, "avelocity");
            if vlen(angular) == 0.0 {
                angular = [0.0, 30.0, 0.0];
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.angular_velocity = angular;
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay > 0.0 {
                set_num(game, token, "distance", f(1.0 / delay));
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            let is_bsp = (spawnflags & 4) != 0;
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = if is_bsp {
                    "bsp".to_string()
                } else {
                    "none".to_string()
                };
                actor.movement = if is_bsp {
                    "push".to_string()
                } else {
                    "none".to_string()
                };
                actor.angles = [0.0, 0.0, 0.0];
            }
            let pos = vec_field(game, token, "pos2");
            if vlen(pos) != 0.0 {
                game.set_origin(token, pos);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}rotate_use"));
            }
            let off = (spawnflags & 1) != 0;
            set_num(game, token, "rotate.state", if off { 0.0 } else { 2.0 });
            if !off {
                // TS seeds the typed `entity.speed` the tween integrates.
                if let Some(actor) = game.entity_mut(token) {
                    actor.speed = 1.0;
                }
                frame_tick_add(game, token, &format!("{pfx}rotate_tick"));
            }
            Ok(())
        });
        set_spawn(game, "rotate_object_continuously", handler)?;
    }
    if program == "mg3" {
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.velocity = [0.0, 0.0, 0.0];
                }
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}breakable_stop"), handlers)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            let stop = format!("{prefix}breakable_stop");
            handlers.pain = Some(Arc::new(move |game, token, _attacker, _damage| {
                set_num(game, token, "health", 10000.0);
                if let Some(actor) = game.entity_mut(token) {
                    actor.velocity = [0.0, 0.0, -20.0];
                }
                let ltime = num(game, token, "ltime");
                game.schedule_at(token, f(ltime + 1.0), &stop.clone());
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}breakable_pain"), handlers)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.die = Some(Arc::new(move |game, token, _attacker| game.remove(token)));
            game.named
                .register(&format!("{prefix}breakable_die"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                brush_push(game, token);
                set_num(game, token, "health", 10000.0);
                if let Some(actor) = game.entity_mut(token) {
                    actor.max_health = 10000.0;
                    actor.damageable = true;
                    actor.aimed_damage = false;
                    actor.pain = Some(format!("{pfx}breakable_pain"));
                    actor.die = Some(format!("{pfx}breakable_die"));
                }
                Ok(())
            });
            set_spawn(game, "func_breakable", handler)?;
        }
    }
    Ok(())
}

// ---- triggers.ts: registerAddonTriggers ----

fn trigger_targets(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = activator;
    }
    game.use_targets(token, activator)
}

fn counter_message_for(
    game: &Q1EntityServices,
    token: u64,
    activator: Option<u64>,
    sacrifice: bool,
    force: bool,
) {
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    let is_p = activator.map(|who| is_player(game, who)).unwrap_or(false);
    if !is_p && (spawnflags & MESSAGE_ALL) == 0 {
        return;
    }
    if !force && (spawnflags & 1) != 0 {
        return;
    }
    let count = game.entity(token).map(|e| e.count as i32).unwrap_or(0);
    broadcast(game, kernel_counter_message(count, sacrifice));
}

fn counter_use(
    game: &mut Q1EntityServices,
    prefix: &str,
    token: u64,
    activator: Option<u64>,
    timed: bool,
    sacrifice: bool,
) -> Result<(), String> {
    let next = f(game.entity(token).map(|e| e.count).unwrap_or(0.0) - 1.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.count = next;
    }
    if next < 0.0 {
        return Ok(());
    }
    if timed {
        let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
        game.schedule(token, delay, &format!("{prefix}counter_reset"));
    }
    counter_message_for(game, token, activator, sacrifice, false);
    if next != 0.0 {
        return Ok(());
    }
    if timed {
        if let Some(actor) = game.entity_mut(token) {
            actor.delay = 0.0;
        }
        game.cancel(token);
    } else if !sacrifice && (game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0) & 2) != 0
    {
        let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
        if let Some(actor) = game.entity_mut(token) {
            actor.count = wait;
        }
    }
    let handler = game.named.use_handler("multi_use")?;
    handler(game, token, None, activator)?;
    if timed {
        game.remove(token)?;
    }
    Ok(())
}

fn set_campaign_flags(game: &mut Q1EntityServices, flags: i32) {
    if let Some(token) = game.world_token {
        if let Some(actor) = game.entity_mut(token) {
            actor
                .fields
                .insert("campaign_flags".to_string(), format!("{flags}"));
        }
    }
}

/// Register addon triggers (`registerAddonTriggers`). Campaign flags ride
/// the world-actor `campaign_flags` field; door/button movement, heal and
/// quad combat writes, and skill cvar writes are host events (`door-relay`,
/// `heal`, `powerup`, `skill`) plus `game.skill`.
pub fn register_addon_triggers(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let program = program.to_string();
    let prefix = format!("{program}:trigger:");
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            let activator = game.entity(token).and_then(|e| e.activator);
            trigger_targets(game, token, activator)
        }));
        game.named.register(&format!("{prefix}targets"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            let cnt = num(game, token, "cnt");
            if let Some(actor) = game.entity_mut(token) {
                actor.count = cnt;
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}counter_reset"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let pfx = prefix.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
            counter_use(game, &pfx, token, activator, false, false)
        }));
        game.named.register(&format!("{prefix}counter"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let pfx = prefix.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
            counter_use(game, &pfx, token, activator, true, false)
        }));
        game.named
            .register(&format!("{prefix}counter_timed"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let pfx = prefix.clone();
        handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
            counter_use(game, &pfx, token, activator, false, true)
        }));
        game.named
            .register(&format!("{prefix}sacrifice_counter"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = -1.0;
            }
            let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
            if count == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = 2.0;
                }
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 2.0;
                }
            }
            let count = game.entity(token).map(|e| e.count).unwrap_or(2.0);
            set_num(game, token, "cnt", count);
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}counter_timed"));
                actor.think = Some(format!("{pfx}counter_reset"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_counter_timed", handler)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
            if count == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = 2.0;
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                let count = game.entity(token).map(|e| e.count).unwrap_or(2.0);
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = count;
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}counter"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_counter", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let repeater_tick = format!("{prefix}repeater_tick");
        let repeater_tick_inner = repeater_tick.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            let activator = game.entity(token).and_then(|e| e.activator);
            trigger_targets(game, token, activator)?;
            if !game.is_live(token) {
                return Ok(());
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
            let pausetime = num(game, token, "pausetime");
            game.schedule(
                token,
                f(wait + pausetime * game.host.random()),
                &repeater_tick_inner.clone(),
            );
            Ok(())
        }));
        game.named.register(&repeater_tick, handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let repeater_tick = format!("{prefix}repeater_tick");
        handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.activator = activator;
                actor.spawnflags = f(f(actor.spawnflags)
                    + if (actor.spawnflags as i32 & 1) != 0 {
                        -1.0
                    } else {
                        1.0
                    });
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) == 0 {
                game.cancel(token);
            } else {
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
                let pausetime = num(game, token, "pausetime");
                game.schedule(
                    token,
                    f(wait + pausetime * game.host.random()),
                    &repeater_tick.clone(),
                );
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}repeater_use"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let tick = format!("{prefix}repeater_tick");
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 1.0;
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}repeater_use"));
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) != 0 {
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
                let pausetime = num(game, token, "pausetime");
                game.schedule(
                    token,
                    f(wait + pausetime * game.host.random()),
                    &tick.clone(),
                );
            }
            Ok(())
        });
        set_spawn(game, "trigger_repeater", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = 0.0;
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 32) == 0 {
                let activator = game.entity(token).and_then(|e| e.activator);
                trigger_targets(game, token, activator)?;
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}multitouch_empty"), handlers)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let empty = format!("{prefix}multitouch_empty");
        handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
            if !is_player(game, other) || health(game, other) <= 0.0 {
                return Ok(());
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 1.0;
                }
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                if (spawnflags & 16) == 0 {
                    trigger_targets(game, token, Some(other))?;
                }
            }
            if game.is_live(token) {
                game.schedule(token, 0.2, &empty.clone());
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}multitouch_touch"), handlers)?;
    }
    {
        let prog = program.clone();
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog) {
                return Ok(());
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = 0.0;
                actor.touch = Some(format!("{pfx}multitouch_touch"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_multitouch", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        let explosion = format!("{prefix}explosion");
        let explosion_inner = explosion.clone();
        let prog = program.clone();
        handlers.action = Some(Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.delay = 0.0;
            }
            let activator = game.entity(token).and_then(|e| e.activator);
            trigger_targets(game, token, activator)?;
            if !game.is_live(token) {
                return Ok(());
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) == 0 {
                let owner = game.entity(token).and_then(|e| e.owner).unwrap_or(token);
                game.radius_damage(token, Some(owner), 120.0, Some(token), "trigger_explosion")?;
            }
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if &prog == "mg3" && (spawnflags & 2) != 0 {
                emit(game, "colored-explosion", "244|3", Some(token), origin);
            } else {
                emit(game, "effect", "explosion", Some(token), origin);
            }
            game.remove(token)
        }));
        let explosion_use = explosion_inner.clone();
        let use_handlers = handlers.action.clone();
        let _ = use_handlers;
        handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.activator = activator;
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay > 0.0 {
                game.schedule(token, delay, &explosion_use.clone());
            } else {
                let handler = game.named.action_handler(&explosion_use.clone())?;
                handler(game, token)?;
            }
            Ok(())
        }));
        game.named.register(&explosion, handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}explosion"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_explosion", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let target = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            let killtarget = game
                .entity(token)
                .map(|e| e.killtarget.clone())
                .unwrap_or_default();
            let matching: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| e.target == target)
                .map(|e| e.token)
                .collect();
            for other in matching {
                if let Some(actor) = game.entity_mut(other) {
                    actor.target = killtarget.clone();
                }
            }
            Ok(())
        }));
        game.named
            .register(&format!("{prefix}change_target"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if removed_outside_coop(game, token, true) {
                return Ok(());
            }
            let (target, killtarget) = game
                .entity(token)
                .map(|e| (e.target.clone(), e.killtarget.clone()))
                .unwrap_or_default();
            if target.is_empty() || killtarget.is_empty() {
                return Err("trigger_changetarget requires target and killtarget".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}change_target"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_changetarget", handler)?;
    }
    {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            let dead: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| e.monster_species.is_some() && game.host.health_of(e.token) <= 0.0)
                .map(|e| e.token)
                .collect();
            for target in dead {
                game.remove(target)?;
            }
            game.remove(token)
        }));
        game.named.register(&format!("{prefix}cleanup"), handlers)?;
    }
    {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if !game.coop {
                return game.remove(token);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}cleanup"));
            }
            Ok(())
        });
        set_spawn(game, "trigger_cleanup_corpses", handler)?;
    }
    if program != "mg3" {
        let pfx = prefix.clone();
        let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            if !game.coop {
                return game.remove(token);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(format!("{pfx}cleanup"));
            }
            Ok(())
        });
        set_spawn(game, "mge2m2_cleanup_corpses", handler)?;
    }
    if program == "mg3" {
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                let targets = format!("{pfx}targets");
                game.schedule(token, 0.1, &targets);
                Ok(())
            });
            set_spawn(game, "trigger_always", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            let targets = format!("{prefix}targets");
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let required = game
                    .entity(token)
                    .map(|e| e.spawnflags as i32 & 15)
                    .unwrap_or(0);
                let flags = campaign_flags(game);
                if (flags & required) != required {
                    return Ok(());
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.activator = activator;
                }
                game.schedule(token, 0.1, &targets.clone());
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}rune_relay"), handlers)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let count = game.entity(token).map(|e| e.count).unwrap_or(2.0) as usize;
                let flags = campaign_flags(game);
                if rune_gate(mg3_rune_count(flags), count) {
                    trigger_targets(game, token, activator)?;
                }
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}rune_counter"), handlers)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let flags = campaign_flags(game);
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                if !bn_relay_ok(spawnflags, flags) {
                    return Ok(());
                }
                let _ = (BLOODY_ACTIVE, BLOODY_DISCOVERED, BLOODY_NEWGAME);
                trigger_targets(game, token, activator)
            }));
            game.named
                .register(&format!("{prefix}bn_relay"), handlers)?;
        }
        for (classname, name) in [
            ("trigger_rune_relay", "rune_relay"),
            ("trigger_rune_counter", "rune_counter"),
        ] {
            let pfx = prefix.clone();
            let n = name.to_string();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                if n == "rune_counter" {
                    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
                    if count == 0.0 {
                        if let Some(actor) = game.entity_mut(token) {
                            actor.count = 2.0;
                        }
                    }
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}{n}"));
                }
                Ok(())
            });
            set_spawn(game, classname, handler)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}bn_relay"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_bloodynightmare_relay", handler)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
                if count == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.count = 2.0;
                    }
                }
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                if wait == 0.0 {
                    let count = game.entity(token).map(|e| e.count).unwrap_or(2.0);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.wait = count;
                    }
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}sacrifice_counter"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_sacrifice_counter", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.0;
                }
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}sacrifice_empty"), handlers)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            let empty = format!("{prefix}sacrifice_empty");
            handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                if !is_player(game, other) || health(game, other) <= 0.0 {
                    return Ok(());
                }
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                if wait == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.wait = 1.0;
                    }
                    let target = game
                        .entity(token)
                        .map(|e| e.target.clone())
                        .unwrap_or_default();
                    let counter = game.find(&target).first().copied();
                    if let Some(counter) = counter {
                        let count = game.entity(counter).map(|e| e.count).unwrap_or(0.0);
                        if count > 0.0 {
                            counter_message_for(game, counter, Some(other), true, true);
                        }
                    }
                }
                game.schedule(token, 0.2, &empty.clone());
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}sacrifice_check"), handlers)?;
        }
        {
            let prog = program.clone();
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, false) || removed_for_runes(game, token, &prog)
                {
                    return Ok(());
                }
                init_trigger(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.0;
                    actor.touch = Some(format!("{pfx}sacrifice_check"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_check_sacrifices", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let target = game
                    .entity(token)
                    .map(|e| e.target.clone())
                    .unwrap_or_default();
                let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
                for member in game.find(&target) {
                    let top = matches!(
                        game.entity(member).map(|e| e.state.as_str()),
                        Some("top") | Some("up")
                    );
                    if (spawnflags & if top { 1 } else { 2 }) != 0 {
                        continue;
                    }
                    let classname = game.classname(member);
                    if classname == "func_door" {
                        emit(
                            game,
                            "door-relay",
                            &format!("{}|{}", member, top),
                            Some(token),
                            game.entity(member)
                                .map(|e| e.origin)
                                .unwrap_or([0.0, 0.0, 0.0]),
                        );
                    } else if classname == "func_button" {
                        if top {
                            let handler = game.named.action_handler("button_return")?;
                            handler(game, member)?;
                        } else {
                            let handler = game.named.use_handler("button_use")?;
                            handler(game, member, None, activator)?;
                        }
                    }
                }
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}door_relay"), handlers)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let category = text(game, token, "category");
                let members: Vec<u64> = game
                    .entities
                    .iter()
                    .filter(|e| e.text("category") == category)
                    .map(|e| e.token)
                    .collect();
                for member in members {
                    let top = matches!(
                        game.entity(member).map(|e| e.state.as_str()),
                        Some("top") | Some("up")
                    );
                    let goal = num(game, member, "goal_state") as i32;
                    if (!top && goal == 0) || (top && goal == 1) {
                        return Ok(());
                    }
                }
                trigger_targets(game, token, activator)
            }));
            game.named
                .register(&format!("{prefix}door_group"), handlers)?;
        }
        for (classname, name) in [
            ("trigger_door_relay", "door_relay"),
            ("trigger_doorgroup_relay", "door_group"),
        ] {
            let pfx = prefix.clone();
            let n = name.to_string();
            let is_group = classname == "trigger_doorgroup_relay";
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                let target = game
                    .entity(token)
                    .map(|e| e.target.clone())
                    .unwrap_or_default();
                let category = text(game, token, "category");
                if target.is_empty() || (is_group && category.is_empty()) {
                    return game.remove(token);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}{n}"));
                }
                Ok(())
            });
            set_spawn(game, classname, handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                if !is_player(game, other) {
                    return Ok(());
                }
                let lore_active = num(game, other, "lore_active");
                if game.time <= lore_active {
                    return Ok(());
                }
                set_num(game, other, "lore_active", f(game.time + 0.5));
                let message = game
                    .entity(token)
                    .map(|e| e.message.clone())
                    .unwrap_or_default();
                emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
                Ok(())
            }));
            game.named.register(&format!("{prefix}lore"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                let flags = campaign_flags(game);
                let map_name = game.map_name.clone();
                if map_name == "hub" {
                    let message = game
                        .entity(token)
                        .map(|e| e.message.clone())
                        .unwrap_or_default();
                    for bit in [1i32, 2, 4] {
                        let number = if bit == 1 {
                            1
                        } else if bit == 2 {
                            2
                        } else {
                            3
                        };
                        if (flags & bit) != 0 && message == format!("$mg3_hub_rune{number}_hint") {
                            let message = game
                                .entity(token)
                                .map(|e| e.message.clone())
                                .unwrap_or_default();
                            if let Some(actor) = game.entity_mut(token) {
                                actor.message = format!("{message}_complete");
                            }
                        }
                    }
                }
                if map_name == "map4" {
                    let message = game
                        .entity(token)
                        .map(|e| e.message.clone())
                        .unwrap_or_default();
                    if message == "$mg3_hint_bloody_nightmare_new" && (flags & 448) != 0 {
                        return game.remove(token);
                    }
                }
                if removed_outside_coop(game, token, false) || removed_for_runes(game, token, "mg3")
                {
                    return Ok(());
                }
                init_trigger(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(format!("{pfx}lore"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_lore", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
                let track = num(game, token, "style") as i32;
                let sounds = game.entity(token).map(|e| e.sounds).unwrap_or(0.0) as i32;
                if sounds == track {
                    return Ok(());
                }
                emit(
                    game,
                    "music",
                    &format!("{track}|{track}"),
                    Some(token),
                    [0.0, 0.0, 0.0],
                );
                let musics: Vec<u64> = game
                    .entities
                    .iter()
                    .filter(|e| e.classname == "trigger_music")
                    .map(|e| e.token)
                    .collect();
                for music in musics {
                    if let Some(actor) = game.entity_mut(music) {
                        actor.sounds = track as f64;
                    }
                }
                Ok(())
            }));
            game.named.register(&format!("{prefix}music"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                let world_sounds = game
                    .world_token
                    .map(|world| num(game, world, "sounds"))
                    .unwrap_or(0.0);
                if let Some(actor) = game.entity_mut(token) {
                    actor.sounds = world_sounds;
                }
                let targetname = game
                    .entity(token)
                    .map(|e| e.targetname.clone())
                    .unwrap_or_default();
                if targetname.is_empty() {
                    return game.remove(token);
                }
                if num(game, token, "style") == 0.0 {
                    set_num(game, token, "style", 3.0);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}music"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_music", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                if !is_player(game, other) {
                    return Ok(());
                }
                let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
                if attack_finished > game.time {
                    return Ok(());
                }
                let health = health(game, other);
                let max_health = game.entity(other).map(|e| e.max_health).unwrap_or(0.0);
                if health > 0.0 && health < max_health {
                    let damage = game.entity(token).map(|e| e.damage).unwrap_or(1.0);
                    let healed = f(health + damage).min(max_health);
                    emit(
                        game,
                        "heal",
                        &format!("{healed}"),
                        Some(other),
                        game.entity(other)
                            .map(|e| e.origin)
                            .unwrap_or([0.0, 0.0, 0.0]),
                    );
                    set_num(game, other, "health", healed);
                }
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.1);
                let now = game.time;
                if let Some(actor) = game.entity_mut(token) {
                    actor.attack_finished = f(now + wait);
                }
                Ok(())
            }));
            game.named.register(&format!("{prefix}heal"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, false) || removed_for_runes(game, token, "mg3")
                {
                    return Ok(());
                }
                let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
                if damage == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.damage = 1.0;
                    }
                }
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                if wait == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.wait = 0.1;
                    }
                }
                init_trigger(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(format!("{pfx}heal"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_heal", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                if !is_player(game, other) {
                    return Ok(());
                }
                let expires = f(game.time + 0.1);
                if num(game, other, "quad_expires") <= game.time {
                    let origin = game
                        .entity(other)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0]);
                    emit(game, "sound", "items/damage.wav", Some(other), origin);
                }
                set_num(game, other, "quad_expires", expires);
                set_num(game, other, "super_time", 2.0);
                emit(
                    game,
                    "powerup",
                    &format!("quad|{expires}"),
                    Some(other),
                    game.entity(token)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0]),
                );
                Ok(())
            }));
            game.named.register(&format!("{prefix}quad"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, false) || removed_for_runes(game, token, "mg3")
                {
                    return Ok(());
                }
                init_trigger(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(format!("{pfx}quad"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_quad", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let target = game
                    .entity(token)
                    .map(|e| e.target.clone())
                    .unwrap_or_default();
                for target_token in game.find(&target) {
                    if is_monster(game, target_token) && health(game, target_token) > 0.0 {
                        let amount = f(health(game, target_token) * 2.0);
                        game.damage(
                            target_token,
                            activator.unwrap_or(token),
                            activator,
                            amount,
                            "trigger_relay_killmonster",
                        )?;
                    }
                }
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}kill_monster"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                let (target, targetname) = game
                    .entity(token)
                    .map(|e| (e.target.clone(), e.targetname.clone()))
                    .unwrap_or_default();
                if target.is_empty() || targetname.is_empty() {
                    return game.remove(token);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}kill_monster"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_relay_killmonster", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                if !is_player(game, other) {
                    return Ok(());
                }
                let height = num(game, token, "height");
                let destination = vadd(
                    game.entity(other)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0]),
                    [0.0, 0.0, f(height + if height < 0.0 { 1.0 } else { 0.0 })],
                );
                let death = spawn_teledeath(game, destination, other);
                let (min, max) = game
                    .entity(other)
                    .map(|e| (e.bounds_min, e.bounds_max))
                    .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
                if let Some(actor) = game.entity_mut(death) {
                    actor.bounds_min = vadd(min, [-1.0, -1.0, -1.0]);
                    actor.bounds_max = vadd(max, [1.0, 1.0, 1.0]);
                }
                let (death_min, death_max) = game
                    .entity(death)
                    .map(|e| (e.bounds_min, e.bounds_max))
                    .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
                let box_min = vadd(destination, death_min);
                let box_max = vadd(destination, death_max);
                let victims: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
                for victim in victims {
                    if victim == token {
                        continue;
                    }
                    let (victim_min, victim_max) = game
                        .entity(victim)
                        .map(|e| (e.bounds_min, e.bounds_max))
                        .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
                    let victim_origin = game
                        .entity(victim)
                        .map(|e| e.origin)
                        .unwrap_or([0.0, 0.0, 0.0]);
                    let victim_box_min = vadd(victim_origin, victim_min);
                    let victim_box_max = vadd(victim_origin, victim_max);
                    let overlaps = box_min[0] <= victim_box_max[0]
                        && box_max[0] >= victim_box_min[0]
                        && box_min[1] <= victim_box_max[1]
                        && box_max[1] >= victim_box_min[1]
                        && box_min[2] <= victim_box_max[2]
                        && box_max[2] >= victim_box_min[2];
                    if overlaps {
                        game.dispatch_touch(death, victim, None)?;
                    }
                }
                game.set_origin(other, destination);
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}silent_teleport"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, false) || removed_for_runes(game, token, "mg3")
                {
                    return Ok(());
                }
                if num(game, token, "height") == 0.0 {
                    set_num(game, token, "height", -2048.0);
                }
                init_trigger(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(format!("{pfx}silent_teleport"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_teleport_silent", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                if !is_player(game, other) {
                    return Ok(());
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = None;
                }
                let camera = game
                    .entities
                    .iter()
                    .find(|e| e.classname == "info_intermission")
                    .map(|e| e.token);
                let Some(camera) = camera else {
                    return Err("trigger_cutscene has no intermission camera".to_string());
                };
                let position = game
                    .entity(camera)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                let angles = vec_field(game, camera, "mangle");
                let players = players_of(game);
                for player in players {
                    game.set_origin(player, position);
                    if let Some(actor) = game.entity_mut(player) {
                        actor.angles = angles;
                        actor.velocity = [0.0, 0.0, 0.0];
                        actor.solid = "none".to_string();
                        actor.movement = "none".to_string();
                        actor.model = String::new();
                    }
                }
                emit(
                    game,
                    "cutscene",
                    &format!("{}|{}|{}", position[0], position[1], position[2]),
                    Some(token),
                    position,
                );
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}cutscene"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, false) || removed_for_runes(game, token, "mg3")
                {
                    return Ok(());
                }
                init_trigger(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.touch = Some(format!("{pfx}cutscene"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_cutscene", handler)?;
        }
        {
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.max_health = 1.0;
                }
                set_num(game, token, "health", 1.0);
                // `spawnButton` (`foundation/movers.ts`): push brush, defaults,
                // button callbacks. Mover callbacks are owned by the foundation
                // mover domain; assign the same names the foundation table uses.
                let angles = game
                    .entity(token)
                    .map(|e| e.angles)
                    .unwrap_or([0.0, 0.0, 0.0]);
                let movedir = movedir_of(angles);
                let origin = game
                    .entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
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
                    actor.pos1 = origin;
                    actor.use_ = Some("button_use".to_string());
                    actor.damageable = true;
                    actor.die = Some("button_killed".to_string());
                }
                Ok(())
            });
            set_spawn(game, "func_axe_button", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                let Some(who) = activator else {
                    return Ok(());
                };
                if !is_player(game, who) {
                    return Ok(());
                }
                let message = game
                    .entity(token)
                    .map(|e| e.message.clone())
                    .unwrap_or_default();
                if message != "4" {
                    let flags = campaign_flags(game);
                    const BLOODY_ACTIVE_LOCAL: i32 = BLOODY_ACTIVE;
                    set_campaign_flags(game, flags & !BLOODY_ACTIVE_LOCAL);
                }
                let skill = match message.as_str() {
                    "0" => Some(0),
                    "1" => Some(1),
                    "2" => Some(2),
                    "3" | "4" => Some(3),
                    _ => None,
                };
                let Some(skill) = skill else {
                    return Ok(());
                };
                if message == "4" {
                    let flags = campaign_flags(game);
                    set_campaign_flags(game, flags | BLOODY_ACTIVE);
                }
                let label = if message == "4" {
                    "$mg3_selected_bloody_nightmare".to_string()
                } else {
                    format!(
                        "$mg3_hub_selected_{}",
                        match skill {
                            0 => "easy",
                            1 => "normal",
                            2 => "hard",
                            _ => "nightmare",
                        }
                    )
                };
                broadcast(game, &label);
                game.skill = skill;
                emit(
                    game,
                    "skill",
                    &skill.to_string(),
                    Some(who),
                    [0.0, 0.0, 0.0],
                );
                Ok(())
            }));
            game.named
                .register(&format!("{prefix}set_skill"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}set_skill"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_relay_setskill", handler)?;
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                trigger_targets(game, token, activator)
            }));
            game.named
                .register(&format!("{prefix}health_relay"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                if removed_outside_coop(game, token, true) {
                    return Ok(());
                }
                if health(game, token) == 0.0 {
                    set_num(game, token, "health", 0.5);
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}health_relay"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_health_relay", handler)?;
        }
        fn explode_repeatedly(
            game: &mut Q1EntityServices,
            prefix: &str,
            token: u64,
        ) -> Result<(), String> {
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay > 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.delay = 0.0;
                }
                game.schedule(token, delay, &format!("{prefix}explosion_repeater"));
                return Ok(());
            }
            let previous = text(game, token, "explosion.child")
                .parse::<u64>()
                .ok()
                .unwrap_or(0);
            if previous != 0
                && game.contains(previous)
                && game.classname(previous) == "spawned_explosion"
            {
                game.remove(previous)?;
            }
            let child = game.create("spawned_explosion", None, None);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(child) {
                actor.owner = Some(token);
            }
            set_text(game, token, "explosion.child", &child.to_string());
            game.set_origin(child, origin);
            let handler = game.named.action_handler(&format!("{prefix}explosion"))?;
            handler(game, child)?;
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 4) != 0 {
                let count = f(game.entity(token).map(|e| e.count).unwrap_or(0.0) - 1.0);
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count;
                }
                if count == 0.0 {
                    return game.remove(token);
                }
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.8);
            let pausetime = num(game, token, "pausetime");
            game.schedule(
                token,
                f(wait + game.host.random() * pausetime),
                &format!("{prefix}explosion_repeater"),
            );
            Ok(())
        }
        {
            let mut handlers = Q1CallbackHandlers::none();
            let pfx = prefix.clone();
            handlers.action = Some(Arc::new(move |game, token| {
                explode_repeatedly(game, &pfx, token)
            }));
            let pfx_use = prefix.clone();
            handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
                explode_repeatedly(game, &pfx_use, token)
            }));
            game.named
                .register(&format!("{prefix}explosion_repeater"), handlers)?;
        }
        {
            let pfx = prefix.clone();
            let handler: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
                if wait == 0.0 {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.wait = 0.8;
                    }
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{pfx}explosion_repeater"));
                }
                Ok(())
            });
            set_spawn(game, "trigger_explosion_repeater", handler)?;
        }
    }
    Ok(())
}

/// Composition mirror of `addons/index.ts` `registerQ1CampaignAddons`:
/// base triggers, triggers, field triggers, brushes, effects, fog, lights,
/// corpses, plus ropes (MG3 in TS; registration is harmless otherwise).
pub fn register_q1_campaign_addons(
    game: &mut Q1EntityServices,
    program: &str,
) -> Result<(), String> {
    register_addon_base_triggers(game, program)?;
    register_addon_triggers(game, program)?;
    register_addon_field_triggers(game, program)?;
    register_addon_brushes(game, program)?;
    register_addon_effects(game, program)?;
    register_addon_fog(game, program)?;
    register_addon_lights(game, program)?;
    register_addon_corpses(game, program)?;
    if program == "mg3" {
        register_addon_ropes(game, program)?;
    }
    Ok(())
}

#[cfg(test)]
mod q1_addon_registers_tests {
    use super::*;
    use crate::q1_entity_services::{Q1FoundationHost, Q1HostEvent};
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct RecordHost {
        events: Mutex<Vec<Q1HostEvent>>,
        players: Mutex<Vec<u64>>,
        health: Mutex<HashMap<u64, f64>>,
        damages: Mutex<Vec<(u64, u64, Option<u64>, f64, String)>>,
        random_value: f64,
        ground: Option<[f64; 3]>,
        visible: bool,
    }

    impl RecordHost {
        fn new() -> RecordHost {
            RecordHost {
                events: Mutex::new(Vec::new()),
                players: Mutex::new(Vec::new()),
                health: Mutex::new(HashMap::new()),
                damages: Mutex::new(Vec::new()),
                random_value: 0.5,
                ground: None,
                visible: true,
            }
        }
        fn kinds(&self, kind: &str) -> Vec<String> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .filter(|e| e.kind == kind)
                .map(|e| e.detail.clone())
                .collect()
        }
    }

    impl Q1FoundationHost for RecordHost {
        fn random(&self) -> f64 {
            self.random_value
        }
        fn emit(&self, event: &Q1HostEvent) {
            self.events.lock().unwrap().push(event.clone());
        }
        fn ground_at(&self, from: [f64; 3]) -> Result<[f64; 3], String> {
            Ok(self.ground.unwrap_or(from))
        }
        fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
            self.visible
        }
        fn move_body(&self, token: u64, origin: [f64; 3]) -> Result<(), String> {
            self.events.lock().unwrap().push(Q1HostEvent {
                kind: "move_body".to_string(),
                detail: format!("{origin:?}"),
                token: Some(token),
                at: origin,
            });
            Ok(())
        }
        fn is_player(&self, token: u64) -> bool {
            self.players.lock().unwrap().contains(&token)
        }
        fn health_of(&self, token: u64) -> f64 {
            self.health
                .lock()
                .unwrap()
                .get(&token)
                .copied()
                .unwrap_or(100.0)
        }
        fn damage(
            &self,
            target: u64,
            inflictor: u64,
            attacker: Option<u64>,
            amount: f64,
            death_type: &str,
        ) -> Result<(), String> {
            self.damages.lock().unwrap().push((
                target,
                inflictor,
                attacker,
                amount,
                death_type.to_string(),
            ));
            Ok(())
        }
        fn clear_powerups(&self, _token: u64) -> Result<(), String> {
            Ok(())
        }
    }

    fn services(host: Arc<RecordHost>) -> Q1EntityServices {
        Q1EntityServices::with_host(host)
    }

    #[test]
    fn base_triggers_register_and_spawn() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        crate::q1_registration::register_foundation_callbacks(&mut game).unwrap();
        register_addon_base_triggers(&mut game, "mg1").unwrap();
        assert!(game.named.contains("mg1:trigger:multi_touch"));
        assert!(game.named.contains("mg1:trigger:activate_multi"));
        assert!(game.has_spawn("trigger_multiple"));
        let multiple = game.create("trigger_multiple", None, None);
        game.spawn_entity(multiple).unwrap();
        let actor = game.entity(multiple).unwrap();
        assert_eq!(actor.text("netname"), "trigger_multiple");
        assert_eq!(actor.use_.as_deref(), Some("mg1:trigger:multi_use"));
        assert_eq!(actor.touch.as_deref(), Some("mg1:trigger:multi_touch"));
        assert_eq!(actor.wait, MULTIPLE_WAIT);
        assert_eq!(actor.solid, "trigger");
        let secret = game.create("trigger_secret", None, None);
        game.spawn_entity(secret).unwrap();
        assert_eq!(game.total_secrets, 1);
        let actor = game.entity(secret).unwrap();
        assert_eq!(actor.message, "$qc_found_secret");
        assert_eq!(actor.sounds, 1.0);
        assert_eq!(actor.wait, -1.0);
        // MG3 dormant teleporter.
        let mut mg3 = services(host.clone());
        crate::q1_registration::register_foundation_callbacks(&mut mg3).unwrap();
        register_addon_base_triggers(&mut mg3, "mg3").unwrap();
        let dest = mg3.create("info_teleport_destination", None, None);
        mg3.entity_mut(dest)
            .unwrap()
            .set_targetname("dest1".to_string());
        let teleport = mg3.create("trigger_teleport", None, None);
        {
            let actor = mg3.entity_mut(teleport).unwrap();
            actor.target = "dest1".to_string();
            actor.targetname = "dormant1".to_string();
            actor.spawnflags = 8.0;
        }
        mg3.spawn_entity(teleport).unwrap();
        let actor = mg3.entity(teleport).unwrap();
        assert_eq!(actor.use_.as_deref(), Some("mg3:teleport_activate"));
        assert_eq!(actor.touch, None);
        // IGNORE_TARGETNAME flag.
        let teleport2 = mg3.create("trigger_teleport", None, None);
        {
            let actor = mg3.entity_mut(teleport2).unwrap();
            actor.target = "dest1".to_string();
            actor.spawnflags = 4.0;
        }
        mg3.spawn_entity(teleport2).unwrap();
        assert_eq!(
            mg3.entity(teleport2)
                .unwrap()
                .text("teleport.ignoreTargetname"),
            "1"
        );
        // Health + notouch is an error.
        let bad = mg3.create("trigger_multiple", None, None);
        {
            let actor = mg3.entity_mut(bad).unwrap();
            actor.max_health = 10.0;
            actor.spawnflags = 1.0;
        }
        assert_eq!(
            mg3.spawn_entity(bad).unwrap_err(),
            "health and notouch don't make sense"
        );
    }

    #[test]
    fn corpses_register_and_spawn() {
        let mut game = Q1EntityServices::default();
        register_addon_corpses(&mut game, "mg1").unwrap();
        assert!(game.has_spawn("misc_corpse"));
        assert!(game.has_spawn("ambient_suck_wind"));
        let corpse = game.create("misc_corpse", None, None);
        game.entity_mut(corpse)
            .unwrap()
            .fields
            .insert("style".to_string(), "0".to_string());
        game.spawn_entity(corpse).unwrap();
        let actor = game.entity(corpse).unwrap();
        assert_eq!(actor.model, "progs/demon.mdl");
        assert_eq!(actor.frame, 53);
        assert_eq!(actor.solid, "none");
        let gib = game.create("misc_corpse", None, None);
        game.entity_mut(gib)
            .unwrap()
            .fields
            .insert("style".to_string(), "37".to_string());
        game.spawn_entity(gib).unwrap();
        assert_eq!(game.entity(gib).unwrap().model, "progs/gib3.mdl");
        let bad = game.create("misc_corpse", None, None);
        game.entity_mut(bad)
            .unwrap()
            .fields
            .insert("style".to_string(), "99".to_string());
        assert_eq!(
            game.spawn_entity(bad).unwrap_err(),
            "misc_corpse with invalid style"
        );
        let ambient = game.create("ambient_drone", None, None);
        game.spawn_entity(ambient).unwrap();
        assert!(!game.is_live(ambient));
    }

    #[test]
    fn lights_register_and_spawn() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        crate::q1_registration::register_foundation_callbacks(&mut game).unwrap();
        register_addon_lights(&mut game, "mg1").unwrap();
        assert!(game.named.contains("mg1:light:ramp_init"));
        let lamp = game.create("light", None, None);
        game.entity_mut(lamp)
            .unwrap()
            .set_targetname("lamp".to_string());
        let ramp = game.create("target_lightramp", None, None);
        {
            let actor = game.entity_mut(ramp).unwrap();
            actor.target = "lamp".to_string();
            actor.targetname = "ramp1".to_string();
            actor.delay = 2.0;
        }
        game.spawn_entity(ramp).unwrap();
        assert_eq!(game.entity(ramp).unwrap().delay, 0.5);
        assert_eq!(game.pending_thinks(), 1);
        game.step_time(0.1).unwrap();
        let actor = game.entity(ramp).unwrap();
        assert_eq!(actor.owner, Some(lamp));
        assert_eq!(actor.number("ramp.state"), 2.0);
        assert_eq!(actor.number("cnt"), 1.0);
        // Direct lightstyle emission.
        let styled = game.create("light", None, None);
        {
            let actor = game.entity_mut(styled).unwrap();
            actor.targetname = "x".to_string();
            actor.fields.insert("style".to_string(), "32".to_string());
        }
        game.spawn_entity(styled).unwrap();
        assert!(host.kinds("lightstyle").iter().any(|d| d == "32:m"));
        assert_eq!(
            game.entity(styled).unwrap().use_.as_deref(),
            Some("light_use")
        );
        // Coop dynamiclight removes.
        game.coop = true;
        let dynamic = game.create("dynamiclight", None, None);
        game.entity_mut(dynamic).unwrap().spawnflags = 1.0;
        game.spawn_entity(dynamic).unwrap();
        assert!(!game.is_live(dynamic));
    }

    #[test]
    fn ropes_register_spawn_and_tick() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        register_addon_ropes(&mut game, "mg3").unwrap();
        assert!(game.named.contains("mg3:rope:tick"));
        let rope = game.create("misc_rope", None, None);
        game.entity_mut(rope)
            .unwrap()
            .fields
            .insert("skin".to_string(), "2".to_string());
        game.spawn_entity(rope).unwrap();
        let actor = game.entity(rope).unwrap();
        assert_eq!(actor.model, "progs/ropex.mdl");
        assert_eq!(actor.skin, 2);
        assert_eq!(actor.count, 0.0);
        assert!(game.pending_thinks() >= 1);
        game.step_time(0.016).unwrap();
        let actor = game.entity(rope).unwrap();
        assert!(actor.count >= 1.0);
        assert!(actor.count <= 32.0);
        let _ = &host;
    }

    #[test]
    fn field_triggers_register_and_spawn() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        register_addon_field_triggers(&mut game, "mg1").unwrap();
        assert!(game.named.contains("mg1:field:hurt"));
        let hurt = game.create("trigger_hurt", None, None);
        game.spawn_entity(hurt).unwrap();
        let actor = game.entity(hurt).unwrap();
        assert_eq!(actor.text("netname"), "trigger_hurt");
        assert_eq!(actor.damage, HURT_DAMAGE);
        assert_eq!(actor.wait, HURT_WAIT);
        assert_eq!(actor.touch.as_deref(), Some("mg1:field:hurt"));
        let push = game.create("trigger_push", None, None);
        game.spawn_entity(push).unwrap();
        assert_eq!(game.entity(push).unwrap().speed, PUSH_SPEED);
        // Hurt touch damages and reschedules.
        let target = game.create("info_null", None, None);
        host.players.lock().unwrap().push(target);
        game.dispatch_touch(hurt, target, None).unwrap();
        assert_eq!(host.damages.lock().unwrap().len(), 1);
        assert!(game.pending_thinks() >= 1);
        // Shelter portal smallest-axis pick.
        let portal = game.create("trigger_shelter_portal", None, None);
        {
            let actor = game.entity_mut(portal).unwrap();
            actor.bounds_min = [0.0, 0.0, 0.0];
            actor.bounds_max = [10.0, 20.0, 30.0];
        }
        game.spawn_entity(portal).unwrap();
        assert_eq!(game.entity(portal).unwrap().pos2, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn effects_and_fog_register_and_spawn() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        register_addon_effects(&mut game, "mg1").unwrap();
        register_addon_fog(&mut game, "mg1").unwrap();
        let shake = game.create("trigger_screenshake", None, None);
        game.spawn_entity(shake).unwrap();
        let actor = game.entity(shake).unwrap();
        assert_eq!(actor.wait, SHAKE_WAIT);
        assert_eq!(actor.damage, SHAKE_DAMAGE);
        assert_eq!(actor.text("noise"), "misc/quake.wav");
        let lightning = game.create("trigger_lightning", None, None);
        game.spawn_entity(lightning).unwrap();
        assert_eq!(game.entity(lightning).unwrap().number("volume"), 1.0);
        let embers = game.create("particle_embers", None, None);
        game.spawn_entity(embers).unwrap();
        assert!(game.pending_thinks() >= 1);
        game.step_time(0.15).unwrap();
        assert!(!host.kinds("particles").is_empty());
        let fog = game.create("trigger_fog", None, None);
        game.spawn_entity(fog).unwrap();
        assert_eq!(game.entity(fog).unwrap().delay, FOG_TRIGGER_DELAY);
        let bad_axis = game.create("trigger_fog_transition", None, None);
        game.entity_mut(bad_axis)
            .unwrap()
            .fields
            .insert("style".to_string(), "5".to_string());
        assert_eq!(
            game.spawn_entity(bad_axis).unwrap_err(),
            "Invalid style for trigger_fog_transition"
        );
        assert_eq!(addon_light_style(0.0, false), "a");
        assert_eq!(addon_light_style(1.0, true), "z");
    }

    #[test]
    fn brushes_register_and_spawn() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        register_addon_brushes(&mut game, "mg1").unwrap();
        assert!(game.named.contains("mg1:brush:bob_think"));
        let bob = game.create("func_bob", None, None);
        game.spawn_entity(bob).unwrap();
        let actor = game.entity(bob).unwrap();
        assert_eq!(actor.wait, BOB_WAIT);
        assert_eq!(actor.angular_velocity, [36.0, 0.0, 0.0]);
        assert_eq!(actor.solid, "bsp");
        assert_eq!(actor.use_.as_deref(), Some("mg1:brush:bob_use"));
        let toss = game.create("func_toss", None, None);
        game.spawn_entity(toss).unwrap();
        assert_eq!(
            game.entity(toss).unwrap().movedir,
            [0.0, 0.0, TOSS_MOVEDIR_Z]
        );
        let rotate = game.create("rotate_object_continuously", None, None);
        game.spawn_entity(rotate).unwrap();
        let actor = game.entity(rotate).unwrap();
        assert_eq!(actor.angular_velocity, [0.0, 30.0, 0.0]);
        assert_eq!(actor.number("rotate.state"), 2.0);
        let no_model = game.create("misc_model", None, None);
        assert_eq!(
            game.spawn_entity(no_model).unwrap_err(),
            "misc_model requires a model"
        );
        let model = game.create("misc_model", None, None);
        {
            let actor = game.entity_mut(model).unwrap();
            actor.model = "progs/test.mdl".to_string();
            actor.fields.insert("frame".to_string(), "2".to_string());
            actor.fields.insert("cnt".to_string(), "5".to_string());
            actor.set_targetname("m1".to_string());
        }
        game.spawn_entity(model).unwrap();
        assert_eq!(game.entity(model).unwrap().frame, 2);
        let _ = &host;
    }

    #[test]
    fn triggers_register_spawn_and_counter() {
        let host = Arc::new(RecordHost::new());
        let mut game = services(host.clone());
        crate::q1_registration::register_foundation_callbacks(&mut game).unwrap();
        register_addon_triggers(&mut game, "mg1").unwrap();
        assert!(game.named.contains("mg1:trigger:counter"));
        let counter = game.create("trigger_counter", None, None);
        game.spawn_entity(counter).unwrap();
        assert_eq!(game.entity(counter).unwrap().count, 2.0);
        assert_eq!(game.entity(counter).unwrap().wait, 2.0);
        let timed = game.create("trigger_counter_timed", None, None);
        game.spawn_entity(timed).unwrap();
        let actor = game.entity(timed).unwrap();
        assert_eq!(actor.wait, -1.0);
        assert_eq!(actor.number("cnt"), 2.0);
        assert_eq!(actor.think.as_deref(), Some("mg1:trigger:counter_reset"));
        let repeater = game.create("trigger_repeater", None, None);
        game.spawn_entity(repeater).unwrap();
        assert_eq!(game.entity(repeater).unwrap().wait, 1.0);
        let multitouch = game.create("trigger_multitouch", None, None);
        game.spawn_entity(multitouch).unwrap();
        assert_eq!(game.entity(multitouch).unwrap().wait, 0.0);
        let change = game.create("trigger_changetarget", None, None);
        assert_eq!(
            game.spawn_entity(change).unwrap_err(),
            "trigger_changetarget requires target and killtarget"
        );
        // Counter decrements through the named use.
        let player = game.create("player", None, None);
        host.players.lock().unwrap().push(player);
        let one = game.create("trigger_counter", None, None);
        {
            let actor = game.entity_mut(one).unwrap();
            actor.count = 1.0;
            actor.wait = 1.0;
        }
        game.spawn_entity(one).unwrap();
        game.dispatch_use(one, Some(player), Some(player)).unwrap();
        assert_eq!(game.entity(one).unwrap().count, 0.0);
        // MG3 health relay defaults health to 0.5.
        let mut mg3 = services(host.clone());
        crate::q1_registration::register_foundation_callbacks(&mut mg3).unwrap();
        register_addon_triggers(&mut mg3, "mg3").unwrap();
        let relay = mg3.create("trigger_health_relay", None, None);
        host.health.lock().unwrap().insert(relay, 0.0);
        mg3.spawn_entity(relay).unwrap();
        assert_eq!(mg3.entity(relay).unwrap().number("health"), 0.5);
    }

    #[test]
    fn campaign_composition_registers_everything() {
        let mut game = Q1EntityServices::default();
        register_q1_campaign_addons(&mut game, "mg3").unwrap();
        for classname in [
            "trigger_multiple",
            "trigger_counter",
            "trigger_hurt",
            "trigger_push",
            "func_bob",
            "trigger_screenshake",
            "trigger_lightning",
            "info_fog",
            "light",
            "target_lightramp",
            "misc_corpse",
            "ambient_drone",
            "func_breakable",
            "misc_rope",
        ] {
            assert!(game.has_spawn(classname), "missing spawn {classname}");
        }
        assert!(game.named.contains("mg3:trigger:counter"));
        assert!(game.named.contains("mg3:brush:bob_think"));
        assert!(game.named.contains("mg3:fx:lightning"));
        assert!(game.named.contains("mg3:fog:activate"));
        assert!(game.named.contains("mg3:light:ramp_init"));
        assert!(game.named.contains("mg3:rope:tick"));
    }
}
