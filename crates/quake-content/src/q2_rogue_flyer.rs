// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue flyer constants.
//! Port of the constants in
//! `src/content/q2/missionpacks/monsters/flyer.ts`: bounds and
//! kamikaze parameters.

/// Rogue flyer bounds.
pub const FLYER_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 16.0]);

/// Kamikaze mass cutoff.
pub const KAMIKAZE_MASS: f64 = 50.0;

/// Kamikaze trigger distance.
pub const KAMIKAZE_DISTANCE: f64 = 90.0;

/// Kamikaze damage.
pub const KAMIKAZE_DAMAGE: i32 = 50;

/// Move selection by mass.
pub fn flyer_run_move(mass: f64, stand_ground: bool) -> &'static str {
    if mass > KAMIKAZE_MASS {
        "flyer_move_kamikaze"
    } else if stand_ground {
        "flyer_move_stand"
    } else {
        "flyer_move_run"
    }
}

/// Kamikaze check.
pub fn kamikaze_detonates(distance: f64) -> bool {
    distance < KAMIKAZE_DISTANCE
}

// ---------------------------------------------------------------------------
// Full `flyer.ts` run/stand/melee/blocked/kamikaze behavior.
// HOST REMAINDER (documented, not faked): carrier slot bookkeeping,
// damage/explosion emissions and actor removal stay host-bound.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Kamikaze classname / kind / mass.
pub const KAMIKAZE_CLASSNAME: &str = "monster_kamikaze";
pub const KAMIKAZE_KIND: &str = "kamikaze";
/// Kamikaze mass.
pub const KAMIKAZE_MASS_EXACT: f64 = 100.0;
/// Kamikaze initialize effects bit (`effects |= 16`).
pub const KAMIKAZE_EFFECTS: i32 = 16;
/// Kamikaze explosion sound.
pub const KAMIKAZE_SOUND: &str = "flyer/flydeth1.wav";
/// Kamikaze idle sound (emitted at initialize).
pub const KAMIKAZE_IDLE_SOUND: &str = "flyer/flyidle1.wav";
/// Kamikaze explosion effect.
pub const KAMIKAZE_EFFECT: &str = "q2:rocket-explosion";
/// Post-kamikaze effect backtrack (`origin - velocity * 0.02`).
pub const KAMIKAZE_BACKTRACK: f64 = 0.02;
/// Carrier commander classname for `returnSlot`.
pub const KAMIKAZE_COMMANDER: &str = "monster_carrier";

/// `stand`/`walk`/`melee` for kamikaze mass: `> 50` runs instead.
pub fn flyer_stand_move(mass: f64) -> &'static str {
    if mass > KAMIKAZE_MASS { "flyer_move_kamikaze" } else { "flyer_move_stand" }
}
pub fn flyer_walk_move(mass: f64) -> &'static str {
    if mass > KAMIKAZE_MASS { "flyer_move_kamikaze" } else { "flyer_move_walk" }
}
pub fn flyer_melee_move(mass: f64) -> &'static str {
    if mass > KAMIKAZE_MASS { "flyer_move_kamikaze" } else { "flyer_move_start_melee" }
}

/// `attack`: `> 50` runs; otherwise straight (`attack2`) vs sliding
/// (`attack3`) by `chance = skill == 0 ? 0 : 1 - 0.5 / skill`.
pub fn flyer_attack_chance(skill: i32) -> f64 {
    if skill == 0 {
        0.0
    } else {
        1.0 - 0.5 / skill as f64
    }
}

/// `attack` straight test (`random > chance`).
pub fn flyer_attack_straight(skill: i32, random: f64) -> bool {
    random > flyer_attack_chance(skill)
}

/// `attack` sliding outcome: `attackState = "sliding"`, lefty coin flip.
pub fn flyer_attack_slide_move() -> &'static str {
    "flyer_move_attack3"
}
/// `attack` straight outcome: `attackState = "straight"`.
pub fn flyer_attack_straight_move() -> &'static str {
    "flyer_move_attack2"
}

/// `pain`: only the mass-50 flyer takes the base pain.
pub fn flyer_pain_taken(mass: f64) -> bool {
    mass == 50.0
}

/// `kamikazeCheck`: detonate when the target is gone (or lost) or
/// within 90. `target_present` covers `enemy !== null && isLive`.
pub fn kamikaze_check_detonates(target_present: bool, distance: f64) -> bool {
    !target_present || kamikaze_detonates(distance)
}

/// `blocked` for the exact kamikaze mass (100): `kamikazeCheck` then
/// the rocket-explosion effect + removal when still live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyerBlockedOutcome {
    /// Mass 100 and detonated/removed; caller removes the actor.
    Detonate,
    /// Mass 100 but still live after `kamikazeCheck` (effects, then
    /// removal); the source also returns `true`.
    DetonateLive,
    /// Non-100 mass: blocked-shot roll applies.
    ShotCheck,
}

/// `blocked`: mass 100 detonates; anything else is the shot check
/// (rerelease: never; classic: the rogue blocked roll).
pub fn flyer_blocked_mass(mass: f64, still_live: bool) -> FlyerBlockedOutcome {
    if mass == KAMIKAZE_MASS_EXACT {
        if still_live {
            FlyerBlockedOutcome::DetonateLive
        } else {
            FlyerBlockedOutcome::Detonate
        }
    } else {
        FlyerBlockedOutcome::ShotCheck
    }
}

/// `blocked` shot-check result for non-100 mass by edition.
pub fn flyer_blocked_shot(mass: f64, rerelease: bool, rogue_roll_would_fire: bool) -> bool {
    if mass == KAMIKAZE_MASS_EXACT {
        true
    } else if rerelease {
        false
    } else {
        rogue_roll_would_fire
    }
}

/// Post-detonation effect origin (`origin - velocity * 0.02`).
pub fn kamikaze_effect_origin(origin: Vec3, velocity: Vec3) -> Vec3 {
    [
        origin[0] - velocity[0] * KAMIKAZE_BACKTRACK,
        origin[1] - velocity[1] * KAMIKAZE_BACKTRACK,
        origin[2] - velocity[2] * KAMIKAZE_BACKTRACK,
    ]
}

/// `returnSlot`: the carrier commander gets its slot back.
pub fn kamikaze_returns_slot(commander_classname: &str) -> bool {
    commander_classname == KAMIKAZE_COMMANDER
}

/// `flyer_setstart` move + next-move stamp.
pub fn flyer_setstart_move() -> &'static str {
    "flyer_move_start"
}
/// `flyer_nextmove`: next stamp `"run"` -> run, else no-op.
pub fn flyer_nextmove(next: &str) -> Option<&'static str> {
    if next == "run" {
        Some("flyer_move_run")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flyer_constants() {
        assert_eq!(FLYER_BOUNDS.1[2], 16.0);
        assert_eq!(flyer_run_move(51.0, false), "flyer_move_kamikaze");
        assert_eq!(flyer_run_move(50.0, true), "flyer_move_stand");
        assert_eq!(flyer_run_move(50.0, false), "flyer_move_run");
        assert!(kamikaze_detonates(89.0));
        assert!(!kamikaze_detonates(90.0));
        assert_eq!(KAMIKAZE_DAMAGE, 50);
    }
}
