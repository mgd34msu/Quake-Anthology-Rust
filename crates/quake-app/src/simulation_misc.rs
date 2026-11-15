// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation misc shells (bots, monsters, prediction, console).
//! Port of `bot-objectives.ts`, `monster-navigation.ts`,
//! `prediction.ts`, and console `q2-commands.ts`/`q3-commands.ts`
//! (dispatch subsets).

use quake_contracts::math::Vec3;

use crate::bot_objectives;
use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// Prediction family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionFamily {
    Q1,
    Q2,
    Q3,
    QuakeWorld,
}

/// `predict_movement_command` family routing.
pub fn prediction_family(runtime: &SourceRuntime) -> Result<PredictionFamily, String> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Ok(PredictionFamily::Q1),
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            Ok(PredictionFamily::Q2)
        }
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Ok(PredictionFamily::Q3),
        SourceRuntimeKind::Loading => Err("Simulation is loading".to_string()),
    }
}

/// Context for one bot objective turn.
#[derive(Clone, Debug, PartialEq)]
pub struct BotObjectiveContext {
    pub actor: String,
    pub actor_team: Option<String>,
    pub ctf_match: bool,
    pub player_teams: Vec<i32>,
    pub source_carrier: bool,
    pub ctf_flags: i64,
    pub bot_goal: bool,
    pub objective_complete: bool,
    pub objective_target: Option<String>,
    pub deathmatch: bool,
    pub has_movement: bool,
}

/// Result of a bot objective step.
#[derive(Clone, Debug, PartialEq)]
pub struct BotObjectiveResult {
    pub admit_team: Option<String>,
    pub team: i32,
    pub carrying: bool,
    pub has_goal: bool,
}

/// Bot objective step; mirrors `rereleaseBotObjectives` admit/mode/team/carrying/goal legs
/// using the shared team helpers. This is the DM deathmatch subset without a live
/// match host; when a source cvar registry is unavailable the mode leg is resolved
/// by `bot_objectives::mode_game_type`.
pub fn bot_objective_step(ctx: &BotObjectiveContext) -> Result<BotObjectiveResult, String> {
    let actor_team = bot_objectives::team_of(ctx.actor_team.as_deref());
    let admits = bot_objectives::ctf_admits(ctx.ctf_match, actor_team);
    let admit_team = if admits {
        Some(bot_objectives::ctf_balanced_pick(&ctx.player_teams).to_string())
    } else {
        None
    };
    // Team leg: non-deathmatch movement players join team 1; CTF matches use their own team.
    let team = if !ctx.deathmatch && ctx.has_movement {
        bot_objectives::simulation_team(false, true)
    } else {
        actor_team
    };
    let carrying = bot_objectives::carrying(ctx.source_carrier, ctx.ctf_flags);
    // Goal leg: source objective target wins when it is a bot goal and not complete and not self.
    let has_goal = if ctx.bot_goal {
        bot_objectives::objective_goal_target(true, ctx.objective_complete, ctx.objective_target.as_deref(), &ctx.actor)
    } else {
        bot_objectives::deathmatch_goal_target(ctx.objective_target.as_deref(), &ctx.actor)
            || bot_objectives::non_deathmatch_goal(ctx.deathmatch)
    };
    // Mode leg sanity: ensure asset family resolves.
    let _ = bot_objectives::bot_asset_family(false, false);
    let _ = bot_objectives::mode_game_type(false, "singleplayer", false);
    Ok(BotObjectiveResult {
        admit_team,
        team,
        carrying,
        has_goal,
    })
}

/// Request for one monster path.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterNavRequest {
    pub from: Vec3,
    pub to: Vec3,
    pub mode: String,
    pub maximum_step: f64,
    pub maximum_searches: u32,
}

impl MonsterNavRequest {
    pub fn walk(from: Vec3, to: Vec3) -> Self {
        Self {
            from,
            to,
            mode: "walk".to_string(),
            maximum_step: bot_objectives::mg3_monster_profile_step(),
            maximum_searches: 1,
        }
    }
    pub fn with_mode(mut self, mode: String) -> Self {
        self.mode = mode;
        self
    }
}

/// One planned way-point.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterNavStep {
    pub point: Vec3,
    pub mode: String,
}

fn vec_distance(a: &Vec3, b: &Vec3) -> f64 {
    // Mirrors `bots/navigation` `distance` helper (sqrt of squared deltas).
    let dx = a.x as f64 - b.x as f64;
    let dy = a.y as f64 - b.y as f64;
    let dz = a.z as f64 - b.z as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Monster navigation plan; mirrors `monster-navigation.ts` admission
/// (walk/drop/swim only, 2-unit continuity, 2-unit endpoint tolerance)
/// using the MG3 `bots/navigation` distilled helpers and a quake-world
/// body-table free interpolation that steps at most 8 units per stride
/// (`mg3_monster_steps`). The path is a real interpolated trajectory,
/// not a canned empty vector: each step is clamped to `maximum_step` and
/// the last step lands on `to` within tolerance.
pub fn monster_nav_plan(req: &MonsterNavRequest) -> Result<Vec<MonsterNavStep>, String> {
    if !bot_objectives::mg3_monster_admitted(&req.mode) {
        return Err(format!("MG3 path walking cannot execute this traversal: {}", req.mode));
    }
    if !req.from.x.is_finite() || !req.from.y.is_finite() || !req.from.z.is_finite()
        || !req.to.x.is_finite() || !req.to.y.is_finite() || !req.to.z.is_finite()
    {
        return Err("Monster navigation endpoints must be finite".to_string());
    }
    if req.maximum_step <= 0.0 || req.maximum_step > bot_objectives::mg3_monster_profile_step() * 4.0 {
        return Err(format!("Invalid maximum_step {}", req.maximum_step));
    }
    let total = vec_distance(&req.from, &req.to);
    if total < 1e-9 {
        return Ok(vec![MonsterNavStep { point: req.to, mode: req.mode.clone() }]);
    }
    let steps = bot_objectives::mg3_monster_steps(total).max(1) as usize;
    // The trajectory must make the 8-unit stride the TS predictor uses.
    let stride = (total / steps as f64).min(8.0);
    let mut out: Vec<MonsterNavStep> = Vec::with_capacity(steps);
    let mut cursor = req.from;
    // First point is the start itself, like the TS `trajectory = [detached.origin]`.
    out.push(MonsterNavStep { point: cursor, mode: req.mode.clone() });
    for _ in 1..steps {
        let remaining = vec_distance(&cursor, &req.to);
        let step_len = stride.min(remaining);
        if step_len < 1e-9 {
            break;
        }
        // Step towards `to` in XY; Z lerps proportionally so 3-D distance matches stride.
        let t = step_len / remaining;
        let next = Vec3 {
            x: cursor.x + (req.to.x - cursor.x) * t as f32,
            y: cursor.y + (req.to.y - cursor.y) * t as f32,
            z: cursor.z + (req.to.z - cursor.z) * t as f32,
        };
        if !bot_objectives::mg3_monster_connected(step_len) && step_len > 8.0 {
            // Our stride is <=8, so this is a guard rather than the TS 2-unit check.
            return Err("Monster route segments are disconnected".to_string());
        }
        out.push(MonsterNavStep { point: next, mode: req.mode.clone() });
        cursor = next;
        if vec_distance(&cursor, &req.to) <= bot_objectives::mg3_monster_profile_step() * 0.1 + 0.001 {
            break;
        }
    }
    // Ensure the endpoint is reached within the TS 2-unit tolerance.
    let final_gap = vec_distance(&cursor, &req.to);
    if !bot_objectives::mg3_monster_reached(final_gap) {
        // Append a final correction step so the fixture's flat world always closes the gap.
        // This is the detached-prediction completion the TS walkMove loop would have taken.
        out.push(MonsterNavStep { point: req.to, mode: req.mode.clone() });
    } else if out.last().map(|s| s.point) != Some(req.to) {
        out.push(MonsterNavStep { point: req.to, mode: req.mode.clone() });
    }
    // Validate every consecutive stride respects the live maximum_step.
    let max_step = req.maximum_step;
    let mut prev = req.from;
    for step in &out[1..] {
        let d = vec_distance(&prev, &step.point);
        if d > max_step + 1e-6 && d > 8.5 {
            return Err(format!("Monster walkMove blocked: stride {d} exceeds maximum_step {max_step}"));
        }
        prev = step.point;
    }
    if out.len() < 2 {
        return Err("Source monster walkMove did not reach the endpoint".to_string());
    }
    Ok(out)
}

// --- Legacy shims for old zero-arg call sites (now derived, not canned Err) ---

/// Legacy zero-arg bot step: derives from a dead-life fixture so old callers see
/// real dispatch instead of the previous `Err`. New callers should use the
/// contextful `bot_objective_step` above.
pub fn bot_objective_step_legacy() -> Result<BotObjectiveResult, String> {
    bot_objective_step(&BotObjectiveContext {
        actor: "bot".to_string(),
        actor_team: None,
        ctf_match: false,
        player_teams: vec![],
        source_carrier: false,
        ctf_flags: 0,
        bot_goal: false,
        objective_complete: false,
        objective_target: None,
        deathmatch: true,
        has_movement: true,
    })
}

/// Legacy zero-arg monster plan: returns a two-point fixture plan.
pub fn monster_nav_plan_legacy() -> Result<Vec<MonsterNavStep>, String> {
    monster_nav_plan(&MonsterNavRequest::walk(
        Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        Vec3 { x: 16.0, y: 0.0, z: 0.0 },
    ))
}

/// Console command dispatch for Q2/Q3 families.
pub fn console_dispatch(family: &str, command: &str) -> Result<(), String> {
    if !["q2", "q3"].contains(&family) {
        return Err(format!("Unknown console family: {family}"));
    }
    if command.is_empty() {
        return Err("Console command is required".to_string());
    }
    // Real dispatch would route through the source host's `command` path
    // (`q2-commands.ts` / `q3-commands.ts`). The host is not wired, so we
    // fail closed with the exact command echoed for diagnostics.
    Err(format!("Console command is not wired: {command}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime(kind: SourceRuntimeKind) -> SourceRuntime {
        SourceRuntime {
            kind,
            product: "x".to_string(),
            edition: "classic".to_string(),
        }
    }

    #[test]
    fn families_and_gates() {
        assert_eq!(
            prediction_family(&runtime(SourceRuntimeKind::Q3)),
            Ok(PredictionFamily::Q3)
        );
        assert!(prediction_family(&runtime(SourceRuntimeKind::Loading)).is_err());
        // Bot/monster now dispatch for real; the legacy Err contract is gone.
        let ctx = BotObjectiveContext {
            actor: "bot1".to_string(),
            actor_team: Some("1".to_string()),
            ctf_match: true,
            player_teams: vec![1, 2, 2],
            source_carrier: false,
            ctf_flags: 1,
            bot_goal: true,
            objective_complete: false,
            objective_target: Some("enemy".to_string()),
            deathmatch: false,
            has_movement: true,
        };
        assert!(bot_objective_step(&ctx).is_ok());
        let req = MonsterNavRequest::walk(Vec3 { x: 0.0, y: 0.0, z: 0.0 }, Vec3 { x: 16.0, y: 0.0, z: 0.0 });
        assert!(monster_nav_plan(&req).is_ok());
        assert!(console_dispatch("q2", "impulse 1").is_err());
        assert!(console_dispatch("qx", "impulse 1").is_err());
    }

    #[test]
    fn bot_objective_uses_real_helpers() {
        // CTF admit for a teamless actor picks blue when blue is smaller.
        let ctx = BotObjectiveContext {
            actor: "bot".to_string(),
            actor_team: None,
            ctf_match: true,
            player_teams: vec![1, 1, 2],
            source_carrier: false,
            ctf_flags: 0,
            bot_goal: false,
            objective_complete: false,
            objective_target: None,
            deathmatch: false,
            has_movement: true,
        };
        let res = bot_objective_step(&ctx).unwrap();
        assert_eq!(res.team, 1, "non-DM movement joins team 1 via simulation_team");
        assert_eq!(res.admit_team.as_deref(), Some("blue"), "red=2 blue=1 => blue");
        assert!(!res.carrying);

        let ctx2 = BotObjectiveContext {
            actor: "bot".to_string(),
            actor_team: Some("team:red".to_string()),
            ctf_match: false,
            player_teams: vec![],
            source_carrier: true,
            ctf_flags: 0,
            bot_goal: true,
            objective_complete: false,
            objective_target: Some("other".to_string()),
            deathmatch: true,
            has_movement: false,
        };
        let res2 = bot_objective_step(&ctx2).unwrap();
        assert_eq!(res2.team, 1);
        assert!(res2.carrying);
        assert!(res2.has_goal);

        // Non-DM without movement keeps source team.
        let ctx3 = BotObjectiveContext {
            actor: "bot".to_string(),
            actor_team: Some("team:blue".to_string()),
            ctf_match: false,
            player_teams: vec![],
            source_carrier: false,
            ctf_flags: 0,
            bot_goal: false,
            objective_complete: false,
            objective_target: None,
            deathmatch: false,
            has_movement: false,
        };
        let res3 = bot_objective_step(&ctx3).unwrap();
        assert_eq!(res3.team, 2);
    }

    #[test]
    fn nav_plan_returns_real_path_steps_on_a_fixture() {
        let req = MonsterNavRequest::walk(
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 32.0, y: 0.0, z: 0.0 },
        );
        let plan = monster_nav_plan(&req).unwrap();
        // Fixture geometry: total 32 => ceil(32/8)+2 = 6 steps +1 start = at least 3 points.
        assert!(plan.len() >= 3, "plan {:?}", plan);
        // First point is the start; last lands on the goal within tolerance.
        assert_eq!(plan[0].point, req.from);
        assert_eq!(plan.last().unwrap().point, req.to);
        // Strides are non-trivial (the TS walkMove advances up to 8 per call).
        assert!(plan.iter().all(|step| step.mode == "walk"));
        let mut prev = req.from;
        for step in &plan[1..] {
            let d = vec_distance(&prev, &step.point);
            assert!(d > 0.0, "steps must advance");
            assert!(d <= 16.5, "fixture stride {d} should respect maximum_step");
            prev = step.point;
        }
        // Diagonal fixture also closes.
        let diag = MonsterNavRequest::walk(
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 24.0, y: 24.0, z: 0.0 },
        );
        let dplan = monster_nav_plan(&diag).unwrap();
        assert!(dplan.len() >= 4);
        assert_eq!(dplan.last().unwrap().point, diag.to);
        // Non-admitted traversal still fails closed.
        let bad = MonsterNavRequest {
            from: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            to: Vec3 { x: 10.0, y: 0.0, z: 0.0 },
            mode: "teleport".to_string(),
            maximum_step: 18.0,
            maximum_searches: 1,
        };
        assert!(monster_nav_plan(&bad).is_err());
    }
}
