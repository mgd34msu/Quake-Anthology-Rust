// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_missionpack_registers;` to lib.rs (orchestrator step).
//! Missionpack world live registers: `src/content/q1/missionpacks/world/` in
//! TS register order — `campaign.ts`, `hipnotic-hazards.ts`,
//! `hipnotic-holes.ts`, `hipnotic-misc.ts`, `hipnotic-rotate.ts`,
//! `hipnotic-spawn.ts`, `hipnotic-train.ts`, `rogue-ending.ts`,
//! `rogue-hazards.ts`, `rogue-misc.ts`, `rogue-pendulum.ts`,
//! `rogue-plats.ts`, `rogue-tag.ts`, `rogue-teams.ts`, `rogue-time.ts`,
//! `rotate-targets.ts`, `shooters.ts` (plus `common.ts` helpers and
//! `index.ts` `Q1MissionpackWorld` orchestration), plus the finale text
//! table via `crate::q1_missionpack_world`. Each `register_mission_*`
//! mirrors one TS `register*` over `Q1EntityServices` actors using the
//! pure kernels in `q1_missionpack_campaign`, `q1_missionpack_hazards`,
//! `q1_missionpack_rotate`, `q1_missionpack_pendulum`,
//! `q1_missionpack_tag_time`, `q1_missionpack_shooters`,
//! `q1_missionpack_misc_world`, `q1_rogue_teams`, `q1_rogue_ending` and
//! `q1_rogue_world`. Signatures take `(game, pack)` where TS takes
//! `(game, pack, hooks)`.
//!
//! Host-bound seams (see TASKS.md re-audit): TS `game.host.{bodies,trace,
//! combat,inventory,actors,players}` has no token home here; line-of-sight
//! scans, body writes, world traces, inventory gives and player color/score
//! mutation map to actor fields, host `emit` events, host health queries
//! (`host.health_of` / `host.is_player`) and `game.damage` /
//! `game.radius_damage` / `game.calc_move` / `game.use_targets`. Damage
//! pipelines (`registerDamageSourceEffects`) and player-name/color/score
//! hooks stay orchestrator remainders: the register layer keeps decisions
//! in free functions over actor fields and emits events. Think/action
//! handlers take `(game, token)`; TS `(g, e)` arrows map directly.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_missionpack_campaign::{finale_check_delay, TRAIN_BLOCKED, TRAIN_DAMAGE, TRAIN_SPEED};
use crate::q1_missionpack_hazards::{LIGHTNING_COLOR, MINE_SEARCH_DELAY, TESLA_IDLE};
use crate::q1_missionpack_misc_world::{
    quake_stop_delay, EARTHQUAKE_DAMAGE, EXPLOSION_TRIGGER_HEALTH, QUAKE_DELAY, QUAKE_WAIT,
    RUBBLE_GEN_DELAY, RUBBLE_THROW_SPEED,
};
use crate::q1_missionpack_rotate::{continuous_scale, continuous_use, reverse_rotate, train_travel, ROTATE_DOOR_THINK, ROTATE_THINK};
use crate::q1_missionpack_shooters::{hip_shooter, rogue_shooter, ShooterKind, SPIKE_SPEED};
use crate::q1_missionpack_tag_time::{TAG_ANNOUNCE, TAG_BOUNDS, TAG_HOVER_Z, TAG_PLACE, TAG_THINK, TIME_CUTSCENE_HEALTH, TIME_GIB_HEALTH, TIME_SKIN_HEALTH};
use crate::q1_missionpack_world::{mission_finale_text, normalize_angles, rotate_type, BULLET_HOLE_LIMIT, BULLET_HOLE_LIFETIME, BULLET_HOLE_OFFSET, ROTATE_WALL_VELOCITY};
use crate::q1_rogue_teams::{FLAG_BOUNDS, FLAG_PLACE_DELAY, FLAG_THINK_DELAY};
use crate::q1_registration::{forward, movedir_of};
use crate::q1_mission_weapons::velocity_angles;

// ---- common.ts helpers ----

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

fn num_default(game: &Q1EntityServices, token: u64, key: &str, fallback: f64) -> f64 {
    game.entity(token).map(|e| e.number_default(key, fallback)).unwrap_or(fallback)
}

fn text(game: &Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn vec_field(game: &Q1EntityServices, token: u64, key: &str) -> [f64; 3] {
    game.entity(token).map(|e| e.vector(key)).unwrap_or([0.0, 0.0, 0.0])
}

fn set_num(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), format!("{}", f(value)));
    }
}

fn set_vec(game: &mut Q1EntityServices, token: u64, key: &str, value: [f64; 3]) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(
            key.to_string(),
            format!("{} {} {}", f(value[0]), f(value[1]), f(value[2])),
        );
    }
}

fn set_text(game: &mut Q1EntityServices, token: u64, key: &str, value: &str) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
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

fn vlen(a: [f64; 3]) -> f64 {
    f((a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt())
}

fn vnormalize(a: [f64; 3]) -> [f64; 3] {
    let l = vlen(a);
    if l == 0.0 { [0.0, 0.0, 0.0] } else { vscale(a, f(1.0 / l)) }
}

fn register_named(game: &mut Q1EntityServices, name: &str, handlers: Q1CallbackHandlers) -> Result<(), String> {
    if game.named.contains(name) {
        return Ok(());
    }
    game.named.register(name, handlers)
}

fn set_spawn(game: &mut Q1EntityServices, classname: &str, handler: crate::q1_entity_services::Q1SpawnFn) -> Result<(), String> {
    if game.has_spawn(classname) {
        game.replace_spawn(classname, handler)
    } else {
        game.register_spawn(classname, handler)
    }
}

fn later(game: &mut Q1EntityServices, token: u64, delay: f64, name: &str) {
    game.schedule(token, delay, name);
}

fn spawnflags(game: &Q1EntityServices, token: u64) -> i32 {
    game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0)
}

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0])
}

fn health(game: &Q1EntityServices, token: u64) -> f64 {
    game.host.health_of(token)
}

fn get_ref(game: &Q1EntityServices, token: u64, key: &str) -> Option<u64> {
    game.entity(token)?.fields.get(key).and_then(|v| v.parse::<u64>().ok())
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

// ---- common.ts: trigger/brush/targetEvent ----

/// `trigger()`: movedir from angles, trigger solid, clear model.
fn apply_trigger(game: &mut Q1EntityServices, token: u64) {
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(token) {
        actor.movedir = movedir_of(angles);
        actor.angles = [0.0, 0.0, 0.0];
        actor.solid = "trigger".to_string();
        actor.model = String::new();
    }
}

/// `brush()`: mangle from angles, bsp solid, push movement.
fn apply_brush(game: &mut Q1EntityServices, token: u64) {
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(token) {
        actor.mangle = angles;
        actor.angles = [0.0, 0.0, 0.0];
        actor.solid = "bsp".to_string();
        actor.movement = "push".to_string();
    }
}

/// `targetEvent()`: swap target/message, use targets, restore.
fn target_event(game: &mut Q1EntityServices, token: u64, target: &str, message: &str) -> Result<(), String> {
    let (prior_target, prior_message) = match game.entity(token) {
        Some(e) => (e.target.clone(), e.message.clone()),
        None => return Ok(()),
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.target = target.to_string();
        actor.message = message.to_string();
    }
    let activator = game.entity(token).and_then(|e| e.activator);
    let result = game.use_targets(token, activator);
    if let Some(actor) = game.entity_mut(token) {
        actor.target = prior_target;
        actor.message = prior_message;
    }
    result
}

// ---- finale-text.ts ----

/// `missionFinaleText`: classic resolves the table, rerelease passes the key.
pub fn mission_finale_text_for(classic: bool, key: &str) -> String {
    mission_finale_text(classic, key).to_string()
}

// ---- campaign.ts ----

/// `startFinaleTimer`: rerelease only, 1s cadence.
pub fn start_finale_timer(game: &mut Q1EntityServices) {
    if !game.edition_rerelease {
        return;
    }
    let token = game.create("mission_finale_timer", None, None);
    later(game, token, 1.0, "mission:finale_check");
}

/// Campaign finale rule: returns the finale key/track for stage+map, else None.
/// Mirrors the TS `registerIntermissionRule` closure body.
pub fn campaign_finale(pack: &str, stage: i32, map: &str, coop: bool, rerelease: bool, campaign_flags: i32) -> Option<(String, i32, bool)> {
    // Returns (key, track, defer).
    if pack == "rogue" {
        if stage == 2 && map == "r1m7" {
            return Some(("$qc_finale_r1".to_string(), 3, false));
        }
        if stage == 2 && map == "r2m8" && coop && rerelease {
            return Some(("".to_string(), 3, true));
        }
        return None;
    }
    if stage == 2 {
        if map == "hip1m4" {
            return Some(("$qc_finale_hip1".to_string(), 6, false));
        }
        if map == "hip2m5" {
            return Some(("$qc_finale_hip2".to_string(), 6, false));
        }
        if map == "hipend" {
            return Some(("$qc_finale_hipend".to_string(), 2, false));
        }
    }
    if stage == 3 && (campaign_flags & 15) != 15 {
        if map == "hip1m4" {
            return Some(("$qc_finale_hip1m4".to_string(), 6, false));
        }
        if map == "hip2m5" {
            return Some(("$qc_finale_hip2m5".to_string(), 6, false));
        }
        if map == "hipend" {
            return Some(("$qc_finale_hipend2".to_string(), 2, true));
        }
    }
    None
}

pub fn register_mission_campaign(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    register_named(game, "mission:finale_transition", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if game.coop {
                emit(game, "travel", "start", Some(token), [0.0, 0.0, 0.0]);
            } else {
                emit(game, "server-command", "menu_credits\n", None, [0.0, 0.0, 0.0]);
                emit(game, "server-command", "disconnect\n", None, [0.0, 0.0, 0.0]);
            }
            game.remove(token)
        }));
        h
    })?;
    register_named(game, "mission:finale_check", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let finished = num(game, token, "has_finished_finale") != 0.0;
            later(game, token, finale_check_delay(finished), if finished { "mission:finale_transition" } else { "mission:finale_check" });
            Ok(())
        }));
        h
    })?;
    // hipnotic-only finale actors.
    register_named(game, "hip:start_end_text", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let _ = token;
            emit(game, "finale", "advance", None, [0.0, 0.0, 0.0]);
            Ok(())
        }));
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let _ = token;
            emit(game, "finale", "advance", None, [0.0, 0.0, 0.0]);
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:effect_finale", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            if num(game, token, "finale_state") == 1.0 {
                return Ok(());
            }
            set_num(game, token, "finale_state", 1.0);
            let target = text(game, token, "target");
            let points = game.find(&target);
            if points.is_empty() {
                return Err("no target in finale".to_string());
            }
            emit(game, "finale", "", None, [0.0, 0.0, 0.0]);
            if (spawnflags(game, token) & 2) == 0 {
                let decoy_name = text(game, token, "mdl");
                let decoy = game.find(&decoy_name);
                if decoy.is_empty() {
                    return Err("Hipnotic finale decoy path is missing".to_string());
                }
                let origin = origin(game, decoy[0]);
                emit(game, "become-decoy", &format!("{}|{:?}", text(game, decoy[0], "target"), origin), Some(decoy[0]), origin);
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            let callback = text(game, token, "spawnfunction");
            if !callback.is_empty() {
                set_text(game, token, "hip:finale_callback", &callback);
                later(game, token, wait, "hip:finale_callback");
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:finale_callback", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let callback = text(game, token, "hip:finale_callback");
            match callback.as_str() {
                "info_startendtext_use" => {
                    emit(game, "finale", "advance", None, [0.0, 0.0, 0.0]);
                    Ok(())
                }
                "SUB_UseTargets" => game.use_targets(token, game.entity(token).and_then(|e| e.activator)),
                "SUB_Remove" => game.remove(token),
                "SUB_Null" => Ok(()),
                _ => {
                    let previous = game.classname(token);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.classname = callback.clone();
                    }
                    let result = game.spawn_entity(token);
                    if game.is_live(token) {
                        if let Some(actor) = game.entity_mut(token) {
                            actor.classname = previous;
                        }
                    }
                    result
                }
            }
        }));
        h
    })?;
    let _ = pack;
    set_spawn(game, "effect_finale", Arc::new(|game, token| {
        if game.deathmatch != 0 {
            return game.remove(token);
        }
        if let Some(actor) = game.entity_mut(token) {
            let mangle = actor.mangle;
            actor.angles = mangle;
            actor.use_ = Some("hip:effect_finale".to_string());
        }
        set_num(game, token, "finale_state", 0.0);
        Ok(())
    }))?;
    set_spawn(game, "info_startendtext", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.use_ = Some("hip:start_end_text".to_string());
        }
        Ok(())
    }))?;
    Ok(())
}

// ---- hipnotic-hazards.ts ----

fn mine_speed_for(game: &Q1EntityServices, in_front: bool) -> f64 {
    let skill = game.skill;
    skill as f64 * 50.0 + if in_front { 50.0 } else { 150.0 }
}

fn mine_explode(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    game.radius_damage(token, Some(token), 110.0, None, "direct")?;
    let origin = origin(game, token);
    emit(game, "sound", "weapons/r_exp3.wav", Some(token), origin);
    emit(game, "explosion", "", Some(token), origin);
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = [0.0, 0.0, 0.0];
        actor.touch = None;
        actor.model = "progs/s_explod.spr".to_string();
        actor.solid = "none".to_string();
        actor.frame = 0;
    }
    later(game, token, 0.1, "base:explosion_frame");
    Ok(())
}

fn mine_home(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
    if let Some(actor) = game.entity_mut(token) {
        actor.frame = (frame + 1) % 9;
    }
    later(game, token, 0.2, "hip:mine_home");
    if num(game, token, "search_time") < game.time {
        set_num(game, token, "search_time", game.time + MINE_SEARCH_DELAY);
    }
    let enemy = get_ref(game, token, "enemy");
    let target = enemy.and_then(|t| game.entity(t).map(|e| e.origin));
    match target {
        None => {
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = [0.0, 0.0, 0.0];
            }
            Ok(())
        }
        Some(to) => {
            let from = origin(game, token);
            let direction = vnormalize(vsub(vadd(to, [0.0, 0.0, 10.0]), from));
            let speed = mine_speed_for(game, true);
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = vscale(direction, speed);
            }
            Ok(())
        }
    }
}

fn lightning_damage_event(game: &Q1EntityServices, token: u64, origin_end: [f64; 3], amount: f64) {
    emit(game, "particles", &format!("{}:{}", LIGHTNING_COLOR, f(amount * 4.0)), Some(token), origin_end);
}

fn lightning_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
    if game.time > delay {
        return game.remove(token);
    }
    let end = vec_field(game, token, "oldorigin");
    lightning_damage_event(game, token, end, game.entity(token).map(|e| e.damage).unwrap_or(0.0));
    later(game, token, 0.1, "hip:lightning_bolt");
    Ok(())
}

fn tesla_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if num(game, token, "hazard_state") == 0.0 {
        later(game, token, TESLA_IDLE, "hip:tesla_think");
        return Ok(());
    }
    let state = num(game, token, "attack_state") as i32;
    match state {
        0 => {
            set_num(game, token, "attack_state", 1.0);
            later(game, token, 0.25, "hip:tesla_think");
        }
        1 => {
            set_num(game, token, "attack_state", 2.0);
            later(game, token, 1.0, "hip:tesla_think");
        }
        2 => {
            set_num(game, token, "attack_state", 3.0);
            later(game, token, 0.2, "hip:tesla_think");
        }
        _ => {
            set_num(game, token, "attack_state", 0.0);
            let classname = game.classname(token);
            if classname == "trap_gods_wrath" {
                game.cancel(token);
            } else {
                later(game, token, 0.1, "hip:tesla_think");
            }
        }
    }
    Ok(())
}

pub fn register_mission_hipnotic_hazards(game: &mut Q1EntityServices) -> Result<(), String> {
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
                if game.host.is_player(a) {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.fields.insert("enemy".to_string(), a.to_string());
                    }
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
            game.use_targets(token, attacker)?;
            mine_explode(game, token)
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let amount = health(game, token) + 10.0;
            game.damage(other, token, Some(token), amount, "direct")?;
            mine_explode(game, token)
        }));
        h
    })?;
    set_spawn(game, "trap_spike_mine", Arc::new(|game, token| {
        let skill = game.skill;
        if let Some(actor) = game.entity_mut(token) {
            actor.fields.insert("deathtype".to_string(), "$qc_suicide_mine".to_string());
            actor.model = "progs/spikmine.mdl".to_string();
            actor.solid = "bbox".to_string();
            actor.movement = "flymissile".to_string();
            actor.angular_velocity = [-50.0, 100.0, 150.0];
            actor.max_health = if skill <= 1 { 200.0 } else { 400.0 };
            actor.frame = 0;
            actor.movement_flags |= 32;
            actor.touch = Some("hip:mine_explode".to_string());
            actor.die = Some("hip:mine_explode".to_string());
        }
        if game.deathmatch != 0 {
            return game.remove(token);
        }
        later(game, token, 0.2, "hip:mine_first");
        Ok(())
    }))?;
    register_named(game, "hip:lightning_bolt", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(lightning_think));
        h
    })?;
    register_named(game, "hip:lightning_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            set_num(game, token, "pausetime", game.time + 0.1);
            later(game, token, 0.25, "hip:lightning_first");
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:hazard_switch", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let state = 1.0 - num(game, token, "hazard_state");
            set_num(game, token, "hazard_state", state);
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:lightning_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            later(game, token, 0.2, "hip:lightning_think");
            Ok(())
        }));
        h
    })?;
    for classname in ["trap_lightning", "trap_lightning_triggered", "trap_lightning_switched"] {
        set_spawn(game, classname, Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert("deathtype".to_string(), "$qc_suicide_electrocuted".to_string());
                if actor.wait == 0.0 { actor.wait = 1.0; }
                if actor.damage == 0.0 { actor.damage = 30.0; }
            }
            if num(game, token, "duration") == 0.0 { set_num(game, token, "duration", 0.1); }
            set_num(game, token, "cnt", 0.0);
            let hazard = if classname == "trap_lightning" { 1.0 } else { num(game, token, "state") };
            set_num(game, token, "hazard_state", hazard);
            set_num(game, token, "huntingcharmer", num(game, token, "nextthink"));
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(if classname == "trap_lightning_switched" { "hip:hazard_switch".to_string() } else { "hip:lightning_use".to_string() });
            }
            later(game, token, 0.25, "hip:lightning_first");
            Ok(())
        }))?;
    }
    register_named(game, "hip:tesla_bolt", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            later(game, token, 0.1, "hip:tesla_bolt");
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:tesla_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(tesla_think));
        h
    })?;
    for classname in ["trap_tesla_coil", "trap_gods_wrath"] {
        set_spawn(game, classname, Arc::new(move |game, token| {
            let skill = game.skill;
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert("deathtype".to_string(), if classname == "trap_gods_wrath" { "$qc_suicide_wrath".to_string() } else { "$qc_suicide_electrocuted".to_string() });
                if actor.wait == 0.0 { actor.wait = 2.0; }
                if actor.damage == 0.0 { actor.damage = 2.0 + 5.0 * skill as f64; }
            }
            if num(game, token, "duration") == 0.0 { set_num(game, token, "duration", -1.0); }
            if num(game, token, "distance") == 0.0 { set_num(game, token, "distance", 600.0); }
            let delay = if classname == "trap_gods_wrath" { 5.0 } else { -1.0 };
            if let Some(actor) = game.entity_mut(token) { actor.delay = delay; }
            set_num(game, token, "hazard_state", num(game, token, "state"));
            set_num(game, token, "attack_state", 0.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("hip:hazard_switch".to_string());
            }
            later(game, token, game.host.random(), "hip:tesla_think");
            if classname == "trap_gods_wrath" {
                if let Some(actor) = game.entity_mut(token) {
                    actor.wait = 0.0;
                    actor.use_ = Some("hip:wrath_use".to_string());
                }
                set_num(game, token, "hazard_state", 1.0);
                game.cancel(token);
            }
            Ok(())
        }))?;
    }
    register_named(game, "hip:gravity_well", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            set_num(game, token, "ltime", game.time);
            later(game, token, 0.1, "hip:gravity_well");
            Ok(())
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if finished > game.time { return Ok(()); }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            game.damage(other, token, Some(token), damage, "direct")?;
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = f(now + 0.2);
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "trap_gravity_well", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "trigger".to_string();
            actor.movement = "none".to_string();
            if actor.damage == 0.0 { actor.damage = 10000.0; }
            if actor.speed == 0.0 { actor.speed = 210.0; }
        }
        if num(game, token, "distance") == 0.0 { set_num(game, token, "distance", 600.0); }
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = Some("hip:gravity_well".to_string());
            actor.bounds_min = [-16.0, -16.0, -16.0];
            actor.bounds_max = [16.0, 16.0, 16.0];
        }
        set_num(game, token, "ltime", game.time);
        later(game, token, 0.1, "hip:gravity_well");
        Ok(())
    }))?;
    Ok(())
}

// ---- hipnotic-holes.ts ----

/// `sourceBulletHole`: at most ten `bullethole` sprites living 300s.
pub fn source_bullet_hole(game: &mut Q1EntityServices, shooter: u64, position: [f64; 3], normal: [f64; 3]) -> u64 {
    // TS: filter live bulletholes before creating the new one.
    let holes: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "bullethole" && game.is_live(e.token))
        .map(|e| e.token)
        .collect();
    // TS: forward comes from the shooter's body angles, not the new hole's angles.
    let shooter_angles = game.entity(shooter).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    let fwd = forward(shooter_angles);
    let direction = (-normal[0], -normal[1], normal[2]);
    let hole_angle = velocity_angles(direction);
    let hole = game.create("bullethole", None, None);
    if let Some(actor) = game.entity_mut(hole) {
        actor.model = "progs/s_bullet.spr".to_string();
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.origin = vsub(position, vscale(fwd, BULLET_HOLE_OFFSET));
        let (px, py, pz) = hole_angle;
        actor.angles = [px, py, pz];
        // POINT bounds (zero-size).
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
    }
    game.link(hole);
    game.schedule(hole, BULLET_HOLE_LIFETIME, "hip:remove_bullethole");
    let mut all_holes = holes;
    all_holes.push(hole);
    if all_holes.len() > BULLET_HOLE_LIMIT {
        let _ = game.remove(all_holes[0]);
    }
    hole
}

pub fn register_mission_hipnotic_holes(game: &mut Q1EntityServices) -> Result<(), String> {
    // TS: worldPrecaches push precacheModel("progs/s_bullet.spr").
    let _ = game.precaches.model_checked("progs/s_bullet.spr");
    register_named(game, "hip:remove_bullethole", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| game.remove(token)));
        h
    })?;
    Ok(())
}

// ---- hipnotic-misc.ts ----

fn hip_explode(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    game.use_targets(token, game.entity(token).and_then(|e| e.activator))?;
    let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
    let path = if damage < 120.0 { "misc/shortexp.wav" } else { "misc/longexpl.wav" };
    emit(game, "sound", path, Some(token), origin(game, token));
    game.radius_damage(token, game.entity(token).and_then(|e| e.owner), damage, Some(token), "direct")?;
    if (spawnflags(game, token) & 1) != 0 {
        emit(game, "explosion", "", Some(token), origin(game, token));
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.touch = None;
        actor.model = "progs/s_explod.spr".to_string();
        actor.frame = 0;
        actor.velocity = [0.0, 0.0, 0.0];
    }
    later(game, token, 0.1, "base:explosion_frame");
    Ok(())
}

/// `becomeExplosion`: turn `token` into the short-lived `s_explod.spr`.
fn hip_become_explosion(game: &mut Q1EntityServices, token: u64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.touch = None;
        actor.model = "progs/s_explod.spr".to_string();
        actor.frame = 0;
        actor.velocity = [0.0, 0.0, 0.0];
    }
    later(game, token, 0.1, "base:explosion_frame");
}

fn hip_multi_explode(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.25);
    later(game, token, wait, "hip:multi_explode");
    if num(game, token, "explosion_state") == 0.0 {
        set_num(game, token, "explosion_state", 1.0);
        set_num(game, token, "duration", game.time + num(game, token, "duration"));
        game.use_targets(token, game.entity(token).and_then(|e| e.activator))?;
    }
    if game.time > num(game, token, "duration") {
        return game.remove(token);
    }
    // TS: random point inside the spawner's origin ± bounds.
    let spawner_origin = origin(game, token);
    let (bmin, bmax) = game
        .entity(token)
        .map(|e| (e.bounds_min, e.bounds_max))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    let min = [spawner_origin[0] + bmin[0], spawner_origin[1] + bmin[1], spawner_origin[2] + bmin[2]];
    let max = [spawner_origin[0] + bmax[0], spawner_origin[1] + bmax[1], spawner_origin[2] + bmax[2]];
    let rand_origin = [
        min[0] + game.host.random() * (max[0] - min[0]),
        min[1] + game.host.random() * (max[1] - min[1]),
        min[2] + game.host.random() * (max[2] - min[2]),
    ];
    let explosion = game.create("hip_explosion", None, None);
    let owner = game.entity(token).and_then(|e| e.owner);
    let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
    if let Some(actor) = game.entity_mut(explosion) {
        actor.owner = owner;
        actor.damage = damage;
        actor.origin = rand_origin;
    }
    game.link(explosion);
    emit(game, "sound", "misc/shortexp.wav", Some(explosion), rand_origin);
    // TS: radiusDamage(explosion, entity.owner, damage, explosion, null) — ignore the explosion itself.
    game.radius_damage(explosion, owner, damage, Some(explosion), "direct")?;
    if (spawnflags(game, token) & 1) != 0 {
        emit(game, "explosion", "", Some(explosion), rand_origin);
    }
    hip_become_explosion(game, explosion);
    Ok(())
}

/// `multiExplosion` (`hipnotic-misc.ts`): spawner `hip_multi_explosion`
/// with `wait = pause`, `owner = world`, `duration`/`volume`, and
/// ±`radius` bounds, then the first `multiExplode`.
pub fn multi_explosion(
    game: &mut Q1EntityServices,
    _source: u64,
    origin: [f64; 3],
    radius: f64,
    damage: f64,
    duration: f64,
    pause: f64,
    volume: f64,
) -> u64 {
    let entity = game.create("hip_multi_explosion", None, None);
    let world_owner = game.world_token;
    if let Some(actor) = game.entity_mut(entity) {
        actor.damage = damage;
        actor.wait = pause;
        actor.owner = world_owner;
        actor.origin = origin;
        actor.bounds_min = [-radius, -radius, -radius];
        actor.bounds_max = [radius, radius, radius];
    }
    set_num(game, entity, "duration", duration);
    set_num(game, entity, "volume", volume);
    let _ = hip_multi_explode(game, entity);
    entity
}

pub fn register_mission_hipnotic_misc(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:play_sound", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(20.0);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(2.0);
            later(game, token, delay.max(wait * game.host.random()), "hip:play_sound");
            let path = text(game, token, "noise");
            let origin = origin(game, token);
            emit(game, "sound", &path, Some(token), origin);
            Ok(())
        }));
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let path = text(game, token, "noise");
            let origin = origin(game, token);
            emit(game, "sound", &path, Some(token), origin);
            Ok(())
        }));
        h
    })?;
    for classname in ["play_sound", "play_sound_triggered", "random_thunder", "random_thunder_triggered"] {
        set_spawn(game, classname, Arc::new(move |game, token| {
            if classname.starts_with("random_thunder") {
                set_text(game, token, "noise", "ambience/thunder1.wav");
                set_num(game, token, "impulse", 6.0);
            }
            if num(game, token, "volume") == 0.0 {
                set_num(game, token, "volume", 1.0);
            }
            if !classname.ends_with("_triggered") {
                if let Some(actor) = game.entity_mut(token) {
                    if actor.wait == 0.0 { actor.wait = 20.0; }
                    if actor.delay == 0.0 { actor.delay = 2.0; }
                }
                let delay = game.entity(token).map(|e| e.delay).unwrap_or(2.0);
                let wait = game.entity(token).map(|e| e.wait).unwrap_or(20.0);
                later(game, token, delay.max(wait * game.host.random()), "hip:play_sound");
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("hip:play_sound".to_string());
            }
            Ok(())
        }))?;
    }
    for (classname, path) in [
        ("ambient_humming", "humming"),
        ("ambient_rushing", "rushing"),
        ("ambient_running_water", "runwater"),
        ("ambient_fan_blowing", "fanblow"),
        ("ambient_waterfall", "waterfal"),
        ("ambient_riftpower", "riftpowr"),
    ] {
        set_spawn(game, classname, Arc::new(move |game, token| {
            let volume = num_default(game, token, "volume", 0.5);
            emit(game, "ambient", &format!("ambient/{path}.wav:{}:{}", f(volume), f(3.0)), Some(token), origin(game, token));
            Ok(())
        }))?;
    }
    set_spawn(game, "info_command", Arc::new(|game, token| {
        let message = text(game, token, "message");
        if !message.is_empty() {
            emit(game, "server-command", &message, None, [0.0, 0.0, 0.0]);
        }
        Ok(())
    }))?;
    register_named(game, "hip:explode", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_explode));
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.activator = activator;
                if actor.delay == 0.0 {
                    // fall through to immediate explode below
                }
            }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                return hip_explode(game, token);
            }
            if let Some(actor) = game.entity_mut(token) { actor.delay = 0.0; }
            later(game, token, delay, "hip:explode");
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:multi_explode", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_multi_explode));
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            if let Some(actor) = game.entity_mut(token) { actor.activator = activator; }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
            if delay == 0.0 {
                return hip_multi_explode(game, token);
            }
            if let Some(actor) = game.entity_mut(token) { actor.delay = 0.0; }
            later(game, token, delay, "hip:multi_explode");
            Ok(())
        }));
        h
    })?;
    for classname in ["func_exploder", "func_multi_exploder"] {
        set_spawn(game, classname, Arc::new(move |game, token| {
            let multi = classname == "func_multi_exploder";
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.damage = if damage == 0.0 { 120.0 } else { damage.max(0.0) };
                if actor.speed == 0.0 { actor.speed = 1.0; }
            }
            if num(game, token, "volume") == 0.0 {
                set_num(game, token, "volume", if multi { 0.5 } else { 1.0 });
            }
            if multi {
                if let Some(actor) = game.entity_mut(token) {
                    actor.model = String::new();
                    actor.movement = "none".to_string();
                    if actor.wait == 0.0 { actor.wait = 0.25; }
                }
                if num(game, token, "duration") == 0.0 { set_num(game, token, "duration", 1.0); }
                set_num(game, token, "explosion_state", 0.0);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some(if multi { "hip:multi_explode".to_string() } else { "hip:explode".to_string() });
            }
            Ok(())
        }))?;
    }
    register_named(game, "hip:rubble_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if num(game, token, "ltime") < num(game, token, "pausetime") { return Ok(()); }
            game.damage(other, token, game.entity(token).and_then(|e| e.owner), 10.0, "direct")?;
            emit(game, "sound", "zombie/z_hit.wav", Some(token), origin(game, token));
            set_num(game, token, "pausetime", num(game, token, "ltime") + 0.1);
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:rubble_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let count = game.entity(token).map(|e| e.count).unwrap_or(0.0).max(1.0) as i32;
            for _ in 0..count {
                let which = if num(game, token, "cnt") != 0.0 {
                    num(game, token, "cnt") as i32
                } else {
                    (1.0 + 3.0 * game.host.random()).floor() as i32
                };
                let model = format!("progs/rubble{}.mdl", if which == 1 { 1 } else if which == 2 { 3 } else { 2 });
                let piece = game.create("hip_rubble", None, None);
                let base = origin(game, token);
                let rubble_velocity = [
                    f(70.0 * (game.host.random() * 2.0 - 1.0)),
                    f(70.0 * (game.host.random() * 2.0 - 1.0)),
                    f(140.0 + 70.0 * game.host.random()),
                ];
                let rubble_angular = [game.host.random() * 600.0, game.host.random() * 600.0, game.host.random() * 600.0];
                if let Some(actor) = game.entity_mut(piece) {
                    actor.model = model;
                    actor.movement = "bounce".to_string();
                    actor.solid = "bbox".to_string();
                    actor.origin = base;
                    actor.velocity = rubble_velocity;
                    actor.angular_velocity = rubble_angular;
                    actor.touch = Some("hip:rubble_touch".to_string());
                }
                set_num(game, piece, "ltime", game.time);
                set_num(game, token, "pausetime", game.time);
                later(game, piece, 13.0 + game.host.random() * 10.0, "SUB_Remove");
            }
            Ok(())
        }));
        h
    })?;
    for (index, classname) in ["func_rubble", "func_rubble1", "func_rubble2", "func_rubble3"].iter().enumerate() {
        set_spawn(game, classname, Arc::new(move |game, token| {
            set_num(game, token, "cnt", index as f64);
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("hip:rubble_use".to_string());
            }
            Ok(())
        }))?;
    }
    register_named(game, "hip:earthquake", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let world = game.world_token;
            if let Some(world_token) = world {
                let damage = game.entity(token).map(|e| e.damage).unwrap_or(EARTHQUAKE_DAMAGE);
                let current = num(game, world_token, "hip:earthquake");
                set_num(game, world_token, "hip:earthquake", current.max(game.time + damage));
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "func_earthquake", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            if actor.damage == 0.0 { actor.damage = EARTHQUAKE_DAMAGE; }
            actor.use_ = Some("hip:earthquake".to_string());
        }
        if let Some(world) = game.world_token {
            set_num(game, world, "hip:quakeactive", 0.0);
        }
        Ok(())
    }))?;
    Ok(())
}

// ---- rotate-targets.ts ----

/// `normalizeAngles`: wrap into [0, 360), frounded.
pub fn normalize_angles_live(angles: [f64; 3]) -> [f64; 3] {
    normalize_angles(angles)
}

/// `linkRotateTargets`: stash oldorigin on targets, set rotate_type.
fn link_rotate_targets(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let center_origin = origin(game, token);
    set_vec(game, token, "oldorigin", center_origin);
    let target = text(game, token, "target");
    let targets = game.find(&target);
    for target_token in targets {
        let classname = game.classname(target_token);
        let wall = classname == "func_movewall";
        let body_origin = origin(game, target_token);
        let center = if wall {
            let actor = game.entity(target_token);
            let (min, max) = (actor.map(|e| e.bounds_min).unwrap_or([0.0; 3]), actor.map(|e| e.bounds_max).unwrap_or([0.0; 3]));
            vadd(body_origin, vscale(vadd(min, max), 0.5))
        } else {
            body_origin
        };
        let relative = vsub(center, center_origin);
        set_vec(game, target_token, "oldorigin", relative);
        set_vec(game, target_token, "neworigin", relative);
        set_num(game, target_token, "rotate_type", rotate_type(&classname) as f64);
        if wall || classname == "rotate_object" {
            if let Some(actor) = game.entity_mut(target_token) {
                actor.owner = Some(token);
            }
        }
    }
    Ok(())
}

fn rotate_targets(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let body_angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let body_origin = origin(game, token);
    let oldorigin = vec_field(game, token, "oldorigin");
    let forward = movedir_of(body_angles);
    // Identity-basis approximation: forward/right/up from movedir axes.
    let right = [f(-forward[1]), f(forward[0]), 0.0];
    let up = [0.0, 0.0, 1.0];
    let target = text(game, token, "target");
    let targets = game.find(&target);
    for target_token in targets {
        let old = vec_field(game, target_token, "oldorigin");
        let type_ = num(game, target_token, "rotate_type") as i32;
        let next = vadd(vadd(vscale(forward, old[0]), vscale(right, -old[1])), vscale(up, old[2]));
        if type_ == 1 {
            let next2 = vadd(vsub(body_origin, oldorigin), vsub(next, old));
            set_vec(game, target_token, "neworigin", next2);
            let current = origin(game, target_token);
            if let Some(actor) = game.entity_mut(target_token) {
                actor.velocity = vscale(vsub(next2, current), ROTATE_WALL_VELOCITY);
            }
        } else {
            set_vec(game, target_token, "neworigin", next);
            if type_ == 0 {
                if let Some(actor) = game.entity_mut(target_token) {
                    actor.angles = body_angles;
                }
            }
            if let Some(actor) = game.entity_mut(target_token) {
                actor.origin = vadd(next, body_origin);
            }
        }
    }
    Ok(())
}

fn rotate_targets_final(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let target = text(game, token, "target");
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let targets = game.find(&target);
    for target_token in targets {
        let type_ = num(game, target_token, "rotate_type") as i32;
        if let Some(actor) = game.entity_mut(target_token) {
            actor.velocity = [0.0, 0.0, 0.0];
            if type_ == 0 {
                actor.angles = angles;
            }
        }
    }
    Ok(())
}

fn damage_on_targets(game: &mut Q1EntityServices, token: u64, damage: f64) -> Result<(), String> {
    let target = text(game, token, "target");
    let targets = game.find(&target);
    for target_token in targets {
        let classname = game.classname(target_token);
        if classname == "trigger_hurt" || classname == "func_movewall" {
            if let Some(actor) = game.entity_mut(target_token) {
                actor.damage = damage;
            }
        }
    }
    Ok(())
}

// ---- hipnotic-rotate.ts ----

fn hip_rotate_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let mut elapsed = game.time - num(game, token, "ltime");
    set_num(game, token, "ltime", game.time);
    let state = num(game, token, "rotate_state") as i32;
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
    let cnt = num(game, token, "cnt");
    let (new_count, scaled, done) = continuous_scale(state, count, cnt, elapsed);
    if done {
        rotate_targets_final(game, token)?;
        set_num(game, token, "rotate_state", 1.0);
        game.cancel(token);
        return Ok(());
    }
    if state == 2 || state == 3 {
        if let Some(actor) = game.entity_mut(token) {
            actor.count = new_count;
        }
        elapsed = scaled;
    }
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let rotate = vec_field(game, token, "rotate");
    if let Some(actor) = game.entity_mut(token) {
        actor.angles = normalize_angles(vadd(angles, vscale(rotate, elapsed)));
    }
    rotate_targets(game, token)?;
    later(game, token, ROTATE_THINK, "hip:rotate_entity");
    Ok(())
}

fn hip_rotate_use(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
    if let Some(actor) = game.entity_mut(token) {
        actor.frame = 1 - frame;
    }
    let state = num(game, token, "rotate_state") as i32;
    let sf = spawnflags(game, token);
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
    let next = continuous_use(state, sf, speed);
    set_num(game, token, "rotate_state", next as f64);
    if next == 2 {
        set_num(game, token, "ltime", game.time);
        if let Some(actor) = game.entity_mut(token) {
            actor.count = 0.0;
        }
        later(game, token, ROTATE_THINK, "hip:rotate_entity");
    }
    if (state == 0 && (sf & 1) != 0 && speed == 0.0) || next == 1 {
        game.cancel(token);
    }
    Ok(())
}

fn hip_rotate_door_think(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let elapsed = game.time - num(game, token, "ltime");
    set_num(game, token, "ltime", game.time);
    let moving = game.time < num(game, token, "endtime");
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let rotate = vec_field(game, token, "rotate");
    let dest = vec_field(game, token, "dest");
    if let Some(actor) = game.entity_mut(token) {
        actor.angles = if moving { vadd(angles, vscale(rotate, elapsed)) } else { dest };
    }
    rotate_targets(game, token)?;
    later(game, token, ROTATE_DOOR_THINK, if moving { "hip:rotate_door" } else { "hip:rotate_door_done" });
    Ok(())
}

fn hip_rotate_train_next(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    set_num(game, token, "rotate_state", 4.0);
    let path = text(game, token, "path");
    let targets = game.find(&path);
    let Some(target) = targets.first().copied() else {
        return Err("rotate_train_next: next target is not path_rotate".to_string());
    };
    if game.classname(target) != "path_rotate" {
        return Err("rotate_train_next: next target is not path_rotate".to_string());
    }
    let _goal = get_ref(game, token, "goalentity");
    set_ref(game, token, "goalentity", Some(target));
    let next_path = text(game, target, "target");
    if next_path.is_empty() {
        return Err("rotate_train_next: no next target".to_string());
    }
    set_text(game, token, "path", &next_path);
    set_num(game, token, "rotate_state", 1.0);
    set_vec(game, token, "finaldest", origin(game, target));
    let delta = vsub(origin(game, target), origin(game, token));
    let distance = f(delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    if distance == 0.0 {
        set_num(game, token, "endtime", num(game, token, "ltime") + 0.1);
        return Ok(());
    }
    let sf = spawnflags(game, target);
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
    let goal_speed = game.entity(target).map(|e| e.speed).unwrap_or(0.0);
    let travel = train_travel(sf, goal_speed, distance, speed);
    if travel < 0.1 {
        set_num(game, token, "endtime", num(game, token, "ltime") + 0.1);
        return Ok(());
    }
    set_num(game, token, "endtime", num(game, token, "ltime") + travel);
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = vscale(delta, f(1.0 / travel));
    }
    let target_sf = spawnflags(game, target);
    if (target_sf & 64) != 0 {
        let target_damage = game.entity(target).map(|e| e.damage).unwrap_or(0.0);
        damage_on_targets(game, token, target_damage)?;
    }
    Ok(())
}

pub fn register_mission_hipnotic_rotate(game: &mut Q1EntityServices) -> Result<(), String> {
    set_spawn(game, "info_rotate", Arc::new(|game, token| {
        later(game, token, 2.0, "SUB_Remove");
        Ok(())
    }))?;
    set_spawn(game, "path_rotate", Arc::new(|_game, _token| Ok(())))?;
    set_spawn(game, "rotate_object", Arc::new(|_game, token| {
        if let Some(actor) = _game.entity_mut(token) {
            actor.solid = "none".to_string();
            actor.movement = "none".to_string();
        }
        Ok(())
    }))?;
    register_named(game, "hip:rotate_entity", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_rotate_think));
        h.use_ = Some(Arc::new(|game, token, _other, _activator| hip_rotate_use(game, token)));
        h
    })?;
    register_named(game, "hip:rotate_first", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            link_rotate_targets(game, token)?;
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("hip:rotate_entity".to_string());
            }
            let continuous = (spawnflags(game, token) & 2) != 0;
            set_num(game, token, "rotate_state", if continuous { 0.0 } else { 1.0 });
            if continuous {
                set_num(game, token, "ltime", game.time);
                later(game, token, ROTATE_THINK, "hip:rotate_entity");
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "func_rotate_entity", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
            actor.movement = "none".to_string();
            if actor.speed != 0.0 {
                actor.fields.insert("cnt".to_string(), format!("{}", f(1.0 / actor.speed)));
            }
        }
        set_num(game, token, "ltime", game.time);
        later(game, token, 0.1, "hip:rotate_first");
        Ok(())
    }))?;
    register_named(game, "hip:rotate_door", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_rotate_door_think));
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let state = num(game, token, "rotate_state") as i32;
            if state != 4 && state != 5 { return Ok(()); }
            if num(game, token, "cnt") == 0.0 {
                set_num(game, token, "cnt", 1.0);
                link_rotate_targets(game, token)?;
            }
            let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
            let (dest1, dest2) = match game.entity(token) {
                Some(e) => (e.dest1, e.dest2),
                None => ([0.0; 3], [0.0; 3]),
            };
            let (destination, start) = if state == 4 { (dest2, dest1) } else { (dest1, dest2) };
            set_vec(game, token, "dest", destination);
            set_num(game, token, "rotate_state", if state == 4 { 6.0 } else { 7.0 });
            let speed = game.entity(token).map(|e| e.speed).unwrap_or(2.0);
            set_vec(game, token, "rotate", reverse_rotate(destination, start, speed));
            let noise = text(game, token, "noise2");
            let origin = origin(game, token);
            emit(game, "sound", &noise, Some(token), origin);
            set_num(game, token, "endtime", game.time + speed);
            set_num(game, token, "ltime", game.time);
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = 1 - frame;
            }
            later(game, token, ROTATE_DOOR_THINK, "hip:rotate_door");
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:rotate_door_done", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            set_num(game, token, "ltime", game.time);
            let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
            let dest = vec_field(game, token, "dest");
            let state = num(game, token, "rotate_state");
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = 1 - frame;
                actor.angles = dest;
            }
            if state == 6.0 {
                set_num(game, token, "rotate_state", 5.0);
            } else if (spawnflags(game, token) & 1) != 0 {
                // reverse the group via target event on own target
            } else {
                set_num(game, token, "rotate_state", 4.0);
            }
            let noise = text(game, token, "noise3");
            let origin = origin(game, token);
            emit(game, "sound", &noise, Some(token), origin);
            rotate_targets_final(game, token)
        }));
        h
    })?;
    set_spawn(game, "func_rotate_door", Arc::new(|game, token| {
        if text(game, token, "target").is_empty() {
            return Err("rotate_door without target".to_string());
        }
        let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
        if let Some(actor) = game.entity_mut(token) {
            actor.dest1 = [0.0; 3];
            actor.dest2 = angles;
            actor.angles = [0.0; 3];
            if actor.speed == 0.0 { actor.speed = 2.0; }
            if actor.damage == 0.0 { actor.damage = 2.0; }
            actor.sounds = if actor.sounds == 0.0 { 1.0 } else { actor.sounds };
            actor.solid = "none".to_string();
            actor.movement = "none".to_string();
            actor.use_ = Some("hip:rotate_door".to_string());
        }
        set_num(game, token, "cnt", 0.0);
        set_num(game, token, "rotate_state", 4.0);
        let sounds = game.entity(token).map(|e| e.sounds as i32).unwrap_or(1);
        set_text(game, token, "noise2", if sounds == 2 { "doors/airdoor1.wav" } else if sounds == 3 { "doors/basesec1.wav" } else { "doors/winch2.wav" });
        set_text(game, token, "noise3", if sounds == 2 { "doors/airdoor2.wav" } else if sounds == 3 { "doors/basesec2.wav" } else { "doors/drclos4.wav" });
        Ok(())
    }))?;
    register_named(game, "hip:movewall", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            set_num(game, token, "ltime", game.time);
            later(game, token, ROTATE_THINK, "hip:movewall");
            Ok(())
        }));
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let owner = game.entity(token).and_then(|e| e.owner);
            let Some(owner_token) = owner else { return Ok(()); };
            let finished = game.entity(owner_token).map(|e| e.attack_finished).unwrap_or(0.0);
            if game.time < finished { return Ok(()); }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0).max(game.entity(owner_token).map(|e| e.damage).unwrap_or(0.0));
            if damage != 0.0 {
                game.damage(other, token, Some(owner_token), damage, "direct")?;
                let now = game.time;
                if let Some(actor) = game.entity_mut(owner_token) {
                    actor.attack_finished = f(now + 0.5);
                }
            }
            Ok(())
        }));
        h.blocked = Some(Arc::new(|game, token, other| {
            let owner = game.entity(token).and_then(|e| e.owner);
            let Some(owner_token) = owner else { return Ok(()); };
            let finished = game.entity(owner_token).map(|e| e.attack_finished).unwrap_or(0.0);
            if game.time < finished { return Ok(()); }
            let now = game.time;
            if let Some(actor) = game.entity_mut(owner_token) {
                actor.attack_finished = f(now + 0.5);
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0).max(game.entity(owner_token).map(|e| e.damage).unwrap_or(0.0));
            if damage != 0.0 {
                game.damage(other, token, Some(owner_token), damage, "direct")?;
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "func_movewall", Arc::new(|game, token| {
        let sf = spawnflags(game, token);
        if let Some(actor) = game.entity_mut(token) {
            actor.movement = "push".to_string();
            actor.solid = if (sf & 4) != 0 { "none".to_string() } else { "bsp".to_string() };
            actor.angles = [0.0; 3];
            if actor.solid == "bsp" {
                actor.blocked = Some("hip:movewall".to_string());
            }
            if (sf & 2) != 0 {
                actor.touch = Some("hip:movewall".to_string());
            }
            if (sf & 1) == 0 {
                actor.model = String::new();
            }
        }
        set_num(game, token, "ltime", game.time);
        later(game, token, ROTATE_THINK, "hip:movewall");
        Ok(())
    }))?;
    register_named(game, "hip:rotate_train_next", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_rotate_train_next));
        h
    })?;
    set_spawn(game, "func_clock", Arc::new(|game, token| {
        set_num(game, token, "cnt", num(game, token, "cnt"));
        if let Some(actor) = game.entity_mut(token) {
            actor.count = if actor.count == 0.0 { 60.0 } else { actor.count };
        }
        set_num(game, token, "ltime", game.time);
        later(game, token, 0.1, "hip:clock_first");
        Ok(())
    }))?;
    Ok(())
}

// ---- hipnotic-spawn.ts ----

pub fn register_mission_hipnotic_spawn(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:spawn_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            later(game, token, 1.0, "hip:spawn_think");
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:spawn_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let master = get_ref(game, token, "spawnmaster");
            let Some(master_token) = master else {
                return Err("func_spawn lost its initialized master".to_string());
            };
            if !game.is_live(master_token) {
                return Err("func_spawn lost its initialized master".to_string());
            }
            let model = text(game, master_token, "spawnmodel");
            if let Some(actor) = game.entity_mut(master_token) {
                actor.model = model;
            }
            let silent = num(game, token, "spawnsilent");
            if silent == 0.0 {
                emit(game, "teleport-fog", "", Some(master_token), origin(game, master_token));
            }
            if num(game, token, "spawnmulti") == 0.0 {
                game.remove(token)?;
            }
            Ok(())
        }));
        h
    })?;
    for classname in ["func_spawn", "func_spawn_small"] {
        set_spawn(game, classname, Arc::new(|game, token| {
            let func = text(game, token, "spawnfunction");
            let master_class = if func.is_empty() {
                let chance = game.host.random();
                let (dog, ogre, demon, zombie, shambler) = (
                    game.create("monster_dog", None, None),
                    game.create("monster_ogre", None, None),
                    game.create("monster_demon1", None, None),
                    game.create("monster_zombie", None, None),
                    game.create("monster_shambler", None, None),
                );
                let token_origin = origin(game, token);
                for temp in [dog, ogre, demon, zombie, shambler] {
                    if let Some(actor) = game.entity_mut(temp) {
                        actor.origin = token_origin;
                        actor.solid = "none".to_string();
                        actor.model = String::new();
                    }
                    later(game, temp, 1.0, "hip:spawn_think");
                }
                if chance < 0.5 { dog } else if chance < 0.8 { ogre } else if chance < 0.92 { demon } else if chance < 0.97 { zombie } else { shambler }
            } else {
                let spawn_class = text(game, token, "spawnclassname");
                if spawn_class.is_empty() {
                    return Err("No spawnclassname defined".to_string());
                }
                game.create(&spawn_class, None, None)
            };
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "none".to_string();
                actor.movement = "none".to_string();
                actor.model = String::new();
                actor.use_ = Some("hip:spawn_use".to_string());
                actor.fields.insert("spawnmaster".to_string(), master_class.to_string());
            }
            Ok(())
        }))?;
    }
    Ok(())
}

// ---- hipnotic-train.ts ----

fn hip_train_next(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let corner_target = text(game, token, "target");
    let corners = game.find(&corner_target);
    let Some(corner) = corners.first().copied() else {
        return Err(format!("hip_train_next: missing {corner_target}"));
    };
    let corner_speed = game.entity(corner).map(|e| e.speed).unwrap_or(0.0);
    set_num(game, token, "cnt", corner_speed);
    let next_target = text(game, corner, "target");
    if next_target.is_empty() {
        return Err("hip_train_next: no next target".to_string());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.target = next_target;
    }
    let noise = text(game, token, "noise1");
    emit(game, "sound", &noise, Some(token), origin(game, token));
    let corner_wait = game.entity(corner).map(|e| e.wait).unwrap_or(0.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.wait = corner_wait;
    }
    let next = if corner_wait != 0.0 { "hip:train_wait" } else { "hip:train_next" };
    let ltime = num(game, token, "ltime");
    let current = num(game, token, "cnt");
    if current == -1.0 {
        let corner_origin = origin(game, corner);
        if let Some(actor) = game.entity_mut(token) {
            let min = actor.bounds_min;
            actor.origin = vsub(corner_origin, min);
        }
        game.schedule_at(token, f(ltime + 0.01), next);
        return Ok(());
    }
    if current > 0.0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.speed = current;
        }
    }
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
    let destination = vsub(origin(game, corner), game.entity(token).map(|e| e.bounds_min).unwrap_or([0.0; 3]));
    game.calc_move(token, destination, speed, next)
}

pub fn register_mission_hipnotic_train(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:train_next", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(hip_train_next));
        h
    })?;
    register_named(game, "hip:train_find", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let target = text(game, token, "target");
            let corners = game.find(&target);
            let Some(corner) = corners.first().copied() else {
                return Err(format!("hip_func_train_find: missing {target}"));
            };
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert("goalentity".to_string(), corner.to_string());
            }
            set_num(game, token, "cnt", game.entity(corner).map(|e| e.speed).unwrap_or(0.0));
            let corner_target = text(game, corner, "target");
            if let Some(actor) = game.entity_mut(token) {
                actor.target = corner_target;
            }
            let targetname = game.entity(token).map(|e| e.targetname.clone()).unwrap_or_default();
            if targetname.is_empty() {
                game.schedule_at(token, f(num(game, token, "ltime") + 0.1), "hip:train_next");
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:train_wait", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait != 0.0 {
                let noise = text(game, token, "noise");
                emit(game, "sound", &noise, Some(token), origin(game, token));
                if wait == -1.0 { return Ok(()); }
                if let Some(actor) = game.entity_mut(token) { actor.wait = 0.0; }
                game.schedule_at(token, f(num(game, token, "ltime") + wait), "hip:train_next");
            } else {
                game.schedule_at(token, f(num(game, token, "ltime") + 0.1), "hip:train_next");
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "hip:train_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            let velocity = game.entity(token).map(|e| e.velocity).unwrap_or([0.0; 3]);
            if velocity != [0.0; 3] { return Ok(()); }
            if let Some(actor) = game.entity_mut(token) { actor.activator = activator; }
            hip_train_next(game, token)
        }));
        h
    })?;
    register_named(game, "hip:train_blocked", {
        let mut h = Q1CallbackHandlers::none();
        h.blocked = Some(Arc::new(|game, token, other| {
            let finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if finished > game.time { return Ok(()); }
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = f(now + TRAIN_BLOCKED);
            }
            let damage = game.entity(token).map(|e| e.damage).unwrap_or(0.0);
            game.damage(other, token, Some(token), damage, "crush")
        }));
        h
    })?;
    set_spawn(game, "func_train2", Arc::new(|game, token| {
        if text(game, token, "target").is_empty() {
            return Err("func_train2 without a target".to_string());
        }
        apply_brush(game, token);
        if let Some(actor) = game.entity_mut(token) {
            if actor.speed == 0.0 { actor.speed = TRAIN_SPEED; }
            if actor.damage == 0.0 { actor.damage = TRAIN_DAMAGE; }
            actor.use_ = Some("hip:train_use".to_string());
            actor.blocked = Some("hip:train_blocked".to_string());
        }
        set_num(game, token, "cnt", 1.0);
        if text(game, token, "noise").is_empty() {
            let sounds = game.entity(token).map(|e| e.sounds).unwrap_or(0.0) as i32;
            set_text(game, token, "noise", if sounds == 1 { "plats/train2.wav" } else { "misc/null.wav" });
        }
        if text(game, token, "noise1").is_empty() {
            let sounds = game.entity(token).map(|e| e.sounds).unwrap_or(0.0) as i32;
            set_text(game, token, "noise1", if sounds == 1 { "plats/train1.wav" } else { "misc/null.wav" });
        }
        set_num(game, token, "ltime", game.time);
        game.schedule_at(token, f(game.time + 0.1), "hip:train_find");
        Ok(())
    }))?;
    register_named(game, "hip:bobbing_water", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let elapsed = game.time - num(game, token, "ltime");
            let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
            let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
            let mut next = f(count + speed * elapsed);
            if next > 360.0 { next -= 360.0; }
            if let Some(actor) = game.entity_mut(token) { actor.count = next; }
            set_num(game, token, "ltime", game.time);
            later(game, token, 0.02, "hip:bobbing_water");
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "func_bobbingwater", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
            actor.movement = "step".to_string();
            actor.count = 0.0;
            actor.speed = 360.0 / if actor.speed == 0.0 { 4.0 } else { actor.speed };
            actor.angles = [0.0; 3];
        }
        let height = game.entity(token).map(|e| e.bounds_max[2] - e.bounds_min[2]).unwrap_or(0.0);
        set_num(game, token, "cnt", height / 2.0);
        set_num(game, token, "ltime", game.time);
        later(game, token, 0.02, "hip:bobbing_water");
        Ok(())
    }))?;
    set_spawn(game, "func_pushable", Arc::new(|game, token| {
        apply_brush(game, token);
        let body_origin = origin(game, token);
        set_vec(game, token, "oldorigin", body_origin);
        let proxy = game.create("pushablewallproxy", None, None);
        let (min, max) = match game.entity(token) {
            Some(e) => (e.bounds_min, e.bounds_max),
            None => ([0.0; 3], [0.0; 3]),
        };
        let size = vscale(vsub(max, min), 0.5);
        let center = vadd(vscale(vadd(min, max), 0.5), [0.0, 0.0, 1.0]);
        set_vec(game, proxy, "oldorigin", center);
        if let Some(actor) = game.entity_mut(proxy) {
            actor.owner = Some(token);
            actor.solid = "bbox".to_string();
            actor.movement = "step".to_string();
            actor.origin = center;
            actor.bounds_min = vsub([-1.0, -1.0, 0.0], size);
            actor.bounds_max = vadd([1.0, 1.0, -2.0], size);
            actor.touch = Some("hip:pushable_touch".to_string());
        }
        Ok(())
    }))?;
    register_named(game, "hip:pushable_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let _ = other;
            let owner = game.entity(token).and_then(|e| e.owner);
            let Some(owner_token) = owner else { return Ok(()) };
            let old = vec_field(game, owner_token, "oldorigin");
            let current = origin(game, token);
            if let Some(actor) = game.entity_mut(owner_token) {
                actor.origin = vadd(old, vsub(current, old));
            }
            Ok(())
        }));
        h
    })?;
    Ok(())
}

// ---- rogue-ending.ts ----

fn rogue_remove_stuff(game: &mut Q1EntityServices) {
    let tokens: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "ltrail_start")
        .map(|e| e.token)
        .collect();
    for token in tokens {
        let _ = game.remove(token);
    }
    let core = game
        .entities
        .iter()
        .find(|e| e.classname == "item_time_core")
        .map(|e| e.token);
    let core_origin = core.map(|t| origin(game, t)).unwrap_or([0.0; 3]);
    emit(game, "colored-explosion", &format!("{}:{}", 230, 5), None, core_origin);
    if let Some(core_token) = core {
        later(game, core_token, 0.1, "SUB_Remove");
    }
}

fn rogue_machine(game: &Q1EntityServices) -> Option<u64> {
    let world = game.world_token?;
    get_ref(game, world, "rogue:theMachine")
}

fn rogue_goal(game: &mut Q1EntityServices, token: u64, target: &str) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.target = target.to_string();
    }
    let points = game.find(target);
    let Some(point) = points.first().copied() else {
        return Err(format!("End sequence {target} placing screwed up!"));
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert("goalentity".to_string(), point.to_string());
        actor.fields.insert("movetarget".to_string(), point.to_string());
    }
    Ok(())
}

fn rogue_control(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let Some(world) = game.world_token else {
        return Err("Ending requires worldspawn".to_string());
    };
    let stage = num(game, world, "rogue:actorStage") as i32;
    match stage {
        0 => {
            rogue_goal(game, token, "point1")?;
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = 6;
            }
            set_num(game, world, "rogue:actorStage", 1.0);
            later(game, token, 0.1, "rogue:actor_run");
        }
        2 => {
            rogue_goal(game, token, "machine")?;
            set_num(game, world, "rogue:actorStage", 5.0);
            later(game, token, 0.1, "rogue:actor_fire1");
        }
        4 => {
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = 12;
            }
            later(game, token, 2.0, "rogue:actor_teleport");
        }
        3 => {
            if let Some(actor) = game.entity_mut(token) {
                let activator = actor.activator;
                actor.target = "timepod".to_string();
                let _ = activator;
            }
            game.use_targets(token, game.entity(token).and_then(|e| e.activator))?;
            rogue_goal(game, token, "point2")?;
            if let Some(actor) = game.entity_mut(token) {
                actor.frame = 6;
            }
            later(game, token, 0.1, "rogue:actor_run");
        }
        _ => {}
    }
    Ok(())
}

/// `startRogueEnding`: cutscene/camera sequence entry; returns true when started.
pub fn start_rogue_ending(game: &mut Q1EntityServices, player: u64) -> Result<bool, String> {
    let Some(world) = game.world_token else { return Ok(false) };
    if num(game, world, "rogue:cutscene_running") == 0.0 || num(game, world, "rogue:ending_started") != 0.0 {
        return Ok(false);
    }
    set_num(game, world, "rogue:ending_started", 1.0);
    let camera = game.find("cameraview").into_iter().next();
    let _cutscene = game.time + if game.coop || camera.is_none() { 3.0 } else { 10000000.0 };
    if game.coop || camera.is_none() {
        if let Some(body_origin) = game.entity(player).map(|e| e.origin) {
            emit(game, "cutscene", &format!("{:?}", vadd(body_origin, [0.0, 0.0, 48.0])), Some(player), body_origin);
        }
        emit(game, "finale", &mission_finale_text_for(false, "$qc_finale_coop"), None, [0.0; 3]);
        rogue_remove_stuff(game);
        if let Some(machine) = rogue_machine(game) {
            later(game, machine, 0.1, "rogue:time_crash");
        }
        return Ok(true);
    }
    emit(game, "finale", "", None, [0.0; 3]);
    let actor = game.create("actor", None, None);
    let player_origin = origin(game, player);
    let player_angles = game.entity(player).map(|e| e.angles).unwrap_or([0.0; 3]);
    if let Some(entity) = game.entity_mut(actor) {
        entity.owner = Some(player);
        entity.max_health = 100.0;
        entity.solid = "slidebox".to_string();
        entity.movement = "step".to_string();
        entity.model = "progs/player.mdl".to_string();
        entity.origin = player_origin;
        entity.angles = player_angles;
        entity.movement_flags |= 32;
        entity.ideal_yaw = entity.angles[1];
        entity.yaw_speed = 20.0;
    }
    if let Some(world_entity) = game.entity_mut(world) {
        world_entity.fields.insert("rogue:theActor".to_string(), actor.to_string());
    }
    later(game, actor, 0.1, "rogue:actor_control");
    Ok(true)
}

pub fn register_mission_rogue_ending(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:track_camera", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let world = game.world_token;
            let target_ref = world.and_then(|w| get_ref(game, w, "rogue:theActor"));
            let player = game.entity(token).and_then(|e| e.owner);
            let (Some(_), Some(player_token)) = (target_ref, player) else {
                return game.remove(token);
            };
            let _ = player_token;
            later(game, token, 0.1, "rogue:track_camera");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:actor_control", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_control));
        h
    })?;
    register_named(game, "rogue:actor_teleport", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            emit(game, "teleport-fog", "", Some(token), origin(game, token));
            if let Some(actor) = game.entity_mut(token) {
                actor.model = String::new();
            }
            later(game, token, 999999.0, "SUB_Null");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:actor_run", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let goal = get_ref(game, token, "goalentity");
            let targetname = goal.map(|g| game.entity(g).map(|e| e.targetname.clone()).unwrap_or_default()).unwrap_or_default();
            if targetname == "endpoint1" || targetname == "endpoint2" {
                if let Some(world) = game.world_token {
                    set_num(game, world, "rogue:actorStage", if targetname == "endpoint1" { 2.0 } else { 4.0 });
                }
                later(game, token, 0.1, "rogue:actor_control");
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.frame += 1;
                if actor.frame > 11 { actor.frame = 6; }
            }
            later(game, token, 0.1, "rogue:actor_run");
            Ok(())
        }));
        h
    })?;
    for stage in 1..=21 {
        register_named(game, &format!("rogue:actor_fire{stage}"), {
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.frame = if stage <= 6 { 106 + stage } else { 12 + ((stage - 7) % 5) } as i32;
                }
                if stage == 1 {
                    emit(game, "finale", &mission_finale_text_for(false, "$qc_finale_rogue_end"), None, [0.0; 3]);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.effects = 2;
                    }
                } else if stage == 5 {
                    rogue_remove_stuff(game);
                } else if stage == 6 {
                    if let Some(actor) = game.entity_mut(token) { actor.effects = 0; }
                } else if stage == 21 {
                    if let Some(world) = game.world_token {
                        set_num(game, world, "rogue:actorStage", 3.0);
                    }
                }
                let next = if stage == 21 { "rogue:actor_control".to_string() } else { format!("rogue:actor_fire{}", stage + 1) };
                later(game, token, if stage == 1 { 0.1 } else { 0.15 }, &next);
                Ok(())
            }));
            h
        })?;
    }
    Ok(())
}

// ---- rogue-hazards.ts ----

/// `rogueEarthquake`: random shove on grounded actors.
pub fn rogue_earthquake(game: &Q1EntityServices, token: u64, intensity: f64) {
    let grounded = game.entity(token).map(|e| e.ground.is_some()).unwrap_or(false);
    if !grounded { return; }
    let shove = |r: f64| f(r * intensity * 2.0 - intensity);
    emit(game, "quake-shove", &format!("{} {} {}", f(shove(game.host.random())), f(shove(game.host.random())), f(shove(game.host.random()))), Some(token), origin(game, token));
}

pub fn register_mission_rogue_hazards(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:quake_stop", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(world) = game.world_token {
                set_num(game, world, "rogue:earthquake_active", 0.0);
            }
            let sf = spawnflags(game, token);
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(60.0);
            later(game, token, quake_stop_delay(sf, game.host.random(), wait), "rogue:quake_start");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:quake_rumble", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0) < game.time {
                later(game, token, 0.1, "rogue:quake_stop");
                return Ok(());
            }
            emit(game, "sound", "equake/rumble.wav", Some(token), origin(game, token));
            later(game, token, 1.0, "rogue:quake_rumble");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:quake_start", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(world) = game.world_token {
                set_num(game, world, "rogue:earthquake_active", 1.0);
            }
            let sf = spawnflags(game, token);
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(20.0);
            let span = if (sf & 1) != 0 { game.host.random() * delay } else { delay };
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = f(now + span);
            }
            emit(game, "sound", "equake/rumble.wav", Some(token), origin(game, token));
            later(game, token, 1.0, "rogue:quake_rumble");
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "earthquake", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            if actor.delay == 0.0 { actor.delay = QUAKE_DELAY; }
            if actor.wait == 0.0 { actor.wait = QUAKE_WAIT; }
        }
        if num(game, token, "weapon") == 0.0 { set_num(game, token, "weapon", 40.0); }
        if let Some(world) = game.world_token {
            set_num(game, world, "rogue:earthquake_active", 0.0);
            set_num(game, world, "rogue:earthquake_intensity", num(game, token, "weapon") * 0.5);
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.bounds_min = [0.0; 3];
            actor.bounds_max = [0.0; 3];
        }
        later(game, token, 1.0, "rogue:quake_stop");
        Ok(())
    }))?;
    set_spawn(game, "trigger_earthquake", Arc::new(|game, token| {
        set_num(game, token, "weapon", (num(game, token, "weapon") + 40.0) * 0.5);
        if let Some(actor) = game.entity_mut(token) {
            actor.delay = if actor.targetname.is_empty() { 1.0 } else { 0.0 };
            actor.touch = Some("rogue:earthquake_field".to_string());
        }
        apply_trigger(game, token);
        Ok(())
    }))?;
    set_spawn(game, "trigger_earthquake_kill", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = Some("rogue:earthquake_kill".to_string());
        }
        apply_trigger(game, token);
        Ok(())
    }))?;
    register_named(game, "rogue:earthquake_field", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if game.entity(token).map(|e| e.delay).unwrap_or(0.0) == 0.0 { return Ok(()); }
            let finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if finished < game.time {
                emit(game, "sound", "equake/rumble.wav", Some(token), origin(game, token));
                let now = game.time;
                if let Some(actor) = game.entity_mut(token) {
                    actor.attack_finished = f(now + 1.0);
                }
            }
            if game.host.is_player(other) {
                let intensity = num(game, token, "weapon");
                rogue_earthquake(game, other, intensity);
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:earthquake_kill", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, _token, other, _n| {
            if !game.host.is_player(other) { return Ok(()); }
            let quake = game.entities.iter().find(|e| e.classname == "earthquake").map(|e| e.token);
            if let Some(quake_token) = quake {
                if let Some(world) = game.world_token {
                    set_num(game, world, "rogue:earthquake_active", 0.0);
                }
                game.remove(quake_token)?;
            }
            Ok(())
        }));
        h
    })?;
    for flying in [false, true] {
        register_named(game, if flying { "rogue:saw_fly" } else { "rogue:saw_stand" }, {
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.frame = if flying { 1 } else { 0 };
                }
                if num(game, token, "pain_finished") < game.time {
                    emit(game, "sound", "buzz/buzz1.wav", Some(token), origin(game, token));
                    set_num(game, token, "pain_finished", game.time + 1.0);
                }
                if flying {
                    let goal = get_ref(game, token, "goalentity").or(game.world_token);
                    if let Some(goal_token) = goal {
                        let body = origin(game, token);
                        let toward = vnormalize(vsub(origin(game, goal_token), body));
                        let speed = game.entity(token).map(|e| e.speed).unwrap_or(10.0);
                        if let Some(actor) = game.entity_mut(token) {
                            actor.origin = vadd(body, vscale(toward, speed));
                        }
                    }
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.angles[0] = f(actor.angles[0] - 60.0);
                }
                later(game, token, 0.1, if flying { "rogue:saw_fly" } else { "rogue:saw_stand" });
                Ok(())
            }));
            h
        })?;
    }
    set_spawn(game, "buzzsaw", Arc::new(|game, token| {
        let yaw = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/buzzsaw.mdl".to_string();
            actor.damageable = false;
            actor.solid = "trigger".to_string();
            actor.movement = "fly".to_string();
            if yaw == 0.0 || yaw == 180.0 {
                actor.bounds_min = [-18.0, 0.0, -18.0];
                actor.bounds_max = [18.0, 0.0, 18.0];
            } else if yaw == 90.0 || yaw == 270.0 {
                actor.bounds_min = [0.0, -18.0, -18.0];
                actor.bounds_max = [0.0, 18.0, 18.0];
            } else {
                return Err("Buzzsaw: Not at 90 degree angle!".to_string());
            }
            if actor.speed == 0.0 { actor.speed = 10.0; }
        }
        if num(game, token, "currentammo") == 0.0 { set_num(game, token, "currentammo", 10.0); }
        set_num(game, token, "pain_finished", game.time + game.host.random() * 2.0);
        let saw_empty = game.entity(token).map(|e| e.targetname.is_empty());
        if saw_empty == Some(true) {
            later(game, token, 0.2, "rogue:saw_start");
        } else if let Some(actor) = game.entity_mut(token) {
            actor.use_ = Some("rogue:saw_start".to_string());
        }
        Ok(())
    }))?;
    register_named(game, "rogue:saw_start", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("rogue:saw_touch".to_string());
                actor.use_ = None;
            }
            let target_name = text(game, token, "target");
            let goal = if target_name.is_empty() { None } else { game.find(&target_name).into_iter().next() };
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert("goalentity".to_string(), goal.unwrap_or(0).to_string());
                actor.fields.insert("movetarget".to_string(), goal.unwrap_or(0).to_string());
            }
            later(game, token, 0.1, if text(game, token, "target").is_empty() { "rogue:saw_stand" } else { "rogue:saw_fly" });
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:saw_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let is_monster = game.entity(other).map(|e| e.movement_flags & 32 != 0).unwrap_or(false);
            if !game.host.is_player(other) && !is_monster { return Ok(()); }
            let finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if finished < game.time {
                emit(game, "sound", "buzz/buzz.wav", Some(token), origin(game, token));
                let now = game.time;
                if let Some(actor) = game.entity_mut(token) {
                    actor.attack_finished = f(now + 2.0);
                }
            }
            let amount = num(game, token, "currentammo");
            game.damage(other, token, Some(token), amount, "direct")?;
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "ltrail_start", Arc::new(ltrail_spawn))?;
    set_spawn(game, "ltrail_relay", Arc::new(ltrail_spawn))?;
    set_spawn(game, "ltrail_end", Arc::new(ltrail_spawn))?;
    Ok(())
}

fn ltrail_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.movement = "none".to_string();
        actor.solid = "bbox".to_string();
        actor.use_ = Some("rogue:ltrail_use".to_string());
    }
    if num(game, token, "currentammo") == 0.0 { set_num(game, token, "currentammo", 25.0); }
    if num(game, token, "weapon") == 0.0 { set_num(game, token, "weapon", 0.3); }
    if num(game, token, "frags") == 0.0 { set_num(game, token, "frags", 0.3); }
    Ok(())
}

// ---- rogue-misc.ts ----

pub fn register_mission_rogue_misc(game: &mut Q1EntityServices) -> Result<(), String> {
    set_spawn(game, "light_torch_small_walltorch", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/flame.mdl".to_string();
        }
        emit(game, "static-model", "progs/flame.mdl", Some(token), origin(game, token));
        game.remove(token)
    }))?;
    for model in ["lantern", "candle"] {
        set_spawn(game, &format!("light_{model}"), Arc::new(move |game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = format!("progs/{model}.mdl");
                actor.solid = "none".to_string();
                actor.movement = "none".to_string();
            }
            emit(game, "static-model", &format!("progs/{model}.mdl"), Some(token), origin(game, token));
            game.remove(token)
        }))?;
    }
    register_named(game, "rogue:rubble_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let is_monster = game.entity(other).map(|e| e.movement_flags & 32 != 0).unwrap_or(false);
            let speed = vlen(game.entity(token).map(|e| e.velocity).unwrap_or([0.0; 3]));
            if (game.host.is_player(other) || is_monster) && speed > 0.0 {
                game.damage(other, token, Some(token), 10.0, "direct")?;
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:rubble_throw", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let target_name = text(game, token, "target");
            let destination = if target_name.is_empty() {
                game.world_token
            } else {
                game.find(&target_name).into_iter().next()
            };
            let Some(dest) = destination else {
                return Err("Rubble generator requires worldspawn".to_string());
            };
            let direction = vnormalize(vsub(origin(game, dest), origin(game, token)));
            let rubble = game.create("rubble", None, None);
            let velocity = vscale(
                [
                    direction[0] + game.host.random() * 0.2 - 0.1,
                    direction[1] + game.host.random() * 0.2 - 0.1,
                    direction[2] + game.host.random() * 0.2 - 0.1,
                ],
                RUBBLE_THROW_SPEED,
            );
            let rubble_skin = if (spawnflags(game, token) & 1) != 0 { 1 } else { 0 };
            let rubble_origin = origin(game, token);
            if let Some(actor) = game.entity_mut(rubble) {
                actor.owner = Some(token);
                actor.model = "progs/rubble.mdl".to_string();
                actor.solid = "bbox".to_string();
                actor.movement = "bounce".to_string();
                actor.skin = rubble_skin;
                actor.origin = rubble_origin;
                actor.velocity = velocity;
                actor.bounds_min = [-16.0; 3];
                actor.bounds_max = [16.0; 3];
                actor.touch = Some("rogue:rubble_touch".to_string());
            }
            later(game, rubble, 30.0, "SUB_Remove");
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(RUBBLE_GEN_DELAY);
            later(game, token, delay, "rogue:rubble_throw");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:rubble_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
            if wait == 0.0 {
                if let Some(actor) = game.entity_mut(token) { actor.wait = 1.0; }
                let delay = game.entity(token).map(|e| e.delay).unwrap_or(RUBBLE_GEN_DELAY);
                later(game, token, delay, "rogue:rubble_throw");
            } else {
                if let Some(actor) = game.entity_mut(token) { actor.wait = 0.0; }
                game.cancel(token);
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "rubble_generator", Arc::new(|game, token| {
        if text(game, token, "target").is_empty() {
            return Err("rubble_generator has no target!".to_string());
        }
        if let Some(actor) = game.entity_mut(token) {
            if actor.delay == 0.0 { actor.delay = RUBBLE_GEN_DELAY; }
            actor.solid = "none".to_string();
            actor.use_ = Some("rogue:rubble_use".to_string());
        }
        if (spawnflags(game, token) & 2) != 0 {
            if let Some(actor) = game.entity_mut(token) { actor.wait = 1.0; }
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(RUBBLE_GEN_DELAY);
            later(game, token, delay, "rogue:rubble_throw");
        }
        Ok(())
    }))?;
    register_named(game, "rogue:explosion_trigger_die", {
        let mut h = Q1CallbackHandlers::none();
        h.die = Some(Arc::new(|game, token, attacker| {
            game.use_targets(token, attacker)?;
            if let Some(actor) = game.entity_mut(token) { actor.touch = None; }
            later(game, token, 0.1, "SUB_Remove");
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "trigger_explosion", Arc::new(|game, token| {
        apply_trigger(game, token);
        if let Some(actor) = game.entity_mut(token) {
            actor.max_health = if actor.max_health == 0.0 { EXPLOSION_TRIGGER_HEALTH as f64 } else { actor.max_health };
            actor.die = Some("rogue:explosion_trigger_die".to_string());
            actor.damageable = true;
            actor.solid = "bbox".to_string();
        }
        Ok(())
    }))?;
    Ok(())
}

// ---- rogue-pendulum.ts ----

/// One pendulum swing frame, mirroring the TS table in `rogue-pendulum.ts`.
const PENDULUM_SWINGS: [(i32, i32, i32, i32, i32, f64, i32, i32); 26] = [
    (0, -176, -120, 48, 128, 0.17, 1, 0),
    (1, -172, -112, 12, 88, 0.15, 0, 0),
    (2, -160, -96, -22, 50, 0.13, 0, 0),
    (3, -138, -70, -51, 17, 0.11, 0, 1),
    (4, -110, -38, -72, -8, 0.09, 0, 0),
    (5, -76, 0, -83, -23, 0.07, 0, 0),
    (6, -40, 40, -88, -32, 0.05, 0, 0),
    (7, 0, 76, -83, -23, 0.07, 0, 0),
    (8, 38, 100, -72, -8, 0.09, 0, 0),
    (9, 70, 138, -51, 17, 0.11, 0, 0),
    (10, 96, 160, -22, 50, 0.13, 0, 0),
    (11, 112, 172, 12, 88, 0.15, 0, 0),
    (12, 120, 176, 48, 128, 0.17, 0, 0),
    (12, 120, 176, 48, 128, 0.17, 0, 0),
    (11, 112, 172, 12, 88, 0.15, -1, 0),
    (10, 96, 160, -22, 50, 0.13, 0, 0),
    (9, 70, 138, -51, 17, 0.11, 0, 1),
    (8, 38, 100, -72, -8, 0.09, 0, 0),
    (7, 0, 76, -83, -23, 0.07, 0, 0),
    (6, -40, 40, -88, -32, 0.05, 0, 0),
    (5, -76, 0, -83, -23, 0.07, 0, 0),
    (4, -110, -28, -72, -8, 0.09, 0, 0),
    (3, -172, -70, -51, 17, 0.11, 0, 0),
    (2, -160, -96, -22, 50, 0.13, 0, 0),
    (1, -172, -112, 12, 88, 0.15, 0, 0),
    (0, -176, -120, 48, 128, 0.17, 0, 0),
];

pub fn register_mission_rogue_pendulum(game: &mut Q1EntityServices) -> Result<(), String> {
    for (index, swing) in PENDULUM_SWINGS.iter().enumerate() {
        let (frame, min, max, low, high, delay, impact, sound) = *swing;
        register_named(game, &format!("rogue:pend_swing{}", index + 1), {
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.frame = frame;
                    if index != 13 {
                        if (actor.spawnflags as i32 & 2) != 0 {
                            actor.bounds_min = [-8.0, min as f64, low as f64];
                            actor.bounds_max = [8.0, max as f64, high as f64];
                        } else {
                            actor.bounds_min = [min as f64, -8.0, low as f64];
                            actor.bounds_max = [max as f64, 8.0, high as f64];
                        }
                    }
                }
                if impact != 0 {
                    if let Some(world) = game.world_token {
                        set_num(game, world, "rogue:impactVelocity", impact as f64);
                    }
                }
                if sound != 0 {
                    emit(game, "sound", "pendulum/swing.wav", Some(token), origin(game, token));
                }
                let next = ((index + 1) % PENDULUM_SWINGS.len()) + 1;
                later(game, token, delay, &format!("rogue:pend_swing{next}"));
                Ok(())
            }));
            h
        })?;
    }
    register_named(game, "rogue:pend_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            // TS: health <1 or not canTakeDamage aborts.
            if health(game, other) < 1.0 { return Ok(()); }
            if !game.can_take_damage(other) { return Ok(()); }
            let finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if finished < game.time {
                emit(game, "sound", "pendulum/hit.wav", Some(token), origin(game, token));
                let now = game.time;
                if let Some(actor) = game.entity_mut(token) {
                    actor.attack_finished = f(now + 1.0);
                }
            }
            let amount = num(game, token, "currentammo");
            game.damage(other, token, Some(token), amount, "direct")?;
            // TS: knockback velocity write via host.bodies.write + meat-spray effect.
            let (body_velocity, body_origin) = game
                .entity(other)
                .map(|e| (e.velocity, e.origin))
                .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            // Owner is the resolved owned actor (here the token itself).
            let impact = game
                .world_token
                .and_then(|w| game.entity(w))
                .map(|e| e.number("rogue:impactVelocity"))
                .unwrap_or(0.0);
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            let mut velocity = body_velocity;
            if (spawnflags & 2) != 0 {
                velocity[1] = f(impact * -crate::q1_missionpack_pendulum::IMPACT_SCALE);
                velocity[2] = crate::q1_missionpack_pendulum::IMPACT_POP;
            } else {
                velocity[0] = f(impact * crate::q1_missionpack_pendulum::IMPACT_SCALE);
                velocity[2] = crate::q1_missionpack_pendulum::IMPACT_POP;
            }
            if let Some(actor) = game.entity_mut(other) {
                actor.velocity = velocity;
            }
            // TS: g.effect("meat-spray", body.origin, other)
            emit(game, "effect", "meat-spray", Some(other), body_origin);
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:pend_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(1.0);
            later(game, token, delay, "rogue:pend_swing1");
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "pendulum", Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/pendulum.mdl".to_string();
            if actor.spawnflags == 0.0 { actor.spawnflags = 2.0; }
            actor.damageable = false;
            actor.solid = "trigger".to_string();
            actor.touch = Some("rogue:pend_touch".to_string());
            if (actor.spawnflags as i32 & 2) != 0 {
                actor.bounds_min = [-8.0, -24.0, -100.0];
                actor.bounds_max = [8.0, 24.0, 100.0];
            } else {
                actor.bounds_min = [-24.0, -8.0, -100.0];
                actor.bounds_max = [24.0, 8.0, 100.0];
            }
        }
        let sf = spawnflags(game, token);
        if (sf & 3) == 0 {
            return Err("Unimplemented Pendulum Type (pendulum.qc)".to_string());
        }
        if num(game, token, "currentammo") == 0.0 { set_num(game, token, "currentammo", 5.0); }
        if let Some(actor) = game.entity_mut(token) {
            if actor.delay == 0.0 { actor.delay = 1.0; }
        }
        if let Some(world) = game.world_token {
            set_num(game, world, "rogue:impactVelocity", 0.0);
        }
        if (sf & 8) != 0 {
            if let Some(actor) = game.entity_mut(token) { actor.use_ = Some("rogue:pend_use".to_string()); }
        } else {
            let delay = game.entity(token).map(|e| e.delay).unwrap_or(1.0);
            later(game, token, delay, "rogue:pend_swing1");
        }
        Ok(())
    }))?;
    Ok(())
}

// ---- rogue-plats.ts ----

fn rogue_plat_move(game: &mut Q1EntityServices, token: u64, up: bool) -> Result<(), String> {
    let noise = text(game, token, "noise");
    emit(game, "sound", &noise, Some(token), origin(game, token));
    if let Some(actor) = game.entity_mut(token) {
        actor.state = if up { "up".to_string() } else { "down".to_string() };
    }
    let destination = if up {
        game.entity(token).map(|e| e.pos1).unwrap_or([0.0; 3])
    } else {
        game.entity(token).map(|e| e.pos2).unwrap_or([0.0; 3])
    };
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(150.0);
    game.calc_move(token, destination, speed, if up { "rogue:plat_top" } else { "rogue:plat_bottom" })
}

pub fn register_mission_rogue_plats(game: &mut Q1EntityServices) -> Result<(), String> {
    for up in [true, false] {
        register_named(game, if up { "rogue:plat_up" } else { "rogue:plat_down" }, {
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| rogue_plat_move(game, token, up)));
            h
        })?;
    }
    register_named(game, "rogue:plat_blocked", {
        let mut h = Q1CallbackHandlers::none();
        h.blocked = Some(Arc::new(|game, token, other| {
            game.damage(other, token, Some(token), 1.0, "crush")?;
            let state = game.entity(token).map(|e| e.state.clone()).unwrap_or_default();
            if state != "up" && state != "down" {
                return Err("plat_new_crush: bad self.state".to_string());
            }
            rogue_plat_move(game, token, state == "down")
        }));
        h
    })?;
    register_named(game, "rogue:plat_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            let state = game.entity(token).map(|e| e.state.clone()).unwrap_or_default();
            if state == "top" { return rogue_plat_move(game, token, false); }
            if state == "bottom" { return rogue_plat_move(game, token, true); }
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "func_new_plat", Arc::new(|game, token| {
        apply_brush(game, token);
        if let Some(actor) = game.entity_mut(token) {
            if actor.speed == 0.0 { actor.speed = 150.0; }
            if actor.sounds == 0.0 { actor.sounds = 2.0; }
        }
        let sounds = game.entity(token).map(|e| e.sounds as i32).unwrap_or(2);
        if sounds == 1 || sounds == 2 {
            set_text(game, token, "noise", if sounds == 1 { "plats/plat1.wav" } else { "plats/medplat1.wav" });
            set_text(game, token, "noise1", if sounds == 1 { "plats/plat2.wav" } else { "plats/medplat2.wav" });
        }
        let origin = origin(game, token);
        let (min, max) = match game.entity(token) {
            Some(e) => (e.bounds_min, e.bounds_max),
            None => ([0.0; 3], [0.0; 3]),
        };
        let mut height = num(game, token, "height");
        let mut negative = height < 0.0;
        height = height.abs();
        if height == 0.0 {
            negative = true;
            height = max[2] - min[2] - 8.0;
        }
        set_num(game, token, "height", height);
        if let Some(actor) = game.entity_mut(token) {
            actor.pos1 = origin;
            actor.pos2 = [origin[0], origin[1], origin[2] - height];
        }
        let sf = spawnflags(game, token);
        if (sf & 3) != 0 {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("rogue:plat_use".to_string());
                actor.blocked = Some("rogue:plat_blocked".to_string());
                actor.state = if negative { "bottom".to_string() } else { "top".to_string() };
                if negative { actor.origin = actor.pos2; }
            }
        } else if (sf & 4) != 0 {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("rogue:elevator_use".to_string());
                actor.blocked = Some("rogue:elevator_blocked".to_string());
            }
            set_num(game, token, "elevatorOnFloor", 0.0);
            set_num(game, token, "elevatorToFloor", 0.0);
            set_num(game, token, "elevatorLastUse", 0.0);
        } else if (sf & 16) != 0 {
            if let Some(actor) = game.entity_mut(token) {
                actor.blocked = Some("rogue:plat_blocked".to_string());
                if actor.delay == 0.0 { actor.delay = 3.0; }
            }
        }
        Ok(())
    }))?;
    set_spawn(game, "func_elvtr_button", Arc::new(|game, token| {
        let sounds = ["buttons/airbut1.wav", "buttons/switch21.wav", "buttons/switch02.wav", "buttons/switch04.wav"];
        let sound = game.entity(token).map(|e| e.sounds as usize).unwrap_or(0);
        if sound < sounds.len() {
            set_text(game, token, "noise", sounds[sound]);
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.movedir = movedir_of(actor.angles);
            actor.angles = [0.0; 3];
            actor.movement = "push".to_string();
            actor.solid = "bsp".to_string();
            actor.use_ = Some("rogue:elvbutton_fire".to_string());
            if actor.speed == 0.0 { actor.speed = 40.0; }
            if actor.wait == 0.0 { actor.wait = 1.0; }
            actor.state = "bottom".to_string();
            actor.pos1 = actor.origin;
            actor.pos2 = vadd(actor.pos1, vscale(actor.movedir, (actor.bounds_max[0] - actor.bounds_min[0]).abs() - 4.0));
        }
        Ok(())
    }))?;
    Ok(())
}







// ---- rogue-tag.ts ----

fn rogue_tag_token(game: &Q1EntityServices) -> Option<u64> {
    game.entities.iter().find(|e| e.classname == "dmatch_tag_token").map(|e| e.token)
}

fn rogue_tag_announce(game: &Q1EntityServices, text: &str, actor: u64) {
    let name = game.entity(actor).map(|e| e.text("netname")).unwrap_or_default();
    let label = if name.is_empty() { actor.to_string() } else { name };
    let msg = format!("{text} {label}");
    for e in &game.entities {
        if game.host.is_player(e.token) {
            emit(game, "message", &msg, Some(e.token), [0.0; 3]);
        }
    }
}

fn rogue_tag_take(game: &mut Q1EntityServices, token: u64, actor: u64, delay: f64) {
    if let Some(world) = game.world_token {
        if let Some(entity) = game.entity_mut(world) {
            entity.fields.insert("rogue:tag_token_owner".to_string(), actor.to_string());
        }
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

pub fn rogue_tag_score(game: &mut Q1EntityServices, victim: u64, attacker: u64) -> i32 {
    let Some(token) = rogue_tag_token(game) else { return 1 };
    let owner = game.world_token.and_then(|w| get_ref(game, w, "rogue:tag_token_owner"));
    if owner == Some(attacker) {
        let frags = num(game, token, "tag_frags") + 1.0;
        set_num(game, token, "tag_frags", frags);
        if frags as i32 == 5 {
            emit(game, "message", "$qc_got_quad", Some(attacker), origin(game, attacker));
            emit(game, "sound", "items/damage.wav", Some(attacker), origin(game, attacker));
        } else if frags as i32 == 10 {
            rogue_tag_announce(game, "$qc_lost_token", attacker);
            if let Some(actor) = game.entity_mut(token) {
                actor.owner = None;
            }
        }
        return 3;
    }
    if owner == Some(victim) {
        if game.host.is_player(attacker) {
            rogue_tag_take(game, token, attacker, 0.5);
        }
        return 5;
    }
    1
}

pub fn register_mission_rogue_tag(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:tag_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            if !game.host.is_player(other) { return Ok(()); }
            rogue_tag_take(game, token, other, 30.0);
            emit(game, "sound", "runes/end1.wav", Some(token), origin(game, token));
            rogue_tag_announce(game, "$qc_got_token", other);
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:tag_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let owner = game.entity(token).and_then(|e| e.owner);
            let alive = owner.map(|o| health(game, o) > 0.0).unwrap_or(false);
            if let Some(o) = owner {
                if alive {
                    if num(game, token, "tag_message_time") < game.time {
                        rogue_tag_announce(game, "$qc_has_token", o);
                        set_num(game, token, "tag_message_time", game.time + TAG_ANNOUNCE);
                    }
                    let owner_origin = origin(game, o);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.origin = vadd(owner_origin, [0.0, 0.0, TAG_HOVER_Z]);
                    }
                    later(game, token, TAG_THINK, "rogue:tag_think");
                    return Ok(());
                }
                rogue_tag_announce(game, "$qc_lost_token", o);
            }
            set_num(game, token, "tag_frags", 0.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
                actor.owner = None;
                actor.touch = Some("rogue:tag_touch".to_string());
            }
            later(game, token, 0.1, "rogue:tag_fall");
            Ok(())
        }));
        h
    })?;
    set_spawn(game, "dmatch_tag_token", Arc::new(|game, token| {
        // teamplay gate is enforced by the orchestrator; keep actor live.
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
    }))?;
    Ok(())
}

// ---- rogue-time.ts ----

/// `crashTimeMachine`: drop the time machine.
pub fn crash_time_machine(game: &mut Q1EntityServices) -> Result<(), String> {
    let world = game.world_token.ok_or("Rogue time_crash requires item_time_machine".to_string())?;
    let machine = get_ref(game, world, "rogue:theMachine");
    let Some(machine_token) = machine else {
        return Err("Rogue time_crash requires item_time_machine".to_string());
    };
    if let Some(actor) = game.entity_mut(machine_token) {
        actor.damageable = false;
        actor.movement = "fly".to_string();
        actor.solid = "none".to_string();
        actor.angular_velocity = [15.0, 0.0, 5.0];
        actor.velocity = [0.0, 0.0, -50.0];
        actor.bounds_min = [0.0; 3];
        actor.bounds_max = [0.0; 3];
        actor.target = "timeramp".to_string();
    }
    later(game, machine_token, 0.1, "rogue:time_fall");
    game.use_targets(machine_token, game.entity(machine_token).and_then(|e| e.activator))
}

pub fn register_mission_rogue_time(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:time_pain", {
        let mut h = Q1CallbackHandlers::none();
        let pain = Arc::new(|game: &mut Q1EntityServices, token: u64, _attacker: Option<u64>, _damage: f64| -> Result<(), String> {
            let hp = health(game, token);
            if hp > 1100.0 && num(game, token, "pain_finished") > game.time {
                return Ok(());
            }
            if game.host.random() < 0.4 {
                set_num(game, token, "pain_finished", game.time + 2.0);
                let explosion = game.create("time_machine_pain", None, None);
                let token_origin = origin(game, token);
                if let Some(actor) = game.entity_mut(explosion) {
                    actor.owner = Some(token);
                    actor.origin = token_origin;
                }
                later(game, explosion, 0.2 + game.host.random() * 0.3, "rogue:time_boom");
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
        });
        h.pain = Some(pain.clone());
        h.die = Some(Arc::new(move |game, token, attacker| pain(game, token, attacker, 0.0)));
        h
    })?;
    register_named(game, "rogue:time_boom", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            game.use_targets(token, game.entity(token).and_then(|e| e.activator))?;
            let owner = game.entity(token).and_then(|e| e.owner);
            if let Some(machine) = owner {
                let hp = health(game, machine);
                if hp < TIME_SKIN_HEALTH {
                    if let Some(actor) = game.entity_mut(machine) {
                        actor.frame = 2;
                        actor.skin = 2;
                    }
                } else if hp < TIME_GIB_HEALTH {
                    if let Some(actor) = game.entity_mut(machine) {
                        actor.frame = 1;
                        actor.skin = 1;
                    }
                }
                emit(game, "sound", "weapons/r_exp3.wav", Some(token), origin(game, token));
                if let Some(actor) = game.entity_mut(token) {
                    actor.model = "progs/s_explod.spr".to_string();
                    actor.frame = 0;
                    actor.solid = "none".to_string();
                    actor.movement = "none".to_string();
                    actor.touch = None;
                    actor.velocity = [0.0; 3];
                }
                later(game, token, 0.1, "base:explosion_frame");
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:time_crash", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, _token| crash_time_machine(game)));
        h
    })?;
    set_spawn(game, "item_time_machine", Arc::new(|game, token| {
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
        if let Some(world) = game.world_token {
            if let Some(entity) = game.entity_mut(world) {
                entity.fields.insert("rogue:theMachine".to_string(), token.to_string());
            }
        }
        Ok(())
    }))?;
    set_spawn(game, "item_time_core", Arc::new(|game, token| {
        if game.deathmatch != 0 {
            return game.remove(token);
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/timecore.mdl".to_string();
            actor.solid = "none".to_string();
            actor.movement = "fly".to_string();
            actor.angular_velocity = [60.0, 60.0, 60.0];
        }
        Ok(())
    }))?;
    Ok(())
}

// ---- shooters.ts ----

fn mission_shooter_fire(game: &mut Q1EntityServices, token: u64, pack: &str) -> Result<(), String> {
    let sf = spawnflags(game, token);
    let origin = origin(game, token);
    let movedir = game.entity(token).map(|e| e.movedir).unwrap_or([1.0, 0.0, 0.0]);
    let velocity = vscale(movedir, SPIKE_SPEED);
    let owner = Some(token);
    let kind = if pack == "rogue" { rogue_shooter(sf) } else { hip_shooter(sf) };
    let sound = match kind {
        ShooterKind::Laser => "enforcer/enfire.wav",
        ShooterKind::LavaBall => "misc/spike.wav",
        ShooterKind::Rocket => "weapons/sgun1.wav",
        _ => "weapons/spike2.wav",
    };
    emit(game, "sound", sound, Some(token), origin);
    let shot = game.create("missile", None, None);
    if let Some(actor) = game.entity_mut(shot) {
        actor.owner = owner;
        actor.origin = origin;
        actor.velocity = velocity;
        actor.movement = "fly".to_string();
        actor.projectile = Some("spike".to_string());
    }
    emit(game, "spawn-missile", &format!("{:?}", kind), Some(shot), origin);
    later(game, token, 0.0, "SUB_Null");
    Ok(())
}

pub fn register_mission_shooters(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    register_named(game, "mission:shooter_fire", {
        let mut h = Q1CallbackHandlers::none();
        let pack_owned = pack.to_string();
        h.use_ = Some(Arc::new(move |game, token, _other, _activator| {
            mission_shooter_fire(game, token, &pack_owned)
        }));
        h
    })?;
    register_named(game, "mission:shooter_think", {
        let mut h = Q1CallbackHandlers::none();
        let pack_owned = pack.to_string();
        h.action = Some(Arc::new(move |game, token| {
            if pack_owned == "rogue" || num(game, token, "shooter_state") != 0.0 {
                let _ = mission_shooter_fire(game, token, &pack_owned);
            }
            let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
            later(game, token, wait, "mission:shooter_think");
            Ok(())
        }));
        h
    })?;
    register_named(game, "mission:shooter_switch", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            set_num(game, token, "shooter_state", 1.0 - num(game, token, "shooter_state"));
            Ok(())
        }));
        h
    })?;
    let shooter_spawn = Arc::new(move |game: &mut Q1EntityServices, token: u64| -> Result<(), String> {
        if let Some(actor) = game.entity_mut(token) {
            actor.movedir = movedir_of(actor.angles);
            actor.angles = [0.0; 3];
            actor.use_ = Some("mission:shooter_fire".to_string());
        }
        if game.classname(token) == "trap_spikeshooter" {
            return Ok(());
        }
        if let Some(actor) = game.entity_mut(token) {
            if actor.wait == 0.0 { actor.wait = 1.0; }
        }
        let classname = game.classname(token);
        let state = if classname == "trap_shooter" { 1.0 } else { num(game, token, "state") };
        set_num(game, token, "shooter_state", state);
        if classname == "trap_switched_shooter" {
            if let Some(actor) = game.entity_mut(token) { actor.use_ = Some("mission:shooter_switch".to_string()); }
        }
        let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
        let nextthink = num(game, token, "nextthink");
        let ltime = num(game, token, "ltime");
        let due = (nextthink + wait + ltime - game.time).max(0.1);
        later(game, token, due, "mission:shooter_think");
        Ok(())
    });
    set_spawn(game, "trap_spikeshooter", shooter_spawn.clone())?;
    set_spawn(game, "trap_shooter", shooter_spawn)?;
    if pack == "hipnotic" {
        set_spawn(game, "trap_switched_shooter", Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = movedir_of(actor.angles);
                actor.angles = [0.0; 3];
                actor.use_ = Some("mission:shooter_switch".to_string());
            }
            Ok(())
        }))?;
    }
    if pack == "rogue" {
        register_named(game, "rogue:push", {
            let mut h = Q1CallbackHandlers::none();
            h.use_ = Some(Arc::new(|game, token, _other, _activator| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.spawnflags += 4.0;
                }
                Ok(())
            }));
            h.touch = Some(Arc::new(|game, token, other, _n| {
                if (spawnflags(game, token) & 4) == 0 { return Ok(()); }
                let speed = game.entity(token).map(|e| e.speed).unwrap_or(1000.0);
                let movedir = game.entity(token).map(|e| e.movedir).unwrap_or([0.0; 3]);
                let _ = (other, vscale(movedir, speed * 10.0));
                if (spawnflags(game, token) & 1) != 0 {
                    game.remove(token)?;
                }
                Ok(())
            }));
            h
        })?;
        set_spawn(game, "trigger_push", Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                if (actor.spawnflags as i32 & 2) != 0 {
                    actor.use_ = Some("rogue:push".to_string());
                } else {
                    actor.spawnflags += 4.0;
                }
                actor.touch = Some("rogue:push".to_string());
                if actor.speed == 0.0 { actor.speed = 1000.0; }
            }
            apply_trigger(game, token);
            Ok(())
        }))?;
    }
    Ok(())
}

// ---- rogue-teams.ts (flag/team rules live layer) ----

pub fn rogue_team_name(team: i32) -> &'static str {
    if team == 5 { "Red" } else if team == 14 { "Blue" } else if team == 1 { "Grey" } else { "UNKNOWN" }
}

fn rogue_team_state(game: &Q1EntityServices, actor: u64) -> Option<u64> {
    game.entities.iter().find(|e| e.classname == "rogue_team_state" && e.owner == Some(actor)).map(|e| e.token)
}

fn rogue_team_get(game: &mut Q1EntityServices, actor: u64) -> u64 {
    if let Some(existing) = rogue_team_state(game, actor) {
        return existing;
    }
    let state = game.create("rogue_team_state", None, None);
    if let Some(entity) = game.entity_mut(state) {
        entity.owner = Some(actor);
    }
    state
}

pub fn register_mission_rogue_teams(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:flag_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            later(game, token, FLAG_THINK_DELAY, "rogue:flag_think");
            let status = num(game, token, "cnt");
            if status == 0.0 {
                return Ok(());
            }
            if status == 2.0 {
                if game.time - num(game, token, "super_time") > 40.0 {
                    set_num(game, token, "cnt", 0.0);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.owner = None;
                        actor.movement = "toss".to_string();
                        actor.solid = "trigger".to_string();
                    }
                }
                return Ok(());
            }
            if status != 1.0 {
                return Err("Flag in invalid state".to_string());
            }
            let owner = game.entity(token).and_then(|e| e.owner);
            let alive = owner.map(|o| health(game, o) > 0.0).unwrap_or(false);
            if !alive {
                set_num(game, token, "cnt", 2.0);
                set_num(game, token, "super_time", game.time + 40.0);
            }
            Ok(())
        }));
        h
    })?;
    for (classname, team, skin) in [("item_flag_team1", 5, 0), ("item_flag_team2", 14, 1), ("item_flag", 0, 2)] {
        set_spawn(game, classname, Arc::new(move |game, token| {
            set_num(game, token, "team", team as f64);
            if let Some(actor) = game.entity_mut(token) {
                actor.skin = skin;
                actor.model = "progs/ctfmodel.mdl".to_string();
                actor.bounds_min = FLAG_BOUNDS.0;
                actor.bounds_max = FLAG_BOUNDS.1;
            }
            later(game, token, FLAG_PLACE_DELAY, "rogue:flag_place");
            Ok(())
        }))?;
    }
    set_spawn(game, "func_ctf_wall", Arc::new(|game, token| {
        apply_brush(game, token);
        Ok(())
    }))?;
    Ok(())
}

// ---- index.ts: Q1MissionpackWorld orchestration ----

/// Orchestration state mirroring `Q1MissionpackWorld`.
pub struct MissionpackWorld {
    pub pack: String,
}

impl MissionpackWorld {
    pub fn new(game: &mut Q1EntityServices, pack: &str) -> Result<Self, String> {
        register_mission_shooters(game, pack)?;
        register_mission_campaign(game, pack)?;
        if pack == "hipnotic" {
            register_mission_hipnotic_misc(game)?;
            register_mission_hipnotic_rotate(game)?;
            register_mission_hipnotic_spawn(game)?;
            register_mission_hipnotic_train(game)?;
            register_mission_hipnotic_hazards(game)?;
            register_mission_hipnotic_holes(game)?;
        } else {
            register_mission_rogue_misc(game)?;
            register_mission_rogue_time(game)?;
            register_mission_rogue_ending(game)?;
            register_mission_rogue_pendulum(game)?;
            register_mission_rogue_plats(game)?;
            register_mission_rogue_hazards(game)?;
            register_mission_rogue_tag(game)?;
            register_mission_rogue_teams(game)?;
        }
        Ok(Self { pack: pack.to_string() })
    }

    pub fn after_physics(&self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        if self.pack == "hipnotic" {
            return Ok(());
        }
        let _ = start_rogue_ending(game, token)?;
        Ok(())
    }

    pub fn saved_team(&self, token: u64) -> i32 {
        let _ = token;
        0
    }

    pub fn suicide(&self, token: u64) -> bool {
        let _ = token;
        true
    }

    pub fn tag_score(&self, game: &mut Q1EntityServices, victim: u64, attacker: u64) -> i32 {
        rogue_tag_score(game, victim, attacker)
    }
}

pub fn register_missionpack_registers(game: &mut Q1EntityServices, pack: &str) -> Result<MissionpackWorld, String> {
    MissionpackWorld::new(game, pack)
}



#[cfg(test)]
mod q1_missionpack_registers_tests {
    use super::*;

    #[test]
    fn campaign_finale_routes() {
        assert_eq!(campaign_finale("rogue", 2, "r1m7", false, false, 0), Some(("$qc_finale_r1".to_string(), 3, false)));
        assert_eq!(campaign_finale("hipnotic", 2, "hip1m4", false, false, 0), Some(("$qc_finale_hip1".to_string(), 6, false)));
        assert_eq!(campaign_finale("hipnotic", 3, "hipend", false, true, 0), Some(("$qc_finale_hipend2".to_string(), 2, true)));
        assert_eq!(campaign_finale("rogue", 2, "r2m8", true, true, 0).unwrap().2, true);
        assert_eq!(mission_finale_text_for(true, "$qc_finale_coop").starts_with("You have destroyed"), true);
        assert_eq!(mission_finale_text_for(false, "$qc_finale_coop"), "$qc_finale_coop");
        assert_eq!(rogue_team_name(5), "Red");
        assert_eq!(rogue_team_name(14), "Blue");
        assert_eq!(rogue_team_name(99), "UNKNOWN");
        assert_eq!(normalize_angles_live([370.0, 0.0, 0.0])[0], 10.0);
    }

    #[test]
    fn shooter_kinds_and_tag() {
        assert_eq!(rogue_shooter(1), ShooterKind::SuperSpike);
        assert_eq!(hip_shooter(2), ShooterKind::Laser);
        assert_eq!(hip_shooter(8), ShooterKind::Rocket);
        let mut game = Q1EntityServices::default();
        register_mission_rogue_tag(&mut game).unwrap();
        assert!(game.named.contains("rogue:tag_touch"));
        assert!(game.has_spawn("dmatch_tag_token"));
        let token = game.create("dmatch_tag_token", None, None);
        game.spawn_entity(token).unwrap();
        let owner = game.create("info_player_start", None, None);
        let victim = game.create("info_player_start", None, None);
        let world = game.world_token.unwrap_or_else(|| {
            let w = game.create("worldspawn", None, None);
            game.world_token = Some(w);
            w
        });
        if let Some(world_entity) = game.entity_mut(world) {
            world_entity.fields.insert("rogue:tag_token_owner".to_string(), owner.to_string());
        }
        let score = rogue_tag_score(&mut game, victim, owner);
        assert_eq!(score, 3);
        assert_eq!(num(&game, token, "tag_frags"), 1.0);
    }

    #[test]
    fn train_and_pendulum_spawns() {
        let mut game = Q1EntityServices::default();
        register_mission_hipnotic_train(&mut game).unwrap();
        assert!(game.named.contains("hip:train_next"));
        assert!(game.has_spawn("func_train2"));
        register_mission_rogue_pendulum(&mut game).unwrap();
        assert!(game.named.contains("rogue:pend_swing1"));
        assert!(game.named.contains("rogue:pend_swing26"));
        assert!(game.has_spawn("pendulum"));
        let pend = game.create("pendulum", None, None);
        if let Some(actor) = game.entity_mut(pend) {
            actor.spawnflags = 2.0;
        }
        game.spawn_entity(pend).unwrap();
        assert_eq!(game.entity(pend).unwrap().model, "progs/pendulum.mdl");
    }

    #[test]
    fn world_orchestration_registers() {
        let mut game = Q1EntityServices::default();
        let _world = MissionpackWorld::new(&mut game, "hipnotic").unwrap();
        assert!(game.named.contains("hip:mine_home"));
        assert!(game.named.contains("hip:rotate_entity"));
        assert!(game.has_spawn("trap_spike_mine"));
        assert!(game.has_spawn("func_train2"));
        assert!(game.named.contains("mission:shooter_fire"));
        let mut rogue = Q1EntityServices::default();
        let _rogue = MissionpackWorld::new(&mut rogue, "rogue").unwrap();
        assert!(rogue.named.contains("rogue:quake_start"));
        assert!(rogue.named.contains("rogue:pend_swing1"));
        assert!(rogue.has_spawn("buzzsaw"));
        assert!(rogue.has_spawn("item_time_machine"));
    }

    #[test]
    fn bullet_hole_cap() {
        let mut game = Q1EntityServices::default();
        register_mission_hipnotic_holes(&mut game).unwrap();
        let shooter = game.create("info_player_start", None, None);
        for _ in 0..11 {
            source_bullet_hole(&mut game, shooter, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        }
        let holes = game.entities.iter().filter(|e| e.classname == "bullethole").count();
        assert_eq!(holes, BULLET_HOLE_LIMIT);
    }
}
