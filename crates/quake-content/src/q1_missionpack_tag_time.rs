// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Rogue tag + time machine kernels + live layer. Pure kernels above
//! stay the core of `rogue-tag.ts` and `rogue-time.ts`; the live layer
//! below ports the registrations, callbacks and spawns that no sibling
//! module covers with matching TS semantics.

/// Tag token requires teamplay mode 3.
pub fn tag_enabled(teamplay: i32) -> bool {
    teamplay == 3
}

/// Tag score: 3 for holder kills, 5 for killing the holder, 1 otherwise.
pub fn tag_score(attacker_is_holder: bool, victim_is_holder: bool) -> i32 {
    if attacker_is_holder {
        3
    } else if victim_is_holder {
        5
    } else {
        1
    }
}
/// Frags to award quad / respawn.
pub const TAG_QUAD_FRAGS: i32 = 5;
pub const TAG_RESPAWN_FRAGS: i32 = 10;
/// Tag delays: respawn 30, think/touch 0.1, place 0.2, announce throttle 30.
pub const TAG_RESPAWN: f64 = 30.0;
pub const TAG_THINK: f64 = 0.1;
pub const TAG_PLACE: f64 = 0.2;
pub const TAG_ANNOUNCE: f64 = 30.0;
/// Tag pickup hop (6) and holder hover height (48).
pub const TAG_PLACE_Z: f64 = 6.0;
pub const TAG_HOVER_Z: f64 = 48.0;
/// Tag token bounds extent (16).
pub const TAG_BOUNDS: f64 = 16.0;
/// Tag steal announcement delay (0.5).
pub const TAG_STEAL_DELAY: f64 = 0.5;

/// Time machine pain explosion chance (0.4).
pub const TIME_PAIN_CHANCE: f64 = 0.4;
/// Pain explosion offset variant by random third.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PainOffset {
    Forward,
    Right,
    Diagonal,
}
pub fn pain_offset(random: f64) -> PainOffset {
    if random < 0.33 {
        PainOffset::Forward
    } else if random < 0.66 {
        PainOffset::Right
    } else {
        PainOffset::Diagonal
    }
}
/// Pain explosion delay: 0.2 + random * 0.3.
pub fn pain_delay(random: f64) -> f64 {
    0.2 + random * 0.3
}
/// Time machine gib offset: forward 84, up -136; spin 300.
pub const GIB_FORWARD: f64 = 84.0;
pub const GIB_UP: f64 = -136.0;
pub const GIB_SPIN: f64 = 300.0;
/// Time machine crash: angular velocity (15, 0, 5), fall speed -50.
pub const CRASH_ANGULAR: [f64; 3] = [15.0, 0.0, 5.0];
pub const CRASH_FALL: f64 = -50.0;
/// Time machine health thresholds: skin 2 below 1250, gib below 1500,
/// cutscene below 1000, pain guard above 1100.
pub const TIME_SKIN_HEALTH: f64 = 1250.0;
pub const TIME_GIB_HEALTH: f64 = 1500.0;
pub const TIME_CUTSCENE_HEALTH: f64 = 1000.0;
pub const TIME_PAIN_GUARD: f64 = 1100.0;

// ---- live layer (`rogue-tag.ts` / `rogue-time.ts`) ----
//
// Covered by `q1_missionpack_registers` with matching TS semantics and
// reused here, not re-registered: `rogue:tag_think`, `rogue:tag_touch`,
// `crashTimeMachine` (`crash_time_machine`, imported below for
// `rogue:time_crash` use/pain/die) and the `item_time_core` spawn.
// The functions below are the live gaps: `rogue:tag_fall`,
// `rogue:tag_place`, `rogue:tag_respawn`, `dropFloor`/`respawn`/`score()`
// completion, the teamplay gate, `chunk`/`time_pain` offset+target,
// `time_boom` guards/effects/link/`stop_shake`, `time_fall`,
// `time_stop_shake` and the `time_crash` use/pain/die arms.
// Host seams follow the registers/world_live pattern (host `emit`
// events, world-field refs, actor fields); `playerName`, the persistent
// `Q1SpawnSelector` state, `game.player()` and `host.combat.setHealth`
// have no token home (see the per-function remainders).

use std::sync::Arc;

use crate::q1_addon_ctf_live::basis_q1;
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_combat::world_teamplay;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_missionpack_registers::crash_time_machine;
use crate::q1_rules::{spawn_select_live, Q1SpawnSelectorState};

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

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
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

fn later(game: &mut Q1EntityServices, token: u64, delay: f64, name: &str) {
    game.schedule(token, delay, name);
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

/// `RogueTag.token()`: the live `dmatch_tag_token`.
fn tag_token(game: &Q1EntityServices) -> Option<u64> {
    game.entities
        .iter()
        .find(|e| e.classname == "dmatch_tag_token")
        .map(|e| e.token)
}

/// `RogueTag.announce()`: `$qc_*token` to every player with the player
/// name. Remainder: the TS `hooks.playerName` throw, and the actor
/// resolution guard, map to the readable `netname` field.
fn tag_announce(game: &Q1EntityServices, text: &str, actor: u64) {
    let name = game
        .entity(actor)
        .map(|e| e.text("netname"))
        .unwrap_or_default();
    let label = if name.is_empty() {
        actor.to_string()
    } else {
        name
    };
    let msg = format!("{text} {label}");
    for e in &game.entities {
        if game.host.is_player(e.token) {
            emit(game, "message", &msg, Some(e.token), [0.0; 3]);
        }
    }
}

/// `RogueTag.take()`: hand the token to `actor`.
fn tag_take(game: &mut Q1EntityServices, token: u64, actor: u64, delay: f64) {
    if let Some(world) = game.world_token {
        set_ref(game, world, "rogue:tag_token_owner", Some(actor));
    }
    if let Some(entity) = game.entity_mut(token) {
        entity.owner = Some(actor);
    }
    set_num(game, token, "tag_frags", 0.0);
    set_num(game, token, "tag_message_time", game.time + delay);
    if let Some(entity) = game.entity_mut(token) {
        entity.solid = "none".to_string();
        entity.touch = None;
    }
    later(game, token, TAG_THINK, "rogue:tag_think");
}

/// `RogueTag.dropFloor()`: trace 256 below and settle, false without a
/// floor. `setBody` only writes origin + ground (velocity untouched).
pub fn rogue_tag_drop_floor(game: &mut Q1EntityServices, entity: u64) -> bool {
    let Some(start) = game.entity(entity).map(|e| e.origin) else {
        return false;
    };
    let end = vadd(start, [0.0, 0.0, -256.0]);
    let trace = game.trace(start, end, Some(entity), true);
    if trace.fraction == 1.0 || trace.start_solid {
        return false;
    }
    if let Some(actor) = game.entity_mut(entity) {
        actor.origin = trace.end;
        actor.ground = trace.actor;
    }
    game.link(entity);
    true
}

/// `rogue:tag_fall` action: clear frags, settle, respawn in 30.
pub fn rogue_tag_fall(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    set_num(game, token, "tag_frags", 0.0);
    let _ = rogue_tag_drop_floor(game, token);
    later(game, token, TAG_RESPAWN, "rogue:tag_respawn");
    Ok(())
}

/// `rogue:tag_place` action: hop 6 up, toss it, drop or remove.
pub fn rogue_tag_place(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let at = origin(game, token);
    if let Some(actor) = game.entity_mut(token) {
        actor.movement = "toss".to_string();
        actor.solid = "trigger".to_string();
    }
    game.set_origin(token, vadd(at, [0.0, 0.0, TAG_PLACE_Z]));
    if rogue_tag_drop_floor(game, token) {
        Ok(())
    } else {
        game.remove(token)
    }
}

/// `RogueTag.respawn()` / `rogue:tag_respawn`: reset the token at a
/// base spawn point. Remainder: the persistent `Q1Base` spawn-selector
/// state is composition-owned; a fresh `Q1SpawnSelectorState` keeps the
/// TS `select(true)` fallback (testplayerstart/coop/deathmatch/start).
pub fn rogue_tag_respawn(game: &mut Q1EntityServices) -> Result<(), String> {
    let Some(token) = tag_token(game) else {
        return Ok(());
    };
    let mut selector = Q1SpawnSelectorState::new();
    let point = spawn_select_live(game, &mut selector, true)?;
    let Some(point) = point else {
        return Err("Tag token has no respawn point".to_string());
    };
    let at = origin(game, point);
    game.set_origin(token, at);
    if let Some(world) = game.world_token {
        set_ref(game, world, "rogue:tag_token_owner", None);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "trigger".to_string();
        actor.touch = Some("rogue:tag_touch".to_string());
        actor.think = Some("SUB_Null".to_string());
        actor.owner = None;
    }
    set_num(game, token, "tag_frags", 0.0);
    let _ = rogue_tag_drop_floor(game, token);
    Ok(())
}

/// `RogueTag.score()`: complete TS scoring (registers' copy drops the
/// quad give/effect, the 10-frag respawn and the victim sound).
/// Remainders: `game.player()` maps to entity-exists, and
/// `givePowerup` maps to the `give_pickup` artifact `powerup` event
/// (default 30s duration).
pub fn rogue_tag_score(game: &mut Q1EntityServices, victim: u64, attacker: u64) -> i32 {
    let Some(token) = tag_token(game) else {
        return 1;
    };
    let owner = game
        .world_token
        .and_then(|w| get_ref(game, w, "rogue:tag_token_owner"));
    if owner == Some(attacker) {
        let frags = num(game, token, "tag_frags") + 1.0;
        set_num(game, token, "tag_frags", frags);
        if frags as i32 == TAG_QUAD_FRAGS {
            if game.entity(attacker).is_some() {
                let at = origin(game, attacker);
                emit(game, "message", "$qc_got_quad", Some(attacker), at);
                let expires = f(game.time + 30.0);
                emit(
                    game,
                    "powerup",
                    &format!("quad:{expires}"),
                    Some(attacker),
                    at,
                );
                emit(game, "sound", "items/damage.wav", Some(attacker), at);
                emit(game, "effect", "pickup", Some(attacker), at);
            }
        } else if frags as i32 == TAG_RESPAWN_FRAGS {
            tag_announce(game, "$qc_lost_token", attacker);
            let _ = rogue_tag_respawn(game);
        }
        return 3;
    }
    if owner == Some(victim) {
        if game.entity(victim).is_some() {
            let at = origin(game, victim);
            emit(game, "sound", "runes/end1.wav", Some(victim), at);
        }
        if game.host.is_player(attacker) {
            tag_take(game, token, attacker, TAG_STEAL_DELAY);
        }
        return 5;
    }
    1
}

/// `dmatch_tag_token` spawn: token exists only under teamplay 3
/// (registers' spawn defers the gate to the orchestrator).
fn rogue_tag_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if !tag_enabled(world_teamplay(game)) {
        return game.remove(token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.model = "progs/sphere.mdl".to_string();
        actor.skin = 1;
        actor.effects |= 8;
        actor.touch = Some("rogue:tag_touch".to_string());
        actor.bounds_min = [-TAG_BOUNDS; 3];
        actor.bounds_max = [TAG_BOUNDS; 3];
    }
    later(game, token, TAG_PLACE, "rogue:tag_place");
    Ok(())
}

/// Register the live tag gaps (`rogue:tag_respawn` / `rogue:tag_fall` /
/// `rogue:tag_place` + the teamplay-gated spawn). `rogue:tag_think` and
/// `rogue:tag_touch` stay with `register_mission_rogue_tag`.
pub fn register_rogue_tag(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:tag_respawn", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, _token| rogue_tag_respawn(game)));
        h
    })?;
    register_named(game, "rogue:tag_fall", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_tag_fall));
        h
    })?;
    register_named(game, "rogue:tag_place", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_tag_place));
        h
    })?;
    set_spawn(game, "dmatch_tag_token", Arc::new(rogue_tag_spawn))?;
    Ok(())
}

/// `chunk()`: throw a time-mach gib. `GIB_UP` is -136, so the kernel
/// add matches the TS `vsub(..., vscale(up, 136))`.
fn rogue_time_chunk(
    game: &mut Q1EntityServices,
    explosion: u64,
    machine: u64,
) -> Result<(), String> {
    let angles = game.entity(machine).map(|e| e.angles).unwrap_or([0.0; 3]);
    let machine_origin = origin(game, machine);
    let basis = basis_q1(angles);
    let gib = game.create("time_machine_gib", None, None);
    let at = vadd(
        machine_origin,
        vadd(vscale(basis.forward, GIB_FORWARD), vscale(basis.up, GIB_UP)),
    );
    if let Some(actor) = game.entity_mut(gib) {
        actor.solid = "none".to_string();
        actor.movement = "toss".to_string();
        actor.model = "progs/timegib.mdl".to_string();
        actor.origin = at;
        actor.velocity = vscale(basis.up, -50.0);
        actor.angles = angles;
        actor.angular_velocity = [GIB_SPIN; 3];
    }
    let explosion_at = origin(game, explosion);
    emit(
        game,
        "sound",
        "weapons/r_exp3.wav",
        Some(explosion),
        explosion_at,
    );
    let gib_at = origin(game, gib);
    emit(game, "effect", "explosion", None, gib_at);
    if let Some(actor) = game.entity_mut(machine) {
        actor.frame = 1;
    }
    later(game, gib, 5.0, "SUB_Remove");
    game.link(gib);
    Ok(())
}

/// `pain()` / `rogue:time_pain`: random offset explosion (registers'
/// copy pins the explosion to the machine origin and drops the target
/// copy), cutscene arm below 1000.
pub fn rogue_time_pain(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let hp = game.host.health_of(token);
    if hp > TIME_PAIN_GUARD && num(game, token, "pain_finished") > game.time {
        return Ok(());
    }
    if game.host.random() < TIME_PAIN_CHANCE {
        set_num(game, token, "pain_finished", f(game.time + 2.0));
        let random = game.host.random();
        let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
        let machine_origin = origin(game, token);
        let target = game
            .entity(token)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        let basis = basis_q1(angles);
        let offset = match pain_offset(random) {
            PainOffset::Forward => vsub(vscale(basis.forward, 80.0), vscale(basis.up, 64.0)),
            PainOffset::Right => vsub(vscale(basis.right, 80.0), vscale(basis.up, 24.0)),
            PainOffset::Diagonal => vsub(
                vsub(vscale(basis.forward, 64.0), vscale(basis.up, 48.0)),
                vscale(basis.right, 48.0),
            ),
        };
        let explosion = game.create("time_machine_pain", None, None);
        if let Some(actor) = game.entity_mut(explosion) {
            actor.owner = Some(token);
            actor.target = target;
        }
        game.set_origin(explosion, vadd(machine_origin, offset));
        later(
            game,
            explosion,
            pain_delay(game.host.random()),
            "rogue:time_boom",
        );
    }
    if hp < TIME_CUTSCENE_HEALTH {
        set_num(game, token, "pain_finished", 0.0);
        if let Some(actor) = game.entity_mut(token) {
            actor.pain = None;
            actor.die = None;
        }
        if let Some(world) = game.world_token {
            set_num(game, world, "rogue:cutscene_running", 1.0);
        }
    }
    Ok(())
}

/// `rogue:time_boom` action: frame/skin guards, gib branch, sprite
/// reset, `time_stop_shake` arm. Registers' copy drops the guards,
/// chunk, effect choice, link and the stop-shake entity.
pub fn rogue_time_boom(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let activator = game.entity(token).and_then(|e| e.activator);
    game.use_targets(token, activator)?;
    let owner = game.entity(token).and_then(|e| e.owner);
    let Some(machine) = owner else {
        return Err("Time machine explosion lost its machine".to_string());
    };
    let hp = game.host.health_of(machine);
    let (frame, skin) = game
        .entity(machine)
        .map(|e| (e.frame, e.skin))
        .unwrap_or((0, 0));
    if hp < TIME_SKIN_HEALTH && frame > 0 {
        if skin < 2 {
            if let Some(actor) = game.entity_mut(machine) {
                actor.frame = 2;
                actor.skin = 2;
            }
        }
    } else if hp < TIME_GIB_HEALTH && frame == 0 {
        rogue_time_chunk(game, token, machine)?;
        if let Some(actor) = game.entity_mut(machine) {
            actor.frame = 1;
            actor.skin = 1;
        }
    }
    let at = origin(game, token);
    emit(game, "sound", "weapons/r_exp3.wav", Some(token), at);
    if game.host.random() < 0.5 {
        emit(game, "effect", "explosion", None, at);
    } else {
        emit(game, "colored-explosion", "244:3", None, at);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.model = "progs/s_explod.spr".to_string();
        actor.frame = 0;
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.touch = None;
        actor.velocity = [0.0; 3];
    }
    later(game, token, 0.1, "base:explosion_frame");
    game.link(token);
    let target = game
        .entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    let stop = game.create("time_stop_shake", None, None);
    if let Some(actor) = game.entity_mut(stop) {
        actor.target = target;
    }
    later(game, stop, 0.7, "rogue:time_stop_shake");
    Ok(())
}

/// `rogue:time_fall` action: sink with lava/explosion cues.
pub fn rogue_time_fall(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (at, velocity) = game
        .entity(token)
        .map(|e| (e.origin, e.velocity))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    if num(game, token, "pain_finished") == 0.0 {
        if at[2] < -20.0 {
            emit(
                game,
                "effect",
                "lava-splash",
                None,
                vadd(at, [0.0, 0.0, -80.0]),
            );
            set_num(game, token, "pain_finished", 1.0);
        } else if game.host.random() < 0.3 {
            emit(game, "effect", "explosion", None, at);
        }
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = [velocity[0], velocity[1], f(velocity[2] - 5.0)];
    }
    later(game, token, 0.1, "rogue:time_fall");
    Ok(())
}

/// `rogue:time_stop_shake` action: fire targets, then remove.
pub fn rogue_time_stop_shake(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let activator = game.entity(token).and_then(|e| e.activator);
    game.use_targets(token, activator)?;
    game.remove(token)
}

/// `item_time_machine` spawn. Remainder: TS `host.combat.setHealth`
/// maps to `game.set_health` (fields + health event).
fn rogue_time_machine_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game.deathmatch != 0 {
        return game.remove(token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.model = "progs/timemach.mdl".to_string();
        actor.solid = "slidebox".to_string();
        actor.movement = "fly".to_string();
        actor.max_health = 1600.0;
        actor.damageable = true;
        actor.movement_flags |= 32;
        actor.angular_velocity = [0.0, 60.0, 0.0];
        actor.pain = Some("rogue:time_pain".to_string());
        actor.die = Some("rogue:time_pain".to_string());
        actor.bounds_min = [-64.0, -64.0, -144.0];
        actor.bounds_max = [64.0, 64.0, 0.0];
    }
    game.set_health(token, 1600.0);
    if let Some(world) = game.world_token {
        set_ref(game, world, "rogue:theMachine", Some(token));
    }
    Ok(())
}

/// Register live time behavior (`chunk`/`pain`/`boom`/`fall`/
/// `stop_shake`, all four `time_crash` arms, machine spawn).
/// `crashTimeMachine` is reused from `q1_missionpack_registers`;
/// `item_time_core` stays there.
pub fn register_rogue_time(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:time_pain", {
        let mut h = Q1CallbackHandlers::none();
        h.pain = Some(Arc::new(|game, token, _attacker, _damage| {
            rogue_time_pain(game, token)
        }));
        h.die = Some(Arc::new(|game, token, _attacker| {
            rogue_time_pain(game, token)
        }));
        h
    })?;
    register_named(game, "rogue:time_stop_shake", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_time_stop_shake));
        h
    })?;
    register_named(game, "rogue:time_boom", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_time_boom));
        h
    })?;
    register_named(game, "rogue:time_fall", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_time_fall));
        h
    })?;
    register_named(game, "rogue:time_crash", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, _token| crash_time_machine(game)));
        h.use_ = Some(Arc::new(|game, _token, _other, _activator| {
            crash_time_machine(game)
        }));
        h.pain = Some(Arc::new(|game, _token, _attacker, _damage| {
            crash_time_machine(game)
        }));
        h.die = Some(Arc::new(|game, _token, _attacker| crash_time_machine(game)));
        h
    })?;
    set_spawn(
        game,
        "item_time_machine",
        Arc::new(rogue_time_machine_spawn),
    )?;
    Ok(())
}
