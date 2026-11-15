// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 character animation. Port of the pure core of
//! `src/content/q1/base/player.ts` (player.qc). Host sound/body wiring stays out.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimRange {
    pub first: i32,
    pub count: i32,
}

/// Player view offset z and air time.
pub const VIEW_OFFSET_Z: f64 = 22.0;
pub const AIR_FINISHED: f64 = 12.0;
/// Animation tick seconds.
pub const ANIMATION_TICK: f64 = 0.1;
/// Pain debounce seconds.
pub const PAIN_DEBOUNCE: f64 = 0.5;
/// Die view offsets z.
pub const DIE_VIEW_Z: f64 = -8.0;
pub const GIB_VIEW_Z: f64 = 8.0;

/// Locomotion frames: run (6 standing / 0 axe), stand (12+5 / 17+12).
pub fn locomotion_frames(running: bool, axe_pose: bool) -> AnimRange {
    if running {
        AnimRange {
            first: if axe_pose { 0 } else { 6 },
            count: 6,
        }
    } else if axe_pose {
        AnimRange {
            first: 17,
            count: 12,
        }
    } else {
        AnimRange {
            first: 12,
            count: 5,
        }
    }
}

/// Axe attack: first 119 + variant*6, count 4.
pub fn axe_attack(variant: i32) -> AnimRange {
    AnimRange {
        first: 119 + variant * 6,
        count: 4,
    }
}

/// Weapon attack frames by kind.
pub fn weapon_attack(kind: &str) -> AnimRange {
    let first = match kind {
        "shotgun" => 113,
        "rocket" => 107,
        "nail" => 103,
        _ => 105,
    };
    let count = if kind == "nail" || kind == "lightning" {
        2
    } else {
        6
    };
    AnimRange { first, count }
}

/// Pain frames: axe 29, else 35, count 6.
/// Rogue lava touch damage: player powered 18, player 9, monster
/// powered 30, monster 15.
pub fn rogue_lava_damage(powered: bool, player: bool) -> i32 {
    if player {
        if powered { 18 } else { 9 }
    } else if powered {
        30
    } else {
        15
    }
}

/// Missionpack continuous-fire laser frame: 103/104.
pub fn missionpack_laser_frame(weapon_frame: i32) -> i32 {
    if weapon_frame == 1 { 103 } else { 104 }
}
/// Missionpack throw frame: 107 + elapsed.
pub fn missionpack_throw_frame(elapsed: i32) -> i32 {
    107 + elapsed
}

pub fn pain_frames(axe_pose: bool) -> AnimRange {
    AnimRange {
        first: if axe_pose { 29 } else { 35 },
        count: 6,
    }
}

/// Axe death animation.
pub const AXE_DEATH: AnimRange = AnimRange {
    first: 41,
    count: 9,
};

/// Random death animations (6 variants, firsts 50, 56, 62, 68, 74, 80).
pub fn random_death(index: i32) -> Option<AnimRange> {
    if (0..6).contains(&index) {
        Some(AnimRange {
            first: 50 + index * 6,
            count: 6,
        })
    } else {
        None
    }
}

/// Gib scale tiers by health: >-50 -> 0.7, >-200 -> 2, else 10.
pub fn gib_scale(health: f64) -> f64 {
    if health > -50.0 {
        0.7
    } else if health > -200.0 {
        2.0
    } else {
        10.0
    }
}

/// Gib threshold: health < -40.
pub fn gibbed(health: f64) -> bool {
    health < -40.0
}

/// Death health clamp: below -99 is set to -99.
pub fn clamped_health(health: f64) -> f64 {
    if health < -99.0 {
        -99.0
    } else {
        health
    }
}

/// Fall damage: last fall speed below -650 deals 5 falling damage.
pub fn fall_damage(last_fall_speed: f64, fall_damage_allowed: bool) -> Option<i32> {
    if last_fall_speed < -650.0 && fall_damage_allowed {
        Some(5)
    } else {
        None
    }
}

/// Tracked fall speed for the landing rule.
pub fn landing_speed(last_fall_speed: f64, grounded: bool, velocity_z: f64) -> f64 {
    if grounded && last_fall_speed < -300.0 {
        0.0
    } else if grounded {
        last_fall_speed
    } else {
        velocity_z
    }
}

/// Death slide speed on the ground: max(0, |velocity| - 20) along velocity.
pub fn dead_slide_speed(velocity: [f64; 3]) -> f64 {
    let speed =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    (speed - 20.0).max(0.0)
}

#[cfg(test)]
mod character_tests {
    use super::*;

    #[test]
    fn anim_cases() {
        assert_eq!(missionpack_laser_frame(1), 103);
        assert_eq!(missionpack_throw_frame(2), 109);
        assert_eq!(rogue_lava_damage(true, false), 30);
        assert_eq!(
            locomotion_frames(true, false),
            AnimRange { first: 6, count: 6 }
        );
        assert_eq!(
            locomotion_frames(true, true),
            AnimRange { first: 0, count: 6 }
        );
        assert_eq!(
            locomotion_frames(false, true),
            AnimRange {
                first: 17,
                count: 12
            }
        );
        assert_eq!(
            locomotion_frames(false, false),
            AnimRange {
                first: 12,
                count: 5
            }
        );
        assert_eq!(
            axe_attack(0),
            AnimRange {
                first: 119,
                count: 4
            }
        );
        assert_eq!(
            axe_attack(2),
            AnimRange {
                first: 131,
                count: 4
            }
        );
        assert_eq!(
            weapon_attack("shotgun"),
            AnimRange {
                first: 113,
                count: 6
            }
        );
        assert_eq!(
            weapon_attack("rocket"),
            AnimRange {
                first: 107,
                count: 6
            }
        );
        assert_eq!(
            weapon_attack("nail"),
            AnimRange {
                first: 103,
                count: 2
            }
        );
        assert_eq!(
            weapon_attack("grenade"),
            AnimRange {
                first: 105,
                count: 6
            }
        );
        assert_eq!(
            weapon_attack("lightning"),
            AnimRange {
                first: 105,
                count: 2
            }
        );
        assert_eq!(
            pain_frames(true),
            AnimRange {
                first: 29,
                count: 6
            }
        );
        assert_eq!(
            pain_frames(false),
            AnimRange {
                first: 35,
                count: 6
            }
        );
        assert_eq!(
            AXE_DEATH,
            AnimRange {
                first: 41,
                count: 9
            }
        );
    }

    #[test]
    fn death_cases() {
        assert_eq!(
            random_death(0),
            Some(AnimRange {
                first: 50,
                count: 6
            })
        );
        assert_eq!(
            random_death(5),
            Some(AnimRange {
                first: 80,
                count: 6
            })
        );
        assert_eq!(random_death(6), None);
        assert!(gibbed(-41.0));
        assert!(!gibbed(-40.0));
        assert_eq!(clamped_health(-150.0), -99.0);
        assert_eq!(clamped_health(-50.0), -50.0);
        assert_eq!(gib_scale(-45.0), 0.7);
        assert_eq!(gib_scale(-100.0), 2.0);
        assert_eq!(gib_scale(-500.0), 10.0);
        assert_eq!(fall_damage(-700.0, true), Some(5));
        assert_eq!(fall_damage(-700.0, false), None);
        assert_eq!(fall_damage(-400.0, true), None);
        assert_eq!(landing_speed(-500.0, true, 0.0), 0.0);
        assert_eq!(landing_speed(-100.0, true, 0.0), -100.0);
        assert_eq!(landing_speed(0.0, false, -300.0), -300.0);
        assert_eq!(dead_slide_speed([0.0, 0.0, 0.0]), 0.0);
        assert_eq!(dead_slide_speed([30.0, 0.0, 0.0]), 10.0);
    }
}
