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

// ---------------------------------------------------------------------------
// Live-execution remainder (`q2DeathBallRules` / `capture` / `restore` /
// `checkRules` print / `clientBegin` / `selectSpawn` / `postSpawn` /
// `changeKnockback` gate / `goalTouch` awards / `ballTouch` slam vectors /
// `goalEffect` + `respawn` spec / `spawn` branching).
//
// HOST REMAINDER (documented, not faked): skin reads/writes, `addScore`,
// `endLevel`, saved-actor resolution (`resolveSaved`/`referenceSaved`),
// entity iteration, and every `game.*` write stay host-bound. Kernels
// below consume already-read skins, distances, and classnames.
// ---------------------------------------------------------------------------

/// Rules stop speed (`q2DeathBallRules`).
pub const STOP_SPEED: f64 = 0.0;

/// Combined rules (`q2DeathBallRules`): stop speed 0, flags OR-ed in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathballRules {
    pub stop_speed: f64,
    pub deathmatch_flags: i32,
}

/// Rules for a base deathmatch flag set.
pub fn deathball_rules(deathmatch_flags: i32) -> DeathballRules {
    DeathballRules {
        stop_speed: STOP_SPEED,
        deathmatch_flags: deathmatch_flags | RULES_FLAGS,
    }
}

/// Live checkpoint (`Q2DeathBallCheckpoint`): ball id plus match fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeathballCheckpoint {
    pub ball: Option<i32>,
    pub starts: i32,
    pub team1_score: i32,
    pub team2_score: i32,
}

/// Capture (`capture`): snapshot ball/starts/scores.
pub fn capture_checkpoint(state: &DeathballState, ball: Option<i32>) -> DeathballCheckpoint {
    DeathballCheckpoint {
        ball,
        starts: state.starts,
        team1_score: state.team1_score,
        team2_score: state.team2_score,
    }
}

/// Restore (`restore`): copy starts/scores back; the host resolves
/// `saved.ball` (`resolveSaved` falling back to `referenceSaved`).
pub fn restore_checkpoint(state: &mut DeathballState, saved: &DeathballCheckpoint) {
    state.starts = saved.starts;
    state.team1_score = saved.team1_score;
    state.team2_score = saved.team2_score;
}

/// Winner print text (`checkRules`): `Team {winner} Wins.\n`, level high.
pub const WINNER_PRINT_LEVEL: &str = "high";

/// Winner print text.
pub fn winner_text(winner: i32) -> String {
    format!("Team {winner} Wins.\n")
}

/// Slash-gated skin team (`clientBegin` / `goalTouch`): the skin must
/// contain `/` and equal a team skin, else unassigned (`None`).
pub fn skin_team(skin: &str, team1_skin: &str, team2_skin: &str) -> Option<i32> {
    if !skin.contains('/') {
        return None;
    }
    if skin == team1_skin {
        Some(1)
    } else if skin == team2_skin {
        Some(2)
    } else {
        None
    }
}

/// `clientBegin` tally over the other players' skins (host excludes self).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientBegin {
    pub team: i32,
    pub team1_count: i32,
    pub team2_count: i32,
    pub unassigned: i32,
}

/// `clientBegin`: count team skins, assign the minority team (ties team 1).
pub fn client_begin(skins: &[&str], team1_skin: &str, team2_skin: &str) -> ClientBegin {
    let mut begin = ClientBegin {
        team: 1,
        team1_count: 0,
        team2_count: 0,
        unassigned: 0,
    };
    for skin in skins {
        match skin_team(skin, team1_skin, team2_skin) {
            Some(1) => begin.team1_count += 1,
            Some(_) => begin.team2_count += 1,
            None => begin.unassigned += 1,
        }
    }
    begin.team = assign_team(begin.team1_count, begin.team2_count);
    begin
}

/// `clientBegin` diagnostic when unassigned players are present.
pub fn client_begin_diagnostic(unassigned: i32) -> Option<String> {
    if unassigned != 0 {
        Some(format!("{unassigned} unassigned players present!"))
    } else {
        None
    }
}

/// Skin for an assigned team (`clientBegin` `setSkin` argument).
pub fn assigned_skin<'a>(team: i32, team1_skin: &'a str, team2_skin: &'a str) -> &'a str {
    if team == 2 {
        team2_skin
    } else {
        team1_skin
    }
}

/// Fallback spawn classname (`selectSpawn` unassigned skin).
pub const FALLBACK_SPAWN_CLASSNAME: &str = "info_player_deathmatch";

/// `selectSpawn` spot classname by plain skin equality (no slash gate):
/// team start, else `info_player_deathmatch`.
pub fn spawn_classname(skin: &str, team1_skin: &str, team2_skin: &str) -> &'static str {
    if skin == team1_skin {
        TEAM1_START_CLASSNAME
    } else if skin == team2_skin {
        TEAM2_START_CLASSNAME
    } else {
        FALLBACK_SPAWN_CLASSNAME
    }
}

/// `selectSpawn` farthest spot: first index whose distance strictly beats
/// the running best (seeded at 0); `None` defers to the host fallback.
pub fn farthest_spot(distances: &[f64]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut distance = 0.0;
    for (index, candidate) in distances.iter().enumerate() {
        if *candidate > distance {
            best = Some(index);
            distance = *candidate;
        }
    }
    best
}

/// Teleporter destination classname cleared by `postSpawn`.
pub const TELEPORTER_DEST_CLASSNAME: &str = "misc_teleporter_dest";

/// `postSpawn` tally: ball starts plus teleporter dests made non-solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PostSpawn {
    pub starts: i32,
    pub teleporter_dests: i32,
}

/// `postSpawn`: count ball starts and teleporter destinations.
pub fn post_spawn(classnames: &[&str]) -> PostSpawn {
    let mut spawn = PostSpawn {
        starts: 0,
        teleporter_dests: 0,
    };
    for classname in classnames {
        if *classname == TELEPORTER_DEST_CLASSNAME {
            spawn.teleporter_dests += 1;
        } else if *classname == BALL_START_CLASSNAME {
            spawn.starts += 1;
        }
    }
    spawn
}

/// `postSpawn` diagnostic when no ball starts exist.
pub fn post_spawn_diagnostic(starts: i32) -> Option<&'static str> {
    if starts == 0 {
        Some("No Deathball start points!")
    } else {
        None
    }
}

/// `changeKnockback`: non-ball targets keep their knockback untouched;
/// ball targets use the means table. Second value flags the diagnostic.
pub fn change_knockback(is_ball_target: bool, knockback: i32, means: i32) -> (i32, bool) {
    if !is_ball_target {
        return (knockback, false);
    }
    ball_knockback(knockback, means)
}

/// Zero-knockback diagnostic text (`changeKnockback`).
pub fn knockback_diagnostic(means: i32) -> String {
    format!("zero knockback, mod {means}")
}

/// Unassigned-player diagnostic (`goalTouch`).
pub const UNASSIGNED_PLAYER_DIAGNOSTIC: &str = "unassigned player!!!!";

/// Per-player `goalTouch` award.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalAward {
    /// No score change (slash-less skin, or opposing non-carrier).
    Skip,
    /// Slashed skin on neither team: host emits the diagnostic.
    Unassigned,
    /// Signed `addScore` amount (negative for the opposing carrier).
    Award(i32),
}

/// `goalTouch` award for one player: `trunc(wait + (carrier ? 5 : 0))`
/// to the scoring team, negated for the opposing ball carrier.
pub fn goal_award(
    skin: &str,
    team1_skin: &str,
    team2_skin: &str,
    scoring_team: i32,
    is_ball_enemy: bool,
    wait: i32,
) -> GoalAward {
    if !skin.contains('/') {
        return GoalAward::Skip;
    }
    let score = goal_player_score(wait, is_ball_enemy);
    match skin_team(skin, team1_skin, team2_skin) {
        None => GoalAward::Unassigned,
        Some(team) if team == scoring_team => GoalAward::Award(score),
        Some(_) if is_ball_enemy => GoalAward::Award(-score),
        Some(_) => GoalAward::Skip,
    }
}

impl DeathballState {
    /// `goalTouch` team half: score `wait` for the goal's team (by
    /// spawnflags) and return that team. Per-player awards, the ball
    /// reset, and `useTargets` stay host-side.
    pub fn apply_goal(&mut self, spawnflags: i32, wait: i32) -> i32 {
        let team = goal_team(spawnflags);
        if team == 1 {
            self.team1_score = goal_team_score(self.team1_score, wait);
        } else {
            self.team2_score = goal_team_score(self.team2_score, wait);
        }
        team
    }
}

/// Vector length (`length` in `ballTouch` / `speedTouch`).
pub fn vec_length(velocity: [f64; 3]) -> f64 {
    (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt()
}

/// Raw slam alignment (`ballTouch`): `dot(ball - other, velocity)`,
/// deliberately unnormalized; the slam needs it above 0.7.
pub fn slam_dot(ball_origin: [f64; 3], other_origin: [f64; 3], velocity: [f64; 3]) -> f64 {
    (ball_origin[0] - other_origin[0]) * velocity[0]
        + (ball_origin[1] - other_origin[1]) * velocity[1]
        + (ball_origin[2] - other_origin[2]) * velocity[2]
}

/// Ball slam hit (`ballTouch` `damage` arguments): damage and knockback
/// are both `trunc(speed / 10)`, means 52, at the ball origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BallSlam {
    pub damage: i32,
    pub knockback: i32,
    pub means: i32,
}

/// Slam hit for a ball speed.
pub fn ball_slam(speed: f64) -> BallSlam {
    let damage = slam_damage(speed);
    BallSlam {
        damage,
        knockback: damage,
        means: SLAM_MEANS,
    }
}

/// `ballTouch` live dispatch: players that can take damage are slammed
/// only with a present body, nonzero speed, and raw dot above 0.7.
pub fn ball_touch_slam(
    is_player: bool,
    can_take_damage: bool,
    ball_origin: [f64; 3],
    other_origin: Option<[f64; 3]>,
    velocity: [f64; 3],
) -> Option<BallSlam> {
    if !is_player || !can_take_damage {
        return None;
    }
    let other = other_origin?;
    let speed = vec_length(velocity);
    if speed != 0.0 && slam_aligned(slam_dot(ball_origin, other, velocity)) {
        Some(ball_slam(speed))
    } else {
        None
    }
}

/// Goal/respawn effect (`goalEffect`).
pub const GOAL_EFFECT: &str = "q2:dball_goal";
/// Respawn entity event (`respawn`).
pub const RESPAWN_EVENT: i32 = 6;
/// Missing-start diagnostic (`respawn`).
pub const NO_BALL_START_DIAGNOSTIC: &str = "No ball start points found!";

/// Ball respawn spec (`respawn`): model restored, solid box, event 6,
/// goal effect at the old origin. Zeroed angles/velocity, cleared
/// ground, `killQ2Box`, show, and link stay host-side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BallRespawn {
    pub model: &'static str,
    pub solid: &'static str,
    pub event: i32,
    pub effect: &'static str,
}

/// Ball respawn spec.
pub fn ball_respawn_spec() -> BallRespawn {
    BallRespawn {
        model: BALL_MODEL,
        solid: "box",
        event: RESPAWN_EVENT,
        effect: GOAL_EFFECT,
    }
}

/// `respawn` diagnostic when no ball start entities exist (the ball
/// then stays at its current origin).
pub fn respawn_diagnostic(available: i32) -> Option<&'static str> {
    if available == 0 {
        Some(NO_BALL_START_DIAGNOSTIC)
    } else {
        None
    }
}

/// `spawn` branching by classname and mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnAction {
    /// Unknown classname: not handled (`false`).
    NotHandled,
    /// Deathball classname outside deathmatch: remove, handled (`true`).
    Remove,
    /// Deathball classname in deathmatch: register callbacks and set up.
    Handled,
}

/// `spawn` admission: classname gate first, then the deathmatch gate.
pub fn spawn_action(classname: &str, is_deathmatch: bool) -> SpawnAction {
    if !deathball_spawn(classname) {
        SpawnAction::NotHandled
    } else if !is_deathmatch {
        SpawnAction::Remove
    } else {
        SpawnAction::Handled
    }
}

/// Pad speed default (`speed ||= 2`): falsy speeds become 2.
pub fn pad_speed_or_default(speed: f64) -> f64 {
    if speed == 0.0 || speed.is_nan() {
        PAD_SPEED
    } else {
        speed
    }
}

/// Pad delay default (`delay ||= 0.2`): falsy delays become 0.2.
pub fn pad_delay_or_default(delay: f64) -> f64 {
    if delay == 0.0 || delay.is_nan() {
        PAD_DELAY
    } else {
        delay
    }
}

/// Goal weight default (`wait ||= 10`): zero becomes 10.
pub fn goal_wait_or_default(wait: i32) -> i32 {
    if wait == 0 {
        GOAL_POINTS
    } else {
        wait
    }
}

/// Live ball setup (`spawn` ball branch): ±32 box, `new-toss` motion,
/// damageable and not invulnerable. Clip mask and combat creation
/// (no armor, no team) stay host-side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallLiveSpawn {
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub solid: &'static str,
    pub motion: &'static str,
    pub can_take_damage: bool,
    pub invulnerable: bool,
}

/// Live ball setup spec.
pub fn ball_live_spawn() -> BallLiveSpawn {
    BallLiveSpawn {
        bounds_min: [-32.0, -32.0, -32.0],
        bounds_max: [32.0, 32.0, 32.0],
        solid: "box",
        motion: "new-toss",
        can_take_damage: true,
        invulnerable: false,
    }
}

/// Live goal/pad setup (`spawn` trigger branch): hidden stationary
/// trigger; `movedir` comes from the spawn angles, then angles zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerSpawn {
    pub solid: &'static str,
    pub motion: &'static str,
    pub visible: bool,
}

/// Live goal/pad setup spec.
pub fn trigger_spawn() -> TriggerSpawn {
    TriggerSpawn {
        solid: "trigger",
        motion: "stationary",
        visible: false,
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
