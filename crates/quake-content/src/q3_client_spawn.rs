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

// --- Live spawn handlers: SpawnPoint / ClientSpawnFrame / spawn* ---
// Port of `SpawnPoint`, `ClientSpawnFrame`, `spawnDeathmatchPoint` and
// `spawnPlayerStart` in `src/content/q3/team-arena/client-spawn.ts`.
// The spawn flags/classname mutation is the live dispatch for the
// `info_player_deathmatch` / `info_player_start` classname routes
// (`src/content/q3/base/map-spawns.ts`); world linking stays host-bound.

/// `SpawnPose` with the source entity (TS `SpawnPoint`).
/// Entity is the `GameEntity` slot (`usize`); origin/angles are the
/// pose the selectors return via `pose()` (origin.z + 9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnPoint {
    pub entity: usize,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

impl SpawnPoint {
    pub fn new(entity: usize, origin: [f64; 3], angles: [f64; 3]) -> Self {
        Self {
            entity,
            origin,
            angles,
        }
    }

    /// Wrap an existing `SpawnPose` with its source entity.
    pub fn from_pose(entity: usize, pose: SpawnPose) -> Self {
        Self {
            entity,
            origin: pose.origin,
            angles: pose.angles,
        }
    }
}

/// Snapshot the host loop passes to `clientSpawn` (TS `ClientSpawnFrame`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientSpawnFrame {
    pub time: i32,
    pub game_type: i32,
    pub inactivity_seconds: i32,
    pub intermission_time: i32,
}

/// `spawnDeathmatchPoint` (`client-spawn.ts`): set `NO_BOTS`/`NO_HUMANS`
/// when the `nobots`/`nohumans` spawn vars are nonzero.
/// The `GameFlags` values are `crate::game_state::GameFlags::{NO_BOTS,NO_HUMANS}`
/// (0x2000/0x4000); host world linking stays outside this pure dispatch.
pub fn spawn_deathmatch_point(
    entity: &mut crate::game_state::GameEntity,
    variables: &crate::q3_spawn_handlers::SpawnVariables,
) {
    if variables.int("nobots", "0").1 != 0 {
        entity.flags |= crate::game_state::GameFlags::NO_BOTS;
    }
    if variables.int("nohumans", "0").1 != 0 {
        entity.flags |= crate::game_state::GameFlags::NO_HUMANS;
    }
}

/// `spawnPlayerStart` (`client-spawn.ts`): reclassify as
/// `info_player_deathmatch` then delegate to `spawnDeathmatchPoint`.
pub fn spawn_player_start(
    entity: &mut crate::game_state::GameEntity,
    variables: &crate::q3_spawn_handlers::SpawnVariables,
) {
    entity.classname = Some("info_player_deathmatch".to_string());
    spawn_deathmatch_point(entity, variables);
}
