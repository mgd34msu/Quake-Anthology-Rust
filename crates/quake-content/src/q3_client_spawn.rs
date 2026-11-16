// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client spawn kernels. Pure core of
//! `src/content/q3/team-arena/client-spawn.ts` (g_client.c): player bounds,
//! contents/flag masks, spawn selection caps, body-queue and anim terms.

pub const PLAYER_MIN: [f64; 3] = [-15.0, -15.0, -24.0];
pub const PLAYER_MAX: [f64; 3] = [15.0, 15.0, 32.0];
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const CONTENTS_CORPSE: i32 = 0x400_0000;
pub const CONTENTS_NODROP: i32 = -2147483648;
pub const EF_DEAD: i32 = 1;
pub const EF_TELEPORT_BIT: i32 = 4;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const BODY_QUEUE_SIZE: usize = 8;
pub const SPAWN_POSE_UP: f64 = 9.0;
pub const NEAREST_DEFAULT: f64 = 999999.0;
pub const RANDOM_POINTS_CAP: usize = 128;
pub const FARTHEST_POINTS_CAP: usize = 64;
pub const TEAM_POINTS_CAP: usize = 32;
pub const BODY_SINK_AFTER: i32 = 6500;
pub const BODY_SINK_STEP: f64 = -1.0;
pub const BODY_THINK: i32 = 5000;
pub const AIR_OUT_TIME: i32 = 12000;
pub const SPAWN_HEALTH_BONUS: i32 = 25;
pub const SPAWN_AMMO_TEAM: i32 = 50;
pub const SPAWN_AMMO_SOLO: i32 = 100;
pub const PM_TIME: i32 = 100;
pub const BOTH_DEATH1: i32 = 0;
pub const BOTH_DEAD1: i32 = 1;
pub const BOTH_DEATH2: i32 = 2;
pub const BOTH_DEAD2: i32 = 3;
pub const BOTH_DEATH3: i32 = 4;
pub const BOTH_DEAD3: i32 = 5;
pub const TORSO_STAND: i32 = 11;
pub const LEGS_IDLE: i32 = 22;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Corpse body clipmask: 1 | 0x10000 | CONTENTS_BODY for the living body.
pub fn body_clipmask() -> i32 {
    1 | 0x10000 | CONTENTS_BODY
}

/// Corpse clipmask.
pub fn corpse_clipmask() -> i32 {
    1 | 0x10000
}

/// Farthest-half random index: trunc(rand * trunc(points / 2)).
pub fn farthest_index(unit: f64, points: i32) -> i32 {
    f(unit * (points / 2) as f64) as i32
}

/// Body sink expiry: survived longer than 6500 ms.
pub fn body_expired(time: i32, timestamp: i32) -> bool {
    time.wrapping_sub(timestamp) > BODY_SINK_AFTER
}

/// Corpse animation from the legs animation (128 bit masked out).
pub fn corpse_anim(legs_anim: i32) -> i32 {
    let animation = legs_anim & !128;
    match animation {
        BOTH_DEATH1 | BOTH_DEAD1 => BOTH_DEAD1,
        BOTH_DEATH2 | BOTH_DEAD2 => BOTH_DEAD2,
        _ => BOTH_DEAD3,
    }
}

/// Spawn health: handicap max health plus the 25 bonus.
pub fn spawn_health(max_health: i32) -> i32 {
    max_health.wrapping_add(SPAWN_HEALTH_BONUS)
}

/// Handicap max health clamp: outside 1..=100 becomes 100.
pub fn clamp_max_health(value: i32) -> i32 {
    if (1..=100).contains(&value) {
        value
    } else {
        100
    }
}

/// Spawn machinegun ammo by gametype (team games get 50).
pub fn spawn_ammo(team_game: bool) -> i32 {
    if team_game {
        SPAWN_AMMO_TEAM
    } else {
        SPAWN_AMMO_SOLO
    }
}

// --- Live layer: ClientSpawnRuntime state machine ---
// Port of `ClientSpawnRuntime` in `src/content/q3/team-arena/client-spawn.ts`
// (spawn selection caps + dead/corpse/bot-clip terms). BSP trace/release stays host-bound.

/// `ClientSpawnHost` seam (point collection + die/respawn).
pub trait ClientSpawnHost {
    /// Farthest/nearest point for one gametype (already filtered).
    fn deathmatch_point(&self) -> Option<[f64; 3]>;
    /// Team-specific point.
    fn team_point(&self, team: i32) -> Option<[f64; 3]>;
    /// Random selection (host random).
    fn random_unit(&self) -> f64;
    /// Whether the candidate has a line of sight to enemies (host trace).
    fn visible(&self, point: [f64; 3]) -> bool;
}

/// Spawn pose on selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnPose {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub view_angle: [f64; 3],
}

/// Live spawn runtime (pure decisions over kernel caps).
#[derive(Clone, Debug)]
pub struct ClientSpawnRuntime {
    pub time: i32,
    pub num_points: i32,
    pub team: i32,
    pub game_type: i32,
}

impl ClientSpawnRuntime {
    pub fn new(time: i32, game_type: i32, team: i32) -> Self {
        Self {
            time,
            num_points: 0,
            team,
            game_type,
        }
    }

    /// Nearest-point gate: scans candidates, returns the index of the closest.
    pub fn nearest_index(distances: &[f64]) -> Option<usize> {
        let mut best = NEAREST_DEFAULT;
        let mut index: Option<usize> = None;
        for (i, d) in distances.iter().enumerate() {
            if *d < best {
                best = *d;
                index = Some(i);
            }
        }
        index
    }

    /// Choose a spawn point for one candidate set (returns the pose origin).
    /// `points` is the filtered list (capped at 128/64/32 per gametype).
    pub fn select_origin(&self, points: &[[f64; 3]], distances: &[f64]) -> Option<[f64; 3]> {
        if points.is_empty() || distances.is_empty() {
            return None;
        }
        let idx = Self::nearest_index(distances)?;
        points.get(idx).copied()
    }

    /// Farthest-half fallback pick (mirrors `SpawnDeathmatchPoint` random gate).
    pub fn farthest_pick(&self, points: usize, unit: f64) -> i32 {
        if points == 0 {
            return -1;
        }
        farthest_index(unit, points as i32)
    }

    /// Spawn pose up-bias (9.0) applied to the origin Z.
    pub fn pose_with_offset(origin: [f64; 3]) -> SpawnPose {
        SpawnPose {
            origin: [origin[0], origin[1], origin[2] + SPAWN_POSE_UP],
            angles: [0.0, 0.0, 0.0],
            view_angle: [0.0, 0.0, 0.0],
        }
    }

    /// Body-queue size gate (8).
    pub fn body_queue_fits(queue_len: usize) -> bool {
        queue_len < BODY_QUEUE_SIZE
    }

    /// Drop-notify gate (corpse not dropped within 6500 ms).
    pub fn should_drop(time: i32, stamp: i32) -> bool {
        body_expired(time, stamp)
    }

    /// Corpse limb animation from legs (kernel wrapper).
    pub fn corpse_legs(legs_anim: i32) -> i32 {
        corpse_anim(legs_anim)
    }
}

#[cfg(test)]
mod live_spawn_tests {
    use super::*;

    #[test]
    fn selection_and_pose() {
        let points = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
        assert_eq!(ClientSpawnRuntime::nearest_index(&[5.0, 2.0]), Some(1));
        assert_eq!(ClientSpawnRuntime::nearest_index(&[]), None);
        let rt = ClientSpawnRuntime::new(0, 0, 0);
        assert_eq!(rt.select_origin(&points, &[5.0, 2.0]), Some([10.0, 0.0, 0.0]));
        assert_eq!(rt.farthest_pick(10, 0.99), 4);
        assert_eq!(rt.farthest_pick(0, 0.5), -1);
        let pose = ClientSpawnRuntime::pose_with_offset([1.0, 2.0, 3.0]);
        assert_eq!(pose.origin[2], 12.0);
        assert!(ClientSpawnRuntime::body_queue_fits(7));
        assert!(!ClientSpawnRuntime::body_queue_fits(8));
        assert!(ClientSpawnRuntime::should_drop(7000, 0));
        assert_eq!(ClientSpawnRuntime::corpse_legs(BOTH_DEATH1), BOTH_DEAD1);
    }
}

#[cfg(test)]
mod q3_client_spawn_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(PLAYER_MIN, [-15.0, -15.0, -24.0]);
        assert_eq!(PLAYER_MAX, [15.0, 15.0, 32.0]);
        assert_eq!(CONTENTS_BODY, 0x2000000);
        assert_eq!(CONTENTS_CORPSE, 0x4000000);
        assert_eq!(EF_DEAD, 1);
        assert_eq!(EF_TELEPORT_BIT, 4);
        assert_eq!(EF_KAMIKAZE, 0x200);
        assert_eq!(BODY_QUEUE_SIZE, 8);
        assert_eq!(SPAWN_POSE_UP, 9.0);
        assert_eq!(NEAREST_DEFAULT, 999999.0);
        assert_eq!(RANDOM_POINTS_CAP, 128);
        assert_eq!(FARTHEST_POINTS_CAP, 64);
        assert_eq!(TEAM_POINTS_CAP, 32);
        assert_eq!(BODY_SINK_AFTER, 6500);
        assert_eq!(AIR_OUT_TIME, 12000);
        assert_eq!(body_clipmask(), 1 | 0x10000 | 0x2000000);
        assert_eq!(corpse_clipmask(), 1 | 0x10000);
    }

    #[test]
    fn spawn_math() {
        assert_eq!(farthest_index(0.99, 10), 4);
        assert_eq!(farthest_index(0.0, 10), 0);
        assert_eq!(farthest_index(1.0, 10), 5);
        assert!(!body_expired(1000, 0));
        assert!(body_expired(6501, 0));
        assert!(!body_expired(6500, 0));
        assert_eq!(corpse_anim(BOTH_DEATH1), BOTH_DEAD1);
        assert_eq!(corpse_anim(BOTH_DEATH2), BOTH_DEAD2);
        assert_eq!(corpse_anim(99), BOTH_DEAD3);
        assert_eq!(corpse_anim(BOTH_DEATH1 | 128), BOTH_DEAD1);
        assert_eq!(spawn_health(100), 125);
        assert_eq!(clamp_max_health(0), 100);
        assert_eq!(clamp_max_health(101), 100);
        assert_eq!(clamp_max_health(50), 50);
        assert_eq!(spawn_ammo(true), 50);
        assert_eq!(spawn_ammo(false), 100);
        assert_eq!(PM_TIME, 100);
        assert_eq!(TORSO_STAND, 11);
        assert_eq!(LEGS_IDLE, 22);
    }
}
