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

// ---------------------------------------------------------------------------
// Live lifecycle (`modes/deathball.ts`): ball/token state machine.
// ---------------------------------------------------------------------------

/// Deathball callbacks.
pub const DEATHBALL_THINK: &[&str] = &["DBall_BallRespawn"];
pub const DEATHBALL_TOUCH: &[&str] = &["DBall_BallTouch", "DBall_GoalTouch", "DBall_SpeedTouch"];
pub const DEATHBALL_PAIN: &[&str] = &["DBall_BallPain"];
pub const DEATHBALL_DIE: &[&str] = &["DBall_BallDie"];
/// Deathball classnames.
pub const BALL_CLASSNAME: &str = "dm_dball_ball";
pub const GOAL_CLASSNAME: &str = "dm_dball_goal";
pub const PAD_CLASSNAME: &str = "dm_dball_speed_change";
pub const BALL_START_CLASSNAME: &str = "dm_dball_ball_start";
pub const TEAM1_START_CLASSNAME: &str = "dm_dball_team1_start";
pub const TEAM2_START_CLASSNAME: &str = "dm_dball_team2_start";
/// Deathball model.
pub const BALL_MODEL: &str = "models/objects/dball/tris.md2";

/// Deathball match state (TS `Q2DeathBall` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeathballState {
    pub starts: i32,
    pub team1_score: i32,
    pub team2_score: i32,
}

/// Live ball/token state (`DBall_BallTouch` / `DBall_BallPain` /
/// `DBall_BallDie` / `DBall_BallRespawn` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeathballBallState {
    pub ball: Option<i32>,
    pub enemy: Option<i32>,
    pub health: i32,
    pub max_health: i32,
}

/// Live scores row.
impl DeathballState {
    pub fn scores(&self) -> (i32, i32) {
        (self.team1_score, self.team2_score)
    }
    /// Apply one goal: team 1/2 scoring + cap at limit.
    pub fn add_goal(&mut self, team: i32, points: i32, limit: i32) -> Option<i32> {
        if team == 1 {
            self.team1_score += points;
        } else {
            self.team2_score += points;
        }
        goal_winner(self.team1_score, self.team2_score, limit)
    }
    /// Whether the rules gate restarts (deathmatch only, limit reached).
    pub fn check_rules(&self, deathmatch: bool, limit: i32) -> Option<i32> {
        if !deathmatch {
            return None;
        }
        goal_winner(self.team1_score, self.team2_score, limit)
    }
}

/// Ball destination pick: `ceil(random * starts) - 1` over the start entities.
pub fn ball_respawn_index(random: f64, starts: i32) -> i32 {
    ball_start_index(random, starts)
}

/// Whether a classname is a deathball spawn.
pub fn deathball_spawn(classname: &str) -> bool {
    matches!(
        classname,
        "dm_dball_ball"
            | "dm_dball_goal"
            | "dm_dball_speed_change"
            | "dm_dball_ball_start"
            | "dm_dball_team1_start"
            | "dm_dball_team2_start"
    )
}

/// Pad triggers need nonzero speed and alignment for team-1 pads.
pub fn pad_aligned(dot_value: f64, team_one: bool) -> bool {
    !team_one || dot_value >= PAD_ALIGNMENT
}

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`modes/deathball.ts`
// `spawn` / `clientBegin` / `selectSpawn` / `postSpawn` /
// `DBall_BallTouch` / `DBall_GoalTouch` / `DBall_SpeedTouch` /
// `DBall_BallPain` / `DBall_BallDie` / `DBall_BallRespawn`).
//
// HOST REMAINDER (documented, not faked): skins / inventory / `useTargets`
// / `killQ2Box` / `game.create|move|schedule|remove` / `damage` / prints
// stay host-bound. Steps below are pure kernels over `DeathballHost`
// (now/random) and never invent a spawn location.
// ---------------------------------------------------------------------------

/// Deathball host seam (`Q2GameServices` subset).
pub trait DeathballHost {
    fn now(&self) -> f64;
    fn random(&mut self) -> f64;
}

/// Ball touch outcome (`DBall_BallTouch` slam).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BallTouchAction {
    /// Non-player or non-damageable: nothing.
    Ignore,
    /// Slam damage `trunc(speed / 10)` (dot > 0.7).
    Slam,
}

/// Ball touch dispatch: the ball slams only when it is actually moving
/// along its velocity (dot > 0.7) with nonzero speed.
pub fn ball_touch_action(
    is_player: bool,
    can_take_damage: bool,
    speed: f64,
    dot_value: f64,
) -> BallTouchAction {
    if !is_player || !can_take_damage {
        return BallTouchAction::Ignore;
    }
    if speed != 0.0 && slam_aligned(dot_value) {
        BallTouchAction::Slam
    } else {
        BallTouchAction::Ignore
    }
}

/// Ball pain (`DBall_BallPain`): track the attacker, refill health.
pub fn ball_pain(attacker: i32, max_health: i32) -> (i32, i32) {
    (attacker, max_health)
}

/// Ball reset (`resetBall` for die/goal): hide + respawn in 2s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallReset {
    pub respawn_delay: f64,
    pub solid: &'static str,
}

/// Ball reset spec.
pub fn ball_reset() -> BallReset {
    BallReset {
        respawn_delay: BALL_RESPAWN_DELAY,
        solid: "none",
    }
}

/// Ball die dispatch (`DBall_BallDie`): always resets the ball.
pub fn ball_die_action() -> BallReset {
    ball_reset()
}

/// Goal team by spawnflags (1 -> team 1, else team 2).
pub fn goal_team_of(spawnflags: i32) -> i32 {
    goal_team(spawnflags)
}

/// Team score after a goal: `trunc(score + wait)`.
pub fn goal_team_score(current: i32, wait: i32) -> i32 {
    (current as f64 + wait as f64).trunc() as i32
}

/// Per-player goal score: `trunc(wait + (carrier ? 5 : 0))`.
pub fn goal_player_score(wait: i32, is_carrier: bool) -> i32 {
    goal_score(wait, is_carrier)
}

/// Goal touch dispatch: only the ball scores.
pub fn goal_touch_should_score(other_is_ball: bool, ball_present: bool) -> bool {
    other_is_ball && ball_present
}

/// Speed-pad touch dispatch (`DBall_SpeedTouch`): ball-only, timestamp
/// gate, nonzero velocity, team-1 alignment.
pub fn speed_touch_applies(
    other_is_ball: bool,
    timestamp: f64,
    now: f64,
    velocity_length: f64,
    team_one: bool,
    dot_value: f64,
) -> bool {
    other_is_ball
        && timestamp < now
        && velocity_length >= 1.0
        && pad_aligned(dot_value, team_one)
}

/// Speed-pad next timestamp: `now + delay`.
pub fn speed_touch_next(now: f64, delay: f64) -> f64 {
    pad_deadline(now, delay)
}

/// Speed-pad launch velocity: `velocity * speed`.
pub fn speed_touch_velocity(velocity: [f64; 3], speed: f64) -> [f64; 3] {
    pad_velocity(velocity, speed)
}

/// `clientBegin` team assignment (minority wins, ties to team 1).
pub fn client_team(one: i32, two: i32) -> i32 {
    assign_team(one, two)
}

/// `selectSpawn` lift: start origin + 9 z.
pub fn spawn_lift(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 9.0]
}

/// `postSpawn` ball-start count over classnames.
pub fn count_ball_starts(classnames: &[&str]) -> i32 {
    classnames
        .iter()
        .filter(|name| **name == BALL_START_CLASSNAME)
        .count() as i32
}

/// Respawn spot pick over a start list: `ceil(random*starts)-1`,
/// falling back to the first spot when out of range.
pub fn respawn_pick(random: f64, starts: i32, available: i32) -> i32 {
    if available == 0 {
        return -1;
    }
    let index = ball_respawn_index(random, starts);
    if index < 0 || index >= available {
        0
    } else {
        index
    }
}

/// `spawn` admission by classname.
pub fn deathball_spawn_admits(classname: &str) -> bool {
    deathball_spawn(classname)
}

/// `spawn` ball spec (health/mass/bounds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallSpawn {
    pub health: i32,
    pub mass: i32,
    pub classname: &'static str,
    pub model: &'static str,
}

/// Ball spawn spec (`dm_dball_ball`).
pub fn ball_spawn() -> BallSpawn {
    BallSpawn {
        health: BALL_HEALTH,
        mass: BALL_MASS,
        classname: BALL_CLASSNAME,
        model: BALL_MODEL,
    }
}

/// Goal weight default (10) and pad defaults (speed 2, delay 0.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoalSpawn {
    pub wait: i32,
}

/// Goal spawn spec (`dm_dball_goal`).
pub fn goal_spawn() -> GoalSpawn {
    GoalSpawn { wait: GOAL_POINTS }
}

/// Pad spawn spec (`dm_dball_speed_change`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadSpawn {
    pub speed: f64,
    pub delay: f64,
}

/// Pad spawn spec.
pub fn pad_spawn() -> PadSpawn {
    PadSpawn {
        speed: PAD_SPEED,
        delay: PAD_DELAY,
    }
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
