// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease environment kernels. Pure core of
//! `src/content/q2/rerelease/environment.ts`: water transitions, drowning,
//! and falling-damage formulas are exact.

/// Air refill time.
pub const AIR_FULL: f64 = 12.0;
/// Breather/suit air time.
pub const AIR_PROTECTED: f64 = 10.0;
/// Drown tick interval.
pub const DROWN_INTERVAL: f64 = 1.0;
/// Drown damage step.
pub const DROWN_STEP: i32 = 2;
/// Drown damage cap.
pub const DROWN_CAP: i32 = 15;
/// Slime debounce.
pub const SLIME_DEBOUNCE: f64 = 0.1;
/// Wade sound cycle.
pub const WADE_SOUNDS: i32 = 3;
/// Water entry flag.
pub const FL_INWATER: i32 = 8;
/// Lava water type bit.
pub const WT_LAVA: i32 = 8;
/// Slime water type bit.
pub const WT_SLIME: i32 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaterTransition {
    None,
    Enter,
    Exit,
    Under,
    Surface,
}

/// Water transition from old/new water levels.
pub fn water_transition(old: i32, new: i32) -> WaterTransition {
    if old == 0 && new != 0 {
        WaterTransition::Enter
    } else if old != 0 && new == 0 {
        WaterTransition::Exit
    } else if old != 3 && new == 3 {
        WaterTransition::Under
    } else if old == 3 && new != 3 {
        WaterTransition::Surface
    } else {
        WaterTransition::None
    }
}

/// Gasp choice: gasp1 when air finished, gasp2 within 11s of it.
pub fn gasp_sound(air_finished: f64, now: f64) -> Option<&'static str> {
    if air_finished < now {
        Some("player/gasp1.wav")
    } else if air_finished < now + 11.0 {
        Some("player/gasp2.wav")
    } else {
        None
    }
}

/// Wade sound: 1 + trunc(now) % 3.
pub fn wade_sound(now: f64) -> String {
    format!(
        "player/wade{}.wav",
        1 + ((now.trunc() as i64) % WADE_SOUNDS as i64) as i32
    )
}

/// Drowning damage: +2 up to 15.
pub fn drown_damage(current: i32) -> i32 {
    (current + DROWN_STEP).min(DROWN_CAP)
}

/// Wade depth sound when drowning starts.
pub fn drown_sound(health: i32, damage: i32, gurp: bool) -> &'static str {
    if health <= damage {
        "*drown1.wav"
    } else if gurp {
        "*gurp2.wav"
    } else {
        "*gurp1.wav"
    }
}

/// Air refill after leaving water.
pub fn air_after_exit() -> f64 {
    AIR_FULL
}

/// Lava damage: (suit ? 1 : 3) * water level.
pub fn lava_damage(water: i32, suit: bool) -> i32 {
    (if suit { 1 } else { 3 }) * water
}

/// Slime damage: water level, blocked by suit.
pub fn slime_damage(water: i32, suit: bool) -> i32 {
    if suit {
        0
    } else {
        water
    }
}

/// Falling delta: impact^2 * 0.0001, water-scaled.
pub fn fall_delta(impact: f64, water: i32) -> f64 {
    let mut delta = impact * impact * 0.0001;
    if water == 2 {
        delta *= 0.25;
    } else if water == 1 {
        delta *= 0.5;
    }
    delta
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FallOutcome {
    None,
    Step,
    Short,
    Fall,
    Far,
}

/// Fall outcome from the delta.
pub fn fall_outcome(delta: f64) -> FallOutcome {
    if delta < 1.0 {
        FallOutcome::None
    } else if delta < 15.0 {
        FallOutcome::Step
    } else if delta <= 30.0 {
        FallOutcome::Short
    } else if delta < 55.0 {
        FallOutcome::Fall
    } else {
        FallOutcome::Far
    }
}

/// Fall damage: max(1, (delta - 30) / 2) for hard falls.
pub fn fall_damage(delta: f64) -> i32 {
    if delta > 30.0 {
        ((delta - 30.0) / 2.0).trunc().max(1.0) as i32
    } else {
        0
    }
}

/// Landmark free-fall cap: 30.
pub fn free_fall_delta(delta: f64) -> f64 {
    delta.min(30.0)
}

/// Fall value: min(delta * 0.5, 40).
pub fn fall_value(delta: f64) -> f64 {
    (delta * 0.5).min(40.0)
}

// ---------------------------------------------------------------------------
// Live sequencing (`environment.ts` `q2RereleaseWorldEffects` /
// `q2RereleaseFallingDamage`). Kernels above are the pure decisions;
// this layer preserves the source order of sound/noise/damage. Host
// random coins arrive as inputs; entity mutation stays host-owned.
// ---------------------------------------------------------------------------

/// Ordered rerelease environment event (TS emits in source order).
#[derive(Clone, Debug, PartialEq)]
pub enum RereleaseEnvEvent {
    Sound { path: String, channel: i32 },
    Noise,
    Damage { amount: i32, means: i32, flags: i32 },
    FlagWet(bool),
}

/// Mutable world-effects state (`Q2PlayerState` water fields plus the
/// rerelease `slimeDebounce` on the extra state).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseEffectsState {
    pub old_water_level: i32,
    pub air_finished: f64,
    pub next_drown_time: f64,
    pub drown_damage: i32,
    pub pain_debounce: f64,
    pub breather_sound: i32,
    pub slime_debounce: f64,
    pub wet: bool,
}

impl Default for RereleaseEffectsState {
    fn default() -> Self {
        Self {
            old_water_level: 0,
            air_finished: 0.0,
            next_drown_time: 0.0,
            drown_damage: DROWN_STEP,
            pain_debounce: 0.0,
            breather_sound: 0,
            slime_debounce: 0.0,
            wet: false,
        }
    }
}

/// World-effects inputs (`Q2CharacterContext` subset). `gurp_coin` and
/// `burn_coin` are the host-random 50/50 rolls (`gurp2`/`burn2` when true).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseEffectsInputs {
    pub water_level: i32,
    pub water_type: i32,
    pub now: f64,
    pub health: f64,
    pub breather_until: f64,
    pub enviro_until: f64,
    pub invulnerability_until: f64,
    pub noclip: bool,
    pub spectator: bool,
    pub gurp_coin: bool,
    pub burn_coin: bool,
}

fn breather_cycle(breather_until: f64, now: f64) -> bool {
    (((breather_until - now) * 1000.0).round() as i64).rem_euclid(2500) == 0
}

/// `q2RereleaseWorldEffects` sequencing. Returns events in source order
/// and the next state. The noclip/spectator early-out writes
/// `air_finished = now + 12` only.
pub fn q2_rerelease_world_effects(state: &mut RereleaseEffectsState, inputs: &RereleaseEffectsInputs) -> Vec<RereleaseEnvEvent> {
    let now = inputs.now;
    if inputs.noclip || inputs.spectator {
        state.air_finished = air_after_exit();
        return Vec::new();
    }
    let water = inputs.water_level;
    let old = state.old_water_level;
    let mut events: Vec<RereleaseEnvEvent> = Vec::new();
    let breather = inputs.breather_until > now;
    let suit = inputs.enviro_until > now;
    state.old_water_level = water;
    if old == 0 && water != 0 {
        events.push(RereleaseEnvEvent::Noise);
        events.push(RereleaseEnvEvent::Sound {
            path: if (inputs.water_type & WT_LAVA) != 0 { "player/lava_in.wav".to_string() } else { "player/watr_in.wav".to_string() },
            channel: 4,
        });
        state.wet = true;
        events.push(RereleaseEnvEvent::FlagWet(true));
    }
    if old != 0 && water == 0 {
        events.push(RereleaseEnvEvent::Noise);
        events.push(RereleaseEnvEvent::Sound { path: "player/watr_out.wav".to_string(), channel: 4 });
        state.wet = false;
        events.push(RereleaseEnvEvent::FlagWet(false));
    }
    if old != 3 && water == 3 {
        events.push(RereleaseEnvEvent::Sound { path: "player/watr_un.wav".to_string(), channel: 4 });
    }
    if old == 3 && water != 3 && inputs.health > 0.0 {
        match gasp_sound(state.air_finished, now) {
            Some(path) => {
                // `gasp1` plays with a noise; `gasp2` does not.
                if path == "player/gasp1.wav" {
                    events.push(RereleaseEnvEvent::Sound { path: path.to_string(), channel: 2 });
                    events.push(RereleaseEnvEvent::Noise);
                } else {
                    events.push(RereleaseEnvEvent::Sound { path: path.to_string(), channel: 2 });
                }
            }
            None => {}
        }
    }
    if water == 3 {
        if breather || suit {
            state.air_finished = now + AIR_PROTECTED;
            if breather_cycle(inputs.breather_until, now) {
                events.push(RereleaseEnvEvent::Sound {
                    path: if state.breather_sound == 0 { "player/u_breath1.wav".to_string() } else { "player/u_breath2.wav".to_string() },
                    channel: 0,
                });
                state.breather_sound ^= 1;
                events.push(RereleaseEnvEvent::Noise);
            }
        }
        let health = inputs.health;
        if state.air_finished < now && state.next_drown_time < now && health > 0.0 {
            state.next_drown_time = now + DROWN_INTERVAL;
            state.drown_damage = drown_damage(state.drown_damage);
            let sound = if health <= state.drown_damage as f64 {
                "*drown1.wav"
            } else if inputs.gurp_coin {
                "*gurp2.wav"
            } else {
                "*gurp1.wav"
            };
            events.push(RereleaseEnvEvent::Sound { path: sound.to_string(), channel: 2 });
            state.pain_debounce = now;
            events.push(RereleaseEnvEvent::Damage { amount: state.drown_damage, means: 17, flags: 2 });
        } else if state.air_finished <= now + 3.0 && state.next_drown_time < now {
            events.push(RereleaseEnvEvent::Sound { path: wade_sound(now), channel: 2 });
            state.next_drown_time = now + DROWN_INTERVAL;
        }
    } else {
        state.air_finished = air_after_exit();
        state.drown_damage = DROWN_STEP;
    }
    if water != 0 && (inputs.water_type & (WT_LAVA | WT_SLIME)) != 0 && state.slime_debounce <= now {
        if (inputs.water_type & WT_LAVA) != 0 {
            if inputs.health > 0.0 && state.pain_debounce <= now && inputs.invulnerability_until < now {
                events.push(RereleaseEnvEvent::Sound {
                    path: if inputs.burn_coin { "player/burn2.wav".to_string() } else { "player/burn1.wav".to_string() },
                    channel: 2,
                });
                state.pain_debounce = now + 1.0;
            }
            events.push(RereleaseEnvEvent::Damage {
                amount: lava_damage(water, suit),
                means: 19,
                flags: 0,
            });
        }
        if (inputs.water_type & WT_SLIME) != 0 && !suit {
            events.push(RereleaseEnvEvent::Damage {
                amount: slime_damage(water, suit),
                means: 18,
                flags: 0,
            });
        }
        state.slime_debounce = now + SLIME_DEBOUNCE;
    }
    events
}

/// Falling-damage inputs (`q2RereleaseFallingDamage`). `impact_delta`
/// is consumed (the host stores it as `extra.impactDelta`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseFallingInputs {
    pub impact_delta: f64,
    pub water_level: i32,
    pub dead: bool,
    pub noclip: bool,
    pub spectator: bool,
    pub health: f64,
    pub grapple_released_until: f64,
    pub grapple_attached: bool,
    pub landmark_free_fall: bool,
    pub on_ladder: bool,
    /// Deathmatch without the no-fall-damage option applies damage.
    pub deathmatch_no_fall_damage: bool,
    pub mode_deathmatch: bool,
    pub now: f64,
    pub frame_seconds: f64,
    pub prev_fall_value: f64,
    pub prev_fall_time: f64,
}

/// `q2RereleaseFallingDamage` sequencing outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseFallingOutcome {
    pub consumed_impact: f64,
    pub bob_reset: bool,
    pub event: Option<&'static str>,
    pub fall_value: f64,
    pub fall_time: f64,
    /// `(amount, means 22)` on heavy falls when damage applies.
    pub damage: Option<(i32, i32)>,
    /// Pain-debounce write on heavy falls (`now + frame_seconds`).
    pub pain_debounce: Option<f64>,
    pub landmark_noise_time: Option<f64>,
    pub landmark_free_fall: bool,
    pub noise: bool,
}

/// Port of `q2RereleaseFallingDamage`. Guards skip entirely (impact
/// still consumed); a sub-1 delta returns after the guard; otherwise
/// the bob resets and the landmark cap, footstep/short/heavy branches
/// run in source order.
pub fn q2_rerelease_falling_damage(inputs: &RereleaseFallingInputs) -> RereleaseFallingOutcome {
    let now = inputs.now;
    let base = RereleaseFallingOutcome {
        consumed_impact: inputs.impact_delta,
        bob_reset: false,
        event: None,
        fall_value: inputs.prev_fall_value,
        fall_time: inputs.prev_fall_time,
        damage: None,
        pain_debounce: None,
        landmark_noise_time: None,
        landmark_free_fall: inputs.landmark_free_fall,
        noise: false,
    };
    if inputs.dead
        || inputs.noclip
        || inputs.spectator
        || inputs.health <= 0.0
        || inputs.water_level == 3
        || inputs.grapple_released_until >= now
        || inputs.grapple_attached
    {
        return base;
    }
    let delta = fall_delta(inputs.impact_delta, inputs.water_level);
    if delta < 1.0 {
        return base;
    }
    let mut outcome = base.clone();
    outcome.consumed_impact = inputs.impact_delta;
    outcome.bob_reset = true;
    let mut delta = delta;
    if inputs.landmark_free_fall {
        delta = free_fall_delta(delta);
        outcome.landmark_free_fall = false;
        outcome.landmark_noise_time = Some(now + 0.1);
    }
    if delta < 15.0 {
        if !inputs.on_ladder {
            outcome.event = Some("q2:footstep");
        }
        outcome.consumed_impact = inputs.impact_delta;
        return outcome;
    }
    outcome.fall_value = fall_value(delta);
    outcome.fall_time = now + 0.3 + (0.1 - inputs.frame_seconds);
    if delta > 30.0 {
        outcome.event = Some(if delta >= 55.0 { "q2:fall-far" } else { "q2:fall" });
        outcome.pain_debounce = Some(now + inputs.frame_seconds);
        if !inputs.mode_deathmatch || !inputs.deathmatch_no_fall_damage {
            outcome.damage = Some((fall_damage(delta), 22));
        }
    } else {
        outcome.event = Some("q2:fall-short");
    }
    outcome.noise = inputs.health != 0.0;
    outcome
}

#[cfg(test)]
mod q2_rerelease_environment_tests {
    use super::*;

    #[test]
    fn water() {
        assert_eq!(water_transition(0, 2), WaterTransition::Enter);
        assert_eq!(water_transition(2, 0), WaterTransition::Exit);
        assert_eq!(water_transition(2, 3), WaterTransition::Under);
        assert_eq!(water_transition(3, 2), WaterTransition::Surface);
        assert_eq!(water_transition(2, 2), WaterTransition::None);
        assert_eq!(gasp_sound(5.0, 10.0), Some("player/gasp1.wav"));
        assert_eq!(gasp_sound(15.0, 10.0), Some("player/gasp2.wav"));
        assert_eq!(gasp_sound(25.0, 10.0), None);
        assert_eq!(wade_sound(10.7), "player/wade2.wav");
        assert_eq!(drown_damage(2), 4);
        assert_eq!(drown_damage(14), 15);
        assert_eq!(drown_damage(15), 15);
        assert_eq!(drown_sound(5, 10, false), "*drown1.wav");
        assert_eq!(drown_sound(20, 10, true), "*gurp2.wav");
        assert_eq!(air_after_exit(), 12.0);
        assert_eq!(lava_damage(3, true), 3);
        assert_eq!(lava_damage(3, false), 9);
        assert_eq!(slime_damage(3, true), 0);
        assert_eq!(slime_damage(3, false), 3);
    }

    #[test]
    fn falling() {
        assert_eq!(fall_delta(100.0, 0), 1.0);
        assert_eq!(fall_delta(100.0, 2), 0.25);
        assert_eq!(fall_delta(100.0, 1), 0.5);
        assert_eq!(fall_outcome(0.5), FallOutcome::None);
        assert_eq!(fall_outcome(5.0), FallOutcome::Step);
        assert_eq!(fall_outcome(20.0), FallOutcome::Short);
        assert_eq!(fall_outcome(40.0), FallOutcome::Fall);
        assert_eq!(fall_outcome(60.0), FallOutcome::Far);
        assert_eq!(fall_damage(40.0), 5);
        assert_eq!(fall_damage(31.0), 1);
        assert_eq!(fall_damage(20.0), 0);
        assert_eq!(free_fall_delta(50.0), 30.0);
        assert_eq!(fall_value(100.0), 40.0);
        assert_eq!(fall_value(50.0), 25.0);
    }
}
