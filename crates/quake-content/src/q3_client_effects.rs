// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client effects kernels. Pure core of
//! `src/content/q3/team-arena/client-effects.ts` (g_active.c): damage
//! feedback, water/air timers, ammo regeneration rules, regen/decay,
//! predictable-event publication, and the frame-end pipeline.

pub const CONTENTS_LAVA: i32 = 8;
pub const CONTENTS_SLIME: i32 = 16;
pub const EF_TICKING: i32 = 2;
pub const EF_CONNECTION: i32 = 0x2000;
pub const EF_PLAYER_EVENT: i32 = 0x10;
pub const CHAN_VOICE: i32 = 3;
pub const DAMAGE_FEEDBACK_CAP: i32 = 255;
pub const PAIN_DEBOUNCE: i32 = 700;
pub const AIR_OUT_TIME: i32 = 12000;
pub const AIR_OUT_SUIT: i32 = 10000;
pub const AIR_OUT_PULSE: i32 = 1000;
pub const DROWN_DAMAGE_CAP: i32 = 15;
pub const DROWN_DAMAGE_STEP: i32 = 2;
pub const DROWN_DEBOUNCE: i32 = 200;
pub const LAVA_DAMAGE: i32 = 30;
pub const SLIME_DAMAGE: i32 = 10;
pub const CONNECTION_TIMEOUT: i32 = 1000;
pub const REGEN_RATE: i32 = 15;
pub const REGEN_SLOW_RATE: i32 = 5;
pub const REGEN_CAP_FACTOR: f64 = 1.1;
pub const SPEED_SCOUT: f64 = 1.5;
pub const SPEED_HASTE: f64 = 1.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmmoRule {
    pub weapon: i32,
    pub max: i32,
    pub increment: i32,
    pub time: i32,
}

/// Original ammo-regeneration rules (weapon, max, increment, time ms).
pub const AMMO_REGEN_RULES: &[AmmoRule] = &[
    AmmoRule {
        weapon: 2,
        max: 50,
        increment: 4,
        time: 1000,
    },
    AmmoRule {
        weapon: 3,
        max: 10,
        increment: 1,
        time: 1500,
    },
    AmmoRule {
        weapon: 4,
        max: 10,
        increment: 1,
        time: 2000,
    },
    AmmoRule {
        weapon: 5,
        max: 10,
        increment: 1,
        time: 1750,
    },
    AmmoRule {
        weapon: 6,
        max: 50,
        increment: 5,
        time: 1500,
    },
    AmmoRule {
        weapon: 7,
        max: 10,
        increment: 1,
        time: 1750,
    },
    AmmoRule {
        weapon: 8,
        max: 50,
        increment: 5,
        time: 1500,
    },
    AmmoRule {
        weapon: 9,
        max: 10,
        increment: 1,
        time: 4000,
    },
    AmmoRule {
        weapon: 11,
        max: 10,
        increment: 1,
        time: 1250,
    },
    AmmoRule {
        weapon: 12,
        max: 5,
        increment: 1,
        time: 2000,
    },
    AmmoRule {
        weapon: 13,
        max: 100,
        increment: 5,
        time: 1000,
    },
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Damage feedback count: blood + armor capped at 255.
pub fn damage_feedback(blood: f64, armor: f64) -> i32 {
    let count = f(blood + armor) as i32;
    count.min(DAMAGE_FEEDBACK_CAP)
}

/// Damage direction byte from an angle: trunc((angle / 360) * 256).
pub fn damage_byte(angle_degrees: f64) -> i32 {
    f(f(angle_degrees / 360.0) * 256.0) as i32
}

/// Drown ramp: min(15, damage + 2).
pub fn drown_damage(damage: i32) -> i32 {
    (damage + DROWN_DAMAGE_STEP).min(DROWN_DAMAGE_CAP)
}

/// Hazard damage per water level (lava 30, slime 10).
pub fn hazard_damage(lava: bool, waterlevel: i32) -> i32 {
    if lava {
        LAVA_DAMAGE * waterlevel
    } else {
        SLIME_DAMAGE * waterlevel
    }
}

/// Ammo rule lookup by weapon.
pub fn ammo_rule(weapon: i32) -> Option<AmmoRule> {
    AMMO_REGEN_RULES
        .iter()
        .find(|rule| rule.weapon == weapon)
        .copied()
}

/// One ammo-regen step: full ammo resets the timer, otherwise accumulate
/// msec and grant increments per whole rule period.
pub fn step_ammo_regen(
    rule: &AmmoRule,
    count: i32,
    milliseconds: i32,
    msec: i32,
) -> (i32, Option<i32>) {
    let mut elapsed = milliseconds.wrapping_add(msec);
    if count >= rule.max {
        elapsed = 0;
    }
    if elapsed < rule.time {
        return (elapsed, None);
    }
    while elapsed >= rule.time {
        elapsed -= rule.time;
    }
    (elapsed, Some((count + rule.increment).min(rule.max)))
}

/// Regen cap: max health scaled by 1.1 (float32 chained).
pub fn regen_cap(max_health: i32) -> i32 {
    f(f(max_health as f64) * f(REGEN_CAP_FACTOR)) as i32
}

/// Speed multiplier: scout 1.5 wins, then haste 1.3, else 1.
pub fn speed_multiplier(scout: bool, haste: bool) -> f64 {
    if scout {
        SPEED_SCOUT
    } else if haste {
        SPEED_HASTE
    } else {
        1.0
    }
}

/// Predictable-event code for a pending sequence:
/// `events[seq & 1] | ((seq & 3) << 8)`. `None` when no event is pending
/// (`entity_event_sequence >= event_sequence`).
pub fn predictable_event_code(
    event_sequence: i32,
    entity_event_sequence: i32,
    events: [i32; 2],
) -> Option<i32> {
    if entity_event_sequence >= event_sequence {
        return None;
    }
    let slot = (entity_event_sequence & 1) as usize;
    Some(events[slot] | ((entity_event_sequence & 3) << 8))
}

/// `Q3MappedAmmoTimer` from `src/content/q3/team-arena/client-effects.ts`.
/// `rule` is readonly, `current()` is a live predicate, and `count` /
/// `elapsedMilliseconds` are mutable. (Distinct from the mapped-inventory
/// `Q3MappedAmmoTimer` in `crates/quake-app/src/q3_ammo_regen.rs`, which
/// carries item/source fields and no `current()`/`count`.)
pub trait Q3MappedAmmoTimer {
    fn rule(&self) -> AmmoRule;
    fn current(&self) -> bool;
    fn count(&self) -> i32;
    fn set_count(&mut self, count: i32);
    fn elapsed_milliseconds(&self) -> i32;
    fn set_elapsed_milliseconds(&mut self, milliseconds: i32);
}

/// `ClientTimerOwnership` from `src/content/q3/team-arena/client-effects.ts`.
/// `ordinaryDecay` gates health/armor decay; `ammo` is `null` (native
/// rules) or mapped timers stepped in order.
pub struct ClientTimerOwnership {
    pub ordinary_decay: bool,
    pub ammo: Option<Vec<Box<dyn Q3MappedAmmoTimer>>>,
}

impl ClientTimerOwnership {
    /// `nativeTimers` (`{ ordinaryDecay: true, ammo: null }`).
    pub fn native() -> Self {
        Self {
            ordinary_decay: true,
            ammo: None,
        }
    }

    pub fn with_mapped(timers: Vec<Box<dyn Q3MappedAmmoTimer>>, ordinary_decay: bool) -> Self {
        Self {
            ordinary_decay,
            ammo: Some(timers),
        }
    }
}

// --- Live layer: ClientEffectsContext ---
// Port of `ClientEffectsContext` + `clientEndFrame` in
// `src/content/q3/team-arena/client-effects.ts` (g_active.c): damage
// feedback, world effects, per-second regen/decay timers, ammo regen,
// powerup expiry, and the frame-end pipeline.

use std::collections::HashMap;

/// Client-side effect state (game client + ps mirrors).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientEffectState {
    pub pm_type: i32,
    pub health: i32,
    pub max_health: i32,
    pub armor: i32,
    pub damage_blood: f64,
    pub damage_armor: f64,
    pub damage_knockback: i32,
    pub damage_from_world: bool,
    pub damage_from: [f64; 3],
    pub damage_pitch: i32,
    pub damage_yaw: i32,
    pub damage_event: i32,
    pub damage_count: i32,
    pub pain_debounce: i32,
    pub damage: i32,
    pub waterlevel: i32,
    pub watertype: i32,
    pub noclip: bool,
    pub air_out: i32,
    pub eflags: i32,
    pub last_cmd_time: i32,
    pub time_residual: i32,
    pub ammo: HashMap<i32, i32>,
    pub ammo_times: HashMap<i32, i32>,
    pub powerups: Vec<i32>,
    pub loop_sound: i32,
    pub session_team: i32,
    /// Predictable-event ring mirrors (`ps.eventSequence`,
    /// `ps.entityEventSequence`, `ps.events[2]`, `ps.externalEvent`).
    pub event_sequence: i32,
    pub entity_event_sequence: i32,
    pub events: [i32; 2],
    pub external_event: i32,
    /// `ps.clientNum`: target of the published predictable-event entity
    /// (`otherEntityNum` / `singleClient`).
    pub client_num: i32,
    /// `ps.commandTime`: ExtraPolate snapshot time.
    pub command_time: i32,
}

impl Default for ClientEffectState {
    fn default() -> Self {
        Self {
            pm_type: 0,
            health: 100,
            max_health: 100,
            armor: 0,
            damage_blood: 0.0,
            damage_armor: 0.0,
            damage_knockback: 0,
            damage_from_world: false,
            damage_from: [0.0, 0.0, 0.0],
            damage_pitch: 0,
            damage_yaw: 0,
            damage_event: 0,
            damage_count: 0,
            pain_debounce: 0,
            damage: 0,
            waterlevel: 0,
            watertype: 0,
            noclip: false,
            air_out: 0,
            eflags: 0,
            last_cmd_time: 0,
            time_residual: 0,
            ammo: HashMap::new(),
            ammo_times: HashMap::new(),
            powerups: vec![0; 16],
            loop_sound: 0,
            session_team: 0,
            event_sequence: 0,
            entity_event_sequence: 0,
            events: [0; 2],
            external_event: 0,
            client_num: 0,
            command_time: 0,
        }
    }
}

/// `ClientEffectsContext` seam.
pub trait ClientEffectsHost {
    fn time(&self) -> i32;
    fn intermission_time(&self) -> i32;
    fn smooth_clients(&self) -> bool;
    fn fry_sound(&self) -> i32;
    fn random_int(&mut self) -> i32;
    fn sound_index(&mut self, path: &str) -> i32;
    fn sound(&mut self, channel: i32, sound_index: i32);
    fn add_event(&mut self, event: i32, parameter: i32);
    fn damage(&mut self, amount: i32, means: i32);
    fn spectator_end_frame(&mut self);
    fn has_battlesuit(&self) -> bool;
    fn has_regen(&self) -> bool;
    fn has_guard(&self) -> bool;
    fn has_scout(&self) -> bool;
    fn has_doubler(&self) -> bool;
    fn has_ammoregen(&self) -> bool;
    fn invulnerable(&self) -> bool;
    fn godmode(&self) -> bool;
    fn ticking(&self) -> bool;
    /// `playerStateToEntityState` / `playerStateToEntityStateExtraPolate`
    /// conversion of the client `ps` into the primary entity state
    /// (sibling `q3_snapshot_state.rs`): `extrapolate` selects the ExtraPolate
    /// arm (`command_time` = `ps.commandTime`); the dispatcher already
    /// advanced the predictable-event ring for the snapshot consumption, so
    /// the host must materialise snapshots without advancing
    /// `entity_event_sequence`. No-op default keeps hosts that resolve the
    /// snapshot elsewhere compiling.
    fn snapshot_entity_state(&mut self, extrapolate: bool, command_time: i32) {
        let _ = (extrapolate, command_time);
    }
    /// `entities.tempEntity(ps.origin, event)` + snapshot stamping for
    /// `sendPendingPredictableEvents`: `eType = ET_EVENTS + event` (13),
    /// `eFlags |= EF_PLAYER_EVENT` (0x10), `otherEntityNum = client_num`,
    /// `svFlags |= NOTSINGLECLIENT` (2048), `singleClient = client_num`.
    /// No-op default keeps hosts that publish the entity elsewhere compiling.
    fn spawn_predictable_event(&mut self, event: i32, client_num: i32) {
        let _ = (event, client_num);
    }
}

/// `ClientEffectsContext` live dispatcher.
pub struct ClientEffectsContext {
    pub missionpack: bool,
}

impl ClientEffectsContext {
    pub fn new(missionpack: bool) -> Self {
        Self { missionpack }
    }

    /// `damageFeedback` — dead check, direction bytes, pain edge.
    pub fn damage_feedback<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
    ) {
        if state.pm_type == 3 {
            // PM_DEAD
            return;
        }
        let count = damage_feedback(state.damage_blood, state.damage_armor);
        if count == 0 {
            return;
        }
        if state.damage_from_world {
            state.damage_pitch = 255;
            state.damage_yaw = 255;
            state.damage_from_world = false;
        } else {
            let angles = vector_to_angles(state.damage_from);
            state.damage_pitch = damage_byte(angles[0]);
            state.damage_yaw = damage_byte(angles[1]);
        }
        let time = host.time();
        if time > state.pain_debounce && !host.godmode() {
            state.pain_debounce = time.wrapping_add(PAIN_DEBOUNCE);
            host.add_event(56, state.health); // EV_PAIN
            state.damage_event = state.damage_event.wrapping_add(1);
        }
        state.damage_count = count;
        state.damage_blood = 0.0;
        state.damage_armor = 0.0;
        state.damage_knockback = 0;
    }

    /// `worldEffects` — noclip air refresh, drown ramp, hazard ticks.
    pub fn world_effects<H: ClientEffectsHost>(&self, host: &mut H, state: &mut ClientEffectState) {
        let time = host.time();
        if state.noclip {
            state.air_out = time.wrapping_add(AIR_OUT_TIME);
            return;
        }
        let suit = host.has_battlesuit();
        if state.waterlevel == 3 {
            if suit {
                state.air_out = time.wrapping_add(AIR_OUT_SUIT);
            }
            if state.air_out < time {
                state.air_out = state.air_out.wrapping_add(AIR_OUT_PULSE);
                if state.health > 0 {
                    state.damage = drown_damage(state.damage);
                    let damage = state.damage;
                    let path = if state.health <= damage {
                        "*drown.wav"
                    } else if (host.random_int() & 1) != 0 {
                        "sound/player/gurp1.wav"
                    } else {
                        "sound/player/gurp2.wav"
                    };
                    let index = host.sound_index(path);
                    host.sound(CHAN_VOICE, index);
                    state.pain_debounce = time.wrapping_add(DROWN_DEBOUNCE);
                    host.damage(damage, 14); // MOD_DROWN
                }
            }
        } else {
            state.air_out = time.wrapping_add(AIR_OUT_TIME);
            state.damage = 2;
        }
        let hazard = state.watertype & (CONTENTS_LAVA | CONTENTS_SLIME);
        if state.waterlevel != 0 && hazard != 0 && state.health > 0 && state.pain_debounce <= time {
            if suit {
                host.add_event(62, 0); // EV_POWERUP_BATTLESUIT
            } else {
                if (state.watertype & CONTENTS_LAVA) != 0 {
                    host.damage(LAVA_DAMAGE * state.waterlevel, 16); // MOD_LAVA
                }
                if (state.watertype & CONTENTS_SLIME) != 0 {
                    host.damage(SLIME_DAMAGE * state.waterlevel, 15); // MOD_SLIME
                }
            }
        }
    }

    /// `setClientSound` — loop sound precedence.
    pub fn set_client_sound<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
    ) {
        state.loop_sound = if self.missionpack && host.ticking() {
            host.sound_index("sound/weapons/proxmine/wstbtick.wav")
        } else if state.waterlevel != 0 && (state.watertype & (CONTENTS_LAVA | CONTENTS_SLIME)) != 0
        {
            host.fry_sound()
        } else {
            0
        };
    }

    /// `clientTimerActions` — per-second regen/decay + ammo regen.
    pub fn timer_actions<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
        msec: i32,
        ordinary_decay: bool,
    ) {
        state.time_residual = state.time_residual.wrapping_add(msec);
        while state.time_residual >= 1000 {
            state.time_residual = state.time_residual.wrapping_sub(1000);
            let maximum = state.max_health;
            let max_health = if self.missionpack && host.has_guard() {
                maximum / 2
            } else if host.has_regen() {
                maximum
            } else {
                0
            };
            if (!self.missionpack && host.has_regen()) || max_health != 0 {
                if state.health < max_health {
                    state.health = state.health.wrapping_add(REGEN_RATE);
                    let cap = regen_cap(max_health);
                    if f(state.health as f64) > f(cap as f64) {
                        state.health = cap;
                    }
                    host.add_event(63, 0); // EV_POWERUP_REGEN
                } else if state.health < max_health * 2 {
                    state.health = state.health.wrapping_add(REGEN_SLOW_RATE);
                    if state.health > max_health * 2 {
                        state.health = max_health * 2;
                    }
                    host.add_event(63, 0);
                }
            } else if ordinary_decay && state.health > maximum {
                state.health = state.health.wrapping_sub(1);
            }
            if ordinary_decay && state.armor > maximum {
                state.armor = state.armor.wrapping_sub(1);
            }
        }
        if self.missionpack && host.has_ammoregen() {
            for rule in AMMO_REGEN_RULES {
                let count = state.ammo.get(&rule.weapon).copied().unwrap_or(0);
                let elapsed = state.ammo_times.get(&rule.weapon).copied().unwrap_or(0);
                let (next_elapsed, next_count) = step_ammo_regen(rule, count, elapsed, msec);
                if let Some(next) = next_count {
                    state.ammo.insert(rule.weapon, next);
                }
                state.ammo_times.insert(rule.weapon, next_elapsed);
            }
        }
    }

    /// `clientTimerActions` — full port with `ClientTimerOwnership`.
    /// Per-second regen/decay is gated by `ownership.ordinary_decay`;
    /// ammo regen uses native rules when `ownership.ammo` is `None`,
    /// else mapped timers in order with TS double-`current()` semantics:
    /// break before stepping when non-current, and only store the new
    /// elapsed when still current after stepping.
    pub fn timer_actions_with_ownership<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
        msec: i32,
        ownership: &mut ClientTimerOwnership,
    ) {
        let ordinary_decay = ownership.ordinary_decay;
        state.time_residual = state.time_residual.wrapping_add(msec);
        while state.time_residual >= 1000 {
            state.time_residual = state.time_residual.wrapping_sub(1000);
            let maximum = state.max_health;
            let max_health = if self.missionpack && host.has_guard() {
                maximum / 2
            } else if host.has_regen() {
                maximum
            } else {
                0
            };
            if (!self.missionpack && host.has_regen()) || max_health != 0 {
                if state.health < max_health {
                    state.health = state.health.wrapping_add(REGEN_RATE);
                    let cap = regen_cap(max_health);
                    if f(state.health as f64) > f(cap as f64) {
                        state.health = cap;
                    }
                    host.add_event(63, 0); // EV_POWERUP_REGEN
                } else if state.health < max_health * 2 {
                    state.health = state.health.wrapping_add(REGEN_SLOW_RATE);
                    if state.health > max_health * 2 {
                        state.health = max_health * 2;
                    }
                    host.add_event(63, 0);
                }
            } else if ordinary_decay && state.health > maximum {
                state.health = state.health.wrapping_sub(1);
            }
            if ordinary_decay && state.armor > maximum {
                state.armor = state.armor.wrapping_sub(1);
            }
        }
        if self.missionpack && host.has_ammoregen() {
            match &mut ownership.ammo {
                None => {
                    for rule in AMMO_REGEN_RULES {
                        let count = state.ammo.get(&rule.weapon).copied().unwrap_or(0);
                        let elapsed = state.ammo_times.get(&rule.weapon).copied().unwrap_or(0);
                        let (next_elapsed, next_count) =
                            step_ammo_regen(rule, count, elapsed, msec);
                        if let Some(next) = next_count {
                            state.ammo.insert(rule.weapon, next);
                        }
                        state.ammo_times.insert(rule.weapon, next_elapsed);
                    }
                }
                Some(timers) => {
                    for timer in timers.iter_mut() {
                        if !timer.current() {
                            break;
                        }
                        let rule = timer.rule();
                        let (next_elapsed, next_count) = step_ammo_regen(
                            &rule,
                            timer.count(),
                            timer.elapsed_milliseconds(),
                            msec,
                        );
                        if let Some(next) = next_count {
                            timer.set_count(next);
                        }
                        if timer.current() {
                            timer.set_elapsed_milliseconds(next_elapsed);
                        }
                    }
                }
            }
        }
    }

    /// `updateQ3ClientPowerups` — expiry sweep + persistent refresh.
    pub fn update_powerups<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
    ) {
        let time = host.time();
        for slot in state.powerups.iter_mut() {
            if *slot < time {
                *slot = 0;
            }
        }
        if self.missionpack {
            // Persistent tags refresh their slots with `time`
            // (PW_GUARD=11, PW_SCOUT=10, PW_DOUBLER=12, PW_AMMOREGEN=13).
            if host.has_guard() {
                state.powerups[11] = time;
            }
            if host.has_scout() {
                state.powerups[10] = time;
            }
            if host.has_doubler() {
                state.powerups[12] = time;
            }
            if host.has_ammoregen() {
                state.powerups[13] = time;
            }
            if host.invulnerable() {
                state.powerups[14] = time;
            }
        }
    }

    /// Snapshot consumption of one pending predictable event (primary
    /// `ps` → entity-state conversion): external event wins without
    /// consuming; else the ring advances one slot with the oldest clamp
    /// (`q3_snapshot_state.rs` `convert` semantics).
    fn snapshot_consume_pending(state: &mut ClientEffectState) {
        if state.external_event != 0 {
            return;
        }
        if state.entity_event_sequence < state.event_sequence {
            let oldest = state.event_sequence.wrapping_sub(2);
            if state.entity_event_sequence < oldest {
                state.entity_event_sequence = oldest;
            }
            state.entity_event_sequence = state.entity_event_sequence.wrapping_add(1);
        }
    }

    /// `sendPendingPredictableEvents` — publishes the oldest pending
    /// predictable event as a temp entity (`spawn_predictable_event`),
    /// consuming one ring slot and restoring `external_event` after the
    /// temp-entity snapshot. Returns the published event code, `None` when
    /// nothing is pending.
    pub fn send_pending_predictable_events<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
    ) -> Option<i32> {
        let event = predictable_event_code(
            state.event_sequence,
            state.entity_event_sequence,
            state.events,
        )?;
        let external = state.external_event;
        state.external_event = 0;
        host.spawn_predictable_event(event, state.client_num);
        state.entity_event_sequence = state.entity_event_sequence.wrapping_add(1);
        state.external_event = external;
        Some(event)
    }

    /// `clientEndFrame` — spectator short-circuit, then world/feedback.
    pub fn client_end_frame<H: ClientEffectsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEffectState,
    ) {
        if state.session_team == 3 {
            // TEAM_SPECTATOR
            host.spectator_end_frame();
            return;
        }
        let time = host.time();
        self.update_powerups(host, state);
        if host.intermission_time() != 0 {
            return;
        }
        self.world_effects(host, state);
        self.damage_feedback(host, state);
        if time.wrapping_sub(state.last_cmd_time) > CONNECTION_TIMEOUT {
            state.eflags |= EF_CONNECTION;
        } else {
            state.eflags &= !EF_CONNECTION;
        }
        // `ps.health = entity.health`: health is merged in `state.health`
        // already, so it is in sync after world effects and feedback.
        self.set_client_sound(host, state);
        // `playerStateToEntityState` / `...ExtraPolate(ps, entity.s,
        // ps.commandTime, true)`: the conversion consumes one pending event
        // (external event wins), then the host materialises the snapshot.
        let extrapolate = host.smooth_clients();
        Self::snapshot_consume_pending(state);
        host.snapshot_entity_state(extrapolate, state.command_time);
        self.send_pending_predictable_events(host, state);
    }
}

/// `vectorToAngles` (float variant): returns (pitch, yaw, 0) in degrees.
fn vector_to_angles(vector: [f64; 3]) -> [f64; 3] {
    let x = f(vector[0]);
    let y = f(vector[1]);
    let z = f(vector[2]);
    let pi = f(std::f64::consts::PI);
    let (yaw, pitch) = if y == 0.0 && x == 0.0 {
        (0.0, if z > 0.0 { 90.0 } else { 270.0 })
    } else {
        let mut yaw = if x != 0.0 {
            f(f(f(y.atan2(x)) * 180.0) / pi)
        } else if y > 0.0 {
            90.0
        } else {
            270.0
        };
        if yaw < 0.0 {
            yaw = f(yaw + 360.0);
        }
        let forward = f(f(f(x * x) + f(y * y)).sqrt());
        let mut pitch = f(f(f(z.atan2(forward)) * 180.0) / pi);
        if pitch < 0.0 {
            pitch = f(pitch + 360.0);
        }
        (yaw, pitch)
    };
    [-pitch, yaw, 0.0]
}
