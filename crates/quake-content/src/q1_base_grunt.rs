// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base grunt/dog kernels. Pure core of
//! `src/content/q1/base/grunt.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// `walkBack` yaw: the monster faces away (yaw + 180).
pub fn walk_back_yaw(yaw: f64) -> f64 {
    yaw + 180.0
}

/// `armyFire` aim: enemy origin led by its velocity over 0.2s, relative to
/// the monster origin, normalized (a zero vector stays zero).
pub fn army_aim(
    enemy_origin: [f64; 3],
    enemy_velocity: [f64; 3],
    monster_origin: [f64; 3],
) -> [f64; 3] {
    let dx = (enemy_origin[0] - enemy_velocity[0] * ARMY_FIRE_LEAD) - monster_origin[0];
    let dy = (enemy_origin[1] - enemy_velocity[1] * ARMY_FIRE_LEAD) - monster_origin[1];
    let dz = (enemy_origin[2] - enemy_velocity[2] * ARMY_FIRE_LEAD) - monster_origin[2];
    let magnitude = (dx * dx + dy * dy + dz * dz).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [dx / magnitude, dy / magnitude, dz / magnitude]
    }
}

/// `dogLeap` velocity: forward * 300 plus 200 up.
pub fn dog_leap_velocity(forward: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * DOG_JUMP_FORWARD,
        forward[1] * DOG_JUMP_FORWARD,
        forward[2] * DOG_JUMP_FORWARD + DOG_JUMP_Z,
    ]
}

/// `dogLeap` origin lift: 1 unit up.
pub fn dog_leap_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 1.0]
}

/// `dogCheckAttack` vertical overlap: body feet at or below the enemy
/// top three-quarter line and head at or above the lower quarter line.
pub fn dog_check_vertical(
    body_origin_z: f64,
    body_min_z: f64,
    body_max_z: f64,
    target_origin_z: f64,
    target_min_z: f64,
    target_max_z: f64,
) -> bool {
    let height = target_max_z - target_min_z;
    body_origin_z + body_min_z <= target_origin_z + target_min_z + height * 0.75
        && body_origin_z + body_max_z >= target_origin_z + target_min_z + height * 0.25
}

/// `dogCheckAttack`: under 120 is a bite, otherwise a leap needs vertical
/// overlap and horizontal distance in [80, 150].
pub fn dog_check_attack(
    range_distance: f64,
    vertical: bool,
    horizontal: f64,
) -> Option<&'static str> {
    if range_distance < 120.0 {
        Some("melee")
    } else if vertical && horizontal >= 80.0 && horizontal <= 150.0 {
        Some("missile")
    } else {
        None
    }
}

/// `armyCheckAttack`: fires only when cooled down, under 1000 units, and
/// the roll beats the distance chance (roll >= chance holds fire).
pub fn army_check_attack(distance: f64, time: f64, attack_finished: f64, roll: f64) -> bool {
    if time < attack_finished || distance >= 1000.0 {
        return false;
    }
    roll < grunt_ranged_chance(distance)
}

/// `armyCheckAttack` strafe-side flip after committing: roll < 0.3.
pub fn army_lefty_flip(roll: f64) -> bool {
    roll < LEFTY_CHANCE
}

/// `armyPain` pause: r < 0.2 gives 0.6, otherwise 1.1.
pub fn army_pain_duration(rand: f64) -> f64 {
    if rand < 0.2 {
        0.6
    } else {
        1.1
    }
}

/// `armyPain` sound: r < 0.2 is pain1, otherwise pain2.
pub fn army_pain_sound(rand: f64) -> &'static str {
    if rand < 0.2 {
        "soldier/pain1.wav"
    } else {
        "soldier/pain2.wav"
    }
}

/// `armyPain` animation: r < 0.2 pain1, r < 0.6 painb, otherwise painc.
pub fn army_pain_frame(rand: f64) -> &'static str {
    if rand < 0.2 {
        "army_pain1"
    } else if rand < 0.6 {
        "army_painb1"
    } else {
        "army_painc1"
    }
}

/// `dogJumpTouch` damage: 10 + 10 * rand.
pub fn dog_jump_touch_damage(rand: f64) -> f64 {
    10.0 + 10.0 * rand
}

/// `dogJumpTouch` speed gate: strictly above 300.
pub fn dog_jump_touch_speed(speed: f64) -> bool {
    speed > 300.0
}

/// `dogJumpTouch` gated cooldown after a hit: time + 0.5.
pub fn dog_jump_touch_cooldown(time: f64) -> f64 {
    time + 0.5
}

/// `dogJumpTouch` landing: ledge edge keeps running, ground leaps again,
/// otherwise still falling.
pub fn dog_jump_touch_landing(check_bottom: bool, grounded: bool) -> Option<&'static str> {
    if check_bottom {
        Some("dog_run1")
    } else if grounded {
        Some("dog_leap1")
    } else {
        None
    }
}

/// `gruntAction` walk-back distances for the cdie frames.
pub fn grunt_frame_walk(name: &str) -> Option<f64> {
    match name {
        "army_cdie2" => Some(5.0),
        "army_cdie3" => Some(4.0),
        "army_cdie4" => Some(13.0),
        "army_cdie5" => Some(3.0),
        "army_cdie6" => Some(4.0),
        _ => None,
    }
}

/// `gruntAction` frames that drop the grunt shells.
pub fn grunt_frame_drops(name: &str) -> bool {
    matches!(name, "army_die3" | "army_cdie3")
}

/// `gruntAction` frame dispatch: `None` means not a grunt/dog frame.
pub fn grunt_frame_kind(name: &str) -> Option<&'static str> {
    match name {
        "army_atk5" => Some("army_fire"),
        "army_atk7" => Some("army_refire"),
        "army_die3" => Some("drop_shells"),
        "army_cdie2" | "army_cdie3" | "army_cdie4" | "army_cdie5" | "army_cdie6" => {
            Some("walk_back")
        }
        "dog_atta4" => Some("dog_bite"),
        "dog_leap2" => Some("dog_leap"),
        _ => None,
    }
}

/// Trooper melee damage roll: (r1+r2+r3)*8.
pub fn trooper_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    f((r1 + r2 + r3) * 8.0)
}
/// Grunt ranged chance ladder: dist <120 -> .9, <500 -> .4, else .05.
pub fn grunt_ranged_chance(distance: f64) -> f64 {
    if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    }
}
/// Dog bite damage: 10 + 10*r.
/// Army fire: lead 0.2, spread 0.1 pellets.
pub const ARMY_FIRE_LEAD: f64 = 0.2;
pub const ARMY_FIRE_SPREAD: f64 = 0.1;
/// Dog bite gate range.
pub const DOG_BITE_RANGE: f64 = 100.0;
/// Army check-attack chance by distance.
pub fn army_check_chance(distance: f64) -> f64 {
    if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    }
}

/// Dog bite damage roll gate helper.
pub fn dog_bite_damage(r: f64) -> f64 {
    f(10.0 + 10.0 * r)
}
/// Dog jump velocity: forward*300 + z 200.
pub const DOG_JUMP_FORWARD: f64 = 300.0;
pub const DOG_JUMP_Z: f64 = 200.0;
/// Dog pain branch: r > 0.5 -> pain1 else painb1.
pub fn dog_pain_frame(r: f64) -> &'static str {
    if r > 0.5 {
        "dog_pain1"
    } else {
        "dog_painb1"
    }
}
/// Grunt lefty flip chance.
pub const LEFTY_CHANCE: f64 = 0.3;
/// Melee attack finished: 1 + r.
pub fn attack_finished(r: f64) -> f64 {
    1.0 + r
}
/// Spawn time clamp for v5 grunt/dog cursors (pure index core).
pub fn legacy_frame(first: usize, index: usize) -> usize {
    first + index
}

#[cfg(test)]
mod q1_base_grunt_tests {
    use super::*;

    #[test]
    fn damage() {
        assert_eq!(trooper_damage(1.0, 1.0, 1.0), 24.0);
        assert_eq!(grunt_ranged_chance(100.0), 0.9);
        assert_eq!(grunt_ranged_chance(300.0), 0.4);
        assert_eq!(grunt_ranged_chance(600.0), 0.05);
    }

    #[test]
    fn dog() {
        assert_eq!(dog_bite_damage(0.5), 15.0);
        assert_eq!(DOG_JUMP_FORWARD, 300.0);
        assert_eq!(DOG_JUMP_Z, 200.0);
        assert_eq!(dog_pain_frame(0.6), "dog_pain1");
        assert_eq!(dog_pain_frame(0.4), "dog_painb1");
        assert_eq!(LEFTY_CHANCE, 0.3);
        assert_eq!(attack_finished(0.5), 1.5);
        assert_eq!(legacy_frame(4, 2), 6);
    }

    #[test]
    fn walk_back_and_aim() {
        assert_eq!(walk_back_yaw(30.0), 210.0);
        assert_eq!(walk_back_yaw(0.0), 180.0);
        // Lead: enemy at (100,0,0) moving +x at 50 -> led point (90,0,0).
        assert_eq!(army_aim([100.0, 0.0, 0.0], [50.0, 0.0, 0.0], [0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        // Stationary diagonal normalizes to (1,1,0)/sqrt(2).
        let aim = army_aim([10.0, 10.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert!((aim[0] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        // Coincident points stay zero (normalize guard).
        assert_eq!(army_aim([5.0, 5.0, 5.0], [0.0, 0.0, 0.0], [5.0, 5.0, 5.0]), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn leap_vectors() {
        assert_eq!(dog_leap_velocity([1.0, 0.0, 0.0]), [300.0, 0.0, 200.0]);
        assert_eq!(dog_leap_velocity([0.0, 1.0, 0.0]), [0.0, 300.0, 200.0]);
        assert_eq!(dog_leap_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 4.0]);
    }

    #[test]
    fn dog_check_attack_gates() {
        // Under 120 is a bite without any other gate.
        assert_eq!(dog_check_attack(119.0, false, 0.0), Some("melee"));
        assert_eq!(dog_check_attack(120.0, true, 100.0), Some("missile"));
        assert_eq!(dog_check_attack(120.0, true, 80.0), Some("missile"));
        assert_eq!(dog_check_attack(120.0, true, 150.0), Some("missile"));
        assert_eq!(dog_check_attack(120.0, true, 79.0), None);
        assert_eq!(dog_check_attack(120.0, true, 151.0), None);
        assert_eq!(dog_check_attack(120.0, false, 100.0), None);
        // Vertical: body 0..56 vs target 0..56 overlaps; far above fails.
        assert!(dog_check_vertical(0.0, -24.0, 40.0, 0.0, -24.0, 40.0));
        assert!(!dog_check_vertical(500.0, -24.0, 40.0, 0.0, -24.0, 40.0));
        assert!(!dog_check_vertical(0.0, -24.0, 40.0, 1000.0, -24.0, 40.0));
    }

    #[test]
    fn army_check_thresholds() {
        assert!(army_check_attack(100.0, 10.0, 10.0, 0.89));
        assert!(!army_check_attack(100.0, 10.0, 10.0, 0.9));
        assert!(!army_check_attack(100.0, 9.0, 10.0, 0.0));
        assert!(!army_check_attack(1000.0, 10.0, 5.0, 0.0));
        assert!(army_check_attack(999.0, 10.0, 5.0, 0.04));
        assert!(!army_check_attack(999.0, 10.0, 5.0, 0.05));
        assert!(army_lefty_flip(0.29));
        assert!(!army_lefty_flip(0.3));
        assert_eq!(army_pain_duration(0.19), 0.6);
        assert_eq!(army_pain_duration(0.2), 1.1);
        assert_eq!(army_pain_frame(0.2), "army_painb1");
        assert_eq!(army_pain_frame(0.6), "army_painc1");
        assert_eq!(army_pain_sound(0.19), "soldier/pain1.wav");
        assert_eq!(army_pain_sound(0.2), "soldier/pain2.wav");
    }

    #[test]
    fn dog_jump_touch_rules() {
        assert_eq!(dog_jump_touch_damage(0.5), 15.0);
        assert!(!dog_jump_touch_speed(300.0));
        assert!(dog_jump_touch_speed(300.5));
        assert_eq!(dog_jump_touch_cooldown(10.0), 10.5);
        assert_eq!(dog_jump_touch_landing(true, false), Some("dog_run1"));
        assert_eq!(dog_jump_touch_landing(false, true), Some("dog_leap1"));
        assert_eq!(dog_jump_touch_landing(false, false), None);
        assert_eq!(grunt_frame_walk("army_cdie4"), Some(13.0));
        assert_eq!(grunt_frame_walk("army_atk5"), None);
        assert!(grunt_frame_drops("army_die3"));
        assert!(grunt_frame_drops("army_cdie3"));
        assert!(!grunt_frame_drops("army_cdie2"));
        assert_eq!(grunt_frame_kind("dog_atta4"), Some("dog_bite"));
        assert_eq!(grunt_frame_kind("ogre_swing6"), None);
    }
}
