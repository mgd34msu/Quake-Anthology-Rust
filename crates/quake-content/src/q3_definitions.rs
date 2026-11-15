// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 shared definitions + trajectory. Pure core of
//! `src/content/q3/base/shared/definitions.ts` and `trajectory.ts`.
//! The game QVM converts every step to binary32; f() mirrors it.

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// Shared constants.
pub const DEFAULT_GRAVITY: f64 = 800.0;
pub const GIB_HEALTH: f64 = -40.0;
pub const ARMOR_PROTECTION: f64 = 0.66;
pub const MAX_ITEMS: i32 = 256;
pub const EVENT_VALID_MSEC: i32 = 300;
pub const EV_EVENT_BIT1: i32 = 0x100;
pub const EV_EVENT_BITS: i32 = 0x300;
/// Entity numbers.
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;

/// Game types.
pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;
pub const GT_MAX_GAME_TYPE: i32 = 8;
/// Teams.
pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;
pub const TEAM_NUM_TEAMS: i32 = 4;
/// Item types.
pub const IT_BAD: i32 = 0;
pub const IT_WEAPON: i32 = 1;
pub const IT_AMMO: i32 = 2;
pub const IT_ARMOR: i32 = 3;
pub const IT_HEALTH: i32 = 4;
pub const IT_POWERUP: i32 = 5;
pub const IT_HOLDABLE: i32 = 6;
pub const IT_PERSISTANT_POWERUP: i32 = 7;
pub const IT_TEAM: i32 = 8;
/// Entity types.
pub const ET_GENERAL: i32 = 0;
pub const ET_PLAYER: i32 = 1;
pub const ET_ITEM: i32 = 2;
pub const ET_MISSILE: i32 = 3;
pub const ET_MOVER: i32 = 4;
pub const ET_BEAM: i32 = 5;
pub const ET_PORTAL: i32 = 6;
pub const ET_SPEAKER: i32 = 7;
pub const ET_PUSH_TRIGGER: i32 = 8;
pub const ET_TELEPORT_TRIGGER: i32 = 9;
pub const ET_INVISIBLE: i32 = 10;
pub const ET_GRAPPLE: i32 = 11;
pub const ET_TEAM: i32 = 12;
pub const ET_EVENTS: i32 = 13;
/// Persistent indices.
pub const PERS_SCORE: i32 = 0;
pub const PERS_HITS: i32 = 1;
pub const PERS_RANK: i32 = 2;
pub const PERS_TEAM: i32 = 3;
pub const PERS_SPAWN_COUNT: i32 = 4;
pub const PERS_PLAYEREVENTS: i32 = 5;
pub const PERS_ATTACKER: i32 = 6;
pub const PERS_ATTACKEE_ARMOR: i32 = 7;
pub const PERS_KILLED: i32 = 8;
pub const PERS_IMPRESSIVE_COUNT: i32 = 9;
pub const PERS_EXCELLENT_COUNT: i32 = 10;
pub const PERS_DEFEND_COUNT: i32 = 11;
pub const PERS_ASSIST_COUNT: i32 = 12;
pub const PERS_GAUNTLET_FRAG_COUNT: i32 = 13;
pub const PERS_CAPTURES: i32 = 14;

/// Weapon count by product: 11 baseq3, 14 missionpack.
pub fn weapon_count(product: &str) -> i32 {
    if product == "baseq3" {
        11
    } else {
        14
    }
}
/// Weapon availability: above WP_NONE and below the count.
pub fn weapon_available(product: &str, weapon: i32) -> bool {
    weapon > 0 && weapon < weapon_count(product)
}
/// Base stat indices.
pub const BASE_STATS: [i32; 7] = [0, 1, 2, 3, 4, 5, 6];
/// Missionpack stat indices (persistent powerup shifts weapons onward).
pub const MISSIONPACK_STATS: [i32; 8] = [0, 1, 3, 4, 5, 6, 7, 2];

/// Trajectory type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrajectoryType {
    Stationary = 0,
    Interpolate = 1,
    Linear = 2,
    LinearStop = 3,
    Sine = 4,
    Gravity = 5,
}

/// Shared trajectory shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trajectory {
    pub kind: TrajectoryType,
    pub time: i32,
    pub duration: i32,
    pub base: [f64; 3],
    pub delta: [f64; 3],
}

fn seconds(milliseconds: f64) -> f64 {
    f(f(milliseconds) * f(0.001))
}

fn periodic_radians(tr: &Trajectory, at_time: f64) -> f64 {
    let fraction = f(f((at_time - tr.time as f64) as i64 as f64) / f(tr.duration as f64));
    f(f(fraction * f(std::f64::consts::PI)) * 2.0)
}

/// Evaluate a trajectory at a time.
pub fn evaluate(tr: &Trajectory, at_time: f64) -> Result<[f64; 3], String> {
    match tr.kind {
        TrajectoryType::Stationary | TrajectoryType::Interpolate => Ok(tr.base),
        TrajectoryType::Linear => {
            let delta_time = seconds((at_time - tr.time as f64) as i64 as f64);
            Ok([
                f(tr.base[0] + f(tr.delta[0] * delta_time)),
                f(tr.base[1] + f(tr.delta[1] * delta_time)),
                f(tr.base[2] + f(tr.delta[2] * delta_time)),
            ])
        }
        TrajectoryType::Sine => {
            let phase = f(periodic_radians(tr, at_time).sin());
            Ok([
                f(tr.base[0] + f(tr.delta[0] * phase)),
                f(tr.base[1] + f(tr.delta[1] * phase)),
                f(tr.base[2] + f(tr.delta[2] * phase)),
            ])
        }
        TrajectoryType::LinearStop => {
            let end = tr.time + tr.duration;
            let time = if at_time > end as f64 {
                end as f64
            } else {
                at_time
            };
            let delta_time = f(f((time - tr.time as f64) as i64 as f64) * f(0.001));
            let delta_time = delta_time.max(0.0);
            Ok([
                f(tr.base[0] + f(tr.delta[0] * delta_time)),
                f(tr.base[1] + f(tr.delta[1] * delta_time)),
                f(tr.base[2] + f(tr.delta[2] * delta_time)),
            ])
        }
        TrajectoryType::Gravity => {
            let delta_time = seconds((at_time - tr.time as f64) as i64 as f64);
            let result = [
                f(tr.base[0] + f(tr.delta[0] * delta_time)),
                f(tr.base[1] + f(tr.delta[1] * delta_time)),
                f(tr.base[2] + f(tr.delta[2] * delta_time)),
            ];
            let fall = f(f(f(0.5) * f(DEFAULT_GRAVITY) * delta_time) * delta_time);
            Ok([result[0], result[1], f(result[2] - fall)])
        }
    }
}

/// Evaluate a trajectory delta at a time.
pub fn evaluate_delta(tr: &Trajectory, at_time: f64) -> Result<[f64; 3], String> {
    match tr.kind {
        TrajectoryType::Stationary | TrajectoryType::Interpolate => Ok([0.0, 0.0, 0.0]),
        TrajectoryType::Linear => Ok(tr.delta),
        TrajectoryType::Sine => {
            let phase = f(f(periodic_radians(tr, at_time).cos()) * f(0.5));
            Ok([
                f(tr.delta[0] * phase),
                f(tr.delta[1] * phase),
                f(tr.delta[2] * phase),
            ])
        }
        TrajectoryType::LinearStop => {
            let end = (tr.time + tr.duration) as f64;
            if at_time > end {
                Ok([0.0, 0.0, 0.0])
            } else {
                Ok(tr.delta)
            }
        }
        TrajectoryType::Gravity => {
            let delta_time = seconds((at_time - tr.time as f64) as i64 as f64);
            Ok([
                tr.delta[0],
                tr.delta[1],
                f(tr.delta[2] - f(DEFAULT_GRAVITY * delta_time)),
            ])
        }
    }
}

#[cfg(test)]
mod definition_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(DEFAULT_GRAVITY, 800.0);
        assert_eq!(GIB_HEALTH, -40.0);
        assert_eq!(ARMOR_PROTECTION, 0.66);
        assert_eq!(MAX_ITEMS, 256);
        assert_eq!(EVENT_VALID_MSEC, 300);
        assert_eq!(EV_EVENT_BITS, 0x300);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ENTITYNUM_NONE, 1023);
        assert_eq!(GT_MAX_GAME_TYPE, 8);
        assert_eq!(TEAM_NUM_TEAMS, 4);
        assert_eq!(IT_TEAM, 8);
        assert_eq!(ET_EVENTS, 13);
        assert_eq!(PERS_CAPTURES, 14);
        assert_eq!(weapon_count("baseq3"), 11);
        assert_eq!(weapon_count("missionpack"), 14);
        assert!(weapon_available("baseq3", 5));
        assert!(!weapon_available("baseq3", 0));
        assert!(!weapon_available("baseq3", 11));
        assert!(weapon_available("missionpack", 13));
        assert_eq!(BASE_STATS, [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(MISSIONPACK_STATS[2], 3);
    }

    #[test]
    fn trajectory() {
        let linear = Trajectory {
            kind: TrajectoryType::Linear,
            time: 1000,
            duration: 1000,
            base: [0.0, 0.0, 0.0],
            delta: [100.0, 0.0, 0.0],
        };
        let pos = evaluate(&linear, 2000.0).unwrap();
        assert!((pos[0] - 100.0).abs() < 1e-4);
        assert_eq!(evaluate_delta(&linear, 2000.0).unwrap(), [100.0, 0.0, 0.0]);
        let gravity = Trajectory {
            kind: TrajectoryType::Gravity,
            time: 0,
            duration: 1000,
            base: [0.0, 0.0, 0.0],
            delta: [0.0, 0.0, 0.0],
        };
        let pos = evaluate(&gravity, 1000.0).unwrap();
        assert!((pos[2] + 400.0).abs() < 1e-3);
        let stopped = Trajectory {
            kind: TrajectoryType::LinearStop,
            time: 0,
            duration: 1000,
            base: [0.0, 0.0, 0.0],
            delta: [10.0, 0.0, 0.0],
        };
        assert_eq!(evaluate_delta(&stopped, 2000.0).unwrap(), [0.0, 0.0, 0.0]);
        assert_eq!(evaluate_delta(&stopped, 500.0).unwrap(), [10.0, 0.0, 0.0]);
        let still = Trajectory {
            kind: TrajectoryType::Stationary,
            time: 0,
            duration: 1000,
            base: [1.0, 2.0, 3.0],
            delta: [0.0, 0.0, 0.0],
        };
        assert_eq!(evaluate(&still, 999.0).unwrap(), [1.0, 2.0, 3.0]);
        assert_eq!(evaluate_delta(&still, 999.0).unwrap(), [0.0, 0.0, 0.0]);
    }
}
