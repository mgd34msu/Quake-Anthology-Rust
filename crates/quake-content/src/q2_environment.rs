// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player environment effects + falling damage + landmark rotation.
//! Port of `src/content/q2/base/player/environment.ts`, `landmarks.ts`
//! (host callbacks parameterized; checkpoint.rs is types-only there), and
//! the rerelease live execution in `src/content/q2/rerelease/environment.ts`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaterEvent {
    None,
    /// Entered water: lava if water type bit 8, else water.
    Enter {
        lava: bool,
    },
    Exit,
    /// Fully submerged (level 3).
    UnderwaterIn,
    /// Surfaced from level 3: gasp1 if air out, gasp2 if air low.
    Surface {
        gasp1: bool,
        gasp2: bool,
    },
}

/// Water level transition classification from `q2WorldEffects`.
pub fn water_event(
    old: i32,
    level: i32,
    water_type: i32,
    air_finished: f64,
    now: f64,
) -> WaterEvent {
    if old == 0 && level != 0 {
        return WaterEvent::Enter {
            lava: water_type & 8 != 0,
        };
    }
    if old != 0 && level == 0 {
        return WaterEvent::Exit;
    }
    if old != 3 && level == 3 {
        return WaterEvent::UnderwaterIn;
    }
    if old == 3 && level != 3 {
        if air_finished < now {
            return WaterEvent::Surface {
                gasp1: true,
                gasp2: false,
            };
        }
        if air_finished < now + 11.0 {
            return WaterEvent::Surface {
                gasp1: false,
                gasp2: true,
            };
        }
    }
    WaterEvent::None
}

/// Drown tick: fires when air is out, the next-drown time passed, and alive.
/// Returns the new drown damage (grows 2/tick, capped at 15).
pub fn drown_tick(
    air_finished: f64,
    next_drown: f64,
    now: f64,
    health: f64,
    damage: i32,
) -> Option<i32> {
    if air_finished < now && next_drown < now && health > 0.0 {
        Some((damage + 2).min(15))
    } else {
        None
    }
}

/// Breather/esoteric air refill while submerged (level 3 with a power helmet).
pub fn air_refill(_air: f64, now: f64) -> f64 {
    now + 10.0
}

/// Environment damage from lava (type 8) and slime (type 16) while wet.
pub fn environment_damage(level: i32, water_type: i32, suit: bool) -> Option<(i32, i32)> {
    // (amount, means) — lava 19, slime 18
    if water_type & 8 != 0 {
        Some(((if suit { 1 } else { 3 }) * level, 19))
    } else if water_type & 16 != 0 && !suit {
        Some((level, 18))
    } else {
        None
    }
}

/// Fall-damage delta: squared velocity change * 0.0001, water-scaled.
/// Mid-air upward break uses the old velocity; grounded uses the difference.
pub fn fall_delta(old_vz: f64, velocity_vz: f64, grounded: bool, water_level: i32) -> Option<f64> {
    let delta = if old_vz < 0.0 && velocity_vz > old_vz && !grounded {
        old_vz
    } else {
        if !grounded {
            return None;
        }
        velocity_vz - old_vz
    };
    let mut scaled = delta * delta * 0.0001;
    match water_level {
        3 => return None,
        2 => scaled *= 0.25,
        1 => scaled *= 0.5,
        _ => {}
    }
    if scaled < 1.0 {
        None
    } else {
        Some(scaled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FallOutcome {
    Footstep,
    /// Short fall: fall value (capped 40), fall time offset 0.3.
    ShortFall {
        value: f64,
    },
    /// Heavy fall: fall value, damage (0 when deathmatch flag 8 blocks it), far flag.
    HeavyFall {
        value: f64,
        damage: i32,
        far: bool,
    },
}

/// Classify a landed fall delta (post water scaling) with the landmark cap
/// already applied by the caller. `in_deathmatch_noflag` mirrors the
/// `mode !== deathmatch || (flags & 8) == 0` gate on the crater damage.
pub fn fall_outcome(delta: f64, in_deathmatch_noflag: bool) -> Option<FallOutcome> {
    if delta < 15.0 {
        return Some(FallOutcome::Footstep);
    }
    let value = (delta * 0.5).min(40.0);
    if delta > 30.0 {
        let damage = if in_deathmatch_noflag {
            (((delta - 30.0) / 2.0).trunc() as i32).max(1)
        } else {
            0
        };
        Some(FallOutcome::HeavyFall {
            value,
            damage,
            far: delta >= 55.0,
        })
    } else {
        Some(FallOutcome::ShortFall { value })
    }
}

/// Footstep event name vs fall event names.
pub fn fall_event(delta: f64) -> &'static str {
    if delta < 15.0 {
        "q2:footstep"
    } else if delta > 30.0 {
        if delta >= 55.0 {
            "q2:fall-far"
        } else {
            "q2:fall"
        }
    } else {
        "q2:fall-short"
    }
}

/// Rotate a vector by angles (pitch X, roll Z, yaw Y, degrees).
/// Port of `rotateQ2Landmark`.
pub fn rotate_q2_landmark(vector: [f64; 3], angles: [f64; 3]) -> [f64; 3] {
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let x = [
        vector[0],
        vector[1] * pitch.cos() - vector[2] * pitch.sin(),
        vector[1] * pitch.sin() + vector[2] * pitch.cos(),
    ];
    let y = [
        x[0] * roll.cos() + x[2] * roll.sin(),
        x[1],
        -x[0] * roll.sin() + x[2] * roll.cos(),
    ];
    [
        y[0] * yaw.cos() - y[1] * yaw.sin(),
        y[0] * yaw.sin() + y[1] * yaw.cos(),
        y[2],
    ]
}

/// Face-probe sides in source order (z+/z-/x+/x-/y+/y-).
pub const STUCK_SIDES: [(usize, f64); 6] = [
    (2, 1.0),
    (2, -1.0),
    (0, 1.0),
    (0, -1.0),
    (1, 1.0),
    (1, -1.0),
];

/// Landmark free-fall caps the delta at 30 (one-shot).
pub fn landmark_fall_cap(delta: f64) -> f64 {
    delta.min(30.0)
}

#[cfg(test)]
mod env_tests {
    use super::*;

    #[test]
    fn water_cases() {
        assert_eq!(
            water_event(0, 2, 8, 0.0, 0.0),
            WaterEvent::Enter { lava: true }
        );
        assert_eq!(
            water_event(0, 1, 0, 0.0, 0.0),
            WaterEvent::Enter { lava: false }
        );
        assert_eq!(water_event(2, 0, 0, 0.0, 0.0), WaterEvent::Exit);
        assert_eq!(
            water_event(0, 3, 0, 0.0, 0.0),
            WaterEvent::Enter { lava: false }
        );
        assert_eq!(water_event(1, 3, 0, 0.0, 0.0), WaterEvent::UnderwaterIn);
        assert_eq!(
            water_event(3, 1, 0, 0.0, 10.0),
            WaterEvent::Surface {
                gasp1: true,
                gasp2: false
            }
        );
        assert_eq!(
            water_event(3, 1, 0, 15.0, 10.0),
            WaterEvent::Surface {
                gasp1: false,
                gasp2: true
            }
        );
        assert_eq!(water_event(3, 1, 0, 100.0, 10.0), WaterEvent::None);
        assert_eq!(water_event(1, 1, 0, 0.0, 0.0), WaterEvent::None);
    }

    #[test]
    fn drown_cases() {
        assert_eq!(drown_tick(0.0, 0.0, 1.0, 100.0, 2), Some(4));
        assert_eq!(drown_tick(0.0, 0.0, 1.0, 100.0, 14), Some(15));
        assert_eq!(drown_tick(5.0, 0.0, 1.0, 100.0, 2), None);
        assert_eq!(drown_tick(0.0, 2.0, 1.0, 100.0, 2), None);
        assert_eq!(drown_tick(0.0, 0.0, 1.0, 0.0, 2), None);
        assert!(near(air_refill(0.0, 3.0), 13.0));
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn fall_cases() {
        // velocity change 1000 -> delta 100 (1000^2 * 1e-4)
        assert!(near(fall_delta(-100.0, -1100.0, true, 0).unwrap(), 100.0));
        // water 2 quarters it
        assert!(near(fall_delta(-100.0, -1100.0, true, 2).unwrap(), 25.0));
        // water 3: no fall damage
        assert_eq!(fall_delta(-100.0, -1100.0, true, 3), None);
        // mid-air upward break uses old velocity
        assert!(near(fall_delta(-100.0, -50.0, false, 0).unwrap(), 1.0));
        // mid-air other than break: no delta
        assert_eq!(fall_delta(-50.0, -100.0, false, 0), None);
        // tiny delta: none
        assert_eq!(fall_delta(-10.0, -10.0, true, 0), None);
        assert_eq!(landmark_fall_cap(50.0), 30.0);
        assert_eq!(fall_event(10.0), "q2:footstep");
        assert_eq!(fall_event(20.0), "q2:fall-short");
        assert_eq!(fall_event(40.0), "q2:fall");
        assert_eq!(fall_event(60.0), "q2:fall-far");
        assert_eq!(fall_outcome(10.0, true), Some(FallOutcome::Footstep));
        assert_eq!(
            fall_outcome(20.0, true),
            Some(FallOutcome::ShortFall { value: 10.0 })
        );
        match fall_outcome(40.0, true) {
            Some(FallOutcome::HeavyFall { value, damage, far }) => {
                assert!(near(value, 20.0) && damage == 5 && !far);
            }
            other => panic!("unexpected {other:?}"),
        }
        match fall_outcome(40.0, false) {
            Some(FallOutcome::HeavyFall { damage, .. }) => assert_eq!(damage, 0),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rotate_cases() {
        // identity
        let out = rotate_q2_landmark([1.0, 2.0, 3.0], [0.0, 0.0, 0.0]);
        assert!(near(out[0], 1.0) && near(out[1], 2.0) && near(out[2], 3.0));
        // yaw 90: x -> y
        let out = rotate_q2_landmark([1.0, 0.0, 0.0], [0.0, 90.0, 0.0]);
        assert!(near(out[0], 0.0) && near(out[1], 1.0));
        // pitch 90: y -> z
        let out = rotate_q2_landmark([0.0, 1.0, 0.0], [90.0, 0.0, 0.0]);
        assert!(near(out[1], 0.0) && near(out[2], 1.0));
        // roll 90: x -> -z
        let out = rotate_q2_landmark([1.0, 0.0, 0.0], [0.0, 0.0, 90.0]);
        assert!(near(out[0], 0.0) && near(out[2], -1.0));
        // layering: pitch then roll then yaw on [1,1,0] with yaw 90
        let out = rotate_q2_landmark([1.0, 1.0, 0.0], [0.0, 90.0, 0.0]);
        assert!(near(out[0], -1.0) && near(out[1], 1.0));
    }

    #[test]
    fn env_damage_cases() {
        assert_eq!(environment_damage(3, 8, false), Some((9, 19)));
        assert_eq!(environment_damage(3, 8, true), Some((3, 19)));
        assert_eq!(environment_damage(2, 16, false), Some((2, 18)));
        assert_eq!(environment_damage(2, 16, true), None);
        assert_eq!(environment_damage(2, 1, false), None);
        assert_eq!(STUCK_SIDES.len(), 6);
    }
}

// ---------------------------------------------------------------------------
// Live sequencing (`q2WorldEffects` / `q2FallingDamage` in
// `src/content/q2/base/player/environment.ts`). Kernels above are the pure
// decisions; this layer preserves the source order of sound/noise/damage.
// ---------------------------------------------------------------------------

/// Ordered environment event (TS emits in source order).
#[derive(Clone, Debug, PartialEq)]
pub enum EnvEvent {
    Sound { path: &'static str, channel: u8 },
    Noise,
    Damage { amount: i32, means: i32, flags: i32 },
    FlagWet(bool),
    Event(&'static str),
}

/// Mutable world-effects state (`Q2PlayerState` water fields).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldEffectsState {
    pub old_water_level: i32,
    pub air_finished: f64,
    pub next_drown_time: f64,
    pub drown_damage: i32,
    pub pain_debounce: f64,
    pub breather_sound: i32,
    pub noclip: bool,
    pub spectator: bool,
}

impl Default for WorldEffectsState {
    fn default() -> Self {
        Self {
            old_water_level: 0,
            air_finished: 0.0,
            next_drown_time: 0.0,
            drown_damage: 2,
            pain_debounce: 0.0,
            breather_sound: 0,
            noclip: false,
            spectator: false,
        }
    }
}

/// World-effects inputs (host-supplied, TS `Q2CharacterContext`).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldEffectsInputs {
    pub water_level: i32,
    pub water_type: i32,
    pub now: f64,
    pub health: f64,
    pub breather_until: f64,
    pub enviro_until: f64,
    pub invulnerability_until: f64,
}

/// `q2WorldEffects` sequencing. Returns events in source order and the next
/// state. The noclip/spectator early-out writes `air_finished = now+12` only.
/// The two host-random 50/50 sound rolls take their `< 0.5` outcomes
/// (`*gurp2.wav` / `player/burn2.wav`); see [`q2_world_effects_coined`].
pub fn q2_world_effects(state: &mut WorldEffectsState, inputs: &WorldEffectsInputs) -> Vec<EnvEvent> {
    q2_world_effects_coined(state, inputs, true, true)
}

/// [`q2_world_effects`] with the host-random rolls supplied: `gurp_coin` /
/// `burn_coin` are the TS `game.host.random() < 0.5` results (`*gurp2.wav` /
/// `player/burn2.wav` when true, `*gurp1.wav` / `player/burn1.wav` otherwise).
pub fn q2_world_effects_coined(state: &mut WorldEffectsState, inputs: &WorldEffectsInputs, gurp_coin: bool, burn_coin: bool) -> Vec<EnvEvent> {
    let now = inputs.now;
    if state.noclip || state.spectator {
        state.air_finished = now + 12.0;
        return Vec::new();
    }
    let level = inputs.water_level;
    let old = state.old_water_level;
    let mut events: Vec<EnvEvent> = Vec::new();
    let breather = inputs.breather_until > now;
    let suit = inputs.enviro_until > now;
    state.old_water_level = level;
    // Enter water: noise then lava/water sound, set wet flag.
    if old == 0 && level != 0 {
        events.push(EnvEvent::Noise);
        events.push(EnvEvent::Sound {
            path: if inputs.water_type & 8 != 0 {
                "player/lava_in.wav"
            } else {
                "player/watr_in.wav"
            },
            channel: 4,
        });
        events.push(EnvEvent::FlagWet(true));
    }
    if old != 0 && level == 0 {
        events.push(EnvEvent::Noise);
        events.push(EnvEvent::Sound {
            path: "player/watr_out.wav",
            channel: 4,
        });
        events.push(EnvEvent::FlagWet(false));
    }
    if old != 3 && level == 3 {
        events.push(EnvEvent::Sound {
            path: "player/watr_un.wav",
            channel: 4,
        });
    }
    if old == 3 && level != 3 {
        if state.air_finished < now {
            events.push(EnvEvent::Sound {
                path: "player/gasp1.wav",
                channel: 2,
            });
            events.push(EnvEvent::Noise);
        } else if state.air_finished < now + 11.0 {
            events.push(EnvEvent::Sound {
                path: "player/gasp2.wav",
                channel: 2,
            });
        }
    }
    if level == 3 {
        if breather || suit {
            state.air_finished = now + 10.0;
            let remaining = ((inputs.breather_until - now) * 10.0).round() as i64;
            if remaining % 25 == 0 {
                events.push(EnvEvent::Sound {
                    path: if state.breather_sound == 0 {
                        "player/u_breath1.wav"
                    } else {
                        "player/u_breath2.wav"
                    },
                    channel: 0,
                });
                state.breather_sound ^= 1;
                events.push(EnvEvent::Noise);
            }
        }
        if let Some(new_damage) = drown_tick(state.air_finished, state.next_drown_time, now, inputs.health, state.drown_damage) {
            state.next_drown_time = now + 1.0;
            state.drown_damage = new_damage;
            events.push(EnvEvent::Sound {
                path: if inputs.health <= state.drown_damage as f64 {
                    "player/drown1.wav"
                } else if gurp_coin {
                    "*gurp2.wav"
                } else {
                    "*gurp1.wav"
                },
                channel: 2,
            });
            state.pain_debounce = now;
            events.push(EnvEvent::Damage {
                amount: state.drown_damage,
                means: 17,
                flags: 2,
            });
        }
    } else {
        state.air_finished = now + 12.0;
        state.drown_damage = 2;
    }
    if level != 0 && (inputs.water_type & (8 | 16)) != 0 {
        if inputs.water_type & 8 != 0 {
            if inputs.health > 0.0 && state.pain_debounce <= now && inputs.invulnerability_until < now {
                events.push(EnvEvent::Sound {
                    path: if burn_coin { "player/burn2.wav" } else { "player/burn1.wav" },
                    channel: 2,
                });
                state.pain_debounce = now + 1.0;
            }
            let amount = (if suit { 1 } else { 3 }) * level;
            events.push(EnvEvent::Damage {
                amount,
                means: 19,
                flags: 0,
            });
        }
        if (inputs.water_type & 16) != 0 && !suit {
            events.push(EnvEvent::Damage {
                amount: level,
                means: 18,
                flags: 0,
            });
        }
    }
    events
}

/// Falling-damage inputs (`q2FallingDamage`).
#[derive(Clone, Debug, PartialEq)]
pub struct FallingInputs {
    pub old_velocity_z: f64,
    pub velocity_z: f64,
    pub grounded: bool,
    pub water_level: i32,
    pub animate_q2: bool,
    pub landmark_free_fall: bool,
    pub now: f64,
    pub in_deathmatch_noflag: bool,
    pub health: f64,
    /// Noclip/spectator players skip falling damage entirely (TS early-out).
    pub noclip: bool,
    pub spectator: bool,
    /// Previous fall state; returned unchanged for footstep/no-delta paths
    /// (TS leaves `fallValue`/`fallTime` untouched there).
    pub prev_fall_value: f64,
    pub prev_fall_time: f64,
}

/// `q2FallingDamage` sequencing: delta, landmark cap, footstep / short /
/// heavy fall with damage and events.
#[derive(Clone, Debug, PartialEq)]
pub struct FallingOutcome {
    pub delta: Option<f64>,
    pub event: Option<&'static str>,
    pub fall_value: f64,
    pub fall_time: f64,
    pub damage: Option<(i32, i32)>,
    /// Pain-debounce write on heavy falls (`state.painDebounce = now`).
    pub pain_debounce: Option<f64>,
    pub landmark_noise_time: Option<f64>,
    pub landmark_free_fall: bool,
}

/// Port of `q2FallingDamage` (pure sequencing over kernels).
pub fn q2_falling_damage(inputs: &FallingInputs) -> FallingOutcome {
    if !inputs.animate_q2 || inputs.noclip || inputs.spectator {
        return FallingOutcome {
            delta: None,
            event: None,
            fall_value: inputs.prev_fall_value,
            fall_time: inputs.prev_fall_time,
            damage: None,
            pain_debounce: None,
            landmark_noise_time: None,
            landmark_free_fall: inputs.landmark_free_fall,
        };
    }
    let delta = fall_delta(inputs.old_velocity_z, inputs.velocity_z, inputs.grounded, inputs.water_level);
    let delta = match delta {
        None => {
            return FallingOutcome {
                delta: None,
                event: None,
                fall_value: inputs.prev_fall_value,
                fall_time: inputs.prev_fall_time,
                damage: None,
                pain_debounce: None,
                landmark_noise_time: None,
                landmark_free_fall: inputs.landmark_free_fall,
            };
        }
        Some(d) => d,
    };
    let (capped, landmark_free_fall, landmark_noise_time) = if inputs.landmark_free_fall {
        (landmark_fall_cap(delta), false, Some(inputs.now + 0.1))
    } else {
        (delta, inputs.landmark_free_fall, None)
    };
    let outcome = fall_outcome(capped, inputs.in_deathmatch_noflag);
    match outcome {
        Some(FallOutcome::Footstep) => FallingOutcome {
            delta: Some(capped),
            event: Some("q2:footstep"),
            fall_value: inputs.prev_fall_value,
            fall_time: inputs.prev_fall_time,
            damage: None,
            pain_debounce: None,
            landmark_noise_time,
            landmark_free_fall,
        },
        Some(FallOutcome::ShortFall { value }) => FallingOutcome {
            delta: Some(capped),
            event: Some("q2:fall-short"),
            fall_value: value,
            fall_time: inputs.now + 0.3,
            damage: None,
            pain_debounce: None,
            landmark_noise_time,
            landmark_free_fall,
        },
        Some(FallOutcome::HeavyFall { value, damage, far }) => {
            let event = if inputs.health > 0.0 {
                if far {
                    "q2:fall-far"
                } else {
                    "q2:fall"
                }
            } else {
                ""
            };
            let dmg = if damage != 0 {
                Some((damage, 22))
            } else {
                None
            };
            FallingOutcome {
                delta: Some(capped),
                event: if event.is_empty() { None } else { Some(event) },
                fall_value: value,
                fall_time: inputs.now + 0.3,
                damage: dmg,
                pain_debounce: Some(inputs.now),
                landmark_noise_time,
                landmark_free_fall,
            }
        }
        None => FallingOutcome {
            delta: Some(capped),
            event: None,
            fall_value: inputs.prev_fall_value,
            fall_time: inputs.prev_fall_time,
            damage: None,
            pain_debounce: None,
            landmark_noise_time,
            landmark_free_fall,
        },
    }
}

// ---------------------------------------------------------------------------
// Live execution (`q2WorldEffects` / `q2EnvironmentDamage` /
// `q2FallingDamage` in `src/content/q2/base/player/environment.ts`,
// executing through `Q2CharacterContext`: `game.sound`, `hooks.noise`,
// `game.host.combat`, and the `environmentDamage` combat application in
// `src/content/q2/base/player/index.ts`). The event-returning sequencing
// above stays for plan consumers; this layer mutates `Q2PlayerState` /
// entity flags and drives the host seams in source order.
// ---------------------------------------------------------------------------

use quake_contracts::gameplay::{AttackProvenance, DamageRequest};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3 as ContractVec3;

use crate::q2_items::Q2PowerupsLive;
use crate::q2_player_rules::Q2PlayerState;
use crate::q2_port_absences::Q2PlayerMovement;

/// Water-entry entity flag (`entity.flags |= 8`).
pub const FL_INWATER: i32 = 8;

/// Entity subset `q2WorldEffects` touches (`entity.actor.id`, `entity.flags`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentEntity {
    pub actor: ActorId,
    pub flags: i32,
}

/// Host seam for world-effects execution (`Q2CharacterServices` +
/// `Q2FoundationHost` subset used by `environment.ts`).
pub trait Q2WorldEffectsHost {
    /// `game.host.now()`.
    fn now(&self) -> f64;
    /// `game.host.random()` (drawn lazily at the TS roll points).
    fn random(&mut self) -> f64;
    /// `game.host.combat.read(actor)?.health`.
    fn combat_health(&self, actor: &ActorId) -> Option<f64>;
    /// `game.body(entity).origin`.
    fn body_origin(&self, actor: &ActorId) -> [f64; 3];
    /// `game.body(entity).velocity`.
    fn body_velocity(&self, actor: &ActorId) -> [f64; 3];
    /// `game.sound(entity, path, channel)` (one-shot presentation sound).
    fn sound(&mut self, actor: &ActorId, path: &str, channel: i32);
    /// `hooks.noise(actor, origin)` (PlayerNoise).
    fn noise(&mut self, actor: &ActorId, origin: [f64; 3]);
    /// `game.host.worldActor()`.
    fn world_actor(&self) -> ActorId;
    /// `game.attack(inflictor, attacker, means, flags, null)`.
    fn game_attack(&mut self, inflictor: &ActorId, attacker: Option<&ActorId>, means: i32, flags: i32) -> AttackProvenance;
    /// `game.host.combat.apply(request)` (TS ignores the outcome here).
    fn combat_apply(&mut self, request: DamageRequest);
}

/// `Q2CharacterActor.context` noise gate (`character.ts`): PlayerNoise is
/// suppressed during a landmark fall, for 0.1 s after it, and while the
/// entity carries flag `0x8000`. Context adapters apply it around
/// [`Q2WorldEffectsHost::noise`]; `environment.ts` itself calls the hook
/// unconditionally.
pub fn character_noise_suppressed(state: &Q2PlayerState, entity_flags: i32, now: f64) -> bool {
    state.landmark_free_fall || state.landmark_noise_time >= now || (entity_flags & 0x8000) != 0
}

fn contract_vec3(value: [f64; 3]) -> ContractVec3 {
    ContractVec3 {
        x: value[0] as f32,
        y: value[1] as f32,
        z: value[2] as f32,
    }
}

/// `q2EnvironmentDamage` with its `Q2PlayerContext.environmentDamage`
/// application (`index.ts`): the attack is minted as
/// `game.attack(entity, world, means, flags, null)` with the inflictor
/// then overridden to the world actor, and applied directly with zero
/// knockback at the body origin (upward direction for means 22 falls).
pub fn q2_environment_damage(host: &mut dyn Q2WorldEffectsHost, actor: &ActorId, amount: f64, means: i32, flags: i32) {
    let world = host.world_actor();
    let mut attack = host.game_attack(actor, Some(&world), means, flags);
    attack.inflictor = Some(world);
    let point = host.body_origin(actor);
    host.combat_apply(DamageRequest {
        attack,
        target: actor.clone(),
        amount,
        knockback: 0.0,
        direction: if means == 22 {
            contract_vec3([0.0, 0.0, 1.0])
        } else {
            ContractVec3::default()
        },
        point: contract_vec3(point),
        normal: ContractVec3::default(),
        delivery: "direct".to_string(),
    });
}

/// `q2WorldEffects` execution: water transitions, drowning, lava/slime
/// damage, with sound/noise/combat legs in source order.
pub fn q2_world_effects_exec(
    host: &mut dyn Q2WorldEffectsHost,
    entity: &mut EnvironmentEntity,
    state: &mut Q2PlayerState,
    movement: &Q2PlayerMovement,
    powerups: &Q2PowerupsLive,
) {
    let now = host.now();
    if state.noclip || state.spectator {
        state.air_finished = now + 12.0;
        return;
    }
    let level = movement.water_level;
    let old = state.old_water_level;
    let breather = powerups.breather_until > now;
    let suit = powerups.enviro_until > now;
    state.old_water_level = level;
    let actor = entity.actor.clone();
    if old == 0 && level != 0 {
        let origin = host.body_origin(&actor);
        host.noise(&actor, origin);
        host.sound(
            &actor,
            if movement.water_type & 8 != 0 { "player/lava_in.wav" } else { "player/watr_in.wav" },
            4,
        );
        entity.flags |= FL_INWATER;
    }
    if old != 0 && level == 0 {
        let origin = host.body_origin(&actor);
        host.noise(&actor, origin);
        host.sound(&actor, "player/watr_out.wav", 4);
        entity.flags &= !FL_INWATER;
    }
    if old != 3 && level == 3 {
        host.sound(&actor, "player/watr_un.wav", 4);
    }
    if old == 3 && level != 3 {
        if state.air_finished < now {
            host.sound(&actor, "player/gasp1.wav", 2);
            let origin = host.body_origin(&actor);
            host.noise(&actor, origin);
        } else if state.air_finished < now + 11.0 {
            host.sound(&actor, "player/gasp2.wav", 2);
        }
    }
    if level == 3 {
        if breather || suit {
            state.air_finished = now + 10.0;
            let remaining = ((powerups.breather_until - now) * 10.0).round() as i64;
            if remaining % 25 == 0 {
                host.sound(
                    &actor,
                    if state.breather_sound == 0 { "player/u_breath1.wav" } else { "player/u_breath2.wav" },
                    0,
                );
                state.breather_sound ^= 1;
                let origin = host.body_origin(&actor);
                host.noise(&actor, origin);
            }
        }
        let health = host.combat_health(&actor).unwrap_or(0.0);
        if let Some(new_damage) = drown_tick(state.air_finished, state.next_drown_time, now, health, state.drown_damage) {
            state.next_drown_time = now + 1.0;
            state.drown_damage = new_damage;
            let path = if health <= state.drown_damage as f64 {
                "player/drown1.wav"
            } else if host.random() < 0.5 {
                "*gurp2.wav"
            } else {
                "*gurp1.wav"
            };
            host.sound(&actor, path, 2);
            state.pain_debounce = now;
            q2_environment_damage(host, &actor, state.drown_damage as f64, 17, 2);
        }
    } else {
        state.air_finished = now + 12.0;
        state.drown_damage = 2;
    }
    if level != 0 && (movement.water_type & (8 | 16)) != 0 {
        if (movement.water_type & 8) != 0 {
            let health = host.combat_health(&actor).unwrap_or(0.0);
            if health > 0.0 && state.pain_debounce <= now && powerups.invuln_until < now {
                let path = if host.random() < 0.5 { "player/burn2.wav" } else { "player/burn1.wav" };
                host.sound(&actor, path, 2);
                state.pain_debounce = now + 1.0;
            }
            q2_environment_damage(host, &actor, ((if suit { 1 } else { 3 }) * level) as f64, 19, 0);
        }
        if (movement.water_type & 16) != 0 && !suit {
            q2_environment_damage(host, &actor, level as f64, 18, 0);
        }
    }
}

/// `q2FallingDamage` execution: landmark cap, footstep / short / heavy
/// fall events and crater damage (means 22) in source order.
pub fn q2_falling_damage_exec(
    host: &mut dyn Q2WorldEffectsHost,
    actor: &ActorId,
    state: &mut Q2PlayerState,
    movement: &Q2PlayerMovement,
    deathmatch: bool,
    deathmatch_flags: i32,
) {
    if !movement.animate_q2 || state.noclip || state.spectator {
        return;
    }
    let velocity_z = host.body_velocity(actor)[2];
    let Some(mut delta) = fall_delta(state.old_velocity[2], velocity_z, movement.grounded, movement.water_level) else {
        return;
    };
    if state.landmark_free_fall {
        delta = landmark_fall_cap(delta);
        state.landmark_free_fall = false;
        state.landmark_noise_time = host.now() + 0.1;
    }
    if delta < 15.0 {
        state.event = "q2:footstep".to_string();
        return;
    }
    state.fall_value = (delta * 0.5).min(40.0);
    state.fall_time = host.now() + 0.3;
    if delta > 30.0 {
        if host.combat_health(actor).unwrap_or(0.0) > 0.0 {
            state.event = if delta >= 55.0 { "q2:fall-far" } else { "q2:fall" }.to_string();
        }
        state.pain_debounce = host.now();
        if !deathmatch || (deathmatch_flags & 8) == 0 {
            let amount = (((delta - 30.0) / 2.0).trunc() as i32).max(1);
            q2_environment_damage(host, actor, amount as f64, 22, 0);
        }
    } else {
        state.event = "q2:fall-short".to_string();
    }
}

// ---------------------------------------------------------------------------
// Rerelease live execution (`q2RereleaseWorldEffects` /
// `q2RereleaseFallingDamage` in
// `src/content/q2/rerelease/environment.ts`). The rerelease kernels and
// event sequencing live in `q2_rerelease_environment`; this layer drives
// the same host seams as the base execution above, preserving every
// rerelease delta: the health-gated gasp, the millisecond breather
// cycle, `*drown1.wav`, the wade warning, the `slimeDebounce` throttle,
// impact-consumed falling with the grapple/ladder gates, and the
// post-fall noise.
// ---------------------------------------------------------------------------

/// Rerelease extra-state subset the environment execution reads and
/// writes (`Q2RereleasePlayerState` fields).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2RereleaseEnvironmentExtra {
    pub slime_debounce: f64,
    pub impact_delta: f64,
    pub on_ladder: bool,
    pub grapple_released_until: f64,
    pub grapple_attached: bool,
}

/// JS `Math.round` (half toward +inf), unlike `f64::round` (half away
/// from zero); the difference is observable on the suit-only breather
/// cycle, where the remaining time is negative.
fn js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// `q2RereleaseWorldEffects` execution: water transitions, drowning
/// (with the wade warning), lava/slime damage throttled by
/// `extra.slime_debounce`, in source order.
pub fn q2_rerelease_world_effects_exec(
    host: &mut dyn Q2WorldEffectsHost,
    entity: &mut EnvironmentEntity,
    state: &mut Q2PlayerState,
    movement: &Q2PlayerMovement,
    powerups: &Q2PowerupsLive,
    extra: &mut Q2RereleaseEnvironmentExtra,
) {
    let now = host.now();
    if state.noclip || state.spectator {
        state.air_finished = now + 12.0;
        return;
    }
    let water = movement.water_level;
    let old = state.old_water_level;
    let breather = powerups.breather_until > now;
    let suit = powerups.enviro_until > now;
    state.old_water_level = water;
    let actor = entity.actor.clone();
    if old == 0 && water != 0 {
        let origin = host.body_origin(&actor);
        host.noise(&actor, origin);
        host.sound(
            &actor,
            if movement.water_type & 8 != 0 { "player/lava_in.wav" } else { "player/watr_in.wav" },
            4,
        );
        entity.flags |= FL_INWATER;
    }
    if old != 0 && water == 0 {
        let origin = host.body_origin(&actor);
        host.noise(&actor, origin);
        host.sound(&actor, "player/watr_out.wav", 4);
        entity.flags &= !FL_INWATER;
    }
    if old != 3 && water == 3 {
        host.sound(&actor, "player/watr_un.wav", 4);
    }
    if old == 3 && water != 3 && host.combat_health(&actor).unwrap_or(0.0) > 0.0 {
        if state.air_finished < now {
            host.sound(&actor, "player/gasp1.wav", 2);
            let origin = host.body_origin(&actor);
            host.noise(&actor, origin);
        } else if state.air_finished < now + 11.0 {
            host.sound(&actor, "player/gasp2.wav", 2);
        }
    }
    if water == 3 {
        if breather || suit {
            state.air_finished = now + 10.0;
            if js_round((powerups.breather_until - now) * 1000.0) % 2500 == 0 {
                host.sound(
                    &actor,
                    if state.breather_sound == 0 { "player/u_breath1.wav" } else { "player/u_breath2.wav" },
                    0,
                );
                state.breather_sound ^= 1;
                let origin = host.body_origin(&actor);
                host.noise(&actor, origin);
            }
        }
        let health = host.combat_health(&actor).unwrap_or(0.0);
        if let Some(new_damage) = drown_tick(state.air_finished, state.next_drown_time, now, health, state.drown_damage) {
            state.next_drown_time = now + 1.0;
            state.drown_damage = new_damage;
            let path = if health <= state.drown_damage as f64 {
                "*drown1.wav"
            } else if host.random() < 0.5 {
                "*gurp2.wav"
            } else {
                "*gurp1.wav"
            };
            host.sound(&actor, path, 2);
            state.pain_debounce = now;
            q2_environment_damage(host, &actor, state.drown_damage as f64, 17, 2);
        } else if state.air_finished <= now + 3.0 && state.next_drown_time < now {
            host.sound(&actor, &crate::q2_rerelease_environment::wade_sound(now), 2);
            state.next_drown_time = now + 1.0;
        }
    } else {
        state.air_finished = now + 12.0;
        state.drown_damage = 2;
    }
    if water != 0 && (movement.water_type & 24) != 0 && extra.slime_debounce <= now {
        if (movement.water_type & 8) != 0 {
            let health = host.combat_health(&actor).unwrap_or(0.0);
            if health > 0.0 && state.pain_debounce <= now && powerups.invuln_until < now {
                let path = if host.random() < 0.5 { "player/burn2.wav" } else { "player/burn1.wav" };
                host.sound(&actor, path, 2);
                state.pain_debounce = now + 1.0;
            }
            q2_environment_damage(host, &actor, ((if suit { 1 } else { 3 }) * water) as f64, 19, 0);
        }
        if (movement.water_type & 16) != 0 && !suit {
            q2_environment_damage(host, &actor, water as f64, 18, 0);
        }
        extra.slime_debounce = now + 0.1;
    }
}

/// `q2RereleaseFallingDamage` execution: consumes `extra.impact_delta`
/// before the dead/grapple/water gates, resets the bob, applies the
/// landmark cap and crater damage (means 22), and noises after any
/// non-footstep fall while the player still has health.
pub fn q2_rerelease_falling_damage_exec(
    host: &mut dyn Q2WorldEffectsHost,
    actor: &ActorId,
    state: &mut Q2PlayerState,
    movement: &Q2PlayerMovement,
    extra: &mut Q2RereleaseEnvironmentExtra,
    deathmatch: bool,
    deathmatch_no_fall_damage: bool,
    frame_seconds: f64,
) {
    let now = host.now();
    let impact = extra.impact_delta;
    extra.impact_delta = 0.0;
    if state.dead
        || state.noclip
        || state.spectator
        || host.combat_health(actor).unwrap_or(0.0) <= 0.0
        || movement.water_level == 3
        || extra.grapple_released_until >= now
        || extra.grapple_attached
    {
        return;
    }
    let mut delta = crate::q2_rerelease_environment::fall_delta(impact, movement.water_level);
    if delta < 1.0 {
        return;
    }
    state.bob_time = 0.0;
    if state.landmark_free_fall {
        delta = landmark_fall_cap(delta);
        state.landmark_free_fall = false;
        state.landmark_noise_time = now + 0.1;
    }
    if delta < 15.0 {
        if !extra.on_ladder {
            state.event = "q2:footstep".to_string();
        }
        return;
    }
    state.fall_value = (delta * 0.5).min(40.0);
    state.fall_time = now + 0.3 + (0.1 - frame_seconds);
    if delta > 30.0 {
        state.event = if delta >= 55.0 { "q2:fall-far" } else { "q2:fall" }.to_string();
        state.pain_debounce = now + frame_seconds;
        if !deathmatch || !deathmatch_no_fall_damage {
            let amount = (((delta - 30.0) / 2.0).trunc() as i32).max(1);
            q2_environment_damage(host, actor, amount as f64, 22, 0);
        }
    } else {
        state.event = "q2:fall-short".to_string();
    }
    if host.combat_health(actor).unwrap_or(0.0) != 0.0 {
        let origin = host.body_origin(actor);
        host.noise(actor, origin);
    }
}
