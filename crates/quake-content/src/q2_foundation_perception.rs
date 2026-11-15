// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation perception kernels. Pure core of
//! `src/content/q2/foundation/monsters/perception.ts` (`defaultCheckAttack`
//! ranges and chance profiles). Trace and entity wiring stay host-bound.

/// Normal attack chance profile.
pub const NORMAL_STAND: f64 = 0.7;
pub const NORMAL_MELEE: f64 = 0.4;
pub const NORMAL_NEAR: f64 = 0.25;
pub const NORMAL_MID: f64 = 0.06;
pub const NORMAL_FAR: f64 = 0.0;
pub const NORMAL_STRAFE: f64 = 1.0;
/// Melee reach: rerelease 20, classic 80.
pub fn melee_reach(rerelease: bool) -> f64 {
    if rerelease {
        20.0
    } else {
        80.0
    }
}
/// Rerelease ranged tiers: <=20 melee, <=440 near, <=940 mid, else far.
pub fn rerelease_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        NORMAL_STAND
    } else if distance <= 20.0 {
        NORMAL_MELEE
    } else if distance <= 440.0 {
        NORMAL_NEAR
    } else if distance <= 940.0 {
        NORMAL_MID
    } else {
        NORMAL_FAR
    }
}
/// Classic ranged tiers: standing 0.4, <500 0.1, <1000 0.02, else 0.
pub fn classic_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if distance < 500.0 {
        0.1
    } else if distance < 1000.0 {
        0.02
    } else {
        0.0
    }
}
/// Classic skill multiplier: skill 0 -> 0.5x, skill >= 2 -> 2x, else 1x.
pub fn skill_scale(skill: i32) -> f64 {
    if skill == 0 {
        0.5
    } else if skill >= 2 {
        2.0
    } else {
        1.0
    }
}
/// Classic ranged gate: distance >= 1000 refuses.
pub const CLASSIC_RANGE_GATE: f64 = 1000.0;
/// Classic attack cooldown after firing: 2 * random.
pub fn classic_cooldown(random: f64) -> f64 {
    2.0 * random
}
/// Skill-0 melee refusal roll (floor(random*4) != 0 refuses).
pub const SKILL0_DICE: f64 = 4.0;
/// Blind fire delay gate (<= 20).
pub const BLIND_DELAY: f64 = 20.0;

#[cfg(test)]
mod perception_tests {
    use super::*;

    #[test]
    fn profiles() {
        assert_eq!(NORMAL_STAND, 0.7);
        assert_eq!(NORMAL_MELEE, 0.4);
        assert_eq!(NORMAL_NEAR, 0.25);
        assert_eq!(NORMAL_MID, 0.06);
        assert_eq!(NORMAL_FAR, 0.0);
        assert_eq!(rerelease_chance(true, 10.0), 0.7);
        assert_eq!(rerelease_chance(false, 10.0), 0.4);
        assert_eq!(rerelease_chance(false, 400.0), 0.25);
        assert_eq!(rerelease_chance(false, 900.0), 0.06);
        assert_eq!(rerelease_chance(false, 2000.0), 0.0);
        assert_eq!(classic_chance(true, 10.0), 0.4);
        assert_eq!(classic_chance(false, 400.0), 0.1);
        assert_eq!(classic_chance(false, 900.0), 0.02);
        assert_eq!(classic_chance(false, 2000.0), 0.0);
        assert_eq!(skill_scale(0), 0.5);
        assert_eq!(skill_scale(1), 1.0);
        assert_eq!(skill_scale(2), 2.0);
        assert_eq!(skill_scale(3), 2.0);
        assert_eq!(melee_reach(true), 20.0);
        assert_eq!(melee_reach(false), 80.0);
        assert_eq!(classic_cooldown(0.5), 1.0);
        assert_eq!(CLASSIC_RANGE_GATE, 1000.0);
        assert_eq!(SKILL0_DICE, 4.0);
        assert_eq!(BLIND_DELAY, 20.0);
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): runner + perception decisions from
// `foundation/monsters/index.ts` and `perception.ts`.
// ---------------------------------------------------------------------------

/// Player-trail cap: 8 points.
pub const TRAIL_CAP: usize = 8;
/// Hostile stamp window after sighting: 1 s.
pub const HOSTILE_WINDOW: f64 = 1.0;
/// Sound-target freshness: 5 s.
pub const SOUND_FRESH: f64 = 5.0;

/// Sight recent window: classic 0.1 s, rerelease one frame.
pub fn sight_recent(now: f64, sight_time: Option<f64>, classic: bool, frame_seconds: f64) -> bool {
    match sight_time {
        Some(t) => {
            if classic {
                t >= now - 0.1
            } else {
                t >= now - frame_seconds
            }
        }
        None => false,
    }
}

/// `targetable`: live, alive, observed, and (visible or disguise violation).
pub fn targetable(live: bool, health: f64, notarget: bool, violating: bool) -> bool {
    live && health > 0.0 && (!notarget || violating)
}

/// Classic visual candidate gates.
pub fn visual_candidate_classic(
    distance: f64,
    light_level: Option<f64>,
    visible: bool,
    hostile_until: f64,
    now: f64,
    in_front: bool,
    good_guy: bool,
) -> bool {
    if distance >= 1000.0 {
        return false;
    }
    if let Some(light) = light_level {
        if light <= 5.0 {
            return false;
        }
    }
    if !visible {
        return false;
    }
    if distance >= 80.0 && distance < 500.0 && hostile_until < now && !in_front {
        return false;
    }
    if distance >= 500.0 && !in_front {
        return false;
    }
    !good_guy
}

/// Rerelease visual candidate gates.
pub fn visual_candidate_rerelease(
    distance: f64,
    hostile_until: f64,
    now: f64,
    spawnflags_suicide: bool,
    visible: bool,
    in_front: bool,
) -> bool {
    if distance > 940.0 {
        return false;
    }
    if distance <= 440.0 && hostile_until >= now && !spawnflags_suicide {
        return true;
    }
    visible && (distance <= 20.0 || in_front)
}

/// `findTarget` combat-point gate: combat points block attacks.
pub fn combat_point_blocks(combat_point: bool, rerelease: bool, target_distance: f64, has_enemy: bool) -> bool {
    if !combat_point {
        return false;
    }
    if !rerelease {
        return true;
    }
    has_enemy && target_distance > 100.0
}

/// `checkAttack` sound-target freshness gate: fresh (<5 s) refuses.
pub fn sound_target_fresh(now: f64, sound_time: f64) -> bool {
    now - sound_time <= SOUND_FRESH
}

/// Reroll for direction chase: rerelease requires an idle random change.
pub fn move_reroll(now: f64, random_change_time: f64, charging: bool, alternate_fly: bool, random: f64) -> bool {
    now >= random_change_time && !charging && !alternate_fly && (random * 4.0).floor() == 1.0
}

/// `closeEnough` with the 2-unit widening.
pub fn close_enough(
    body_origin: [f64; 3],
    body_min: [f64; 3],
    body_max: [f64; 3],
    target_origin: [f64; 3],
    target_min: [f64; 3],
    target_max: [f64; 3],
    distance: f64,
) -> bool {
    let d = distance + 2.0;
    let axis = |b0: f64, b1: f64, t0: f64, t1: f64| -> bool { t0 <= b1 + d && t1 >= b0 - d };
    axis(
        body_origin[0] + body_min[0],
        body_origin[0] + body_max[0],
        target_origin[0] + target_min[0],
        target_origin[0] + target_max[0],
    ) && axis(
        body_origin[1] + body_min[1],
        body_origin[1] + body_max[1],
        target_origin[1] + target_min[1],
        target_origin[1] + target_max[1],
    ) && axis(
        body_origin[2] + body_min[2],
        body_origin[2] + body_max[2],
        target_origin[2] + target_min[2],
        target_origin[2] + target_max[2],
    )
}

/// Classic pursuit reach: straight distance within step.
pub fn pursuit_reached_classic(d1: f64, step: f64) -> bool {
    d1 <= step
}

/// Rerelease pursuit reach: last sighting inside the mover bounds.
pub fn pursuit_reached_rerelease(sighting: [f64; 3], body_origin: [f64; 3], body_min: [f64; 3], body_max: [f64; 3]) -> bool {
    sighting[0] >= body_origin[0] + body_min[0]
        && sighting[0] <= body_origin[0] + body_max[0]
        && sighting[1] >= body_origin[1] + body_min[1]
        && sighting[1] <= body_origin[1] + body_max[1]
        && sighting[2] >= body_origin[2] + body_min[2]
        && sighting[2] <= body_origin[2] + body_max[2]
}

/// Hostile deadline after a sighting.
pub fn hostile_deadline(now: f64) -> f64 {
    now + HOSTILE_WINDOW
}

/// Blind-fire fallback: behind-0.1 s prediction.
pub fn blind_prediction(origin: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + velocity[0] * -0.1,
        origin[1] + velocity[1] * -0.1,
        origin[2] + velocity[2] * -0.1,
    ]
}

#[cfg(test)]
mod perception_live_tests {
    use super::*;

    #[test]
    fn sight_and_targets() {
        assert!(sight_recent(2.0, Some(1.95), true, 0.1));
        assert!(!sight_recent(2.0, Some(1.8), true, 0.1));
        assert!(!sight_recent(2.0, None, true, 0.1));
        assert!(targetable(true, 100.0, false, false));
        assert!(!targetable(true, 0.0, false, false));
        assert!(targetable(true, 100.0, true, true));
        assert!(!targetable(true, 100.0, true, false));
        assert!(visual_candidate_classic(100.0, Some(10.0), true, 3.0, 2.0, false, false));
        assert!(!visual_candidate_classic(100.0, Some(10.0), true, 1.0, 2.0, false, false));
        assert!(!visual_candidate_classic(100.0, Some(5.0), true, 3.0, 2.0, true, false));
        assert!(!visual_candidate_classic(1100.0, Some(10.0), true, 3.0, 2.0, true, false));
        assert!(visual_candidate_rerelease(100.0, 3.0, 2.0, false, false, false));
        assert!(visual_candidate_rerelease(100.0, 1.0, 2.0, false, true, true));
        assert!(!visual_candidate_rerelease(1000.0, 3.0, 2.0, false, true, true));
        assert!(combat_point_blocks(true, false, 10.0, false));
        assert!(combat_point_blocks(true, true, 150.0, true));
        assert!(!combat_point_blocks(true, true, 50.0, true));
        assert!(sound_target_fresh(10.0, 6.0));
        assert!(!sound_target_fresh(10.0, 4.0));
        assert!(move_reroll(2.0, 1.0, false, false, 0.25));
        assert!(!move_reroll(2.0, 1.0, true, false, 0.25));
        assert!(close_enough(
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            [20.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            0.0
        ));
        assert!(!close_enough(
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            [100.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0],
            0.0
        ));
        assert!(pursuit_reached_classic(5.0, 10.0));
        assert!(pursuit_reached_rerelease(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0]
        ));
        assert!(!pursuit_reached_rerelease(
            [20.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -16.0],
            [16.0, 16.0, 32.0]
        ));
        assert_eq!(hostile_deadline(2.0), 3.0);
        assert_eq!(blind_prediction([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]), [-10.0, 0.0, 0.0]);
        assert_eq!(TRAIL_CAP, 8);
        assert_eq!(HOSTILE_WINDOW, 1.0);
    }
}
