// SPDX-License-Identifier: GPL-2.0-or-later
//! Armagon targeting.
//! Port of `src/content/q1/missionpacks/monsters/armagon.ts`
//! (`armagonDefinition`): turn quanta and spec constants.

/// Turn quantum degrees.
pub const ARMAGON_TURN_QUANTUM: f64 = 9.0;

/// Turn deadband degrees.
pub const ARMAGON_TURN_DEADBAND: f64 = 5.0;

/// `turn`: 9-degree steps inside 10 degrees converge on target.
pub fn armagon_turn(current: f64, difference: f64, target: f64) -> f64 {
    if difference.abs() < 10.0 {
        target
    } else if difference > 5.0 {
        current + 9.0
    } else if difference < -5.0 {
        current - 9.0
    } else {
        target
    }
}

/// Idle sound interval seconds.
pub const IDLE_SOUND_INTERVAL: f64 = 3.0;

/// Final death: gib stage gate at 25, explosion z 80, wait 5.
pub const ARMAGON_GIB_STAGES: i32 = 25;
pub const ARMAGON_DEATH_Z: f64 = 80.0;
/// Missile/laser race.
pub fn armagon_missile_pick(r: f64) -> &'static str {
    if r < 0.5 { "armagon_watk1" } else { "armagon_wlaseratk1" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armagon_targeting() {
        assert_eq!(armagon_turn(0.0, 3.0, 40.0), 40.0);
        assert_eq!(armagon_turn(0.0, 20.0, 40.0), 9.0);
        assert_eq!(armagon_turn(0.0, -20.0, 40.0), -9.0);
        // 5.5 is inside the 10-degree deadband, so TS converges to target.
        assert_eq!(armagon_turn(0.0, 5.5, 40.0), 40.0);
        assert_eq!(armagon_turn(0.0, 15.0, 40.0), 9.0);
        assert_eq!(armagon_turn(0.0, -15.0, 40.0), -9.0);
        assert_eq!(IDLE_SOUND_INTERVAL, 3.0);
        assert_ne!(armagon_turn(0.0, 20.0, 40.0), 40.0);
    }
}
