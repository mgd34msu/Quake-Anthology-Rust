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
    other_is_ball && timestamp < now && velocity_length >= 1.0 && pad_aligned(dot_value, team_one)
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

// ---------------------------------------------------------------------------
// Live layer (`Q2DeathBall` in `modes/deathball.ts`): ball/goal/pad
// spawn/think/touch/pain/die orchestration plus `checkRules` /
// `clientBegin` / `selectSpawn` / `postSpawn` / capture+restore, driven
// through the shared [`Q2MpHost`] seam (the CTF/LMCTF live pattern).
// Settings reuse `crate::q2_match_selection::DeathballSettings`
// (`team1Skin` / `team2Skin` / `goalLimit`).
//
// HOST REMAINDER (documented, not faked): `combat.create` mass/armor,
// `entity.maxHealth` / `entity.wait|speed|delay|movedir` entity-field
// writes (no `Q2MpHost` seam — mirrored in [`DeathballLive::triggers`],
// defaulted at spawn exactly like TS `||=`), `angularVelocity`,
// ball damage knockback/point/normal/direction (`Q2MpHost::damage`
// has no such args), saved-actor resolution (`restore` takes the
// host-resolved ball), and the `selectSpawn` fallback (`None` defers
// to the host default, the CTF `select_spawn` pattern). Pain/die are
// bound by the orchestrator through `pain_dispatch` / `die_dispatch`
// by callback name (only touch has an entity setter on the seam).
// ---------------------------------------------------------------------------

use crate::q2_callbacks::CallbackFamily;
use crate::q2_entities::movedir;
use crate::q2_fields_masks::monster_solid_mask;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_match_selection::DeathballSettings;
use crate::q2_mp_ctf::{vdot, vlen, vscale, vsub, Q2MpHost};
use crate::q2_runtime::{Q2Foundation, Q2Host};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Deathball classnames for `Q2Foundation` registration.
pub const DEATHBALL_CLASSNAMES: [&str; 6] = [
    BALL_CLASSNAME,
    GOAL_CLASSNAME,
    PAD_CLASSNAME,
    BALL_START_CLASSNAME,
    TEAM1_START_CLASSNAME,
    TEAM2_START_CLASSNAME,
];

/// Register every deathball classname into `Q2Foundation` (the
/// `register_ctf_classnames` pattern). The live think/touch/die rows
/// are [`deathball_live_registrations`]; the goal/pad starts are
/// covered here by classname.
pub fn register_deathball_classnames<H: Q2Host>(foundation: &mut Q2Foundation<H>) {
    for classname in DEATHBALL_CLASSNAMES {
        foundation.register_classname(classname);
    }
}

/// Live registration rows for the foundation (the
/// `tag_live_registrations` analogue): (classname, think seed, touch
/// seed, die seed) from the TS `callbacks` getter. The ball carries
/// think/touch/die; the goal and pad carry only a touch.
pub fn deathball_live_registrations(
) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        (
            BALL_CLASSNAME,
            "DBall_BallRespawn",
            "DBall_BallTouch",
            "DBall_BallDie",
        ),
        (GOAL_CLASSNAME, "", "DBall_GoalTouch", ""),
        (PAD_CLASSNAME, "", "DBall_SpeedTouch", ""),
    ]
}

/// Whether a callback name belongs to the deathball think set.
/// Mirrors `q2_mines::is_mine_think`.
pub fn is_deathball_think(name: &str) -> bool {
    DEATHBALL_THINK.contains(&name)
}

/// Whether a callback name belongs to the deathball touch set.
/// Mirrors `q2_mines::is_mine_touch`.
pub fn is_deathball_touch(name: &str) -> bool {
    DEATHBALL_TOUCH.contains(&name)
}

/// Whether a callback name belongs to the deathball pain set.
pub fn is_deathball_pain(name: &str) -> bool {
    DEATHBALL_PAIN.contains(&name)
}

/// Whether a callback name belongs to the deathball die set.
/// Mirrors `q2_mines::is_mine_die`.
pub fn is_deathball_die(name: &str) -> bool {
    DEATHBALL_DIE.contains(&name)
}

/// Unified callbacks (TS `callbacks` getter): think + touch + pain + die
/// names the host scheduler routes. Mirrors `q2_tag::tag_callbacks`.
pub fn deathball_callbacks() -> (
    Vec<&'static str>,
    Vec<&'static str>,
    Vec<&'static str>,
    Vec<&'static str>,
) {
    (
        DEATHBALL_THINK.to_vec(),
        DEATHBALL_TOUCH.to_vec(),
        DEATHBALL_PAIN.to_vec(),
        DEATHBALL_DIE.to_vec(),
    )
}

/// Which live role a classname plays: the scoring ball, the scoring
/// goal trigger, or the speed pad. The start markers
/// (`dm_dball_ball_start` / `dm_dball_team1_start` /
/// `dm_dball_team2_start`) carry no callbacks in TS and return `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathballLiveGroup {
    Ball,
    Goal,
    Pad,
}

/// Route a classname to its live role; unknown classnames return `None`.
/// Mirrors `q2_doppleganger::live_group`.
pub fn live_group(classname: &str) -> Option<DeathballLiveGroup> {
    if classname == BALL_CLASSNAME {
        Some(DeathballLiveGroup::Ball)
    } else if classname == GOAL_CLASSNAME {
        Some(DeathballLiveGroup::Goal)
    } else if classname == PAD_CLASSNAME {
        Some(DeathballLiveGroup::Pad)
    } else {
        None
    }
}

/// Whether the deathball live layer claims the classname at all.
/// Mirrors `q2_doppleganger::live_claims`.
pub fn live_claims(classname: &str) -> bool {
    live_group(classname).is_some()
}

/// Live callback role for the host loop (TS `callbacks` getter handles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathballCallbackKind {
    BallRespawn,
    BallTouch,
    GoalTouch,
    SpeedTouch,
    BallPain,
    BallDie,
}

/// Callback role for a name, or `None` when this class does not own it.
/// Mirrors `q2_doppleganger::live_callback_kind`.
pub fn live_callback_kind(name: &str) -> Option<DeathballCallbackKind> {
    if name == DEATHBALL_THINK[0] {
        Some(DeathballCallbackKind::BallRespawn)
    } else if name == DEATHBALL_TOUCH[0] {
        Some(DeathballCallbackKind::BallTouch)
    } else if name == DEATHBALL_TOUCH[1] {
        Some(DeathballCallbackKind::GoalTouch)
    } else if name == DEATHBALL_TOUCH[2] {
        Some(DeathballCallbackKind::SpeedTouch)
    } else if name == DEATHBALL_PAIN[0] {
        Some(DeathballCallbackKind::BallPain)
    } else if name == DEATHBALL_DIE[0] {
        Some(DeathballCallbackKind::BallDie)
    } else {
        None
    }
}

/// Register the deathball callbacks (TS `callbacks` getter via
/// `game.sourceCallbacks.register(this.callbacks)`, `deathball.ts:242`).
/// Mirrors `q2_doppleganger::register_doppleganger_live` /
/// `q2_spheres::register_spheres_live`. Idempotent:
/// re-registering the same names is `Ok`.
pub fn register_deathball_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in DEATHBALL_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in DEATHBALL_TOUCH {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    for name in DEATHBALL_PAIN {
        registry.register_family(CallbackFamily::Pain, &[(*name, *name)])?;
    }
    for name in DEATHBALL_DIE {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    Ok(())
}

/// Per-trigger mirror of the TS entity fields `entity.wait`,
/// `entity.speed`, `entity.delay`, and `entity.movedir` (no
/// `Q2MpHost` seam for generic entity fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathballTrigger {
    pub wait: i32,
    pub speed: f64,
    pub delay: f64,
    pub movedir: [f64; 3],
}

/// `Q2DeathBall` live class (`modes/deathball.ts`).
#[derive(Clone, Debug)]
pub struct DeathballLive {
    settings: DeathballSettings,
    rerelease: bool,
    ball: Option<ActorId>,
    starts: i32,
    team1_score: i32,
    team2_score: i32,
    triggers: HashMap<ActorId, DeathballTrigger>,
}

impl DeathballLive {
    pub fn new(settings: DeathballSettings, rerelease: bool) -> Self {
        Self {
            settings,
            rerelease,
            ball: None,
            starts: 0,
            team1_score: 0,
            team2_score: 0,
            triggers: HashMap::new(),
        }
    }

    /// `ballActor`.
    pub fn ball_actor(&self) -> Option<&ActorId> {
        self.ball.as_ref()
    }

    /// `scores`.
    pub fn scores(&self) -> (i32, i32) {
        (self.team1_score, self.team2_score)
    }

    /// `hooks.settings()` (the `Q2Ctf::rules` analogue).
    pub fn settings(&self) -> &DeathballSettings {
        &self.settings
    }

    /// TS `callbacks` getter (see [`register_deathball_live`]):
    /// think names the host scheduler routes.
    pub fn think_callbacks() -> &'static [&'static str] {
        DEATHBALL_THINK
    }

    /// TS `callbacks` getter (see [`register_deathball_live`]):
    /// touch names the host scheduler routes.
    pub fn touch_callbacks() -> &'static [&'static str] {
        DEATHBALL_TOUCH
    }

    /// TS `callbacks` getter (see [`register_deathball_live`]):
    /// pain names the host scheduler routes.
    pub fn pain_callbacks() -> &'static [&'static str] {
        DEATHBALL_PAIN
    }

    /// TS `callbacks` getter (see [`register_deathball_live`]):
    /// die names the host scheduler routes.
    pub fn die_callbacks() -> &'static [&'static str] {
        DEATHBALL_DIE
    }

    /// Register the deathball callbacks (TS `callbacks` getter):
    /// [`register_deathball_live`]. The live path registers through
    /// `host.register_callbacks()` inside `spawn`
    /// (`game.sourceCallbacks.register`, `deathball.ts:242`); this
    /// registry-direct form serves hosts without the live `Q2MpHost`.
    pub fn register(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
        register_deathball_live(registry)
    }

    /// `changeDamage` (TS `Q2DeathBall.changeDamage`) via the pure
    /// kernel: the ball itself takes 1, a non-ball attacker halves,
    /// the ball attacker deals full damage. A `None` attacker
    /// matches only a missing ball (the Tag `change_damage_for`
    /// analogue).
    pub fn change_damage(&self, target: &ActorId, attacker: Option<&ActorId>, damage: i32) -> i32 {
        change_damage(
            self.ball.as_ref() == Some(target),
            self.ball.as_ref() == attacker,
            damage,
        )
    }

    /// `changeKnockback` (TS `Q2DeathBall.changeKnockback`): non-ball
    /// targets keep their knockback; ball targets use the means
    /// table, with the zero-knockback diagnostic emitted through the
    /// host.
    pub fn change_knockback(
        &self,
        host: &mut impl Q2MpHost,
        target: &ActorId,
        knockback: i32,
        means: i32,
    ) -> i32 {
        if self.ball.as_ref() != Some(target) {
            return knockback;
        }
        let (next, diagnosed) = change_knockback(true, knockback, means);
        if diagnosed {
            host.diagnostic(knockback_diagnostic(means));
        }
        next
    }

    /// `capture`: snapshot ball slot plus starts/scores.
    pub fn capture(&self) -> DeathballCheckpoint {
        DeathballCheckpoint {
            ball: self.ball.as_ref().map(|actor| actor.slot() as i32),
            starts: self.starts,
            team1_score: self.team1_score,
            team2_score: self.team2_score,
        }
    }

    /// `restore`: the host resolves `saved.ball`
    /// (`resolveSaved` / `referenceSaved`) and passes the live ball;
    /// starts/scores apply through [`restore_checkpoint`].
    pub fn restore(&mut self, saved: &DeathballCheckpoint, ball: Option<ActorId>) {
        let mut state = DeathballState {
            starts: self.starts,
            team1_score: self.team1_score,
            team2_score: self.team2_score,
        };
        restore_checkpoint(&mut state, saved);
        self.starts = state.starts;
        self.team1_score = state.team1_score;
        self.team2_score = state.team2_score;
        self.ball = ball;
    }

    /// `checkRules`: at the goal limit, print the winner, end the
    /// level, and report `true`.
    pub fn check_rules(&mut self, host: &mut impl Q2MpHost) -> bool {
        let limit = self.settings.goal_limit;
        if limit == 0.0 {
            return false;
        }
        let winner = if self.team1_score as f64 >= limit {
            Some(1)
        } else if self.team2_score as f64 >= limit {
            Some(2)
        } else {
            None
        };
        let Some(winner) = winner else {
            return false;
        };
        host.print(&winner_text(winner), None, WINNER_PRINT_LEVEL);
        host.end_level(None);
        true
    }

    /// `clientBegin`: assign the minority team skin to the joiner.
    pub fn client_begin(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let mut one = 0;
        let mut two = 0;
        let mut unassigned = 0;
        for player in host.players() {
            if &player == actor {
                continue;
            }
            let skin = host.player_skin(&player);
            if skin.contains('/') && skin == self.settings.team1_skin {
                one += 1;
            } else if skin.contains('/') && skin == self.settings.team2_skin {
                two += 1;
            } else {
                unassigned += 1;
            }
        }
        let skin = assigned_skin(
            assign_team(one, two),
            self.settings.team1_skin,
            self.settings.team2_skin,
        );
        host.set_skin(actor, skin);
        if let Some(message) = client_begin_diagnostic(unassigned) {
            host.diagnostic(message);
        }
    }

    /// `selectSpawn`: farthest team start (z + 9). `None` defers to
    /// the host fallback (`hooks.selectSpawn`).
    pub fn select_spawn(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &ActorId,
    ) -> Option<([f64; 3], [f64; 3])> {
        let skin = host.player_skin(actor);
        let classname = spawn_classname(&skin, self.settings.team1_skin, self.settings.team2_skin);
        let mut best: Option<ActorId> = None;
        let mut distance = 0.0;
        for spot in host.find_classname(classname) {
            let candidate = spawn_distance(host, &spot);
            if candidate > distance {
                best = Some(spot);
                distance = candidate;
            }
        }
        let best = best?;
        let body = host.entity(&best)?;
        Some((spawn_lift(body.origin), body.angles))
    }

    /// `postSpawn`: count ball starts, hide teleporter destinations.
    pub fn post_spawn(&mut self, host: &mut impl Q2MpHost) {
        self.starts = 0;
        for actor in host.find_classname(TELEPORTER_DEST_CLASSNAME) {
            host.set_solid(&actor, "none");
        }
        self.starts = host.find_classname(BALL_START_CLASSNAME).len() as i32;
        if let Some(message) = post_spawn_diagnostic(self.starts) {
            host.diagnostic(message.to_string());
        }
    }

    /// `spawn`: classname gate, deathmatch gate, ball/goal/pad setup.
    pub fn spawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let Some(snapshot) = host.entity(actor) else {
            return false;
        };
        if !deathball_spawn_admits(&snapshot.classname) {
            return false;
        }
        if !host.deathmatch_mode() {
            host.remove(actor);
            return true;
        }
        host.register_callbacks();
        match snapshot.classname.as_str() {
            BALL_CLASSNAME => {
                self.ball = Some(actor.clone());
                host.set_model(actor, BALL_MODEL);
                host.set_clip_mask(actor, monster_solid_mask(self.rerelease));
                host.set_touch(actor, Some("DBall_BallTouch"));
                host.set_health(actor, BALL_HEALTH);
                host.set_combat_traits(actor, None, true, false);
                host.move_entity(
                    actor,
                    snapshot.origin,
                    snapshot.velocity,
                    [-32.0, -32.0, -32.0],
                    [32.0, 32.0, 32.0],
                );
                host.set_solid(actor, "box");
                host.set_motion(actor, "new-toss");
                host.show(actor);
            }
            GOAL_CLASSNAME | PAD_CLASSNAME => {
                let pad = snapshot.classname == PAD_CLASSNAME;
                host.set_touch(
                    actor,
                    Some(if pad {
                        "DBall_SpeedTouch"
                    } else {
                        "DBall_GoalTouch"
                    }),
                );
                host.set_visible(actor, false);
                let params = DeathballTrigger {
                    wait: if pad { 0 } else { GOAL_POINTS },
                    speed: if pad { PAD_SPEED } else { 0.0 },
                    delay: if pad { PAD_DELAY } else { 0.0 },
                    movedir: movedir(snapshot.angles),
                };
                self.triggers.insert(actor.clone(), params);
                host.set_angles(actor, [0.0, 0.0, 0.0]);
                host.set_solid(actor, "trigger");
                host.set_motion(actor, "stationary");
                host.show(actor);
            }
            _ => {}
        }
        true
    }

    /// Think dispatch (`callbacks.think`). Unknown names `false`.
    pub fn think_dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
    ) -> bool {
        match name {
            "DBall_BallRespawn" => {
                self.respawn(host, actor);
                true
            }
            _ => false,
        }
    }

    /// Touch dispatch (`callbacks.touch`). Unknown names `false`.
    pub fn touch_dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
        other: &ActorId,
    ) -> bool {
        match name {
            "DBall_BallTouch" => {
                self.ball_touch(host, actor, other);
                true
            }
            "DBall_GoalTouch" => {
                self.goal_touch(host, actor, other);
                true
            }
            "DBall_SpeedTouch" => {
                self.speed_touch(host, actor, other);
                true
            }
            _ => false,
        }
    }

    /// Pain dispatch (`callbacks.pain`). Unknown names `false`.
    pub fn pain_dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
        attacker: Option<&ActorId>,
    ) -> bool {
        match name {
            "DBall_BallPain" => {
                self.ball_pain(host, actor, attacker);
                true
            }
            _ => false,
        }
    }

    /// Die dispatch (`callbacks.die`). Unknown names `false`.
    pub fn die_dispatch(&mut self, host: &mut impl Q2MpHost, name: &str, actor: &ActorId) -> bool {
        match name {
            "DBall_BallDie" => {
                self.reset_ball(host, actor);
                true
            }
            _ => false,
        }
    }

    /// `DBall_BallTouch`: slam a damageable player along the velocity.
    fn ball_touch(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, other: &ActorId) {
        if !host.is_player(other) || !host.can_take_damage(other) {
            return;
        }
        let Some(ball) = host.entity(actor) else {
            return;
        };
        let Some(other_body) = host.entity(other) else {
            return;
        };
        if let Some(slam) = ball_touch_slam(
            true,
            true,
            ball.origin,
            Some(other_body.origin),
            ball.velocity,
        ) {
            host.damage(
                other,
                Some(actor),
                Some(actor),
                slam.damage as f64,
                slam.means,
                0,
            );
        }
    }

    /// `DBall_GoalTouch`: score the goal's team, award players.
    fn goal_touch(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, other: &ActorId) {
        let Some(ball_id) = self.ball.clone() else {
            return;
        };
        if *other != ball_id {
            return;
        }
        let Some(goal) = host.entity(actor) else {
            return;
        };
        let Some(ball) = host.entity(&ball_id) else {
            return;
        };
        let team = goal_team(goal.spawnflags);
        let wait = self
            .triggers
            .get(actor)
            .map(|params| params.wait)
            .unwrap_or(GOAL_POINTS);
        if team == 1 {
            self.team1_score = goal_team_score(self.team1_score, wait);
        } else {
            self.team2_score = goal_team_score(self.team2_score, wait);
        }
        let enemy = ball.enemy.clone();
        for player in host.players() {
            let skin = host.player_skin(&player);
            let is_enemy = enemy.as_ref() == Some(&player);
            match goal_award(
                &skin,
                self.settings.team1_skin,
                self.settings.team2_skin,
                team,
                is_enemy,
                wait,
            ) {
                GoalAward::Skip => {}
                GoalAward::Unassigned => host.diagnostic(UNASSIGNED_PLAYER_DIAGNOSTIC.to_string()),
                GoalAward::Award(amount) => host.add_score(&player, amount),
            }
        }
        self.reset_ball(host, &ball_id);
        host.use_targets(actor, &ball_id);
    }

    /// `DBall_SpeedTouch`: launch the ball along its velocity.
    fn speed_touch(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, other: &ActorId) {
        let Some(ball_id) = self.ball.clone() else {
            return;
        };
        if *other != ball_id {
            return;
        }
        let Some(pad) = host.entity(actor) else {
            return;
        };
        if pad.timestamp >= host.now() {
            return;
        }
        let Some(ball) = host.entity(&ball_id) else {
            return;
        };
        let velocity = ball.velocity;
        let speed = vlen(velocity);
        if speed < 1.0 {
            return;
        }
        let params = self
            .triggers
            .get(actor)
            .copied()
            .unwrap_or(DeathballTrigger {
                wait: GOAL_POINTS,
                speed: PAD_SPEED,
                delay: PAD_DELAY,
                movedir: [0.0, 0.0, 0.0],
            });
        if (pad.spawnflags & 1) != 0
            && vdot(vscale(velocity, 1.0 / speed), params.movedir) < PAD_ALIGNMENT
        {
            return;
        }
        host.set_timestamp(actor, speed_touch_next(host.now(), params.delay));
        host.set_velocity(&ball_id, speed_touch_velocity(velocity, params.speed));
        host.set_motion(&ball_id, &ball.motion);
    }

    /// `DBall_BallPain`: remember the attacker, refill health.
    fn ball_pain(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, attacker: Option<&ActorId>) {
        host.set_enemy(actor, attacker);
        let max = host
            .entity(actor)
            .map(|snapshot| snapshot.max_health)
            .unwrap_or(0.0);
        let health = if max > 0.0 { max as i32 } else { BALL_HEALTH };
        host.set_health(actor, health);
    }

    /// `resetBall` for die/goal: hide the ball, respawn in 2s.
    fn reset_ball(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let Some(entity) = host.entity(actor) else {
            return;
        };
        host.emit_effect(GOAL_EFFECT, entity.origin, [0.0, 0.0, 0.0], 0, 0);
        host.set_angles(actor, [0.0, 0.0, 0.0]);
        host.set_velocity(actor, [0.0, 0.0, 0.0]);
        host.set_motion(actor, &entity.motion);
        host.set_solid(actor, "none");
        host.schedule(actor, BALL_RESPAWN_DELAY, "DBall_BallRespawn");
    }

    /// `DBall_BallRespawn`: re-place the ball at a random start.
    fn respawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let Some(entity) = host.entity(actor) else {
            return;
        };
        host.emit_effect(GOAL_EFFECT, entity.origin, [0.0, 0.0, 0.0], 0, 0);
        let starts = host.find_classname(BALL_START_CLASSNAME);
        let pick = respawn_pick(host.random(), self.starts, starts.len() as i32);
        if pick < 0 {
            host.diagnostic(NO_BALL_START_DIAGNOSTIC.to_string());
        }
        let origin = if pick >= 0 {
            host.entity(&starts[pick as usize])
                .map(|spot| spot.origin)
                .unwrap_or(entity.origin)
        } else {
            entity.origin
        };
        host.set_model(actor, BALL_MODEL);
        host.move_entity(
            actor,
            origin,
            [0.0, 0.0, 0.0],
            entity.bounds_min,
            entity.bounds_max,
        );
        host.set_angles(actor, [0.0, 0.0, 0.0]);
        host.set_solid(actor, "box");
        host.set_motion(actor, &entity.motion);
        host.show(actor);
        host.entity_event(actor, RESPAWN_EVENT);
        host.kill_box(actor);
        host.link(actor);
    }
}

/// Spawn distance (`q2PlayersRange`): nearest living player to a spot.
fn spawn_distance(host: &impl Q2MpHost, spot: &ActorId) -> f64 {
    let spot_origin = host
        .entity(spot)
        .map(|entity| entity.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let mut closest: f64 = 9999999.0;
    for player in host.players() {
        if host.health(&player) <= 0 {
            continue;
        }
        if let Some(body) = host.entity(&player) {
            closest = closest.min(vlen(vsub(body.origin, spot_origin)));
        }
    }
    closest
}
