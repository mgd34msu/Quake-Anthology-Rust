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
