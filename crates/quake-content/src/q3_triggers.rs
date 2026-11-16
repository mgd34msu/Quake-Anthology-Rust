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
    let activator = activator_slot.ok_or_else(|| "trigger_multiple requires an activator".to_string())?;
    if activator >= pool.entities.len() || !(activator as i32) < pool.max_clients() {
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
    let nextthink = if entity.wait > 0 {
        source_schedule(time, entity.wait as f64, entity.random as f64, crandom)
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
    let nextthink = source_schedule(time, entity.wait as f64, entity.random as f64, crandom);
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
    let interval = if (trigger.spawnflags & 16) != 0 { 1000 } else { FRAMETIME };
    pool.entities[trigger_slot].timestamp = time.wrapping_add(interval);
    Ok(Some(hurt_damage(trigger.damage)))
}

#[cfg(test)]
mod q3_triggers_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(FRAMETIME, 100);
        assert_eq!(CONTENTS_TRIGGER, 0x40000000);
        assert_eq!(MOD_TRIGGER_HURT, 22);
        assert_eq!(ALWAYS_DELAY, 300);
        assert_eq!(HURT_DAMAGE, 5);
        assert_eq!(MULTIPLE_WAIT, 0.5);
    }

    #[test]
    fn schedules() {
        assert_eq!(float_schedule(1000, 1.5), 2500);
        assert_eq!(source_schedule(1000, 0.5, 0.0, 0.0), 1500);
        assert_eq!(source_schedule(1000, 0.5, 1.0, 0.5), 2000);
        assert_eq!(source_schedule(1000, 0.5, 1.0, -0.5), 1000);
        let time = aim_time(200.0, 800.0);
        assert!((time - (0.5f64).sqrt()).abs() < 1e-6);
        assert_eq!(aim_speed(900.0, 1.0), 900.0);
        assert_eq!(aim_rise(1.0, 800.0), 800.0);
        assert_eq!(clamp_random(0.5, 0.6), (f(0.4), true));
        assert_eq!(clamp_random(0.5, 0.3), (0.3, false));
        assert_eq!(hurt_damage(0), 5);
        assert_eq!(hurt_damage(10), 10);
    }
}
