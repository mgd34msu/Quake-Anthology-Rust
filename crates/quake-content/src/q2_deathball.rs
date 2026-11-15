// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 deathball kernels. Pure core of
//! `src/content/q2/missionpacks/modes/deathball.ts`: rules flags,
//! knockback table, goal scoring, ball slam, and speed pads.

/// Rules flags: 0x20000 | 0x80000 | 0x40000 | 256 | 64.
pub const RULES_FLAGS: i32 = 0x20000 | 0x80000 | 0x40000 | 256 | 64;
/// Ball health and mass.
pub const BALL_HEALTH: i32 = 50000;
pub const BALL_MASS: i32 = 50;
/// Goal points default.
pub const GOAL_POINTS: i32 = 10;
/// Carrier bonus points.
pub const CARRIER_BONUS: i32 = 5;
/// Ball slam damage divisor.
pub const SLAM_DIVISOR: i32 = 10;
/// Ball slam means.
pub const SLAM_MEANS: i32 = 52;
/// Ball respawn delay.
pub const BALL_RESPAWN_DELAY: f64 = 2.0;
/// Speed-pad defaults.
pub const PAD_SPEED: f64 = 2.0;
pub const PAD_DELAY: f64 = 0.2;
/// Speed-pad alignment threshold.
pub const PAD_ALIGNMENT: f64 = 0.8;
/// Ball random start selection: ceil(random * starts) - 1.
pub fn ball_start_index(random: f64, starts: i32) -> i32 {
    (random * starts as f64).ceil() as i32 - 1
}

/// Goal winner: team 1 at the limit first, then team 2.
pub fn goal_winner(team1: i32, team2: i32, limit: i32) -> Option<i32> {
    if limit == 0 {
        return None;
    }
    if team1 >= limit {
        Some(1)
    } else if team2 >= limit {
        Some(2)
    } else {
        None
    }
}

/// Client team assignment: minority team wins, ties go to team1.
pub fn assign_team(one: i32, two: i32) -> i32 {
    if one > two {
        2
    } else {
        1
    }
}

/// Damage change: ball passes through (1), non-ball attacker halves.
pub fn change_damage(is_ball: bool, is_ball_attacker: bool, damage: i32) -> i32 {
    if is_ball {
        1
    } else if !is_ball_attacker {
        (damage as f64 / 2.0).trunc() as i32
    } else {
        damage
    }
}

/// Ball knockback table by means of death.
pub fn ball_knockback(knockback: i32, means: i32) -> (i32, bool) {
    // returns (new knockback, diagnosed)
    if knockback < 1 {
        return match means {
            8 => (70, false),
            14 => (90, false),
            _ => (knockback, true),
        };
    }
    match means {
        1 => (knockback * 3, false),
        2 => (((knockback * 3) as f64 / 8.0).trunc() as i32, false),
        3 => ((knockback as f64 / 3.0).trunc() as i32, false),
        4 | 9 => (((knockback * 3) as f64 / 2.0).trunc() as i32, false),
        10 => (knockback * 4, false),
        6 | 15 | 46 | 7 | 16 | 24 | 51 | 41 => ((knockback as f64 / 2.0).trunc() as i32, false),
        11 | 44 => ((knockback as f64 / 3.0).trunc() as i32, false),
        _ => (knockback, false),
    }
}

/// Goal team: spawnflag 1 -> team 1.
pub fn goal_team(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        1
    } else {
        2
    }
}

/// Goal player score: points plus carrier bonus (negative for the carrier).
pub fn goal_score(wait: i32, is_carrier: bool) -> i32 {
    wait + if is_carrier { CARRIER_BONUS } else { 0 }
}

/// Ball slam damage: trunc(speed / 10).
pub fn slam_damage(speed: f64) -> i32 {
    (speed / SLAM_DIVISOR as f64).trunc() as i32
}

/// Ball slam alignment: dot > 0.7.
pub fn slam_aligned(dot_value: f64) -> bool {
    dot_value > 0.7
}

/// Speed-pad deadline.
pub fn pad_deadline(now: f64, delay: f64) -> f64 {
    now + delay
}

/// Speed-pad launch: velocity scaled.
pub fn pad_velocity(velocity: [f64; 3], speed: f64) -> [f64; 3] {
    [
        velocity[0] * speed,
        velocity[1] * speed,
        velocity[2] * speed,
    ]
}

/// Pad triggers need nonzero speed and alignment for team-1 pads.
pub fn pad_aligned(dot_value: f64, team_one: bool) -> bool {
    !team_one || dot_value >= PAD_ALIGNMENT
}

#[cfg(test)]
mod q2_deathball_tests {
    use super::*;

    #[test]
    fn rules_and_scores() {
        assert_eq!(RULES_FLAGS, 0xE0140);
        assert_eq!(ball_start_index(0.5, 4), 1);
        assert_eq!(ball_start_index(0.0, 4), -1);
        assert_eq!(goal_winner(5, 3, 5), Some(1));
        assert_eq!(goal_winner(3, 5, 5), Some(2));
        assert_eq!(goal_winner(5, 5, 0), None);
        assert_eq!(assign_team(3, 1), 2);
        assert_eq!(assign_team(1, 3), 1);
        assert_eq!(assign_team(2, 2), 1);
        assert_eq!(goal_team(1), 1);
        assert_eq!(goal_team(0), 2);
        assert_eq!(goal_score(10, true), 15);
        assert_eq!(goal_score(10, false), 10);
        assert_eq!(BALL_HEALTH, 50000);
        assert_eq!(GOAL_POINTS, 10);
    }

    #[test]
    fn knockback_and_pads() {
        assert_eq!(change_damage(true, false, 100), 1);
        assert_eq!(change_damage(false, false, 100), 50);
        assert_eq!(change_damage(false, true, 100), 100);
        assert_eq!(ball_knockback(10, 1), (30, false));
        assert_eq!(ball_knockback(16, 2), (6, false));
        assert_eq!(ball_knockback(9, 3), (3, false));
        assert_eq!(ball_knockback(10, 4), (15, false));
        assert_eq!(ball_knockback(10, 10), (40, false));
        assert_eq!(ball_knockback(10, 6), (5, false));
        assert_eq!(ball_knockback(9, 11), (3, false));
        assert_eq!(ball_knockback(0, 8), (70, false));
        assert_eq!(ball_knockback(0, 14), (90, false));
        assert_eq!(ball_knockback(0, 5), (0, true));
        assert_eq!(ball_knockback(10, 99), (10, false));
        assert_eq!(slam_damage(95.0), 9);
        assert!(slam_aligned(0.8));
        assert!(!slam_aligned(0.7));
        assert_eq!(pad_velocity([10.0, 0.0, 0.0], 2.0), [20.0, 0.0, 0.0]);
        assert!(pad_aligned(0.8, true));
        assert!(!pad_aligned(0.79, true));
        assert!(pad_aligned(0.0, false));
        assert_eq!(pad_deadline(10.0, 0.2), 10.2);
    }
}
