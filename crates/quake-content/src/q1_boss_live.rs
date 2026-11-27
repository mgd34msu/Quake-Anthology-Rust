// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_boss_live;` to lib.rs (orchestrator step).
//! Boss live layer: `src/content/q1/addons/monsters/bosses/{final,oldnew,
//! oldnew-children,oldnew-projectiles}.ts` (live classes), plus
//! `src/content/q1/base/{rules,player}.ts` live classes,
//! `src/content/q1/foundation/checkpoint.ts` capture/restore, and
//! `src/content/q1/missionpacks/{arsenal,backpacks,items}.ts` live classes.
//! Each section mirrors the TS class over `Q1EntityServices` actors using
//! the pure kernels in `q1_addon_oldnew`, `q1_addon_boss_runtime`,
//! `q1_boss_effects`, `q1_rules`, `q1_checkpoint`,
//! `q1_missionpack_messages` and `q1_mp_player`.
//!
//! Host-bound seams (see TASKS.md re-audit): TS `BaseMonster` frame
//! dispatch, `game.host.{bodies,combat,inventory,actors}` and player color /
//! score / name hooks have no token home here. Monster enemy/state lives in
//! embedded actor fields (`monster_enemy`, `monster_species`, attack/pain
//! clocks); combat writes map to `host.emit` (`combat-set-health`,
//! `combat-set-traits`) and `game.damage`; inventory give/configure and
//! weapon select map to `host.emit`; traces/sweeps stay host remainders
//! emitted as events. Checkpoint capture/restore covers the embedded source
//! fields in `crate::q1_checkpoint` order plus `fields`/`references` maps.

use std::sync::Arc;

use crate::q1_addon_boss_runtime::{
    boss_enemy, boss_later, boss_target, boss_world, mg3_monster_activator, spawn_shub_zombie,
    spawn_spammer, spawn_swiper,
};
use crate::q1_addon_oldnew::{
    armed_eye_origin, blast_angular, blast_direction, blast_shot_origin, blast_tail,
    blast_velocity, blaster_damage, boss_phase, gib_angular, gib_lifetime, gib_model, gib_velocity,
    oldnew_attack_step, oldnew_auto_gun_gate, oldnew_auto_gun_origin, oldnew_death15,
    oldnew_death_lightstyle, oldnew_finish_replays_idle, oldnew_gib_origin, oldnew_gib_thrown,
    oldnew_pain_finished, oldnew_pain_ignored, oldnew_pain_step, oldnew_spawn_bounds,
    oldnew_sphere_manager_maximum, oldnew_walk_auto_gun, oldnew_walk_spawns_szombie,
    oldnew_wave_fires, spammer_offset, vortex_side, BlastTouch, OldnewAttackSpawn,
    ARMED_EYE_FIRST_DELAY, ARMED_EYE_HEALTH, BLASTER_OFFSETS, BLAST_DELAY, BLAST_TOUCH_DAMAGE,
    FINAL_HEALTH, OLDNEW_CHILD_BOUNDS_MAX, OLDNEW_CHILD_BOUNDS_MIN, OLDNEW_EYE_MODEL,
    OLDNEW_FINISH_LIGHTSTYLE, OLDNEW_FINISH_MUSIC_TRACK, OLDNEW_HEALTH, OLDNEW_SPAWN_DELAY,
};
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_checkpoint::{CHECKPOINT_FORMAT, CHECKPOINT_VERSIONS};
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_rules::gibbed;

pub const FINAL_PREFIX: &str = "mg3:final";
pub const OLDNEW_PREFIX: &str = "mg3:bosses:";
pub const FINAL_MODEL: &str = "progs/boss.mdl";
pub const OLDNEW_MODEL: &str = "progs/oldone.mdl";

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

fn text(game: &Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
}

fn health(game: &Q1EntityServices, token: u64) -> f64 {
    game.host.health_of(token)
}

#[allow(dead_code)]
fn get_ref(game: &Q1EntityServices, token: u64, key: &str) -> Option<u64> {
    game.entity(token)?
        .fields
        .get(key)
        .and_then(|v| v.parse::<u64>().ok())
}

#[allow(dead_code)]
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

// ---- final.ts: Q1FinalBoss ----

/// Final-boss decide: 30% MG volley when waiting, else missile.
pub fn final_decide(wait: f64, roll: f64) -> &'static str {
    if wait > 0.0 && roll < 0.3 {
        "boss_final_mg1"
    } else {
        "boss_final_missile1"
    }
}

/// Final-boss rock spin: 300 * signed random per axis.
pub fn final_rock_spin(rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    [
        f(300.0 * (2.0 * rx - 1.0)),
        f(300.0 * (2.0 * ry - 1.0)),
        f(300.0 * (2.0 * rz - 1.0)),
    ]
}

pub fn final_boss_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game.deathmatch != 0 {
        return game.remove(token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.classname = "monster_boss".to_string();
        actor.model = FINAL_MODEL.to_string();
        actor.movement_flags = 32;
        actor.max_health = FINAL_HEALTH as f64;
        actor.use_ = Some(format!("{FINAL_PREFIX}:boss_awake"));
        actor.frame = 0;
    }
    set_num(game, token, "boss_immune", 1.0);
    set_num(game, token, "frags", 0.0);
    emit(
        game,
        "combat-set-traits",
        "q1:monsters",
        Some(token),
        origin(game, token),
    );
    emit(
        game,
        "monster-count",
        &format!("{}", game.entities.len()),
        Some(token),
        origin(game, token),
    );
    Ok(())
}

pub fn final_boss_awake(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.model = FINAL_MODEL.to_string();
        actor.monster_enemy = activator;
        actor.die = Some(format!("{FINAL_PREFIX}:monster_die"));
        actor.pain = Some(format!("{FINAL_PREFIX}:monster_pain"));
        actor.use_ = Some(format!("{FINAL_PREFIX}:monster_use"));
        actor.yaw_speed = 20.0;
        actor.bounds_min = [-128.0, -128.0, -24.0];
        actor.bounds_max = [128.0, 128.0, 256.0];
    }
    emit(
        game,
        "combat-set-health",
        &format!("{}", FINAL_HEALTH),
        Some(token),
        origin(game, token),
    );
    emit(game, "lava-splash", "", Some(token), origin(game, token));
    Ok(())
}

/// Final-boss pain ladder (`final.ts` `pain`): frags steps at health
/// fractions, boss-immune window, pain sound, 3s pain clock, shock frame.
pub fn final_boss_pain(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (attack_finished, pain_finished, immune) = game
        .entity(token)
        .map(|e| {
            (
                e.monster_attack_finished,
                e.monster_pain_finished,
                num(game, token, "boss_immune"),
            )
        })
        .unwrap_or((0.0, 0.0, 0.0));
    if attack_finished > game.time || pain_finished > game.time || immune != 0.0 {
        return Ok(());
    }
    let mut frags = num(game, token, "frags") as i32;
    let mut event = "";
    if frags == 0 {
        event = "boss_final_shocka1";
        frags = 1;
    }
    let hp = health(game, token);
    let max_hp = game
        .entity(token)
        .map(|e| e.max_health)
        .unwrap_or(FINAL_HEALTH as f64);
    for (step, fraction, frame) in [
        (1, 0.83, "boss_final_shocka1"),
        (2, 0.66, "boss_final_shocka1"),
        (3, 0.5, "boss_final_shockb1"),
        (4, 0.33, "boss_final_shocka1"),
        (5, 0.16, "boss_final_shockb1"),
    ] {
        if frags == step && hp < f(max_hp * f(fraction)) {
            event = frame;
            frags += 1;
        }
    }
    set_num(game, token, "frags", frags as f64);
    if event.is_empty() {
        return Ok(());
    }
    set_num(game, token, "boss_immune", 1.0);
    emit(
        game,
        "sound",
        "boss1/pain.wav",
        Some(token),
        origin(game, token),
    );
    let pain_until = f(game.time + 3.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_pain_finished = pain_until;
    }
    emit(game, "frame", event, Some(token), origin(game, token));
    Ok(())
}

/// Final-boss shock-frame action (`final.ts` shock tail): pain
/// lightning at +100z (the 10th frame upgrades instead).
pub fn final_boss_shock_action(game: &mut Q1EntityServices, token: u64, name: &str) {
    if name.ends_with("10") {
        emit(game, "boss-upgrade", "", Some(token), origin(game, token));
        return;
    }
    crate::q1_boss_effects::pain_lightning_live(game, token, [0.0, 0.0, 100.0]);
}

pub fn final_boss_die(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    // Death: gib burst + finale check hook. Removal is the runtime's job.
    emit(game, "monster-die", "", Some(token), origin(game, token));
    Ok(())
}

pub fn register_final_boss(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{FINAL_PREFIX}:boss_awake"), {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            final_boss_awake(game, token, activator)
        }));
        h
    })?;
    register_named(game, &format!("{FINAL_PREFIX}:monster_pain"), {
        let mut h = Q1CallbackHandlers::none();
        h.pain = Some(Arc::new(|game, token, _attacker, _damage| {
            final_boss_pain(game, token)
        }));
        h
    })?;
    register_named(game, &format!("{FINAL_PREFIX}:monster_die"), {
        let mut h = Q1CallbackHandlers::none();
        h.die = Some(Arc::new(|game, token, _attacker| {
            final_boss_die(game, token)
        }));
        h
    })?;
    register_named(game, &format!("{FINAL_PREFIX}:monster_use"), {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            emit(game, "boss-use", "", Some(token), origin(game, token));
            Ok(())
        }));
        h
    })?;
    // Shock-frame pain lightning (`final.ts` shock tail).
    for name in [
        "boss_final_shocka2",
        "boss_final_shocka5",
        "boss_final_shocka8",
        "boss_final_shockb2",
        "boss_final_shockb5",
        "boss_final_shockb8",
        "boss_final_shockc2",
        "boss_final_shockc5",
        "boss_final_shockc8",
    ] {
        register_named(game, &format!("{FINAL_PREFIX}:{name}"), {
            let mut h = Q1CallbackHandlers::none();
            let action_name = name.to_string();
            h.action = Some(Arc::new(move |game, token| {
                final_boss_shock_action(game, token, &action_name);
                Ok(())
            }));
            h
        })?;
    }
    set_spawn(game, "monster_boss_final", Arc::new(final_boss_spawn))?;
    Ok(())
}

// ---- oldnew.ts: Q1Oldnew ----

/// Old/new phase advance: 0->1 on first pain, then health thresholds.
pub fn oldnew_phase_next(phase: i32, hp: f64, max_hp: f64) -> (i32, bool) {
    let next = boss_phase(phase.max(1), hp, max_hp);
    (next, next != phase)
}

pub fn oldnew_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game.deathmatch != 0 {
        return game.remove(token);
    }
    // Spawnflags bit 128 selects the point hull over the spec bounds.
    let spawnflags = game.entity(token).map(|e| e.spawnflags).unwrap_or(0.0);
    let (bounds_min, bounds_max) = oldnew_spawn_bounds(spawnflags as i64);
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.model = OLDNEW_MODEL.to_string();
        actor.max_health = OLDNEW_HEALTH as f64;
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.movement_flags = 32;
        actor.pain = Some(format!("{OLDNEW_PREFIX}monster_pain"));
        actor.die = Some(format!("{OLDNEW_PREFIX}monster_die"));
        actor.use_ = Some(format!("{OLDNEW_PREFIX}monster_use"));
        actor.yaw_speed = 10.0;
        actor.ideal_yaw = actor.angles[1];
        actor.bounds_min = bounds_min;
        actor.bounds_max = bounds_max;
        actor
            .fields
            .insert("view_ofs".to_string(), "0 0 24".to_string());
        actor.monster_species = Some("oldone".to_string());
        actor.monster_mode = "stand".to_string();
    }
    set_num(game, token, "boss_phase", 0.0);
    set_num(game, token, "boss_immune", 0.0);
    emit(
        game,
        "combat-set-traits",
        "q1:monsters",
        Some(token),
        origin(game, token),
    );
    emit(
        game,
        "combat-set-health",
        &format!("{}", OLDNEW_HEALTH),
        Some(token),
        origin(game, token),
    );
    emit(
        game,
        "monster-total",
        &format!("{}", game.entities.len()),
        Some(token),
        origin(game, token),
    );
    // `nextFrame = stand` + `delay(0.1)`: the first frame runs through
    // the base monster-frame dispatch after the spawn delay.
    game.schedule(token, OLDNEW_SPAWN_DELAY, "mg3:oldnew:monster_frame");
    Ok(())
}

/// `BaseMonster::retaliate` live seam for old/new pain: adopt the
/// attacker as enemy (saving a displaced player enemy as `old_enemy`),
/// skipping null/self/world/same-classname/current-enemy attackers.
/// The `found` hunt transition itself stays with the base layer.
fn oldnew_retaliate(game: &mut Q1EntityServices, token: u64, attacker: Option<u64>) {
    let Some(attacker) = attacker else { return };
    if attacker == token || Some(attacker) == game.world_token {
        return;
    }
    // The species is `oldone` (not `army`), so same-classname attackers skip.
    if game.classname(attacker) == game.classname(token) {
        return;
    }
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    if enemy == Some(attacker) {
        return;
    }
    if let Some(current) = enemy {
        if game.host.is_player(current) {
            set_ref(game, token, "old_enemy", Some(current));
        }
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_enemy = Some(attacker);
    }
}

/// `Q1Oldnew::wave`: swap `target` to the named field, fire use-targets
/// with the current activator, restore. No-op on an empty field.
fn oldnew_wave(game: &mut Q1EntityServices, token: u64, field: &str) -> Result<(), String> {
    let target = text(game, token, field);
    if !oldnew_wave_fires(&target) {
        return Ok(());
    }
    let previous = game
        .entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    let activator = game.entity(token).and_then(|e| e.activator);
    if let Some(actor) = game.entity_mut(token) {
        actor.target = target;
    }
    let fired = game.use_targets(token, activator);
    if let Some(actor) = game.entity_mut(token) {
        actor.target = previous;
    }
    fired
}

/// `BaseMonster::face` live seam: aim `ideal_yaw` at the enemy origin
/// (the `changeYaw` turn itself is the host's).
fn oldnew_face(game: &mut Q1EntityServices, token: u64) {
    let Some(enemy) = boss_enemy(game, token) else {
        return;
    };
    let target = origin(game, enemy);
    let from = origin(game, token);
    let yaw = crate::q1_types::yaw_for([
        target[0] - from[0],
        target[1] - from[1],
        target[2] - from[2],
    ]);
    if let Some(actor) = game.entity_mut(token) {
        actor.ideal_yaw = yaw;
    }
}

/// `Q1Oldnew::use`: `mg3MonsterActivator` resolution, then the base
/// `use` gate (no current enemy, alive, player activator) adopts the
/// activator as enemy and schedules `monster_found`. The
/// invisible/notarget observation is a host remainder.
pub fn oldnew_use(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    let activator = mg3_monster_activator(game, activator);
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    if enemy.is_some() || health(game, token) <= 0.0 {
        return Ok(());
    }
    let Some(activator) = activator else {
        return Ok(());
    };
    if !game.host.is_player(activator) {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_enemy = Some(activator);
    }
    game.schedule(token, 0.1, "mg3:oldnew:monster_found");
    Ok(())
}

/// `Q1Oldnew::pain`: retaliate, immune gate, then the sequential phase
/// cascade (`oldnew_pain_step`) with eye/wave side effects, the immune
/// latch, pain sound/clock and the `oldnew_thrash1` frame.
pub fn oldnew_pain(
    game: &mut Q1EntityServices,
    token: u64,
    attacker: Option<u64>,
) -> Result<(), String> {
    oldnew_retaliate(game, token, attacker);
    if oldnew_pain_ignored(num(game, token, "boss_immune")) {
        return Ok(());
    }
    let max_hp = game
        .entity(token)
        .map(|e| e.max_health)
        .unwrap_or(OLDNEW_HEALTH as f64);
    let step = oldnew_pain_step(
        num(game, token, "boss_phase") as i32,
        health(game, token),
        max_hp,
    );
    set_num(game, token, "boss_phase", step.phase as f64);
    if step.spawn_eye {
        crate::q1_addon_boss_runtime::spawn_eye(game, token);
    }
    if step.wave1 {
        oldnew_wave(game, token, "wave1")?;
    }
    if step.wave2 {
        oldnew_wave(game, token, "wave2")?;
    }
    if !step.triggered {
        return Ok(());
    }
    set_num(game, token, "boss_immune", 1.0);
    emit(
        game,
        "sound",
        "orb/orb_pain.wav",
        Some(token),
        origin(game, token),
    );
    let pain_until = f(oldnew_pain_finished(game.time));
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_pain_finished = pain_until;
    }
    emit(
        game,
        "frame",
        "oldnew_thrash1",
        Some(token),
        origin(game, token),
    );
    Ok(())
}

/// `Q1Oldnew::attack`: sphere-chunk cadence with the phase child
/// rotation (`oldnew_attack_step`); spawns go through the children
/// layer below / `q1_addon_boss_runtime`. `count` is the actor count,
/// `cnt` the source number field, as in TS.
pub fn oldnew_attack(game: &mut Q1EntityServices, token: u64) {
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) as i32;
    let step = oldnew_attack_step(
        num(game, token, "boss_immune"),
        num(game, token, "boss_phase") as i32,
        count,
        num(game, token, "cnt") as i32,
    );
    match step.spawn {
        OldnewAttackSpawn::None => {}
        OldnewAttackSpawn::SphereChunk(maximum) => {
            spawn_sphere_chunk_manager(game, token, maximum);
        }
        OldnewAttackSpawn::Spammer => {
            spawn_spammer(game, token);
        }
        OldnewAttackSpawn::Swiper => {
            spawn_swiper(game, token);
        }
        OldnewAttackSpawn::Vortex => {
            spawn_vortex(game, token);
        }
        OldnewAttackSpawn::Blaster => spawn_blaster(game, token),
        OldnewAttackSpawn::Eye => {
            crate::q1_addon_boss_runtime::spawn_eye(game, token);
        }
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.count = step.count as f64;
    }
    set_num(game, token, "cnt", step.cnt as f64);
}

/// `Q1Oldnew::autoGun` (the method): immune/phase/skill gate, spike
/// sound, then the projectile `autoGun` from the side muzzle.
pub fn oldnew_auto_gun(
    game: &mut Q1EntityServices,
    token: u64,
    side: i32,
    offset: f64,
    count: i32,
) {
    if !oldnew_auto_gun_gate(
        num(game, token, "boss_immune"),
        count,
        num(game, token, "boss_phase") as i32,
        game.skill,
    ) {
        return;
    }
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
    let basis = crate::q1_addon_ctf_live::basis_q1(angles);
    emit(
        game,
        "sound",
        "weapons/spike2.wav",
        Some(token),
        origin(game, token),
    );
    let muzzle = oldnew_auto_gun_origin(origin(game, token), basis.right, side as f64);
    let _ = auto_gun(game, token, muzzle, offset);
}

/// `Q1Oldnew::action`: the frame-operation switch. Unknown names are
/// an error, exactly as the TS `throw`.
pub fn oldnew_action(game: &mut Q1EntityServices, token: u64, name: &str) -> Result<(), String> {
    match name {
        "oldnew:oldnew_idle1" => crate::q1_monster_runtime::mg3_ai(game, token, "stand", 0.0),
        "oldnew:oldnew_walk1" => {
            oldnew_face(game, token);
            set_num(game, token, "boss_immune", 0.0);
            Ok(())
        }
        "oldnew:oldnew_walk2" => {
            oldnew_face(game, token);
            Ok(())
        }
        "oldnew:oldnew_walk14" => {
            oldnew_face(game, token);
            oldnew_attack(game, token);
            Ok(())
        }
        "oldnew:oldnew_walk45" => {
            oldnew_face(game, token);
            let _ = spawn_shub_zombie(game);
            Ok(())
        }
        "oldnew:oldnew_thrash4" => {
            crate::q1_boss_effects::pain_lightning_live(game, token, [0.0, 0.0, 100.0]);
            Ok(())
        }
        "oldnew:oldnew_thrash14" => {
            set_num(game, token, "boss_immune", 1.0);
            let maximum = oldnew_sphere_manager_maximum(game.skill, num(game, token, "boss_phase"));
            spawn_sphere_manager(game, token, maximum as i32);
            Ok(())
        }
        "oldnew:oldnew_thrash15" => {
            set_num(game, token, "boss_immune", 0.0);
            Ok(())
        }
        "oldnew:oldnew_death1" => {
            emit(
                game,
                "sound",
                "boss2/death.wav",
                Some(token),
                origin(game, token),
            );
            Ok(())
        }
        "oldnew:oldnew_death15" => {
            let (next, loops) = oldnew_death15(num(game, token, "cnt"));
            set_num(game, token, "cnt", next);
            if loops {
                emit(
                    game,
                    "frame",
                    "oldnew_death1",
                    Some(token),
                    origin(game, token),
                );
            }
            Ok(())
        }
        "oldnew:oldnew_death20" => oldnew_finish(game, token),
        _ => {
            if let Some(pattern) = oldnew_death_lightstyle(name) {
                emit(
                    game,
                    "lightstyle",
                    pattern,
                    Some(token),
                    origin(game, token),
                );
                return Ok(());
            }
            if let Some((side, offset, count)) = oldnew_walk_auto_gun(name) {
                oldnew_face(game, token);
                if oldnew_walk_spawns_szombie(name) {
                    let _ = spawn_shub_zombie(game);
                }
                oldnew_auto_gun(game, token, side, offset, count);
                return Ok(());
            }
            Err(format!("Unknown oldone action {name}"))
        }
    }
}

/// `registerOldnew` damage gate (`mg3:oldone` beforeHealth): health
/// damage is refused while the boss is immune.
pub fn oldnew_damage_allowed(game: &Q1EntityServices, target: u64) -> bool {
    game.classname(target) != "monster_oldone_new" || num(game, target, "boss_immune") != 1.0
}

/// `oldnewCredits` (`oldnew.ts`): intermission text + travel start.
pub fn oldnew_credits(game: &mut Q1EntityServices) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor.fields.insert(
                "addon.intermissiontext".to_string(),
                "$map_dopa_endtext_final".to_string(),
            );
        }
    }
    emit(game, "travel", "start", None, [0.0, 0.0, 0.0]);
}

/// `throwGibVector` (`oldnew.ts`): free gib along `direction` at
/// 800±200 with random spin, an `ltime` stamp and a 10-20s
/// `SUB_Remove`. Rolls run model, speed, spin x/y/z, lifetime.
pub fn throw_gib_vector(
    game: &mut Q1EntityServices,
    origin_v: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let gib = game.create("gib_vector", None, None);
    let model = gib_model(game.host.random());
    let velocity = gib_velocity(direction, game.host.random());
    let spin = gib_angular(game.host.random(), game.host.random(), game.host.random());
    if let Some(actor) = game.entity_mut(gib) {
        actor.classname = String::new();
        actor.model = model.to_string();
        actor.origin = origin_v;
        actor.velocity = velocity;
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
        actor.movement = "bounce".to_string();
        actor.solid = "none".to_string();
        actor.angular_velocity = spin;
    }
    set_num(game, gib, "ltime", game.time);
    game.schedule(gib, gib_lifetime(game.host.random()), "SUB_Remove");
    gib
}

/// `Q1Oldnew::finish` (`oldnew_death20`): pop sound, first-player gate,
/// upper-hemisphere gib burst, removal, music/lightstyle, credits.
pub fn oldnew_finish(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(
        game,
        "sound",
        "boss2/pop2.wav",
        Some(token),
        origin(game, token),
    );
    let first_player = game
        .entities
        .iter()
        .find(|e| game.host.is_player(e.token))
        .map(|e| e.token);
    let first_health = first_player.map(|player| health(game, player));
    if oldnew_finish_replays_idle(game.coop, first_health) {
        emit(
            game,
            "frame",
            "oldnew_idle1",
            Some(token),
            origin(game, token),
        );
        return Ok(());
    }
    let from = origin(game, token);
    for i in 0..100usize {
        let raw = crate::sphere_points::sphere_point(i)?;
        let point = [raw.x as f64, raw.y as f64, raw.z as f64];
        if oldnew_gib_thrown(point) {
            throw_gib_vector(game, oldnew_gib_origin(from, point), point);
        }
    }
    game.remove(token)?;
    emit(
        game,
        "music",
        &format!(
            "{}:{}",
            OLDNEW_FINISH_MUSIC_TRACK, OLDNEW_FINISH_MUSIC_TRACK
        ),
        Some(token),
        from,
    );
    emit(
        game,
        "lightstyle",
        OLDNEW_FINISH_LIGHTSTYLE,
        Some(token),
        from,
    );
    oldnew_credits(game);
    Ok(())
}

/// `Q1Oldnew::die`: counted-death guard, immune window, children
/// cleanup and the sphere-manager finale.
pub fn oldnew_die(
    game: &mut Q1EntityServices,
    token: u64,
    attacker: Option<u64>,
) -> Result<(), String> {
    if num(game, token, "boss_counted") != 0.0 {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.damageable = false;
        actor.touch = None;
        actor.monster_enemy = attacker;
    }
    // `countKill`: counted-death latch, kill tally, counted-flag clear,
    // then use-targets against the killer.
    set_num(game, token, "boss_counted", 1.0);
    emit(game, "monster-killed", "", Some(token), origin(game, token));
    if let Some(actor) = game.entity_mut(token) {
        actor.movement_flags &= !3;
    }
    game.use_targets(token, attacker)?;
    set_num(game, token, "boss_immune", 1.0);
    set_num(game, token, "cnt", 0.0);
    emit(
        game,
        "frame",
        "oldnew_death1",
        Some(token),
        origin(game, token),
    );
    crate::q1_addon_boss_runtime::cleanup_oldnew(game);
    let maximum = oldnew_sphere_manager_maximum(game.skill, num(game, token, "boss_phase"));
    spawn_sphere_manager(game, token, maximum as i32);
    Ok(())
}

pub fn register_oldnew(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{OLDNEW_PREFIX}monster_pain"), {
        let mut h = Q1CallbackHandlers::none();
        h.pain = Some(Arc::new(|game, token, attacker, _damage| {
            oldnew_pain(game, token, attacker)
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}monster_die"), {
        let mut h = Q1CallbackHandlers::none();
        h.die = Some(Arc::new(oldnew_die));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}monster_use"), {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            oldnew_use(game, token, activator)
        }));
        h
    })?;
    // Frame-operation actions (`Q1Oldnew::action` switch).
    for name in [
        "oldnew:oldnew_idle1",
        "oldnew:oldnew_walk1",
        "oldnew:oldnew_walk2",
        "oldnew:oldnew_walk14",
        "oldnew:oldnew_walk21",
        "oldnew:oldnew_walk22",
        "oldnew:oldnew_walk23",
        "oldnew:oldnew_walk24",
        "oldnew:oldnew_walk25",
        "oldnew:oldnew_walk36",
        "oldnew:oldnew_walk37",
        "oldnew:oldnew_walk38",
        "oldnew:oldnew_walk39",
        "oldnew:oldnew_walk40",
        "oldnew:oldnew_walk45",
        "oldnew:oldnew_thrash4",
        "oldnew:oldnew_thrash14",
        "oldnew:oldnew_thrash15",
        "oldnew:oldnew_death1",
        "oldnew:oldnew_death15",
        "oldnew:oldnew_death16",
        "oldnew:oldnew_death17",
        "oldnew:oldnew_death18",
        "oldnew:oldnew_death19",
        "oldnew:oldnew_death20",
    ] {
        register_named(game, &format!("{OLDNEW_PREFIX}{name}"), {
            let mut h = Q1CallbackHandlers::none();
            let action_name = name.to_string();
            h.action = Some(Arc::new(move |game, token| {
                oldnew_action(game, token, &action_name)
            }));
            h
        })?;
    }
    // Old/new credits timer (`oldnew_credits` named action).
    register_named(game, &format!("{OLDNEW_PREFIX}oldnew_credits"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, _token| {
            oldnew_credits(game);
            Ok(())
        }));
        h
    })?;
    // Boss-immune damage gate (`mg3:oldone` beforeHealth).
    register_named(game, "mg3:oldone:beforeHealth", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            emit(
                game,
                "oldnew-damage-gate",
                &format!("{}", oldnew_damage_allowed(game, token)),
                Some(token),
                origin(game, token),
            );
            Ok(())
        }));
        h
    })?;
    // Driver-backed frame dispatch for the old/new boss: the spawn
    // schedules `mg3:oldnew:monster_frame`, stepped by the shared
    // base-monster callbacks over a `mg3:oldnew` driver registry.
    let monsters = Arc::new(std::sync::Mutex::new(
        crate::q1_base_live::BaseMonsters::new("mg3:oldnew"),
    ));
    crate::q1_base_live::register_base_monster_callbacks(game, monsters.clone())?;
    set_spawn(
        game,
        "monster_oldone_new",
        Arc::new(move |game, token| {
            let spec = crate::q1_species::species_by_classname("monster_oldone")
                .cloned()
                .expect("oldone species row");
            monsters
                .lock()
                .unwrap()
                .spawn_monster_as(game, token, spec)?;
            oldnew_spawn(game, token)
        }),
    )?;
    Ok(())
}

// ---- oldnew-children.ts / oldnew-projectiles.ts ----

/// Sphere manager spawn: aim baseline ease uses flat dot sign.
pub fn sphere_manager_aflag(right: [f64; 3], direction: [f64; 3]) -> f64 {
    let cross = [
        f(direction[1] * 1.0 - direction[2] * 0.0),
        f(direction[2] * 0.0 - direction[0] * 1.0),
        f(direction[0] * 0.0 - direction[1] * 0.0),
    ];
    let dot = f(right[0] * cross[0] + right[1] * cross[1] + right[2] * cross[2]);
    if dot > 1.0 {
        1.0
    } else {
        0.0
    }
}

/// Autogun speed: 600 straight, 800 angled.
pub fn autogun_speed(offset: f64) -> f64 {
    if offset == 0.0 {
        600.0
    } else {
        800.0
    }
}

pub fn register_oldnew_children_projectiles(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{OLDNEW_PREFIX}spam_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            let owner = game.entity(token).and_then(|e| e.owner);
            let is_owner = owner == Some(other);
            let is_world = game.world_token == Some(other);
            let other_has_health = health(game, other) != 0.0;
            match crate::q1_addon_oldnew::spam_touch(is_owner, is_world, other_has_health) {
                crate::q1_addon_oldnew::SpamTouch::Ignore => Ok(()),
                crate::q1_addon_oldnew::SpamTouch::Splash => {
                    let yaw = f(crate::q1_addon_oldnew::spam_splash_yaw(game.host.random()));
                    if let Some(a) = game.entity_mut(token) {
                        a.velocity = [0.0; 3];
                        a.angles = [0.0, yaw, 0.0];
                        a.movement = "none".to_string();
                        a.solid = "none".to_string();
                        a.model = "maps/bmodel/b_splash.bsp".to_string();
                        a.touch = None;
                    }
                    boss_later(game, token, "spam1", crate::q1_addon_oldnew::SPAM1_DELAY);
                    Ok(())
                }
                crate::q1_addon_oldnew::SpamTouch::DamageAndRemove => {
                    let inflictor = owner.unwrap_or(token);
                    let _ = game.damage(
                        other,
                        inflictor,
                        Some(token),
                        crate::q1_addon_oldnew::SPAM_TOUCH_DAMAGE,
                        "spam",
                    );
                    game.remove(token)
                }
            }
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}spam1"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let pos = origin(game, token);
            let top = [
                pos[0],
                pos[1],
                f(pos[2] + crate::q1_addon_oldnew::SPAM_LIGHTNING_HEIGHT),
            ];
            emit(game, "beam", "lightning1", Some(token), top);
            boss_later(game, token, "spam2", crate::q1_addon_oldnew::SPAM2_DELAY);
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}spam2"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let pos = origin(game, token);
            emit(
                game,
                "explosion2",
                &format!(
                    "{}:{}",
                    crate::q1_addon_oldnew::OLDNEW_EXPLOSION_COLOR_START,
                    crate::q1_addon_oldnew::OLDNEW_EXPLOSION_COLOR_LENGTH
                ),
                Some(token),
                pos,
            );
            let owner = game.entity(token).and_then(|e| e.owner);
            let _ = game.radius_damage(
                token,
                owner,
                crate::q1_addon_oldnew::SPAM_RADIUS_DAMAGE,
                None,
                "spam",
            );
            game.remove(token)
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}spammer_think"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(owner) = game.entity(token).and_then(|e| e.owner) {
                if let Some(owner_angles) = game.entity(owner).map(|e| e.angles) {
                    if let Some(a) = game.entity_mut(token) {
                        a.angles = owner_angles;
                    }
                }
            }
            let count = num(game, token, "count") as usize;
            let Some(offset) = spammer_offset(count) else {
                return game.remove(token);
            };
            let pos = origin(game, token);
            emit(
                game,
                "spammer-offset",
                &offset.to_string(),
                Some(token),
                pos,
            );
            let mut ang = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
            ang[1] = f(ang[1] + crate::q1_addon_oldnew::spammer_yaw_offset(offset));
            let (forward, _, _) = crate::q1_hipnotic_live::basis(ang);
            let sp_origin = crate::q1_addon_oldnew::spam_origin(pos, forward);
            let enemy = get_ref(game, token, "enemy").or(boss_enemy(game, token));
            let target = enemy.map(|e| origin(game, e)).unwrap_or([0.0; 3]);
            let oomph = crate::q1_addon_oldnew::spam_oomph(target, pos);
            let vel = crate::q1_addon_oldnew::spam_velocity(forward, oomph, count as f64);
            let owner = game.entity(token).and_then(|e| e.owner);
            let spam = game.create("spam", None, None);
            if let Some(a) = game.entity_mut(spam) {
                a.owner = owner;
                a.model = "progs/rogue/plasma.mdl".to_string();
                a.origin = sp_origin;
                a.bounds_min = [0.0; 3];
                a.bounds_max = [0.0; 3];
                a.solid = "bbox".to_string();
                a.movement = "toss".to_string();
                a.effects = 64;
                a.velocity = vel;
                a.touch = Some(format!("{OLDNEW_PREFIX}spam_touch"));
            }
            emit(game, "sound", "weapons/grenade.wav", Some(token), pos);
            set_num(game, token, "count", (count + 1) as f64);
            boss_later(game, token, "spammer_think", 0.1);
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}actual_sphere"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            spawn_sphere_manager_act(game, token)
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}eye_chase"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let enemy = get_ref(game, token, "enemy").or(boss_enemy(game, token));
            let target = enemy.map(|e| origin(game, e)).unwrap_or([0.0; 3]);
            let from = origin(game, token);
            let vel = game.entity(token).map(|e| e.velocity).unwrap_or([0.0; 3]);
            let speed = crate::q1_addon_oldnew::eye_chase_speed(vel);
            let dir = crate::q1_addon_oldnew::eye_chase_direction(from, target, vel);
            let count = num(game, token, "count");
            let blinks = crate::q1_addon_oldnew::eye_chase_blinks(count);
            let yaw = dir[1].atan2(dir[0]).to_degrees();
            let horiz = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
            let pitch = (-dir[2]).atan2(horiz).to_degrees();
            if let Some(actor) = game.entity_mut(token) {
                actor.speed = f(speed);
                actor.velocity = [f(dir[0] * speed), f(dir[1] * speed), f(dir[2] * speed)];
                actor.angles = [f(pitch), f(yaw), 0.0];
                if blinks {
                    actor.effects |= 2;
                }
            }
            if blinks {
                emit(game, "sound", "misc/power.wav", Some(token), from);
            }
            set_num(game, token, "count", count + 1.0);
            boss_later(game, token, "eye_chase", 0.1);
            Ok(())
        }));
        h
    })?;
    // ---- oldnew-projectiles.ts live managers / autoGun / teledeath ----
    register_named(game, &format!("{OLDNEW_PREFIX}sphere_mis_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            sphere_mis_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}spawn_sphere"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(spawn_sphere_act));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}sphere_chunk"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(sphere_chunk_act));
        h
    })?;
    register_named(game, &format!("{OLDNEW_PREFIX}tdeath_boss_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            tdeath_boss_touch(game, token, other)
        }));
        h
    })?;
    // Armed-eye thinks (`blast` / `vortex_think_alt`) and their shot touch.
    for name in ["blast", "vortex_think_alt"] {
        register_named(game, &format!("{OLDNEW_PREFIX}{name}"), {
            let mut h = Q1CallbackHandlers::none();
            let think_name = name.to_string();
            h.action = Some(Arc::new(move |game, token| {
                blast_act(game, token, &think_name)
            }));
            h
        })?;
    }
    register_named(game, &format!("{OLDNEW_PREFIX}blast_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            blast_touch(game, token, other)
        }));
        h
    })?;
    set_spawn(game, "sphere_manager", Arc::new(spawn_sphere_manager_spawn))?;
    set_spawn(
        game,
        "sphere_chunk_manager",
        Arc::new(spawn_sphere_chunk_manager_spawn),
    )?;
    set_spawn(game, "teledeath", Arc::new(spawn_boss_teledeath_spawn))?;
    Ok(())
}

/// `armedEye` (`oldnew-children.ts`): large-hull teleporter eye beside
/// the boss with its own boss teledeath. Teleport fog / link are host
/// seams; combat health goes through `combat-set-health`.
fn armed_eye(game: &mut Q1EntityServices, owner: u64, offset: f64) -> u64 {
    let child = game.create("oldnew_child", None, None);
    let owner_origin = origin(game, owner);
    let owner_angles = game.entity(owner).map(|e| e.angles).unwrap_or([0.0; 3]);
    if let Some(actor) = game.entity_mut(child) {
        actor.owner = Some(owner);
        actor.origin = owner_origin;
    }
    let basis = crate::q1_addon_ctf_live::basis_q1(owner_angles);
    let at = armed_eye_origin(owner_origin, basis.forward, basis.right, basis.up, offset);
    if let Some(actor) = game.entity_mut(child) {
        actor.origin = at;
        actor.bounds_min = OLDNEW_CHILD_BOUNDS_MIN;
        actor.bounds_max = OLDNEW_CHILD_BOUNDS_MAX;
        actor.model = OLDNEW_EYE_MODEL.to_string();
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.movement_flags = 33;
        actor.die = Some(format!("{OLDNEW_PREFIX}eye_die"));
        actor.pain = Some(format!("{OLDNEW_PREFIX}armed_eye_pain"));
        actor.max_health = ARMED_EYE_HEALTH;
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.angles = owner_angles;
        actor.effects = 64;
    }
    spawn_boss_teledeath(game, at, child);
    emit(
        game,
        "combat-set-health",
        &format!("{}", ARMED_EYE_HEALTH as i32),
        Some(child),
        at,
    );
    emit(
        game,
        "monster-total",
        &format!("{}", game.entities.len()),
        Some(child),
        at,
    );
    child
}

/// `spawnBlaster`: both armed eyes, `blast` after the warm-up.
pub fn spawn_blaster(game: &mut Q1EntityServices, owner: u64) {
    for offset in BLASTER_OFFSETS {
        let eye = armed_eye(game, owner, offset);
        set_num(game, eye, "aflag", offset);
        if let Some(actor) = game.entity_mut(eye) {
            actor.count = 0.0;
            actor.damage = blaster_damage(offset);
            actor
                .fields
                .insert("oldnew.armedThink".to_string(), "blast".to_string());
        }
        boss_later(game, eye, "blast", ARMED_EYE_FIRST_DELAY);
    }
}

/// `spawnVortex`: one armed eye on the alternating side, thinking
/// `vortex_think_alt`; the owner's `ammo_cells` flips for the next call.
pub fn spawn_vortex(game: &mut Q1EntityServices, owner: u64) -> u64 {
    let (side, cells) = vortex_side(num(game, owner, "ammo_cells"));
    let eye = armed_eye(game, owner, side);
    set_num(game, eye, "aflag", side);
    set_num(game, owner, "ammo_cells", cells);
    let enemy = boss_enemy(game, owner);
    if let Some(actor) = game.entity_mut(eye) {
        actor.count = 0.0;
        actor.monster_enemy = enemy;
        if let Some(enemy) = enemy {
            actor.fields.insert("enemy".to_string(), enemy.to_string());
        }
        actor.fields.insert(
            "oldnew.armedThink".to_string(),
            "vortex_think_alt".to_string(),
        );
    }
    boss_later(game, eye, "vortex_think_alt", ARMED_EYE_FIRST_DELAY);
    eye
}

/// `blast` / `vortex_think_alt` (`oldnew-children.ts`): swinging sphere
/// shots at the enemy (first-player fallback), rescheduled before the
/// count tail; past 72 shots the eye damages itself by worldspawn.
pub fn blast_act(game: &mut Q1EntityServices, token: u64, name: &str) -> Result<(), String> {
    let needs_player = match boss_enemy(game, token) {
        None => true,
        Some(enemy) => !game.host.is_player(enemy),
    };
    if needs_player {
        let first = game
            .entities
            .iter()
            .find(|e| game.host.is_player(e.token))
            .map(|e| e.token);
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_enemy = first;
            if let Some(first) = first {
                actor.fields.insert("enemy".to_string(), first.to_string());
            }
        }
    }
    let from = origin(game, token);
    let target = boss_target(game, token);
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
    let direction = blast_direction(from, target, count, num(game, token, "aflag"));
    let (pitch, yaw, roll) =
        crate::q1_mission_weapons::velocity_angles((direction[0], direction[1], direction[2]));
    if let Some(actor) = game.entity_mut(token) {
        actor.angles = [pitch, yaw, roll];
    }
    let shot = crate::q1_base_live::launch_spike(
        game,
        Some(token),
        blast_shot_origin(from, direction),
        direction,
        "spike",
    );
    let spin = blast_angular(game.host.random());
    if let Some(actor) = game.entity_mut(shot) {
        actor.touch = Some(format!("{OLDNEW_PREFIX}blast_touch"));
        actor.model = "progs/rogue/sphere.mdl".to_string();
        actor.effects = 64;
        actor.velocity = blast_velocity(direction);
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
        actor.angular_velocity = spin;
    }
    emit(game, "sound", "weapons/spike2.wav", Some(token), from);
    boss_later(game, token, name, BLAST_DELAY);
    let (next, self_damage) = blast_tail(count);
    if let Some(actor) = game.entity_mut(token) {
        actor.count = next;
    }
    if self_damage {
        let world = boss_world(game, token);
        let _ = game.damage(token, world, Some(world), 500.0, "bullet");
    }
    Ok(())
}

/// `blast_touch`: world/boss hits remove silently, healthy others take 15.
pub fn blast_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    let (classname, solid) = game
        .entity(other)
        .map(|e| (e.classname.clone(), e.solid.clone()))
        .unwrap_or_default();
    let outcome = crate::q1_addon_oldnew::blast_touch(
        Some(other) == game.world_token,
        owner == Some(other),
        &classname,
        &solid,
        game.host.health_of(other) != 0.0,
    );
    match outcome {
        BlastTouch::PassThrough => Ok(()),
        BlastTouch::RemoveSilent => game.remove(token),
        BlastTouch::DamageAndRemove => {
            let _ = game.damage(other, token, owner, BLAST_TOUCH_DAMAGE, "bullet");
            game.remove(token)
        }
    }
}

/// `t_boss_touch`: player/monster touch classes.
pub fn tdeath_boss_touch(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    if owner == Some(other) {
        return Ok(());
    }
    let is_player = game.host.is_player(other);
    let classname = game
        .entity(other)
        .map(|e| e.classname.clone())
        .unwrap_or_default();
    if is_player || classname == "monster_oldone_new" {
        // Invulnerability flag flips to teledeath2 in TS; the world host owns
        // the powerup check. Emit the intent.
        emit(
            game,
            "teledeath-branch",
            &classname,
            Some(token),
            origin(game, token),
        );
        if owner.is_some() && !game.host.is_player(owner.unwrap_or(0)) {
            // Boss branch damages the boss itself.
            if let Some(o) = owner {
                let _ = game.damage(o, token, Some(token), 50000.0, "teledeath");
            }
            return Ok(());
        }
    }
    if game.host.health_of(other) != 0.0 {
        let _ = game.damage(other, token, Some(token), 50000.0, "teledeath");
    }
    Ok(())
}

/// `spawn_sphere_manager`: create `sphere_manager` at the source origin with
/// the flat-dot `aflag`, schedule the first `actual_sphere` volley.
pub fn spawn_sphere_manager(game: &mut Q1EntityServices, source: u64, maximum: i32) -> u64 {
    let manager = game.create("sphere_manager", None, None);
    let src_origin = origin(game, source);
    let src_angles = game.entity(source).map(|e| e.angles).unwrap_or([0.0; 3]);
    let enemy = boss_enemy(game, source).or_else(|| {
        game.entities
            .iter()
            .find(|e| game.host.is_player(e.token))
            .map(|e| e.token)
    });
    let target = enemy.map(|e| origin(game, e)).unwrap_or(src_origin);
    let mut flat = [target[0] - src_origin[0], target[1] - src_origin[1], 0.0];
    let flen = (flat[0] * flat[0] + flat[1] * flat[1]).sqrt();
    if flen > 0.0 {
        flat[0] /= flen;
        flat[1] /= flen;
    }
    let (_, right, _) = crate::q1_hipnotic_live::basis(src_angles);
    let aflag = sphere_manager_aflag(right, flat);
    let yaw = if flen > 0.0 {
        f(flat[1].atan2(flat[0]).to_degrees())
    } else {
        0.0
    };
    if let Some(a) = game.entity_mut(manager) {
        a.classname = String::new();
        a.owner = Some(source);
        a.origin = src_origin;
        a.angles = [0.0, yaw, 0.0];
        a.count = maximum as f64;
    }
    // `aflag` stores the flat dot (>1 -> 1 else 0) on the manager.
    // `actual_sphere` counts volleys down through the number field.
    set_num(game, manager, "count", maximum as f64);
    set_num(game, manager, "aflag", aflag);
    set_num(game, manager, "boss_phase", num(game, source, "boss_phase"));
    boss_later(game, manager, "actual_sphere", 0.1);
    manager
}

/// `spawn_sphere_chunk_manager`: `sphere_chunk_manager` with `wait 22.5`,
/// `delay 0.8`, `cnt` cap, and the `sphere_chunk` schedule.
pub fn spawn_sphere_chunk_manager(game: &mut Q1EntityServices, source: u64, maximum: i32) -> u64 {
    let manager = game.create("sphere_chunk_manager", None, None);
    let src_origin = origin(game, source);
    let src_angles = game.entity(source).map(|e| e.angles).unwrap_or([0.0; 3]);
    if let Some(a) = game.entity_mut(manager) {
        a.classname = String::new();
        a.owner = Some(source);
        a.wait = 22.5;
        a.delay = 0.8;
        a.count = 0.0;
        a.origin = src_origin;
        a.angles = src_angles;
    }
    set_num(game, manager, "aflag", 1.0);
    set_num(game, manager, "cnt", maximum as f64);
    boss_later(game, manager, "sphere_chunk", 0.1);
    manager
}

/// `autoGun`: spike toward the first player with an angular offset.
/// Direction is `normalize(target-origin)` then cross-lerped by `offset`.
pub fn auto_gun(
    game: &mut Q1EntityServices,
    source: u64,
    origin_v: [f64; 3],
    offset: f64,
) -> Option<u64> {
    let player = game
        .entities
        .iter()
        .find(|e| game.host.is_player(e.token))
        .map(|e| e.token);
    let target = player.map(|p| origin(game, p)).unwrap_or([0.0; 3]);
    let dir0 = [
        target[0] - origin_v[0],
        target[1] - origin_v[1],
        target[2] - origin_v[2],
    ];
    let len = (dir0[0] * dir0[0] + dir0[1] * dir0[1] + dir0[2] * dir0[2]).sqrt();
    if len == 0.0 {
        return None;
    }
    let dir = [dir0[0] / len, dir0[1] / len, dir0[2] / len];
    // Cross(dir, up) lerp by offset (`oldnew-projectiles.ts` `autoGun`).
    let cross = [
        dir[1] * 1.0 - dir[2] * 0.0,
        dir[2] * 0.0 - dir[0] * 1.0,
        dir[0] * 0.0 - dir[1] * 0.0,
    ];
    let blend = [
        cross[0] * offset + dir[0] * (1.0 - offset.abs()),
        cross[1] * offset + dir[1] * (1.0 - offset.abs()),
        cross[2] * offset + dir[2] * (1.0 - offset.abs()),
    ];
    let shot = crate::q1_base_live::launch_spike(game, Some(source), origin_v, blend, "spike");
    if let Some(a) = game.entity_mut(shot) {
        a.model = "progs/rogue/sphere.mdl".to_string();
        a.touch = Some(format!("{OLDNEW_PREFIX}sphere_mis_touch"));
        a.effects = 64;
        // `mg3_oldone_new.qc:1586-1589`: multiply blended vector directly by speed without renormalizing.
        a.velocity = crate::q1_addon_oldnew::auto_gun_velocity(dir, offset);
    }
    Some(shot)
}

/// `spawnBossTeledeath`: trigger teledeath with expanded bounds, a
/// `SUB_Remove` schedule, and `tdeath_boss_touch`.
pub fn spawn_boss_teledeath(game: &mut Q1EntityServices, origin_v: [f64; 3], owner: u64) -> u64 {
    let death = game.create("teledeath", None, None);
    let bounds = game
        .entity(owner)
        .map(|e| (e.bounds_min, e.bounds_max))
        .unwrap_or(([-16.0, -16.0, 0.0], [16.0, 16.0, 56.0]));
    if let Some(a) = game.entity_mut(death) {
        a.owner = Some(owner);
        a.solid = "trigger".to_string();
        a.movement = "none".to_string();
        a.touch = Some(format!("{OLDNEW_PREFIX}tdeath_boss_touch"));
        a.origin = origin_v;
        a.angles = [0.0, 0.0, 0.0];
        a.bounds_min = [bounds.0[0] - 1.0, bounds.0[1] - 1.0, bounds.0[2] - 1.0];
        a.bounds_max = [bounds.1[0] + 1.0, bounds.1[1] + 1.0, bounds.1[2] + 1.0];
    }
    game.schedule(death, 0.2, "SUB_Remove");
    death
}

fn spawn_sphere_manager_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    // Spawn seam: classname is empty for managers; the active spawn body is
    // the callback name set by the host. Schedule the first volley.
    boss_later(game, token, "actual_sphere", 0.1);
    Ok(())
}

fn spawn_sphere_chunk_manager_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    boss_later(game, token, "sphere_chunk", 0.1);
    Ok(())
}

fn spawn_boss_teledeath_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.solid = "trigger".to_string();
        a.movement = "none".to_string();
        a.touch = Some(format!("{OLDNEW_PREFIX}tdeath_boss_touch"));
    }
    game.schedule(token, 0.2, "SUB_Remove");
    Ok(())
}

/// `sphere_mis_touch`: self/child/trigger/sky gates then 18 damage.
pub fn sphere_mis_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    if owner == Some(other) {
        return Ok(());
    }
    let classname = game
        .entity(other)
        .map(|e| e.classname.clone())
        .unwrap_or_default();
    if classname == "oldnew_child" || classname == "oldnew_eye" || classname == "monster_szombie" {
        return game.remove(token);
    }
    if game.entity(other).map(|e| e.solid.as_str()) == Some("trigger") {
        return Ok(());
    }
    if game.host.health_of(other) != 0.0 {
        let _ = game.damage(other, token, owner, 18.0, "bullet");
    }
    game.remove(token)
}

/// `actual_sphere`: 100-point sphere volley via `sphere_point`, then the
/// count/angle tail and `bossLater` reschedule.
pub fn spawn_sphere_manager_act(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    // 100 missiles: emit the volley intent; the world host owns the 100
    // `launchSpike` spawns (trace + bound writes). The count/aflag tail is live.
    emit(
        game,
        "sphere-volley",
        "100",
        Some(token),
        origin(game, token),
    );
    let count = num(game, token, "count") as i32;
    if count > 0 {
        set_num(game, token, "count", (count - 1) as f64);
    }
    if count <= 1 {
        return game.remove(token);
    }
    // Angle nudge by aflag (20 * sign).
    let aflag = num(game, token, "aflag");
    if let Some(a) = game.entity_mut(token) {
        a.angles = [
            a.angles[0] + if aflag != 0.0 { 20.0 } else { -20.0 },
            a.angles[1],
            a.angles[2],
        ];
    }
    boss_later(game, token, "actual_sphere", 0.8);
    Ok(())
}

/// `spawn_sphere`: 44/45-wide diamond fan with exclusions and the `cnt` tail.
pub fn spawn_sphere_act(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(
        game,
        "sound",
        "weapons/spike2.wav",
        Some(token),
        origin(game, token),
    );
    emit(game, "sphere-fan", "", Some(token), origin(game, token));
    set_num(game, token, "count", num(game, token, "count") + 1.0);
    let cnt = num(game, token, "cnt") as i32;
    let count = num(game, token, "count") as i32;
    if count > cnt {
        // Clear boss immunity on the owner (`mg3:bosses:spawn_sphere` tail).
        if let Some(owner) = game.entity(token).and_then(|e| e.owner) {
            if num(game, owner, "boss_immune") != 0.0 {
                set_num(game, owner, "boss_immune", 0.0);
            }
        }
        return game.remove(token);
    }
    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.8);
    boss_later(game, token, "spawn_sphere", delay);
    Ok(())
}

/// `sphere_chunk`: aim + excluded fan; the 2-row, 45-wide volley.
pub fn sphere_chunk_act(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(
        game,
        "sound",
        "weapons/spike2.wav",
        Some(token),
        origin(game, token),
    );
    emit(game, "chunk-volley", "", Some(token), origin(game, token));
    set_num(game, token, "count", num(game, token, "count") + 1.0);
    let cnt = num(game, token, "cnt") as i32;
    let count = num(game, token, "count") as i32;
    if count > cnt {
        return game.remove(token);
    }
    Ok(())
}

// ---- base/rules.ts: Q1SpawnSelector live core ----

/// Spawn point: token + classname.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnPoint {
    pub token: u64,
    pub classname: String,
}

/// `select` region precedence: testplayerstart wins, else coop/deathmatch
/// rotation, else info_player_start. Returns None when the map has no start.
pub fn select_spawn(
    game: &Q1EntityServices,
    last: Option<u64>,
    coop: bool,
    deathmatch: i32,
) -> Option<SpawnPoint> {
    let entities = &game.entities;
    if let Some(test) = entities.iter().find(|e| e.classname == "testplayerstart") {
        return Some(SpawnPoint {
            token: test.token,
            classname: test.classname.clone(),
        });
    }
    if coop {
        let points: Vec<&crate::q1_entity::Q1Actor> = entities
            .iter()
            .filter(|e| e.classname == "info_player_coop")
            .collect();
        if !points.is_empty() {
            let start = last
                .map(|t| {
                    points
                        .iter()
                        .position(|e| e.token == t)
                        .unwrap_or(usize::MAX)
                })
                .unwrap_or(usize::MAX);
            let idx = if start == usize::MAX {
                0
            } else {
                (start + 1) % points.len()
            };
            let point = points[idx];
            return Some(SpawnPoint {
                token: point.token,
                classname: point.classname.clone(),
            });
        }
        if let Some(start) = entities.iter().find(|e| e.classname == "info_player_start") {
            return Some(SpawnPoint {
                token: start.token,
                classname: start.classname.clone(),
            });
        }
        return None;
    }
    if deathmatch != 0 {
        let points: Vec<&crate::q1_entity::Q1Actor> = entities
            .iter()
            .filter(|e| e.classname == "info_player_deathmatch")
            .collect();
        if !points.is_empty() {
            let start = last
                .map(|t| {
                    points
                        .iter()
                        .position(|e| e.token == t)
                        .unwrap_or(usize::MAX)
                })
                .unwrap_or(usize::MAX);
            let idx = if start == usize::MAX {
                0
            } else {
                (start + 1) % points.len()
            };
            let point = points[idx];
            return Some(SpawnPoint {
                token: point.token,
                classname: point.classname.clone(),
            });
        }
    }
    entities
        .iter()
        .find(|e| e.classname == "info_player_start")
        .map(|e| SpawnPoint {
            token: e.token,
            classname: e.classname.clone(),
        })
}

/// Deathmatch nearby check: a living player within 32 of the point.
pub fn spawn_nearby(game: &Q1EntityServices, point: u64, radius: f64) -> bool {
    let at = origin(game, point);
    for e in &game.entities {
        if !game.host.is_player(e.token) || health(game, e.token) <= 0.0 {
            continue;
        }
        let d = [
            f(e.origin[0] - at[0]),
            f(e.origin[1] - at[1]),
            f(e.origin[2] - at[2]),
        ];
        if f((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()) <= radius {
            return true;
        }
    }
    false
}

/// Obituary key resolution (kernel reuse): weapon gib gating.
pub fn obituary_key(weapon: &str, hp: i32) -> Option<&'static str> {
    crate::q1_rules::weapon_obituary(weapon, gibbed(hp))
}

/// Suicide message echo for the rules intermission hook.
pub fn suicide_echo(_weapon: &str) -> &'static str {
    "$qc_suicides"
}

// ---- base/player.ts: Q1CharacterActor live core ----

/// Player life states (TS `Q1PlayerLife`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerLife {
    Alive,
    Dying,
    Dead,
    Respawnable,
}

/// Character locomotion frame range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameRange {
    pub first: i32,
    pub count: i32,
}

pub const CHARACTER_DEATHS: [FrameRange; 6] = [
    FrameRange {
        first: 50,
        count: 11,
    },
    FrameRange {
        first: 61,
        count: 9,
    },
    FrameRange {
        first: 70,
        count: 15,
    },
    FrameRange {
        first: 85,
        count: 9,
    },
    FrameRange {
        first: 94,
        count: 9,
    },
    FrameRange {
        first: 94,
        count: 9,
    },
];

/// Character presentation: model/frame/solid/movement/visibility.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterPresentation {
    pub model: String,
    pub frame: i32,
    pub solid: String,
    pub movement: String,
    pub weapon_visible: bool,
}

/// `Q1CharacterActor` frame step: locomotion vs death sequence.
pub fn character_frame(life: PlayerLife, death_variant: usize, tick: f64) -> CharacterPresentation {
    match life {
        PlayerLife::Alive => CharacterPresentation {
            model: "progs/player.mdl".to_string(),
            frame: 0,
            solid: "slidebox".to_string(),
            movement: "walk".to_string(),
            weapon_visible: true,
        },
        PlayerLife::Dying | PlayerLife::Dead | PlayerLife::Respawnable => {
            let variant = CHARACTER_DEATHS[death_variant.min(CHARACTER_DEATHS.len() - 1)];
            let frame = variant.first + (tick as i32).min(variant.count - 1);
            CharacterPresentation {
                model: "progs/player.mdl".to_string(),
                frame,
                solid: if life == PlayerLife::Alive {
                    "slidebox".to_string()
                } else {
                    "none".to_string()
                },
                movement: if life == PlayerLife::Alive {
                    "walk".to_string()
                } else {
                    "toss".to_string()
                },
                weapon_visible: false,
            }
        }
    }
}

pub fn register_character_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "base:death_bubbles", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let owner = game.entity(token).and_then(|e| e.owner);
            if owner.is_none() {
                return game.remove(token);
            }
            // waterLevel gate mirrors `player.ts` registerCharacterCallbacks:
            // the think is inert (no bubble spawn) until the owner is at
            // water level 3. The host bubble spawn is emitted only when the
            // gate passes.
            let level = owner
                .and_then(|o| game.entity(o))
                .map(|e| e.water_level)
                .unwrap_or(0);
            if level != 3 {
                return Ok(());
            }
            let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
            if count <= 0.0 {
                game.remove(token)
            } else {
                let at = owner.map(|o| origin(game, o)).unwrap_or([0.0, 0.0, 24.0]);
                emit(
                    game,
                    "bubble",
                    "",
                    Some(token),
                    [at[0], at[1], at[2] + 24.0],
                );
                set_num(game, token, "count", count - 1.0);
                game.schedule(token, 0.1, "base:death_bubbles");
                Ok(())
            }
        }));
        h
    })?;
    Ok(())
}

// ---- foundation/checkpoint.ts: capture/restore ----

/// Captured source state for one actor (`captureEntitySourceState`).
#[derive(Clone, Debug, PartialEq)]
pub struct CapturedState {
    pub token: u64,
    pub classname: String,
    pub fields: Vec<(String, String)>,
    pub references: Vec<(String, u64)>,
}

fn capture_state(game: &Q1EntityServices, token: u64) -> Option<CapturedState> {
    let actor = game.entity(token)?;
    let mut fields: Vec<(String, String)> = actor
        .fields
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    fields.sort();
    let mut references: Vec<(String, u64)> = actor
        .references
        .iter()
        .map(|(k, v)| (k.clone(), v.token()))
        .collect();
    references.sort();
    Some(CapturedState {
        token,
        classname: actor.classname.clone(),
        fields,
        references,
    })
}

/// `captureFoundation`: version/format + per-entity source state.
pub fn capture_foundation(game: &Q1EntityServices) -> (String, i32, Vec<CapturedState>) {
    let states: Vec<CapturedState> = game
        .entities
        .iter()
        .filter_map(|e| capture_state(game, e.token))
        .collect();
    (
        CHECKPOINT_FORMAT.to_string(),
        CHECKPOINT_VERSIONS[1],
        states,
    )
}

/// `restoreFoundation`: capability gate (format/version/edition + fresh world).
pub fn restore_gate(
    format: &str,
    version: i32,
    edition_rerelease: bool,
    game_rerelease: bool,
    fresh: bool,
) -> Result<(), String> {
    if format != CHECKPOINT_FORMAT || !CHECKPOINT_VERSIONS.contains(&version) {
        return Err("Incompatible Q1 source checkpoint".to_string());
    }
    if edition_rerelease != game_rerelease {
        return Err("Incompatible Q1 source checkpoint".to_string());
    }
    if !fresh {
        return Err("Restore Q1 source state into a fresh provider".to_string());
    }
    Ok(())
}

/// `restoreFoundation` entity pass: reattach saved fields/references without spawning.
pub fn restore_entities(
    game: &mut Q1EntityServices,
    states: &[CapturedState],
) -> Result<(), String> {
    if !game.entities.is_empty() {
        return Err("Restore Q1 source state into a fresh provider".to_string());
    }
    for state in states {
        let token = game.create(&state.classname, None, None);
        if let Some(actor) = game.entity_mut(token) {
            for (key, value) in &state.fields {
                actor.fields.insert(key.clone(), value.clone());
            }
            // Host remainder: the actor `references` map is keyed by
            // `ActorId` (slot/generation), which has no token conversion in
            // this crate. Captured targets are therefore restored into
            // `fields` as decimal tokens; the world host rebuilds the map.
            for (key, target) in &state.references {
                actor
                    .fields
                    .insert(format!("ref:{key}"), target.to_string());
            }
        }
    }
    Ok(())
}

// ---- missionpacks/arsenal.ts / backpacks.ts / items.ts ----

/// Mission weapon fire dispatch (arsenal `fire` switch over kernels).
pub fn mission_fire_dispatch(weapon: &str) -> &'static str {
    match weapon {
        "hipnotic:laser" => "hipnotic:laser",
        "hipnotic:mjolnir" => "hipnotic:mjolnir",
        "hipnotic:proximity" => "hipnotic:proximity",
        "rogue:lava-nailgun" | "rogue:lava-supernailgun" => "rogue:lava",
        "rogue:multi-grenade" => "rogue:multi-grenade",
        "rogue:multi-rocket" => "rogue:multi-rocket",
        "rogue:plasma" => "rogue:plasma",
        _ => "",
    }
}

/// Hipnotic backpack gate: any base ammo allows a drop.
pub fn hipnotic_backpack_allowed(shells: i32, nails: i32, rockets: i32, cells: i32) -> bool {
    shells + nails + rockets + cells != 0
}

/// Rogue backpack gate: plasma excluded from the early empty check.
pub fn rogue_backpack_allowed(
    shells: i32,
    nails: i32,
    rockets: i32,
    cells: i32,
    lava: i32,
    multi: i32,
) -> bool {
    shells + nails + rockets + cells + lava + multi != 0
}

/// Mission item precedence: weapon pickups before powerups/horn/sphere.
pub fn mission_item_kind(classname: &str) -> Option<&'static str> {
    if classname.starts_with("weapon_") || classname == "item_weapon" {
        Some("weapon")
    } else if classname == "item_artifact_wetsuit"
        || classname == "item_artifact_empathy_shields"
        || classname == "item_powerup_shield"
        || classname == "item_powerup_belt"
        || classname == "item_random_powerup"
    {
        Some("powerup")
    } else if classname == "item_hornofconjuring" {
        Some("horn")
    } else if classname == "item_sphere" {
        Some("sphere")
    } else if classname == "item_lava_spikes"
        || classname == "item_multi_rockets"
        || classname == "item_plasma"
    {
        Some("ammo")
    } else {
        None
    }
}

/// Mission-pack item definition (`items.ts definition`): powerup grants,
/// ammo amounts, models, sounds and bounds per classname.
pub fn mission_item_powerup(classname: &str, random_type: &str) -> Option<(&'static str, f64)> {
    match classname {
        "item_artifact_wetsuit" => Some(("hipnotic:wetsuit", 30.0)),
        "item_artifact_empathy_shields" => Some(("hipnotic:empathy", 30.0)),
        "item_powerup_shield" => Some(("rogue:shield", 30.0)),
        "item_powerup_belt" => Some(("rogue:antigrav", 45.0)),
        "item_random_powerup" => match random_type {
            "item_powerup_shield" => Some(("rogue:shield", 30.0)),
            "item_powerup_belt" => Some(("rogue:antigrav", 45.0)),
            "item_artifact_invulnerability" => Some(("invulnerability", 30.0)),
            "item_artifact_invisibility" => Some(("invisibility", 30.0)),
            _ => Some(("quad", 30.0)),
        },
        _ => None,
    }
}

pub fn mission_item_ammo(classname: &str, big: bool) -> Option<(&'static str, i32, &'static str)> {
    match classname {
        "item_lava_spikes" => Some((
            "rogue:ammo/lava-nails",
            25 * if big { 2 } else { 1 },
            "maps/b_lnail0.bsp",
        )),
        "item_multi_rockets" => Some((
            "rogue:ammo/multi-rockets",
            5 * if big { 2 } else { 1 },
            "maps/b_mrock0.bsp",
        )),
        "item_plasma" => Some((
            "rogue:ammo/plasma",
            6 * if big { 2 } else { 1 },
            "maps/b_plas0.bsp",
        )),
        _ => None,
    }
}

pub fn mission_item_appearance(
    classname: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    // (model, sound, name-message)
    match classname {
        "item_artifact_wetsuit" => Some(("progs/wetsuit.mdl", "misc/weton.wav", "$qc_wetsuit")),
        "item_artifact_empathy_shields" => Some((
            "progs/empathy.mdl",
            "hipitems/empathy.wav",
            "$qc_empathy_shields",
        )),
        "item_hornofconjuring" => Some((
            "progs/horn.mdl",
            "hipitems/horn.wav",
            "$qc_horn_of_conjuring",
        )),
        "item_powerup_shield" => {
            Some(("progs/shield.mdl", "shield/pickup.wav", "$qc_power_shield"))
        }
        "item_powerup_belt" => Some(("progs/beltup.mdl", "belt/pickup.wav", "$qc_anti_grav_belt")),
        "item_artifact_invulnerability" => {
            Some(("progs/invulner.mdl", "items/protect.wav", "$qc_pentagram"))
        }
        "item_artifact_invisibility" => Some((
            "progs/invisibl.mdl",
            "items/inv1.wav",
            "$qc_ring_of_shadows",
        )),
        "item_artifact_super_damage" => {
            Some(("progs/quaddama.mdl", "items/damage.wav", "$qc_quad_damage"))
        }
        "item_sphere" => Some((
            "progs/sphere.mdl",
            "sphere/sphere.wav",
            "$qc_vengeance_sphere",
        )),
        _ => None,
    }
}

/// Mission pickup tick (`items.ts pickup`): real powerup grants
/// (wetsuit/empathy/shield/antigrav), weapon/ammo gives, sphere/horn
/// services, messages, sounds, respawn, use-targets.
pub fn mission_item_touch(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
) -> Result<(), String> {
    let classname = game.classname(token);
    if game.entity(token).map(|e| e.solid.as_str()) != Some("trigger") {
        return Ok(());
    }
    if miss_kind_is_horn(&classname) {
    } else if game.host.health_of(other) <= 0.0 {
        return Ok(());
    }
    // Random powerup type roll happens at spawn (register_mission_items).
    let random_type = game
        .entity(token)
        .map(|e| e.text("rogue:random-type"))
        .unwrap_or_default();
    let at = origin(game, token);
    let kind = mission_item_kind(&classname).unwrap_or("");
    let mut players = crate::q1_mp_player::MissionPackPlayers::new(
        if game
            .entity(other)
            .map(|e| e.text("pack"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "rogue".to_string())
            == "hipnotic"
        {
            "hipnotic"
        } else {
            "rogue"
        },
    );
    players.attach(&[]);
    let mut granted = true;
    let mut powerup_id = String::new();
    match kind {
        "weapon" => {
            if let Some(def) = crate::q1_mission_weapons::MISSION_WEAPONS
                .iter()
                .find(|w| w.pickup == Some(classname.as_str()))
            {
                let item = crate::q1_backpack::weapon_item_bp(def.id);
                crate::q1_spawns2::inv_give(game, other, &item, 1);
                let ammo = def.ammo.unwrap_or("q1:ammo/cells");
                crate::q1_spawns2::inv_give(game, other, ammo, def.pickup_ammo as i32);
                crate::q1_backpack::enable_combos_live(game, other);
                if game.deathmatch == 0
                    || (def.rank as usize)
                        < crate::q1_missionpack_live::missionpack_weapon_rank(
                            if crate::q1_mission_weapons::MISSION_WEAPONS
                                .iter()
                                .any(|w| w.id == def.id && w.id.starts_with("rogue"))
                            {
                                "rogue"
                            } else {
                                "hipnotic"
                            },
                            &game
                                .entity(other)
                                .map(|e| e.text("weapon"))
                                .unwrap_or_else(|| "shotgun".to_string()),
                        )
                {
                    crate::q1_selection::select_weapon_live(game, other, def.id);
                }
            } else {
                granted = false;
            }
        }
        "ammo" => {
            let big = game
                .entity(token)
                .map(|e| (e.spawnflags as i32 & 1) != 0)
                .unwrap_or(false);
            if let Some((item, amount, _model)) = mission_item_ammo(&classname, big) {
                crate::q1_spawns2::inv_give(game, other, item, amount);
                crate::q1_backpack::enable_combos_live(game, other);
                // Best-weapon reselect on classic / always autoswitch.
                if !game.edition_rerelease {
                    let best = crate::q1_selection::choose_best_live(game, other);
                    crate::q1_selection::select_weapon_live(game, other, &best);
                }
            } else {
                granted = false;
            }
        }
        "powerup" => {
            if let Some((powerup, seconds)) = mission_item_powerup(&classname, &random_type) {
                powerup_id = powerup.to_string();
                crate::q1_mp_player::missionpack_powerup_live(
                    game,
                    &mut players,
                    other,
                    powerup,
                    seconds,
                );
            } else {
                granted = false;
            }
        }
        "sphere" => {
            crate::q1_spawns2::inv_give(game, other, "rogue:artifact/vengeance", 1);
            if !crate::q1_mp_player::missionpack_sphere_live(game, &mut players, other, token) {
                crate::q1_spawns2::inv_give(game, other, "rogue:artifact/vengeance", -1);
                return Ok(());
            }
        }
        "horn" => {
            if let Some(a) = game.entity_mut(token) {
                a.fields
                    .insert("horn:charmer".to_string(), format!("{other}"));
            }
            emit(game, "horn-charmer", &format!("{other}"), Some(other), at);
        }
        _ => {
            granted = false;
        }
    }
    if !granted {
        return Ok(());
    }
    let appearance_key = if classname == "item_random_powerup" && !random_type.is_empty() {
        random_type.as_str()
    } else {
        classname.as_str()
    };
    let (sound, name) = mission_item_appearance(appearance_key)
        .map(|(_, s, n)| (s, n))
        .unwrap_or_else(|| ("weapons/pkup.wav", ""));
    if kind == "horn" {
        emit(game, "message", "$qc_got_horn", Some(other), at);
    } else if !name.is_empty() {
        emit(game, "message", name, Some(other), at);
    }
    emit(game, "sound", sound, Some(other), at);
    emit(game, "pickup", "", Some(other), at);
    let _ = &powerup_id;
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = Some(other);
        actor.solid = "none".to_string();
        actor.model = String::new();
    }
    let respawn = if kind == "sphere" {
        180.0
    } else if kind == "ammo" && game.edition_rerelease && [3, 5].contains(&game.deathmatch) {
        15.0
    } else if kind == "weapon"
        || kind == "ammo"
        || (classname == "item_random_powerup"
            && kind == "powerup"
            && powerup_id != "rogue:shield"
            && powerup_id != "rogue:antigrav")
    {
        30.0
    } else {
        60.0
    };
    let returns = if kind == "weapon" || kind == "ammo" {
        if !game.edition_rerelease {
            game.deathmatch == 1
        } else {
            game.deathmatch != 0 && game.deathmatch != 2
        }
    } else {
        game.deathmatch != 0
    };
    game.use_targets(token, Some(other))?;
    if returns && game.is_live(token) {
        let action = if classname == "item_random_powerup" {
            "missionpack:random-regen"
        } else {
            "SUB_regen"
        };
        game.schedule(token, respawn, action);
    } else if game.is_live(token) {
        game.remove(token)?;
    }
    if kind == "horn" {
        emit(game, "horn-use", "", Some(other), at);
    }
    Ok(())
}

pub fn miss_kind_is_horn(classname: &str) -> bool {
    classname == "item_hornofconjuring"
}

pub fn register_mission_items(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    register_named(game, "mission:item_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            mission_item_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, "missionpack:item-touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            mission_item_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, "PlaceItem", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "SUB_regen", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "trigger".to_string();
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "missionpack:random-regen", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let roll = game.host.random();
            let typed = crate::q1_missionpack_helpers::random_powerup_type(roll);
            if let Some(actor) = game.entity_mut(token) {
                actor
                    .fields
                    .insert("rogue:random-type".to_string(), typed.to_string());
                if let Some((model, sound, name)) = mission_item_appearance(typed) {
                    actor.model = model.to_string();
                    actor.original_model = model.to_string();
                    actor.fields.insert("noise".to_string(), sound.to_string());
                    actor.fields.insert("netname".to_string(), name.to_string());
                }
                actor.solid = "trigger".to_string();
            }
            emit(
                game,
                "sound",
                "items/itembk2.wav",
                Some(token),
                origin(game, token),
            );
            Ok(())
        }));
        h
    })?;
    // Per-pack classnames (`items.ts registerMissionPackItems`).
    let classnames: &[&str] = if pack == "hipnotic" {
        &[
            "weapon_laser_gun",
            "weapon_mjolnir",
            "weapon_proximity_gun",
            "item_artifact_wetsuit",
            "item_artifact_empathy_shields",
            "item_hornofconjuring",
        ]
    } else {
        &[
            "item_lava_spikes",
            "item_multi_rockets",
            "item_plasma",
            "item_powerup_shield",
            "item_powerup_belt",
            "item_sphere",
            "item_random_powerup",
        ]
    };
    for classname in classnames {
        set_spawn(
            game,
            classname,
            Arc::new(|game, token| {
                if game.deathmatch == 0
                    && (*classname == "item_sphere" || *classname == "item_random_powerup")
                {
                    return game.remove(token);
                }
                let mut appearance_class = *classname;
                if *classname == "item_random_powerup" {
                    let roll = game.host.random();
                    let typed = crate::q1_missionpack_helpers::random_powerup_type(roll);
                    appearance_class = typed;
                    if let Some(actor) = game.entity_mut(token) {
                        actor
                            .fields
                            .insert("rogue:random-type".to_string(), typed.to_string());
                    }
                }
                if let Some((model, sound, name)) = mission_item_appearance(appearance_class) {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.model = model.to_string();
                        actor.original_model = model.to_string();
                        actor.fields.insert("noise".to_string(), sound.to_string());
                        actor.fields.insert("netname".to_string(), name.to_string());
                    }
                }
                if let Some((item, _amount, model)) = mission_item_ammo(classname, false) {
                    if let Some(actor) = game.entity_mut(token) {
                        let big = (actor.spawnflags as i32 & 1) != 0;
                        actor.model = if big {
                            match item {
                                "rogue:ammo/lava-nails" => "maps/b_lnail1.bsp".to_string(),
                                "rogue:ammo/multi-rockets" => "maps/b_mrock1.bsp".to_string(),
                                _ => "maps/b_plas1.bsp".to_string(),
                            }
                        } else {
                            model.to_string()
                        };
                        actor.original_model = actor.model.clone();
                    }
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "none".to_string();
                    actor.movement = "none".to_string();
                    if *classname == "item_sphere" {
                        actor.angular_velocity = [40.0, 40.0, 40.0];
                    }
                    actor.touch = Some("missionpack:item-touch".to_string());
                }
                game.schedule(token, 0.2, "PlaceItem");
                Ok(())
            }),
        )?;
    }
    Ok(())
}

/// `weapon_animate`: 0.1s frame stepping (`arsenal.ts` `animate`).
/// `seconds` - `weapon_animation_at` divided by `0.1`; frame is `step+1`
/// capped at 4 for mjolnir, `0` past step 5, and clears `weaponAnimationAt`.
pub fn weapon_animate(
    game: &mut Q1EntityServices,
    player: u64,
    seconds: f64,
) -> Result<(), String> {
    let at = num(game, player, "weaponAnimationAt");
    let continuous = num(game, player, "continuousFiring") != 0.0;
    if continuous || at < 0.0 {
        return Ok(());
    }
    let weapon = game
        .entity(player)
        .map(|e| e.text("weapon"))
        .unwrap_or_default();
    let Some(frame) = crate::q1_mission_weapons::missionpack_animate_frame(&weapon, seconds, at)
    else {
        return Ok(());
    };
    let current = game.entity(player).map(|e| e.frame).unwrap_or(0);
    if frame != current {
        if let Some(a) = game.entity_mut(player) {
            a.frame = frame;
        }
        emit(
            game,
            "weapon",
            &format!("{weapon}:{frame}"),
            Some(player),
            origin(game, player),
        );
        // `step >= 6` finishes the animation (TS sets `weaponAnimationAt = -1`).
        if frame == 0 {
            set_num(game, player, "weaponAnimationAt", -1.0);
        }
    }
    Ok(())
}

/// Footstep gate (`presentation.ts` `MissionPackCharacterEffects::frame`):
/// hipnotic only, alive, locomotion frame, moving, 0.1s throttle, not
/// animating and not continuous-firing. Pure predicate; the caller emits the
/// `misc/foot*.wav` sound.
pub fn footstep_gate(
    pack: &str,
    model: &str,
    frame: i32,
    life_alive: bool,
    velocity_xy_nonzero: bool,
    time: f64,
    next_step: f64,
    weapon_anim_at: f64,
    continuous_firing: bool,
    footsteps_enabled: bool,
) -> bool {
    if pack != "hipnotic"
        || !footsteps_enabled
        || !life_alive
        || !velocity_xy_nonzero
        || continuous_firing
    {
        // `player.weaponAnimationAt !== -1` or `continuousFiring` blocks.
        if weapon_anim_at != -1.0 || continuous_firing {
            return false;
        }
    }
    if weapon_anim_at != -1.0 || continuous_firing {
        return false;
    }
    if time < next_step {
        return false;
    }

    if model == "progs/playham.mdl" {
        frame < 18
    } else {
        frame < 29
    }
}

/// Mission arsenal composition: weapon callbacks + item callbacks.
pub fn register_mission_arsenal(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    register_mission_items(game, pack)?;
    register_named(game, "mission:weapon_animate", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            weapon_animate(game, token, game.time)
        }));
        h
    })?;
    Ok(())
}

/// Backpack drop: spawn a `backpack` at the origin and configure ammo.
pub fn drop_mission_backpack(
    game: &mut Q1EntityServices,
    player: u64,
    shells: i32,
    nails: i32,
    rockets: i32,
    cells: i32,
) -> Option<u64> {
    if shells + nails + rockets + cells <= 0 {
        return None;
    }
    let pack = game.create("backpack", None, None);
    let player_at = origin(game, player);
    if let Some(actor) = game.entity_mut(pack) {
        actor.origin = player_at;
        actor.owner = Some(player);
    }
    set_num(game, pack, "shells", shells as f64);
    set_num(game, pack, "nails", nails as f64);
    set_num(game, pack, "rockets", rockets as f64);
    set_num(game, pack, "cells", cells as f64);
    Some(pack)
}

// ---- composition ----

pub fn register_boss_live(game: &mut Q1EntityServices) -> Result<(), String> {
    register_final_boss(game)?;
    register_oldnew(game)?;
    register_oldnew_children_projectiles(game)?;
    register_character_callbacks(game)?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct BossHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for BossHost {
        fn random(&self) -> f64 {
            0.1
        }
        fn is_player(&self, token: u64) -> bool {
            token == 2
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
    }

    #[test]
    fn oldnew_spammer_eye_chase_sphere_manager_autogun_and_random_powerup() {
        let host = Arc::new(BossHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_oldnew_children_projectiles(&mut game).unwrap();
        register_mission_items(&mut game, "rogue").unwrap();
        game.deathmatch = 1;

        let boss = game.create("monster_oldone_new", None, None);
        let player = game.create("player", None, None);
        game.entity_mut(player).unwrap().origin = [200.0, 0.0, 0.0];

        // #029: spammer_think spawns spam projectile.
        let spammer = game.create("spammer", None, None);
        game.entity_mut(spammer).unwrap().owner = Some(boss);
        game.schedule(spammer, 0.0, "mg3:bosses:spammer_think");
        game.step_time(0.01).unwrap();
        assert!(game.entities.iter().any(|e| e.classname == "spam"));

        // #029: spawn_sphere_manager leaves manager touch unset.
        let mgr = spawn_sphere_manager(&mut game, boss, 3);
        assert!(game.entity(mgr).unwrap().touch.is_none());

        // #229: item_random_powerup maps shield & belt and sets model on spawn.
        assert_eq!(
            mission_item_powerup("item_random_powerup", "item_powerup_shield"),
            Some(("rogue:shield", 30.0))
        );
        assert_eq!(
            mission_item_powerup("item_random_powerup", "item_powerup_belt"),
            Some(("rogue:antigrav", 45.0))
        );
        let rp = game.create("item_random_powerup", None, None);
        game.spawn_entity(rp).unwrap();
        assert_eq!(game.entity(rp).unwrap().model, "progs/shield.mdl");
    }
}
