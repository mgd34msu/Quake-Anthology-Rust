// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client effects kernels. Pure core of
//! `src/content/q3/team-arena/client-effects.ts` (g_active.c): damage
//! feedback, water/air timers, ammo regeneration rules, and regen/decay.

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
    pub fn damage_feedback<H: ClientEffectsHost>(&self, host: &mut H, state: &mut ClientEffectState) {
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
    pub fn set_client_sound<H: ClientEffectsHost>(&self, host: &mut H, state: &mut ClientEffectState) {
        state.loop_sound = if self.missionpack && host.ticking() {
            host.sound_index("sound/weapons/proxmine/wstbtick.wav")
        } else if state.waterlevel != 0
            && (state.watertype & (CONTENTS_LAVA | CONTENTS_SLIME)) != 0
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

    /// `updateQ3ClientPowerups` — expiry sweep + persistent refresh.
    pub fn update_powerups<H: ClientEffectsHost>(&self, host: &mut H, state: &mut ClientEffectState) {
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

    /// `clientEndFrame` — spectator short-circuit, then world/feedback.
    pub fn client_end_frame<H: ClientEffectsHost>(&self, host: &mut H, state: &mut ClientEffectState) {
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
        self.set_client_sound(host, state);
        let _ = host.smooth_clients();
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

#[cfg(test)]
mod q3_client_effects_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(CONTENTS_LAVA, 8);
        assert_eq!(CONTENTS_SLIME, 16);
        assert_eq!(EF_TICKING, 2);
        assert_eq!(EF_CONNECTION, 0x2000);
        assert_eq!(EF_PLAYER_EVENT, 0x10);
        assert_eq!(CHAN_VOICE, 3);
        assert_eq!(DAMAGE_FEEDBACK_CAP, 255);
        assert_eq!(PAIN_DEBOUNCE, 700);
        assert_eq!(AIR_OUT_TIME, 12000);
        assert_eq!(AIR_OUT_SUIT, 10000);
        assert_eq!(AMMO_REGEN_RULES.len(), 11);
    }

    #[test]
    fn feedback() {
        assert_eq!(damage_feedback(100.0, 50.0), 150);
        assert_eq!(damage_feedback(300.0, 100.0), 255);
        assert_eq!(damage_feedback(0.0, 0.0), 0);
        assert_eq!(damage_byte(90.0), 64);
        assert_eq!(damage_byte(180.0), 128);
        assert_eq!(damage_byte(0.0), 0);
        assert_eq!(drown_damage(2), 4);
        assert_eq!(drown_damage(14), 15);
        assert_eq!(drown_damage(20), 15);
        assert_eq!(hazard_damage(true, 3), 90);
        assert_eq!(hazard_damage(false, 2), 20);
    }

    #[test]
    fn regen_rules() {
        assert_eq!(
            ammo_rule(2),
            Some(AmmoRule {
                weapon: 2,
                max: 50,
                increment: 4,
                time: 1000
            })
        );
        assert_eq!(
            ammo_rule(13),
            Some(AmmoRule {
                weapon: 13,
                max: 100,
                increment: 5,
                time: 1000
            })
        );
        assert_eq!(ammo_rule(1), None);
        let rule = ammo_rule(3).unwrap();
        assert_eq!(step_ammo_regen(&rule, 5, 0, 500), (500, None));
        assert_eq!(step_ammo_regen(&rule, 5, 1000, 600), (100, Some(6)));
        assert_eq!(step_ammo_regen(&rule, 10, 900, 900), (0, None));
        assert_eq!(step_ammo_regen(&rule, 9, 1400, 200), (100, Some(10)));
        assert_eq!(regen_cap(100), 110);
        assert_eq!(speed_multiplier(true, true), 1.5);
        assert_eq!(speed_multiplier(false, true), 1.3);
        assert_eq!(speed_multiplier(false, false), 1.0);
        assert_eq!(REGEN_RATE, 15);
        assert_eq!(REGEN_SLOW_RATE, 5);
        assert_eq!(CONNECTION_TIMEOUT, 1000);
    }
}
