// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 trigger kernels. Pure core of
//! `src/content/q3/base/game/triggers.ts` (g_trigger.c): schedule math,
//! aim-at-target times, and spawn defaults.

pub const FRAMETIME: i32 = 100;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const MOD_TRIGGER_HURT: i32 = 22;
pub const ALWAYS_DELAY: i32 = 300;
pub const HURT_DAMAGE: i32 = 5;
pub const MULTIPLE_WAIT: f64 = 0.5;

/// Finite non-zero bit pattern stored in `GameEntity::pos1.z` when
/// `spawn_trigger_multiple` / `spawn_func_timer` records exact `f32`
/// `wait` (`pos1.x`) and `random` (`pos1.y`) seconds on an entity whose
/// `GameEntity::wait`/`random` fields are `i32`.
const TRIGGER_FLOAT_TIMING_MAGIC: u32 = 0x5133_5452;

/// Store float `wait` and `random` seconds on a trigger `GameEntity`
/// without losing sub-second precision (e.g. default `wait = 0.5`).
pub fn set_trigger_wait_random(entity: &mut crate::game_state::GameEntity, wait: f64, random: f64) {
    let wait_f = f(wait);
    let random_f = f(random);
    entity.wait = source_float_to_int(wait_f);
    entity.random = source_float_to_int(random_f);
    entity.pos1 = quake_contracts::math::Vec3 {
        x: wait_f as f32,
        y: random_f as f32,
        z: f32::from_bits(TRIGGER_FLOAT_TIMING_MAGIC),
    };
}

/// Read float `(wait, random)` seconds from a trigger `GameEntity`,
/// honoring sub-second precision stored by [`set_trigger_wait_random`]
/// while still respecting direct integer overrides on `entity.wait`/`random`.
pub fn trigger_wait_random(entity: &crate::game_state::GameEntity) -> (f64, f64) {
    if entity.pos1.z.to_bits() == TRIGGER_FLOAT_TIMING_MAGIC {
        let stored_wait = f(entity.pos1.x as f64);
        let stored_random = f(entity.pos1.y as f64);
        let wait = if entity.wait == source_float_to_int(stored_wait) {
            stored_wait
        } else {
            entity.wait as f64
        };
        let random = if entity.random == source_float_to_int(stored_random) {
            stored_random
        } else {
            entity.random as f64
        };
        return (wait, random);
    }
    (entity.wait as f64, entity.random as f64)
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Float schedule: time + fround(seconds) * 1000, int-truncated.
pub fn float_schedule(time: i32, seconds: f64) -> i32 {
    let milliseconds = f(f(seconds) * 1000.0);
    (f(time as f64) + milliseconds) as i32
}

/// Source delay schedule: (wait + random * crandom) seconds.
pub fn source_schedule(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    let seconds = f(f(wait) + f(f(random) * f(crandom)));
    float_schedule(time, seconds)
}

/// Aim-at-target flight time: sqrt(height / (0.5 * gravity)).
pub fn aim_time(height: f64, gravity: f64) -> f64 {
    f(f(f(height) / f(f(0.5) * f(gravity))).sqrt())
}

/// Aim forward speed: distance / time.
pub fn aim_speed(distance: f64, time: f64) -> f64 {
    f(f(distance) / f(time))
}

/// Aim rise: time * gravity.
pub fn aim_rise(time: f64, gravity: f64) -> f64 {
    f(f(time) * f(gravity))
}

/// Multiple-trigger random clamp: random >= wait becomes wait - 0.1s.
pub fn clamp_random(wait: f64, random: f64) -> (f64, bool) {
    if random >= wait && wait >= 0.0 {
        (f(wait - 0.1), true)
    } else {
        (random, false)
    }
}

/// Hurt trigger damage default.
pub fn hurt_damage(damage: i32) -> i32 {
    if damage == 0 {
        HURT_DAMAGE
    } else {
        damage
    }
}

/// Live `multiTrigger` gate over the pool: team filtering and wait
/// scheduling (`triggers.ts` `multiTrigger`). Returns whether targets
/// dispatch and the scheduled `nextthink`.
pub fn multi_trigger_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    activator_slot: Option<usize>,
    time: i32,
    crandom: f64,
) -> Result<(bool, i32), String> {
    let entity = pool
        .get(slot as i32)
        .ok_or_else(|| "Trigger entity does not belong to this pool".to_string())?;
    if !entity.inuse {
        return Err("Trigger entity does not belong to this pool".to_string());
    }
    if entity.nextthink != 0 {
        return Ok((false, entity.nextthink));
    }
    let activator =
        activator_slot.ok_or_else(|| "trigger_multiple requires an activator".to_string())?;
    if activator >= pool.entities.len() || (activator as i32) >= pool.max_clients() {
        return Err("trigger_multiple requires a client activator".to_string());
    }
    let activator_team = pool.clients[activator].sess.session_team;
    let spawnflags = entity.spawnflags;
    if (spawnflags & 1) != 0 && activator_team != 1 {
        return Ok((false, 0));
    }
    if (spawnflags & 2) != 0 && activator_team != 2 {
        return Ok((false, 0));
    }
    let dispatched = true;
    let (wait, random) = trigger_wait_random(entity);
    let nextthink = if wait > 0.0 {
        source_schedule(time, wait, random, crandom)
    } else {
        time.wrapping_add(FRAMETIME)
    };
    pool.entities[slot].activator = Some(activator);
    pool.entities[slot].nextthink = nextthink;
    Ok((dispatched, nextthink))
}

/// Live `timerThink` over the pool: dispatches and reschedules with
/// the source float schedule.
pub fn timer_think_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    time: i32,
    crandom: f64,
) -> Result<i32, String> {
    let entity = pool
        .get(slot as i32)
        .ok_or_else(|| "Trigger entity does not belong to this pool".to_string())?;
    if !entity.inuse {
        return Err("Trigger entity does not belong to this pool".to_string());
    }
    let (wait, random) = trigger_wait_random(entity);
    let nextthink = source_schedule(time, wait, random, crandom);
    pool.entities[slot].nextthink = nextthink;
    Ok(nextthink)
}

/// Live `trigger_hurt` touch gate over the pool: damageable + timestamp
/// throttling. Returns the damage amount when triggered.
pub fn trigger_hurt_touch_over_pool(
    pool: &mut crate::game_state::EntityPool,
    trigger_slot: usize,
    target_slot: usize,
    time: i32,
) -> Result<Option<i32>, String> {
    let trigger = pool
        .get(trigger_slot as i32)
        .ok_or_else(|| "Trigger entity does not belong to this pool".to_string())?
        .clone();
    let target = pool
        .get(target_slot as i32)
        .ok_or_else(|| "Trigger target does not belong to this pool".to_string())?
        .clone();
    if !target.takedamage || trigger.timestamp > time {
        return Ok(None);
    }
    let interval = if (trigger.spawnflags & 16) != 0 {
        1000
    } else {
        FRAMETIME
    };
    pool.entities[trigger_slot].timestamp = time.wrapping_add(interval);
    Ok(Some(hurt_damage(trigger.damage)))
}

#[cfg(test)]
mod phase4_audit_tests {
    use super::*;

    #[test]
    fn q3_phase4_audit_regressions_verified() {
        // 1. `multi_trigger_over_pool` accepts client 0 (previously failed due to `!(0i32) < 64`).
        let mut pool = crate::game_state::EntityPool::new("baseq3", 8);
        pool.entities[0].inuse = true;
        let trig_slot = pool.spawn(0, 100);
        pool.entities[trig_slot].wait = 500;
        assert!(
            multi_trigger_over_pool(&mut pool, trig_slot, Some(8), 1000, 0.0).is_err(),
            "non-client slot >= max_clients must be rejected"
        );
        let (fired, next_think) = multi_trigger_over_pool(&mut pool, trig_slot, Some(0), 1000, 0.0)
            .expect("client 0 must activate trigger_multiple");
        assert!(fired && next_think > 1000);

        // 2. `q3_team` obelisk defaults & CTF taken status.
        let ob = crate::q3_team::default_obelisk_settings();
        assert_eq!(
            (ob.health, ob.regen_amount, ob.respawn_delay_seconds),
            (2500, 15, 10)
        );
        let mut team = crate::q3_team::TeamRuntime::new();
        team.on_taken(crate::q3_team::TEAM_RED, 500);
        assert_eq!(team.state.red_status, crate::q3_team::TAKEN);

        // 3. `q3_weapons` eject_kinds, cycle skips grapple (10), fire_weapon_decision checks WP_LIGHTNING (6) & PW_QUAD (1<<1).
        let reg = crate::q3_weapons::ClientWeaponMediaRegistry::new("missionpack", "missionpack")
            .expect("registry");
        assert_eq!(reg.eject_kind(2), 1);
        assert_eq!(reg.eject_kind(3), 2);
        assert_eq!(reg.eject_kind(11), 3);
        assert_eq!(reg.eject_kind(13), 1);
        let mut sel = crate::q3_weapons::ClientWeaponSelection::new(9);
        let ammo = [10; 16];
        let owned = (1 << 9) | (1 << 10) | (1 << 13);
        assert_eq!(sel.cycle(1, &ammo, owned), Some(13));
        assert_eq!(
            crate::q3_weapons::fire_weapon_decision(6, &reg, 0, 1, 1).unwrap(),
            crate::q3_weapons::FireDecision::LightningGate
        );
        assert_eq!(
            crate::q3_weapons::fire_weapon_decision(2, &reg, 1 << 1, 0, 1).unwrap(),
            crate::q3_weapons::FireDecision::QuadAndFlashSound(1)
        );
        assert_eq!(
            crate::q3_weapons::fire_weapon_decision(2, &reg, 1 << 1, 0, 0).unwrap(),
            crate::q3_weapons::FireDecision::QuadSound
        );

        // 4. `q3_players` powerup bits & LEGS_RUN/LEGS_BACK (15/16).
        assert_eq!(
            crate::q3_players::powerup_pass(1 << 4, 0),
            Some(crate::q3_players::PowerupPass::InvisSolo)
        );
        assert_eq!(
            crate::q3_players::powerup_pass(1 << 1, 0),
            Some(crate::q3_players::PowerupPass::Quad)
        );
        assert!(crate::q3_players::PlayerPresenter::haste_trail_wanted(15));
        assert!(!crate::q3_players::PlayerPresenter::haste_trail_wanted(24));

        // 5. `q3_view` damage_active & pitch-independent angle_right.
        assert!(crate::q3_view::damage_active(250.0));
        assert!(!crate::q3_view::damage_active(600.0));
        let r = crate::q3_view::angle_right(60.0, 0.0);
        assert!((r[1] + 1.0).abs() < 1e-5 && r[2].abs() < 1e-5);

        // 6. `q3_local_entities` has 11 number shaders (0..=9 + minus at 10) & `remapShader` is case-insensitive.
        assert_eq!(
            crate::q3_local_entities::LocalEntityMedia::default()
                .number_shaders
                .len(),
            11
        );
        assert_eq!(
            crate::q3_presentation_server_commands::DispatchDecision::decide(&[
                "remapShader".to_string(),
                "a".to_string(),
                "b".to_string()
            ])
            .kind,
            crate::q3_presentation_server_commands::DispatchKind::RemapShaderAlias
        );
    }

    #[test]
    fn trigger_multiple_preserves_fractional_default_wait() {
        struct NullTriggerHost;
        impl TriggerHost for NullTriggerHost {
            fn gravity(&self) -> f64 {
                800.0
            }
            fn rand(&mut self) -> i32 {
                0
            }
            fn set_brush_model(&mut self, _slot: usize, _model: Option<&str>) {}
            fn sound_index(&mut self, _name: &str) -> i32 {
                0
            }
            fn warn(&mut self, _message: &str) {}
            fn crandom(&mut self) -> f64 {
                0.0
            }
            fn remap_shader(&mut self, _old_name: &str, _new_name: &str, _time_seconds: f64) {}
        }

        let mut pool = crate::game_state::EntityPool::new("baseq3", 8);
        pool.entities[0].inuse = true;
        let slot = pool.spawn(0, 100);
        let vars = SpawnVariables::new(vec![]).unwrap();
        let mut host = NullTriggerHost;
        let effect =
            spawn_trigger_multiple(&mut pool, slot, &vars, 100, Vec3::default(), &mut host)
                .expect("spawn_trigger_multiple");
        assert!(
            matches!(effect, TriggerSpawnEffect::Multiple { wait, .. } if (wait - 0.5).abs() < 1e-6)
        );

        // Default wait=0.5s must repeat (500ms nextthink, MULTI_TRIGGER_THINK_ID), NOT self-destruct.
        let outcome =
            multi_trigger(&mut pool, slot, Some(0), 1000, &mut host).expect("multi_trigger");
        match outcome {
            MultiTriggerOutcome::Dispatched {
                nextthink,
                think_id,
                touch_cleared,
                ..
            } => {
                assert_eq!(nextthink, 1500);
                assert_eq!(think_id, MULTI_TRIGGER_THINK_ID);
                assert!(!touch_cleared);
            }
            other => panic!("expected repeating dispatch, got {:?}", other),
        }

        // func_timer with fractional wait=0.5 and random=0.25 preserves both.
        let timer_slot = pool.spawn(0, 100);
        let timer_vars = SpawnVariables::new(vec![
            crate::q3_spawn_handlers::SpawnPair {
                key: "wait".to_string(),
                value: "0.5".to_string(),
            },
            crate::q3_spawn_handlers::SpawnPair {
                key: "random".to_string(),
                value: "0.25".to_string(),
            },
        ])
        .unwrap();
        spawn_func_timer(
            &mut pool,
            timer_slot,
            &timer_vars,
            100,
            Vec3::default(),
            &mut host,
        )
        .expect("spawn_func_timer");
        let next = timer_think_over_pool(&mut pool, timer_slot, 2000, 1.0).expect("timer_think");
        assert_eq!(next, 2750);
    }
}

// ---------------------------------------------------------------------------
// Live layer: `triggerSpawnHandlers` map, `aimAtTarget`, and
// `bindTriggerSaveCallbacks` dispatch (`triggers.ts`). The pool-local
// halves run over `EntityPool`; brush-model/sound-index/shader/warn
// effects go through [`TriggerHost`] (the TS `TriggerHost` minus the
// pool, passed separately). Combat/world remainders (`damage`,
// `teleportPlayer`) are returned as effects for the caller to apply.
// TS `entity.activation` maps to `GameEntity::activator` and
// `entity.s.origin2` maps to `GameEntity::pos2`; brush contents,
// `svFlags` and `eType` have no pool fields and ride in the effects.
// ---------------------------------------------------------------------------

use crate::q3_spawn_handlers::SpawnVariables;
use quake_contracts::math::Vec3;

pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;
pub const ET_PUSH_TRIGGER: i32 = 8;
pub const ET_TELEPORT_TRIGGER: i32 = 9;
pub const SVF_NOCLIENT: i32 = 1;
pub const PM_NORMAL: i32 = 0;
pub const PM_DEAD: i32 = 3;
pub const EV_GENERAL_SOUND: i32 = 45;
pub const DAMAGE_NO_PROTECTION: i32 = 0x8;
pub const JUMPPAD_SOUND: &str = "sound/world/jumppad.wav";
pub const HURT_SOUND: &str = "sound/world/electro.wav";

pub const MULTI_TRIGGER_THINK_ID: &str = "q3.base.game.triggers.multiTrigger.think";
pub const MULTI_TRIGGER_FREE_ID: &str = "q3.base.game.triggers.multiTrigger.free";
pub const TRIGGER_MULTIPLE_TOUCH_ID: &str = "q3.base.game.triggers.spawnTriggerMultiple.touch";
pub const TRIGGER_MULTIPLE_USE_ID: &str = "q3.base.game.triggers.spawnTriggerMultiple.use";
pub const TRIGGER_ALWAYS_THINK_ID: &str = "q3.base.game.triggers.spawnTriggerAlways.think";
pub const TRIGGER_PUSH_TOUCH_ID: &str = "q3.base.game.triggers.spawnTriggerPush.touch";
pub const TRIGGER_PUSH_THINK_ID: &str = "q3.base.game.triggers.spawnTriggerPush.think";
pub const TRIGGER_TELEPORT_TOUCH_ID: &str = "q3.base.game.triggers.spawnTriggerTeleport.touch";
pub const TRIGGER_HURT_TOUCH_ID: &str = "q3.base.game.triggers.spawnTriggerHurt.touch";
pub const TRIGGER_HURT_USE_ID: &str = "q3.base.game.triggers.spawnTriggerHurt.use";
pub const FUNC_TIMER_USE_ID: &str = "q3.base.game.triggers.spawnFuncTimer.use";
pub const FUNC_TIMER_THINK_ID: &str = "q3.base.game.triggers.spawnFuncTimer.think";

/// TS `TriggerHost` (pool and world/combat remainders stay with the
/// caller; see the effect enums below).
pub trait TriggerHost {
    fn gravity(&self) -> f64;
    fn rand(&mut self) -> i32;
    fn crandom(&mut self) -> f64;
    /// `setBrushModel`, including its source-side immediate link.
    fn set_brush_model(&mut self, slot: usize, name: Option<&str>);
    fn sound_index(&mut self, path: &str) -> i32;
    fn remap_shader(&mut self, old_name: &str, new_name: &str, time_seconds: f64);
    fn warn(&mut self, message: &str);
}

/// `gameTime`: host clocks must be signed 32-bit milliseconds.
pub fn game_time(time: i64) -> Result<i32, String> {
    if !(-2_147_483_648..=2_147_483_647).contains(&time) {
        return Err("Trigger host time must be a signed 32-bit millisecond value".to_string());
    }
    Ok(time as i32)
}

/// `sourceFloatToInt` (QVM CVFI indefinite value outside the range).
pub fn source_float_to_int(value: f64) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&value) {
        value.trunc() as i32
    } else {
        -2_147_483_648
    }
}

/// `checkedCrandom`.
pub fn checked_crandom(value: f64) -> Result<f64, String> {
    if !value.is_finite() || !(-1.0..=1.0).contains(&value) {
        return Err("Game crandom() must return a value within [-1, 1]".to_string());
    }
    Ok(f(value))
}

/// `requireOwned`.
pub fn require_owned(pool: &crate::game_state::EntityPool, slot: usize) -> Result<(), String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => Ok(()),
        _ => Err("Trigger entity does not belong to its entity pool or was replaced".to_string()),
    }
}

/// `pickTarget` over slots; draws `rand` only once choices exist.
pub fn pick_target_slot(
    pool: &crate::game_state::EntityPool,
    target_name: Option<&str>,
    host: &mut dyn TriggerHost,
) -> Result<Option<usize>, String> {
    let Some(target_name) = target_name else {
        host.warn("G_PickTarget called with NULL targetname\n");
        return Ok(None);
    };
    let mut choices = Vec::new();
    let mut found: Option<usize> = None;
    while choices.len() < 32 {
        match crate::game_state::find_entity(
            pool,
            found,
            |e| e.targetname.as_deref(),
            Some(target_name),
        ) {
            Some(slot) => {
                found = Some(slot);
                choices.push(slot);
            }
            None => break,
        }
    }
    if choices.is_empty() {
        host.warn(&format!("G_PickTarget: target {target_name} not found\n"));
        return Ok(None);
    }
    let random = host.rand();
    if random < 0 {
        return Err("Game rand must return a nonnegative integer".to_string());
    }
    Ok(Some(choices[(random as usize) % choices.len()]))
}

/// `dispatchTargets` (`useTargets`): shader remap, then the
/// `targetname == entity.target` occupants in slot order. The
/// occupants' `use` invocations chain from the returned slots;
/// a self-target warns and is skipped, as in the source loop.
pub fn dispatch_targets(
    pool: &crate::game_state::EntityPool,
    slot: usize,
    time: i32,
    host: &mut dyn TriggerHost,
) -> Result<Vec<usize>, String> {
    let entity = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => entity,
        _ => {
            return Err(
                "Trigger entity does not belong to its entity pool or was replaced".to_string(),
            )
        }
    };
    if let (Some(old_name), Some(new_name)) =
        (&entity.target_shader_name, &entity.target_shader_new_name)
    {
        let time_seconds = f(f(time as f64) * f(0.001));
        let (old_name, new_name) = (old_name.clone(), new_name.clone());
        host.remap_shader(&old_name, &new_name, time_seconds);
    }
    let Some(target) = entity.target.clone() else {
        return Ok(Vec::new());
    };
    let mut targets = Vec::new();
    let mut found: Option<usize> = None;
    loop {
        let next = crate::game_state::find_entity(
            pool,
            found,
            |e| e.targetname.as_deref(),
            Some(target.as_str()),
        );
        let Some(next) = next else { break };
        found = Some(next);
        if next == slot {
            host.warn("WARNING: Entity used itself.\n");
        } else {
            targets.push(next);
        }
        if targets.len() > pool.entities.len() {
            return Err("useTargets: target cycle".to_string());
        }
    }
    Ok(targets)
}

/// Result of `aimAtTarget`: the entity frees itself when no target
/// resolves or the flight time is zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AimOutcome {
    Freed,
    Velocity(Vec3),
}

/// `aimAtTarget`: gravity-compensated velocity toward a picked
/// target, stored in `pos2` (the `s.origin2` carrier). `origin` is
/// the caller-supplied abs-bounds center, per the source contract.
pub fn aim_at_target(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    origin: Vec3,
    time: i32,
    host: &mut dyn TriggerHost,
) -> Result<AimOutcome, String> {
    let target_name = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => entity.target.clone(),
        _ => {
            return Err(
                "Trigger entity does not belong to its entity pool or was replaced".to_string(),
            )
        }
    };
    let target = pick_target_slot(pool, target_name.as_deref(), host)?;
    let Some(target) = target else {
        pool.free(slot, time as i64);
        return Ok(AimOutcome::Freed);
    };
    let target_origin = pool.entities[target].origin;
    let height = f(target_origin.z as f64 - origin.z as f64);
    let gravity = f(host.gravity());
    let flight = aim_time(height, gravity);
    if flight == 0.0 {
        pool.free(slot, time as i64);
        return Ok(AimOutcome::Freed);
    }
    let offset = quake_core::math::sub3(target_origin, origin);
    let horizontal = Vec3 {
        x: offset.x,
        y: offset.y,
        z: 0.0,
    };
    let distance = f((horizontal.x as f64 * horizontal.x as f64
        + horizontal.y as f64 * horizontal.y as f64)
        .sqrt());
    let direction = if distance == 0.0 {
        horizontal
    } else {
        quake_core::math::scale3(horizontal, f(1.0 / distance) as f32)
    };
    let forward = aim_speed(distance, flight);
    let planar = quake_core::math::scale3(direction, forward as f32);
    let velocity = Vec3 {
        x: planar.x,
        y: planar.y,
        z: aim_rise(flight, gravity) as f32,
    };
    pool.entities[slot].pos2 = velocity;
    Ok(AimOutcome::Velocity(velocity))
}

/// `initTrigger` facts with no pool fields (`r.contents`/`r.svFlags`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerInit {
    pub contents: i32,
    pub sv_flags: i32,
}

/// `initTrigger`: editor angles become `movedir`, then the brush
/// model is set through the host.
pub fn init_trigger(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerInit, String> {
    require_owned(pool, slot)?;
    if angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0 {
        let (direction, _) = crate::game_state::move_direction(angles);
        pool.entities[slot].movedir = direction;
    }
    let model = pool.entities[slot].model.clone();
    host.set_brush_model(slot, model.as_deref());
    Ok(TriggerInit {
        contents: CONTENTS_TRIGGER,
        sv_flags: SVF_NOCLIENT,
    })
}

/// `multiWait` (the `multiTrigger.think` save callback).
pub fn multi_wait(pool: &mut crate::game_state::EntityPool, slot: usize) -> Result<(), String> {
    require_owned(pool, slot)?;
    pool.entities[slot].nextthink = 0;
    Ok(())
}

/// Result of one `multiTrigger` call.
#[derive(Clone, Debug, PartialEq)]
pub enum MultiTriggerOutcome {
    /// `nextthink` was already armed; activation still updated.
    Waiting { nextthink: i32 },
    /// Client team gate (spawnflag 1 red-only, 2 blue-only).
    TeamBlocked,
    Dispatched {
        targets: Vec<usize>,
        nextthink: i32,
        think_id: &'static str,
        /// The `wait <= 0` branch clears `touch` and arms the free.
        touch_cleared: bool,
    },
}

/// `multiTrigger`: activation is stored before the wait gate, a
/// missing activator errors, the team gate applies only to client
/// activators, then targets dispatch and the wait/free arms.
pub fn multi_trigger(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    activator: Option<usize>,
    time: i32,
    host: &mut dyn TriggerHost,
) -> Result<MultiTriggerOutcome, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    pool.entities[slot].activator = activator;
    if pool.entities[slot].nextthink != 0 {
        return Ok(MultiTriggerOutcome::Waiting {
            nextthink: pool.entities[slot].nextthink,
        });
    }
    let Some(activator_slot) = activator else {
        return Err("trigger_multiple requires an activator".to_string());
    };
    if (activator_slot as i32) < pool.max_clients() && activator_slot < pool.clients.len() {
        let team = pool.clients[activator_slot].sess.session_team;
        let spawnflags = pool.entities[slot].spawnflags;
        if (spawnflags & 1) != 0 && team != TEAM_RED {
            return Ok(MultiTriggerOutcome::TeamBlocked);
        }
        if (spawnflags & 2) != 0 && team != TEAM_BLUE {
            return Ok(MultiTriggerOutcome::TeamBlocked);
        }
    }
    let targets = dispatch_targets(pool, slot, time, host)?;
    let (wait, random) = trigger_wait_random(&pool.entities[slot]);
    if wait > 0.0 {
        let crandom = checked_crandom(host.crandom())?;
        let nextthink = source_schedule(time, wait, random, crandom);
        pool.entities[slot].nextthink = nextthink;
        Ok(MultiTriggerOutcome::Dispatched {
            targets,
            nextthink,
            think_id: MULTI_TRIGGER_THINK_ID,
            touch_cleared: false,
        })
    } else {
        let nextthink = time.wrapping_add(FRAMETIME);
        pool.entities[slot].nextthink = nextthink;
        Ok(MultiTriggerOutcome::Dispatched {
            targets,
            nextthink,
            think_id: MULTI_TRIGGER_FREE_ID,
            touch_cleared: true,
        })
    }
}

/// `timerThink`: dispatch to the stored activation, then reschedule
/// with the source float schedule. Returns (targets, nextthink).
pub fn timer_think(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    time: i32,
    host: &mut dyn TriggerHost,
) -> Result<(Vec<usize>, i32), String> {
    require_owned(pool, slot)?;
    let targets = dispatch_targets(pool, slot, time, host)?;
    let (wait, random) = trigger_wait_random(&pool.entities[slot]);
    let crandom = checked_crandom(host.crandom())?;
    let nextthink = source_schedule(time, wait, random, crandom);
    pool.entities[slot].nextthink = nextthink;
    Ok((targets, nextthink))
}

/// One `triggerSpawnHandlers` value (`SpawnHandler`): slot,
/// variables, game time, editor angles (`s.angles`), host.
pub type TriggerSpawnHandler = fn(
    &mut crate::game_state::EntityPool,
    usize,
    &SpawnVariables,
    i32,
    Vec3,
    &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String>;

/// Result of one trigger spawn handler.
#[derive(Clone, Debug, PartialEq)]
pub enum TriggerSpawnEffect {
    Multiple {
        wait: f64,
        random: f64,
        clamped: bool,
        init: TriggerInit,
        touch_id: &'static str,
        use_id: &'static str,
        linked: bool,
    },
    Always {
        nextthink: i32,
        think_id: &'static str,
    },
    Push {
        init: TriggerInit,
        e_type: i32,
        sound: &'static str,
        touch_id: &'static str,
        think_id: &'static str,
        nextthink: i32,
        linked: bool,
    },
    Teleport {
        init: TriggerInit,
        no_client: bool,
        e_type: i32,
        sound: &'static str,
        touch_id: &'static str,
        linked: bool,
    },
    Hurt {
        init: TriggerInit,
        noise_index: i32,
        damage: i32,
        touch_id: &'static str,
        use_id: Option<&'static str>,
        linked: bool,
    },
    Timer {
        wait: f64,
        random: f64,
        clamped: bool,
        use_id: &'static str,
        think_id: &'static str,
        nextthink: i32,
        self_activated: bool,
        sv_flags: i32,
    },
}

/// `spawnTriggerMultiple`.
pub fn spawn_trigger_multiple(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    variables: &SpawnVariables,
    _time: i32,
    angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    let wait = f(variables.float("wait", "0.5").1);
    let (random, clamped) = clamp_random(wait, f(variables.float("random", "0").1));
    if clamped {
        host.warn("trigger_multiple has random >= wait\n");
    }
    set_trigger_wait_random(&mut pool.entities[slot], wait, random);
    let init = init_trigger(pool, slot, angles, host)?;
    pool.link(slot)?;
    Ok(TriggerSpawnEffect::Multiple {
        wait,
        random,
        clamped,
        init,
        touch_id: TRIGGER_MULTIPLE_TOUCH_ID,
        use_id: TRIGGER_MULTIPLE_USE_ID,
        linked: true,
    })
}

/// `spawnTriggerAlways`.
pub fn spawn_trigger_always(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    time: i32,
    _angles: Vec3,
    _host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    let nextthink = time.wrapping_add(ALWAYS_DELAY);
    pool.entities[slot].nextthink = nextthink;
    Ok(TriggerSpawnEffect::Always {
        nextthink,
        think_id: TRIGGER_ALWAYS_THINK_ID,
    })
}

/// `spawnTriggerPush`.
pub fn spawn_trigger_push(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    time: i32,
    angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    let mut init = init_trigger(pool, slot, angles, host)?;
    init.sv_flags &= !SVF_NOCLIENT;
    let _ = host.sound_index(JUMPPAD_SOUND);
    let nextthink = time.wrapping_add(FRAMETIME);
    pool.entities[slot].nextthink = nextthink;
    pool.link(slot)?;
    Ok(TriggerSpawnEffect::Push {
        init,
        e_type: ET_PUSH_TRIGGER,
        sound: JUMPPAD_SOUND,
        touch_id: TRIGGER_PUSH_TOUCH_ID,
        think_id: TRIGGER_PUSH_THINK_ID,
        nextthink,
        linked: true,
    })
}

/// `spawnTriggerTeleport`.
pub fn spawn_trigger_teleport(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    _time: i32,
    angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    let mut init = init_trigger(pool, slot, angles, host)?;
    let no_client = (pool.entities[slot].spawnflags & 1) != 0;
    if no_client {
        init.sv_flags |= SVF_NOCLIENT;
    } else {
        init.sv_flags &= !SVF_NOCLIENT;
    }
    let _ = host.sound_index(JUMPPAD_SOUND);
    pool.link(slot)?;
    Ok(TriggerSpawnEffect::Teleport {
        init,
        no_client,
        e_type: ET_TELEPORT_TRIGGER,
        sound: JUMPPAD_SOUND,
        touch_id: TRIGGER_TELEPORT_TOUCH_ID,
        linked: true,
    })
}

/// `spawnTriggerHurt`.
pub fn spawn_trigger_hurt(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    _variables: &SpawnVariables,
    _time: i32,
    angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    let init = init_trigger(pool, slot, angles, host)?;
    let noise_index = host.sound_index(HURT_SOUND);
    pool.entities[slot].noise_index = noise_index;
    let damage = hurt_damage(pool.entities[slot].damage);
    pool.entities[slot].damage = damage;
    let spawnflags = pool.entities[slot].spawnflags;
    let use_id = if (spawnflags & 2) != 0 {
        Some(TRIGGER_HURT_USE_ID)
    } else {
        None
    };
    let linked = (spawnflags & 1) == 0;
    if linked {
        pool.link(slot)?;
    }
    Ok(TriggerSpawnEffect::Hurt {
        init,
        noise_index,
        damage,
        touch_id: TRIGGER_HURT_TOUCH_ID,
        use_id,
        linked,
    })
}

/// `spawnFuncTimer`.
pub fn spawn_func_timer(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    variables: &SpawnVariables,
    time: i32,
    _angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    let _ = bind_trigger_save_callbacks();
    require_owned(pool, slot)?;
    let wait = f(variables.float("wait", "1").1);
    let mut random = f(variables.float("random", "1").1);
    // Source clamp without the multiple-trigger `wait >= 0` guard.
    let clamped = random >= wait;
    if clamped {
        random = f(wait - 0.1);
        let origin = pool.entities[slot].origin;
        host.warn(&format!(
            "func_timer at ({} {} {}) has random >= wait\n",
            source_float_to_int(origin.x as f64),
            source_float_to_int(origin.y as f64),
            source_float_to_int(origin.z as f64)
        ));
    }
    set_trigger_wait_random(&mut pool.entities[slot], wait, random);
    let self_activated = (pool.entities[slot].spawnflags & 1) != 0;
    let nextthink = if self_activated {
        let nextthink = time.wrapping_add(FRAMETIME);
        pool.entities[slot].nextthink = nextthink;
        pool.entities[slot].activator = Some(slot);
        nextthink
    } else {
        pool.entities[slot].nextthink
    };
    Ok(TriggerSpawnEffect::Timer {
        wait,
        random,
        clamped,
        use_id: FUNC_TIMER_USE_ID,
        think_id: FUNC_TIMER_THINK_ID,
        nextthink,
        self_activated,
        sv_flags: SVF_NOCLIENT,
    })
}

/// `triggerSpawnHandlers` classnames in registration order: every
/// concrete g_trigger.c entity except target_push.
pub fn trigger_spawn_classnames() -> &'static [&'static str] {
    &[
        "trigger_multiple",
        "trigger_always",
        "trigger_push",
        "trigger_teleport",
        "trigger_hurt",
        "func_timer",
    ]
}

/// `triggerSpawnHandlers(host)` map: binds the save callbacks, then
/// returns the classname handlers in source order.
pub fn trigger_spawn_handlers() -> Vec<(&'static str, TriggerSpawnHandler)> {
    let _ = bind_trigger_save_callbacks();
    vec![
        (
            "trigger_multiple",
            spawn_trigger_multiple as TriggerSpawnHandler,
        ),
        (
            "trigger_always",
            spawn_trigger_always as TriggerSpawnHandler,
        ),
        ("trigger_push", spawn_trigger_push as TriggerSpawnHandler),
        (
            "trigger_teleport",
            spawn_trigger_teleport as TriggerSpawnHandler,
        ),
        ("trigger_hurt", spawn_trigger_hurt as TriggerSpawnHandler),
        ("func_timer", spawn_func_timer as TriggerSpawnHandler),
    ]
}

/// Whether `classname` has a trigger spawn handler.
pub fn trigger_kind_known(classname: &str) -> bool {
    trigger_spawn_classnames().contains(&classname)
}

/// Dispatch one classname through the `triggerSpawnHandlers` map.
pub fn spawn_trigger(
    pool: &mut crate::game_state::EntityPool,
    classname: &str,
    slot: usize,
    variables: &SpawnVariables,
    time: i32,
    angles: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerSpawnEffect, String> {
    for (name, handler) in trigger_spawn_handlers() {
        if name == classname {
            return handler(pool, slot, variables, time, angles, host);
        }
    }
    Err(format!("Unknown trigger handler: {classname}"))
}

/// `bindTriggerSaveCallbacks`: the interned think/touch/use
/// identities, in source intern order. Bodies run through
/// [`dispatch_trigger_callback`].
pub fn bind_trigger_save_callbacks() -> &'static [&'static str] {
    &[
        MULTI_TRIGGER_THINK_ID,
        MULTI_TRIGGER_FREE_ID,
        TRIGGER_MULTIPLE_TOUCH_ID,
        TRIGGER_MULTIPLE_USE_ID,
        TRIGGER_ALWAYS_THINK_ID,
        TRIGGER_PUSH_TOUCH_ID,
        TRIGGER_PUSH_THINK_ID,
        TRIGGER_TELEPORT_TOUCH_ID,
        TRIGGER_HURT_TOUCH_ID,
        TRIGGER_HURT_USE_ID,
        FUNC_TIMER_USE_ID,
        FUNC_TIMER_THINK_ID,
    ]
}

/// Save-callback family (`think`/`touch`/`use`) for one bound id.
pub fn trigger_callback_family(id: &str) -> Option<&'static str> {
    match id {
        MULTI_TRIGGER_THINK_ID
        | MULTI_TRIGGER_FREE_ID
        | TRIGGER_ALWAYS_THINK_ID
        | TRIGGER_PUSH_THINK_ID
        | FUNC_TIMER_THINK_ID => Some("think"),
        TRIGGER_MULTIPLE_TOUCH_ID
        | TRIGGER_PUSH_TOUCH_ID
        | TRIGGER_TELEPORT_TOUCH_ID
        | TRIGGER_HURT_TOUCH_ID => Some("touch"),
        TRIGGER_MULTIPLE_USE_ID | TRIGGER_HURT_USE_ID | FUNC_TIMER_USE_ID => Some("use"),
        _ => None,
    }
}

/// Result of one bound save-callback dispatch.
#[derive(Clone, Debug, PartialEq)]
pub enum TriggerCallbackEffect {
    /// `multiWait`: schedule cleared.
    WaitCleared,
    /// `multiTrigger.free`: slot freed.
    Freed,
    /// A source gate returned without effect.
    Ignored,
    Multi(MultiTriggerOutcome),
    AlwaysFired {
        targets: Vec<usize>,
        freed: bool,
    },
    /// Jump-pad velocity applied to the client player state.
    JumpPad {
        client: usize,
        applied: bool,
    },
    Aimed(AimOutcome),
    /// `teleportPlayer` remainder (world/combat host-bound).
    Teleport {
        player: usize,
        destination: usize,
        origin: Vec3,
    },
    /// `damage` remainder (combat host-bound).
    Hurt {
        target: usize,
        damage: i32,
        flags: i32,
        method_of_death: i32,
        sound_entity: Option<usize>,
        next_timestamp: i32,
    },
    LinkToggled {
        linked: bool,
    },
    TimerStopped,
    TimerFired {
        targets: Vec<usize>,
        nextthink: i32,
    },
}

fn is_client_slot(pool: &crate::game_state::EntityPool, slot: usize) -> bool {
    (slot as i32) < pool.max_clients() && slot < pool.clients.len()
}

/// Dispatch one `bindTriggerSaveCallbacks` identity by id.
/// `absmin`/`absmax` feed the push-think aim center; unknown ids
/// fail with the save-callback resolve error.
pub fn dispatch_trigger_callback(
    pool: &mut crate::game_state::EntityPool,
    id: &str,
    slot: usize,
    other: Option<usize>,
    activator: Option<usize>,
    time: i32,
    map_start_time: i32,
    absmin: Vec3,
    absmax: Vec3,
    host: &mut dyn TriggerHost,
) -> Result<TriggerCallbackEffect, String> {
    match id {
        MULTI_TRIGGER_THINK_ID => {
            multi_wait(pool, slot)?;
            Ok(TriggerCallbackEffect::WaitCleared)
        }
        MULTI_TRIGGER_FREE_ID => {
            require_owned(pool, slot)?;
            pool.free(slot, time as i64);
            Ok(TriggerCallbackEffect::Freed)
        }
        TRIGGER_MULTIPLE_TOUCH_ID => match other {
            Some(other_slot) if is_client_slot(pool, other_slot) => {
                Ok(TriggerCallbackEffect::Multi(multi_trigger(
                    pool,
                    slot,
                    Some(other_slot),
                    time,
                    host,
                )?))
            }
            _ => Ok(TriggerCallbackEffect::Ignored),
        },
        TRIGGER_MULTIPLE_USE_ID => Ok(TriggerCallbackEffect::Multi(multi_trigger(
            pool, slot, activator, time, host,
        )?)),
        TRIGGER_ALWAYS_THINK_ID => {
            require_owned(pool, slot)?;
            let targets = dispatch_targets(pool, slot, time, host)?;
            pool.free(slot, time as i64);
            Ok(TriggerCallbackEffect::AlwaysFired {
                targets,
                freed: !pool.entities[slot].inuse,
            })
        }
        TRIGGER_PUSH_TOUCH_ID => {
            let Some(other_slot) = other.filter(|s| is_client_slot(pool, *s)) else {
                return Ok(TriggerCallbackEffect::Ignored);
            };
            require_owned(pool, slot)?;
            let pad = crate::JumpPadEntity {
                number: pool.entities[slot].number,
                origin2: pool.entities[slot].pos2,
            };
            let applied = {
                let ps = &pool.clients[other_slot].ps;
                ps.pm_type == PM_NORMAL && (ps.powerups.len() <= 6 || ps.powerups.get(6) == 0)
            };
            crate::touch_jump_pad(&mut pool.clients[other_slot].ps, &pad);
            Ok(TriggerCallbackEffect::JumpPad {
                client: other_slot,
                applied,
            })
        }
        TRIGGER_PUSH_THINK_ID => {
            let center = quake_core::math::scale3(quake_core::math::add3(absmin, absmax), 0.5);
            Ok(TriggerCallbackEffect::Aimed(aim_at_target(
                pool, slot, center, time, host,
            )?))
        }
        TRIGGER_TELEPORT_TOUCH_ID => {
            let Some(other_slot) = other else {
                return Ok(TriggerCallbackEffect::Ignored);
            };
            if pool.get(other_slot as i32).is_none_or(|e| !e.inuse)
                || !is_client_slot(pool, other_slot)
            {
                return Ok(TriggerCallbackEffect::Ignored);
            }
            require_owned(pool, slot)?;
            let (pm_type, team) = {
                let client = &pool.clients[other_slot];
                (client.ps.pm_type, client.sess.session_team)
            };
            if pm_type == PM_DEAD {
                return Ok(TriggerCallbackEffect::Ignored);
            }
            if (pool.entities[slot].spawnflags & 1) != 0 && team != TEAM_SPECTATOR {
                return Ok(TriggerCallbackEffect::Ignored);
            }
            let target_name = pool.entities[slot].target.clone();
            let destination = pick_target_slot(pool, target_name.as_deref(), host)?;
            match destination {
                None => {
                    host.warn("Couldn't find teleporter destination\n");
                    Ok(TriggerCallbackEffect::Ignored)
                }
                Some(destination) => Ok(TriggerCallbackEffect::Teleport {
                    player: other_slot,
                    destination,
                    origin: pool.entities[destination].origin,
                }),
            }
        }
        TRIGGER_HURT_TOUCH_ID => {
            let Some(other_slot) = other else {
                return Ok(TriggerCallbackEffect::Ignored);
            };
            require_owned(pool, slot)?;
            let (damageable, other_origin) = match pool.get(other_slot as i32) {
                Some(entity) if entity.inuse => (entity.takedamage, entity.origin),
                _ => return Ok(TriggerCallbackEffect::Ignored),
            };
            let (spawnflags, timestamp, damage, noise_index) = {
                let entity = &pool.entities[slot];
                (
                    entity.spawnflags,
                    entity.timestamp,
                    entity.damage,
                    entity.noise_index,
                )
            };
            if !damageable || timestamp > time {
                return Ok(TriggerCallbackEffect::Ignored);
            }
            let next_timestamp = time.wrapping_add(if (spawnflags & 16) != 0 {
                1000
            } else {
                FRAMETIME
            });
            pool.entities[slot].timestamp = next_timestamp;
            let sound_entity = if (spawnflags & 4) == 0 {
                let temp =
                    pool.temp_entity(map_start_time, time as i64, other_origin, EV_GENERAL_SOUND);
                pool.entities[temp].event_parm = noise_index;
                Some(temp)
            } else {
                None
            };
            Ok(TriggerCallbackEffect::Hurt {
                target: other_slot,
                damage,
                flags: if (spawnflags & 8) != 0 {
                    DAMAGE_NO_PROTECTION
                } else {
                    0
                },
                method_of_death: MOD_TRIGGER_HURT,
                sound_entity,
                next_timestamp,
            })
        }
        TRIGGER_HURT_USE_ID => {
            require_owned(pool, slot)?;
            if pool.is_linked(slot) {
                pool.unlink(slot)?;
            } else {
                pool.link(slot)?;
            }
            Ok(TriggerCallbackEffect::LinkToggled {
                linked: pool.is_linked(slot),
            })
        }
        FUNC_TIMER_USE_ID => {
            require_owned(pool, slot)?;
            pool.entities[slot].activator = activator;
            if pool.entities[slot].nextthink != 0 {
                pool.entities[slot].nextthink = 0;
                Ok(TriggerCallbackEffect::TimerStopped)
            } else {
                let (targets, nextthink) = timer_think(pool, slot, time, host)?;
                Ok(TriggerCallbackEffect::TimerFired { targets, nextthink })
            }
        }
        FUNC_TIMER_THINK_ID => {
            let (targets, nextthink) = timer_think(pool, slot, time, host)?;
            Ok(TriggerCallbackEffect::TimerFired { targets, nextthink })
        }
        unknown => Err(format!("Unknown native Q3 callback {unknown}")),
    }
}
