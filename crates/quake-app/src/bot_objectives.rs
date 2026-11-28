// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot objective teams.
//! Port of the team legs in
//! `src/app/bootstrap/simulation/bot-objectives.ts`:
//! team-string parsing and CTF admission balancing.
//!
//! The live host (`rerelease_bot_objectives`) ports the factory
//! `rereleaseBotObjectives` (simulation + knowledge capture) and its
//! five named closures (`admit`, `mode`, `team`, `carrying`,
//! `goal`) behind [`RereleaseBotObjectivesSeam`]. The real
//! `SharedSimulation` binding (Q1/Q2 sources, cvar registry, combat,
//! bodies, inventory, and Q2 match runtimes) is the host remainder:
//! it implements the seam; the host never fakes effects.

use quake_bots::behavior::rerelease::brain::BotGameMode;
use quake_bots::behavior::rerelease::data::knowledge::BotKnowledge;
use quake_bots::behavior::rerelease::data::knowledge_q2::bot_game_mode;
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;

/// `rereleaseBotObjectives` team leg.
pub fn team_of(team: Option<&str>) -> i32 {
    match team {
        Some("team:red" | "red" | "1") => 1,
        Some("team:blue" | "blue" | "2") => 2,
        _ => 0,
    }
}

/// CTF admission balancing: join the smaller team.
pub fn balanced_team(red: i32, blue: i32) -> &'static str {
    if red <= blue {
        "red"
    } else {
        "blue"
    }
}

/// CTF admission gate: only CTF/LMCTF matches admit, and only
/// for teamless actors.
pub fn ctf_admits(ctf_match: bool, actor_team: i32) -> bool {
    ctf_match && actor_team == 0
}

/// CTF team tally and balanced pick from player teams.
pub fn ctf_balanced_pick(teams: &[i32]) -> &'static str {
    let red = teams.iter().filter(|team| **team == 1).count() as i32;
    let blue = teams.iter().filter(|team| **team == 2).count() as i32;
    balanced_team(red, blue)
}

/// Carrying check: any source objective carrier match, or CTF
/// inventory counts above zero for team flags.
pub fn carrying(source_carrier: bool, ctf_flags: i64) -> bool {
    source_carrier || ctf_flags > 0
}

/// Goal target eligibility: bot objective target that is not the
/// actor and not complete.
pub fn objective_goal_target(
    bot_goal: bool,
    complete: bool,
    target: Option<&str>,
    actor: &str,
) -> bool {
    bot_goal && !complete && target.is_some_and(|value| value != actor)
}

/// Deathmatch goal suppression: tag/deathball targets return
/// null for self or null targets.
pub fn deathmatch_goal_target(target: Option<&str>, actor: &str) -> bool {
    target.is_some_and(|value| value != actor)
}

/// Non-deathmatch goal fallback.
pub fn non_deathmatch_goal(deathmatch: bool) -> bool {
    !deathmatch
}

/// Bot asset family from simulation source presence.
pub fn bot_asset_family(q3: bool, q1: bool) -> &'static str {
    if q3 {
        "q3"
    } else if q1 {
        "q1"
    } else {
        "q2"
    }
}

/// Rerelease sibling product id for a family.
pub fn rerelease_sibling(family: &str) -> &'static str {
    if family == "q1" {
        "q1-rerelease-id1"
    } else {
        "q2-rerelease-baseq2"
    }
}

/// Rerelease asset source from simulation source presence.
pub fn rerelease_asset_source(q1: bool) -> &'static str {
    if q1 {
        "q1-rerelease"
    } else {
        "q2-rerelease"
    }
}

/// Arsenal knowledge family from provider prefix.
pub fn arsenal_family(provider: &str) -> &'static str {
    if provider.starts_with("q3:") {
        "q3"
    } else if provider.starts_with("q1:") {
        "q1"
    } else {
        "q2"
    }
}

/// Arsenal sibling id for a selected provider.
pub fn arsenal_sibling(provider: &str) -> &'static str {
    if provider.starts_with("q1:") {
        "q1-rerelease-id1"
    } else {
        "q2-rerelease-baseq2"
    }
}

/// Arsenal provenance note bytes target.
pub fn arsenal_provenance(provider: &str, content: &str, digest: &str) -> String {
    format!("{provider}\n{content}\n{digest}")
}

/// Bot asset selection kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotAssetKind {
    Q3,
    Rerelease,
}

impl BotAssetKind {
    pub fn name(self) -> &'static str {
        match self {
            BotAssetKind::Q3 => "q3",
            BotAssetKind::Rerelease => "rerelease",
        }
    }
}

/// Asset kind from source presence: Q3 wins, else rerelease.
pub fn bot_asset_kind(has_q3: bool) -> BotAssetKind {
    if has_q3 {
        BotAssetKind::Q3
    } else {
        BotAssetKind::Rerelease
    }
}

/// Sibling fallback gate: classic products without bot files
/// load the installed rerelease sibling.
pub fn sibling_fallback(has_weapons: bool, sibling_installed: bool) -> bool {
    !has_weapons && sibling_installed
}

/// Knowledge errors are fatal.
pub fn knowledge_valid(errors: &[String]) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Invalid native bot definitions: {}",
            errors.join("; ")
        ))
    }
}

/// Missing knowledge is fatal.
pub fn knowledge_present(present: bool) -> Result<(), String> {
    if present {
        Ok(())
    } else {
        Err("Native bot definitions disappeared during loading".to_string())
    }
}

/// Empty weapon knowledge is fatal.
pub fn weapon_knowledge_valid(count: usize) -> Result<(), String> {
    if count == 0 {
        Err("Selected arsenal lacks authored bot weapon knowledge".to_string())
    } else {
        Ok(())
    }
}

/// Native definitions missing error.
pub fn native_definitions_missing(present: bool) -> Result<(), String> {
    if present {
        Ok(())
    } else {
        Err("Native bot definitions disappeared during loading".to_string())
    }
}

/// Q1 bot shot row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1BotShot {
    pub damage: f64,
    pub count: i32,
    pub cycle: f64,
    pub ammo: i32,
    pub speed: f64,
    pub range: f64,
    pub radius: f64,
    pub spread_x: f64,
    pub spread_y: f64,
    pub forward: f64,
    pub side: f64,
}

/// Q1 bot shot kernel from `bot-q1-knowledge.ts`.
pub fn q1_bot_shot(
    weapon: &str,
    nails: i32,
    shells: i32,
    nail_speed: f64,
    nail_side: f64,
) -> Result<Q1BotShot, String> {
    let row = |damage: f64,
               count: i32,
               cycle: f64,
               ammo: i32,
               speed: f64,
               range: f64,
               radius: f64,
               spread_x: f64,
               spread_y: f64,
               forward: f64,
               side: f64| Q1BotShot {
        damage,
        count,
        cycle,
        ammo,
        speed,
        range,
        radius,
        spread_x,
        spread_y,
        forward,
        side,
    };
    match weapon {
        "axe" => Ok(row(20.0, 1, 0.5, 0, 0.0, 64.0, 0.0, 0.0, 0.0, 0.0, 0.0)),
        "shotgun" => Ok(row(4.0, 6, 0.5, 1, 0.0, 2048.0, 0.0, 0.04, 0.04, 10.0, 0.0)),
        "supershotgun" => {
            if shells > 1 {
                Ok(row(
                    4.0, 14, 0.7, 2, 0.0, 2048.0, 0.0, 0.14, 0.08, 10.0, 0.0,
                ))
            } else {
                Ok(row(4.0, 6, 0.7, 1, 0.0, 2048.0, 0.0, 0.04, 0.04, 10.0, 0.0))
            }
        }
        "nailgun" => Ok(row(
            9.0,
            1,
            0.1,
            1,
            nail_speed,
            nail_speed * 6.0,
            0.0,
            0.0,
            0.0,
            0.0,
            nail_side * 4.0,
        )),
        "supernailgun" => {
            if nails >= 2 {
                Ok(row(
                    18.0,
                    1,
                    0.1,
                    2,
                    nail_speed,
                    nail_speed * 6.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ))
            } else {
                Ok(row(
                    9.0,
                    1,
                    0.1,
                    1,
                    nail_speed,
                    nail_speed * 6.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    nail_side * 4.0,
                ))
            }
        }
        "rocketlauncher" => Ok(row(
            110.0, 1, 0.8, 1, 1000.0, 5000.0, 160.0, 0.0, 0.0, 8.0, 0.0,
        )),
        "lightning" => Ok(row(30.0, 1, 0.1, 1, 0.0, 600.0, 0.0, 0.0, 0.0, 0.0, 0.0)),
        "grenadelauncher" => {
            Err("Q1 grenade trajectories are not admitted by bot weapon knowledge".to_string())
        }
        _ => Err(format!("Unknown Q1 bot weapon: {weapon}")),
    }
}

/// Spread conversion to degrees.
pub fn spread_degrees(spread: f64) -> f64 {
    (spread.atan() * 180.0 / std::f64::consts::PI) / 6.0
}

/// Bullet muzzle height.
pub fn bullet_muzzle_height(bounds_min_z: f64, bounds_max_z: f64, has_body: bool) -> f64 {
    if has_body {
        bounds_min_z + (bounds_max_z - bounds_min_z) * 0.7
    } else {
        15.2
    }
}

/// Non-bullet muzzle height.
pub fn default_muzzle_height(bullets: bool) -> f64 {
    if bullets {
        15.2
    } else {
        16.0
    }
}

/// Q1 bot knowledge uncovered weapons.
pub fn q1_uncovered(base_weapon: bool, registered: bool) -> bool {
    !base_weapon || registered
}

/// Q2 bot ballistics row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2BotBallistics {
    pub damage: f64,
    pub speed: f64,
    pub range: f64,
    pub radius: f64,
    pub horizontal: f64,
    pub vertical: f64,
    pub count: i32,
    pub cycle: f64,
    pub gravity: f64,
    pub bounce: f64,
    pub detonation: f64,
    pub lift: f64,
}

/// Q2 bot ballistics from `bot-q2-knowledge.ts`.
pub fn q2_bot_ballistics(name: &str, rerelease: bool, deathmatch: bool) -> Option<Q2BotBallistics> {
    let shot = |damage: f64,
                speed: f64,
                range: f64,
                radius: f64,
                horizontal: f64,
                vertical: f64,
                count: i32,
                cycle: f64| Q2BotBallistics {
        damage,
        speed,
        range,
        radius,
        horizontal,
        vertical,
        count,
        cycle,
        gravity: 0.0,
        bounce: 0.0,
        detonation: 0.0,
        lift: 0.0,
    };
    match name {
        "blaster" => Some(shot(
            if rerelease || deathmatch { 15.0 } else { 10.0 },
            if rerelease { 1500.0 } else { 1000.0 },
            if rerelease { 3000.0 } else { 2000.0 },
            0.0,
            0.0,
            0.0,
            1,
            0.5,
        )),
        "shotgun" => Some(shot(4.0, 0.0, 8192.0, 0.0, 500.0, 500.0, 12, 1.2)),
        "supershotgun" => Some(shot(6.0, 0.0, 8192.0, 0.0, 1000.0, 500.0, 20, 1.2)),
        "machinegun" => Some(shot(8.0, 0.0, 8192.0, 0.0, 300.0, 500.0, 1, 0.1)),
        "chaingun" => Some(shot(
            if deathmatch { 6.0 } else { 8.0 },
            0.0,
            8192.0,
            0.0,
            300.0,
            500.0,
            3,
            0.1,
        )),
        "grenadelauncher" => Some(Q2BotBallistics {
            damage: 120.0,
            speed: 600.0,
            range: 1500.0,
            radius: 160.0,
            horizontal: 0.0,
            vertical: 0.0,
            count: 1,
            cycle: 1.2,
            gravity: 1.0,
            bounce: 1.5,
            detonation: 2.5,
            lift: 200.0,
        }),
        "rocketlauncher" => Some(shot(109.5, 650.0, 8000.0, 120.0, 0.0, 0.0, 1, 0.9)),
        "hyperblaster" => Some(shot(
            if deathmatch { 15.0 } else { 20.0 },
            1000.0,
            2000.0,
            0.0,
            0.0,
            0.0,
            1,
            0.1,
        )),
        "railgun" => Some(shot(
            if deathmatch {
                100.0
            } else if rerelease {
                125.0
            } else {
                150.0
            },
            0.0,
            8192.0,
            0.0,
            0.0,
            0.0,
            1,
            1.6,
        )),
        "ionripper" => Some(shot(
            if deathmatch { 30.0 } else { 50.0 },
            500.0,
            1500.0,
            0.0,
            (std::f64::consts::PI / 180.0).tan() * 8192.0,
            0.0,
            1,
            0.3,
        )),
        "phalanx" => Some(shot(
            74.5,
            725.0,
            8000.0,
            120.0,
            ((1.5 * std::f64::consts::PI) / 180.0).tan() * 8192.0,
            0.0,
            2,
            1.6,
        )),
        "etf_rifle" => Some(shot(
            10.0,
            if rerelease { 1150.0 } else { 750.0 },
            8000.0,
            0.0,
            0.0,
            0.0,
            1,
            0.1,
        )),
        "heatbeam" => Some(shot(15.0, 0.0, 8192.0, 0.0, 0.0, 0.0, 1, 0.1)),
        _ => None,
    }
}

/// Q2 bot uncovered weapons: unknown or gravity weapons.
pub fn q2_uncovered(ballistics: Option<&Q2BotBallistics>) -> bool {
    ballistics.is_none_or(|ballistics| ballistics.gravity > 0.0)
}

/// Q2 bot usable gate: owned weapon and enough ammo.
pub fn q2_usable(owned: i64, ammo_count: Option<i64>, quantity: i64) -> bool {
    owned > 0 && ammo_count.is_some_and(|count| count >= quantity)
}

/// Q3 bot maximum range: gauntlet 60, else unlimited.
pub fn q3_bot_max_range(weapon: i32) -> Option<i32> {
    if weapon == 1 {
        Some(60)
    } else {
        None
    }
}

/// Q3 bot melee: gauntlet only.
pub fn q3_bot_melee(weapon: i32) -> bool {
    weapon == 1
}

/// Q3 bot weapon routing: base weapons through grappling hook.
pub fn q3_bot_weapon_included(weapon: i32) -> bool {
    (1..=10).contains(&weapon)
}

/// Q3 bot resolve weapon: owned and nonzero ammo.
pub fn q3_resolve_weapon(owned: i64, ammo: Option<i64>) -> bool {
    owned > 0 && ammo.is_none_or(|count| count != 0)
}

/// Rerelease population checkpoint validation.
#[derive(Clone, Debug)]
pub struct RereleasePopulation {
    pub version: i64,
    pub kind: String,
    pub assets: String,
    pub next_observation: i64,
    pub heard_count: usize,
    pub client_slots: Vec<i64>,
    pub observation_numbers: Vec<i64>,
}

/// `RereleasePopulationCheckpoint.restore` validation rules.
pub fn validate_rerelease_population(
    population: &RereleasePopulation,
    expected_assets: &str,
    transport_clients: usize,
    elapsed_milliseconds: f64,
) -> Result<(), String> {
    if population.version != 1 {
        return Err("Invalid rerelease population version".to_string());
    }
    if population.kind != "rerelease" {
        return Err("Invalid rerelease population kind".to_string());
    }
    if population.assets != expected_assets {
        return Err("Saved native bot assets differ from mounted definitions".to_string());
    }
    if population.next_observation < 1 {
        return Err("Invalid native bot observation sequence".to_string());
    }
    if !elapsed_milliseconds.is_finite() || elapsed_milliseconds < 0.0 {
        return Err("Native bot elapsed is invalid".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    for number in &population.observation_numbers {
        if *number < 1 || *number >= population.next_observation || !seen.insert(*number) {
            return Err("Invalid native bot observation sequence".to_string());
        }
    }
    let mut slots = std::collections::HashSet::new();
    for slot in &population.client_slots {
        if *slot < 0 || !slots.insert(*slot) {
            return Err("Invalid native bot client slot".to_string());
        }
    }
    if population.client_slots.len() != transport_clients {
        return Err("Saved native bot decisions and transport clients differ".to_string());
    }
    Ok(())
}

/// Rerelease goal status mapping for move/follow calls.
pub fn rerelease_goal_status(before: i64, after: i64) -> i64 {
    if after == 0 {
        0
    } else if after == 1 {
        3
    } else if before == 0 {
        1
    } else {
        2
    }
}

/// Move-to-point completion within tolerance.
pub fn goal_within_tolerance(origin: [f64; 3], point: [f64; 3], tolerance: f64) -> bool {
    let dx = origin[0] - point[0];
    let dy = origin[1] - point[1];
    let dz = origin[2] - point[2];
    (dx * dx + dy * dy + dz * dz).sqrt() <= tolerance
}

/// Round-robin character index for addbot/minimum fills.
pub fn round_robin_index(connections: usize, character_count: usize) -> usize {
    if character_count == 0 {
        0
    } else {
        connections % character_count
    }
}

/// Numeric addbot skill: clamp into the skill table or default.
pub fn addbot_numeric_skill(raw: Option<f64>, skill_count: usize, default_index: usize) -> usize {
    match raw {
        Some(value) if value.is_finite() => {
            if skill_count == 0 {
                default_index
            } else {
                (skill_count - 1).min((value.trunc() as i64).max(0) as usize)
            }
        }
        _ => default_index,
    }
}

/// Minimum-bot fill gate: enabled and below the minimum.
pub fn minimum_bot_fill(enabled: bool, identities: usize, minimum: i64) -> bool {
    enabled && (identities as i64) < minimum
}

/// Clamped minimum count for a max-client cap.
pub fn clamped_minimum(max_clients: usize, requested: i64) -> i64 {
    (max_clients as i64).min(requested.max(0))
}

/// MG3 monster profile constants.
pub fn mg3_monster_profile_step() -> f64 {
    18.0
}

/// MG3 monster profile floor normal.
pub fn mg3_monster_profile_floor() -> f64 {
    0.7
}

/// MG3 monster profile maximum drop.
pub fn mg3_monster_profile_drop() -> f64 {
    18.0
}

/// MG3 monster admission: walk/drop/swim only.
pub fn mg3_monster_admitted(mode: &str) -> bool {
    matches!(mode, "walk" | "drop" | "swim")
}

/// MG3 monster route continuity: within 2 units.
pub fn mg3_monster_connected(gap: f64) -> bool {
    gap <= 2.0
}

/// MG3 monster endpoint tolerance: within 2 units.
pub fn mg3_monster_reached(gap: f64) -> bool {
    gap <= 2.0
}

/// MG3 monster trajectory steps: ceil(distance/8) + 2.
pub fn mg3_monster_steps(distance: f64) -> i64 {
    ((distance / 8.0).ceil() as i64) + 2
}

/// MG3 admit platform requirement.
pub fn mg3_requires_q1(kind: &str) -> bool {
    kind == "q1-netquake" || kind == "q1-quakeworld"
}

/// Q2 bot weapon offsets.
pub fn q2_bot_offset(name: &str, rerelease: bool) -> (f64, f64, f64) {
    if name == "blaster" || name == "hyperblaster" {
        (24.0, 8.0, -8.0)
    } else if name == "ionripper" {
        (16.0, 7.0, -8.0)
    } else if name == "etf_rifle" {
        (15.0, 8.0, -8.0)
    } else if name == "heatbeam" {
        (7.0, 2.0, -3.0)
    } else if name == "railgun" {
        (0.0, 7.0, -8.0)
    } else if name == "rocketlauncher" {
        (8.0, 8.0, -8.0)
    } else if name == "grenadelauncher" {
        (8.0, if rerelease { 0.0 } else { 8.0 }, -8.0)
    } else {
        (
            0.0,
            if name == "phalanx" {
                8.0
            } else if rerelease {
                0.0
            } else {
                8.0
            },
            -8.0,
        )
    }
}

/// Bot mode game type: CTF/LMCTF forces ctf, otherwise coop/
/// singleplayer selects horde when horde cvar is nonzero.
pub fn mode_game_type(
    ctf: bool,
    simulation_mode: &str,
    horde_nonzero: bool,
) -> Option<&'static str> {
    if ctf {
        Some("ctf")
    } else if simulation_mode == "coop" || simulation_mode == "singleplayer" {
        Some(if horde_nonzero { "horde" } else { "coop" })
    } else {
        None
    }
}

/// Deathball team from skin comparison.
pub fn deathball_team(skin: &str, team1_skin: &str, team2_skin: &str) -> i32 {
    if skin == team1_skin {
        1
    } else if skin == team2_skin {
        2
    } else {
        0
    }
}

/// Non-deathmatch simulation movement players join team 1.
pub fn simulation_team(is_deathmatch: bool, has_movement: bool) -> i32 {
    if !is_deathmatch && has_movement {
        1
    } else {
        0
    }
}

/// Live Q2 match behind `rereleaseBotObjectives` (TS `instanceof` checks).
/// [`BotObjectivesMatchKind::Other`] covers no Q2 source and any Q2
/// match that is not CTF/LMCTF/Tag/DeathBall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotObjectivesMatchKind {
    Other,
    Q2Ctf,
    Q2Lmctf,
    Q2Tag,
    Q2DeathBall,
}

/// One source objective row (`SourceObjectiveState` plus `botGoal`).
/// `stage` and `id` are unread by `rereleaseBotObjectives` and stay
/// out of the seam.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotObjective {
    pub bot_goal: bool,
    pub complete: bool,
    pub carrier: Option<ActorId>,
    pub target: Option<ActorId>,
}

/// Simulation seam for `rereleaseBotObjectives`. The real binding
/// projects `SharedSimulation` (q1/q2 sources, cvar registry,
/// players, combat, bodies, inventory, and the Q2 match runtimes).
/// Reads take `&self`; the one effect (`playerCommand("team", …)`
/// from `admit`) takes `&mut self`.
pub trait RereleaseBotObjectivesSeam {
    /// `q1?.cvars ?? simulation.q2ServerCvars()` is non-null.
    fn has_cvar_registry(&self) -> bool;
    /// `registry.variableValue(name)` (0 when missing).
    fn cvar_value(&self, name: &str) -> f64;
    /// `simulation.options.mode`.
    fn simulation_mode(&self) -> &str;
    /// `simulation.q2Source()` is non-null.
    fn has_q2_source(&self) -> bool;
    /// `simulation.q2Source()?.product.match.source` runtime kind.
    fn match_kind(&self) -> BotObjectivesMatchKind;
    /// `q1?.composition.ctf !== null && !== undefined`.
    fn q1_ctf_present(&self) -> bool;
    /// `q1.composition.ctf.carried(actor) !== null`.
    fn q1_ctf_carried(&self, actor: &ActorId) -> bool;
    /// `match.flags.carried(actor, q2.game) !== null` (LMCTF).
    fn lmctf_carried(&self, actor: &ActorId) -> bool;
    /// `match.states.get(actor)?.team ?? 0` (Q2 CTF/LMCTF).
    fn ctf_team(&self, actor: &ActorId) -> i32;
    /// `simulation.players()`.
    fn players(&self) -> Vec<ActorId>;
    /// `simulation.movementPlayer(actor) !== null`.
    fn has_movement_player(&self, actor: &ActorId) -> bool;
    /// `simulation.combat.read(actor)?.team`.
    fn combat_team(&self, actor: &ActorId) -> Option<String>;
    /// `match.hooks.skin(actor)` (DeathBall).
    fn deathball_skin(&self, actor: &ActorId) -> String;
    /// `match.hooks.settings()` (DeathBall): (team1Skin, team2Skin).
    fn deathball_team_skins(&self) -> (String, String);
    /// `simulation.sourceObjectives()`.
    fn source_objectives(&self) -> Vec<BotObjective>;
    /// `simulation.inventory.count(actor, item)`.
    fn flag_item_count(&self, actor: &ActorId, item: &str) -> i64;
    /// `simulation.bodies.read(target)?.origin`.
    fn body_origin(&self, actor: &ActorId) -> Option<Vec3>;
    /// `q2?.product.rerelease?.entities.poi?.origin`.
    fn rerelease_poi_origin(&self) -> Option<Vec3>;
    /// `match.ownerActor()` (Tag).
    fn tag_owner(&self) -> Option<ActorId>;
    /// `match.ballActor()` (DeathBall).
    fn deathball_ball(&self) -> Option<ActorId>;
    /// `simulation.playerCommand(actor, name, args)`.
    fn player_command(&mut self, actor: &ActorId, name: &str, args: &[&str]);
}

/// Live `RereleaseBotObjectives` (`admit`/`mode`/`team`/`carrying`/
/// `goal`). Borrows the simulation mutably for `admit` and the
/// knowledge for `mode`; calling the five methods drives the
/// simulation through the seam.
pub struct RereleaseBotObjectives<'a, S> {
    simulation: &'a mut S,
    knowledge: &'a BotKnowledge,
}

/// `rereleaseBotObjectives` factory: captures the simulation and the
/// knowledge, failing when no cvar registry backs `gameMode`.
pub fn rerelease_bot_objectives<'a, S: RereleaseBotObjectivesSeam>(
    simulation: &'a mut S,
    knowledge: &'a BotKnowledge,
) -> Result<RereleaseBotObjectives<'a, S>, String> {
    if !simulation.has_cvar_registry() {
        return Err("Bot objective source registry unavailable".to_string());
    }
    Ok(RereleaseBotObjectives {
        simulation,
        knowledge,
    })
}

impl<S: RereleaseBotObjectivesSeam> RereleaseBotObjectives<'_, S> {
    /// `admit`: CTF/LMCTF teamless actors join the smaller team.
    pub fn admit(&mut self, actor: &ActorId) {
        let is_ctf = matches!(
            self.simulation.match_kind(),
            BotObjectivesMatchKind::Q2Ctf | BotObjectivesMatchKind::Q2Lmctf
        );
        if !ctf_admits(is_ctf, self.simulation.ctf_team(actor)) {
            return;
        }
        let teams: Vec<i32> = self
            .simulation
            .players()
            .iter()
            .map(|player| self.simulation.ctf_team(player))
            .collect();
        let pick = ctf_balanced_pick(&teams);
        self.simulation.player_command(actor, "team", &[pick]);
    }

    /// `mode`: knowledge game mode with CTF/coop/deathball overrides.
    pub fn mode(&self) -> BotGameMode {
        let mut mode = bot_game_mode(self.knowledge, &|name: &str| {
            self.simulation.cvar_value(name)
        });
        let kind = self.simulation.match_kind();
        let ctf = self.simulation.q1_ctf_present()
            || matches!(
                kind,
                BotObjectivesMatchKind::Q2Ctf | BotObjectivesMatchKind::Q2Lmctf
            );
        if let Some(game_type) = mode_game_type(
            ctf,
            self.simulation.simulation_mode(),
            self.simulation.cvar_value("horde") != 0.0,
        ) {
            mode.game_type = game_type.to_string();
            mode.has_teams = Some(true);
        } else if kind == BotObjectivesMatchKind::Q2DeathBall {
            mode.has_teams = Some(true);
        }
        mode
    }

    /// `team`: movement, CTF/LMCTF, deathball, then combat strings.
    pub fn team(&self, actor: &ActorId) -> i32 {
        let movement_team = simulation_team(
            self.simulation.simulation_mode() == "deathmatch",
            self.simulation.has_movement_player(actor),
        );
        if movement_team != 0 {
            return movement_team;
        }
        match self.simulation.match_kind() {
            BotObjectivesMatchKind::Q2Ctf | BotObjectivesMatchKind::Q2Lmctf => {
                self.simulation.ctf_team(actor)
            }
            BotObjectivesMatchKind::Q2DeathBall => {
                let (team1_skin, team2_skin) = self.simulation.deathball_team_skins();
                deathball_team(
                    &self.simulation.deathball_skin(actor),
                    &team1_skin,
                    &team2_skin,
                )
            }
            _ => team_of(self.simulation.combat_team(actor).as_deref()),
        }
    }

    /// `carrying`: source carrier, Q1 CTF, LMCTF, Q2 CTF inventory,
    /// then Tag owner (first branch that applies decides).
    pub fn carrying(&self, actor: &ActorId) -> bool {
        if self
            .simulation
            .source_objectives()
            .iter()
            .any(|objective| objective.carrier.as_ref() == Some(actor))
        {
            return true;
        }
        if self.simulation.q1_ctf_present() {
            return self.simulation.q1_ctf_carried(actor);
        }
        let kind = self.simulation.match_kind();
        if kind == BotObjectivesMatchKind::Q2Lmctf && self.simulation.has_q2_source() {
            return self.simulation.lmctf_carried(actor);
        }
        if kind == BotObjectivesMatchKind::Q2Ctf {
            return self.simulation.flag_item_count(actor, "q2:item_flag_team1") > 0
                || self.simulation.flag_item_count(actor, "q2:item_flag_team2") > 0;
        }
        kind == BotObjectivesMatchKind::Q2Tag && self.simulation.tag_owner().as_ref() == Some(actor)
    }

    /// `goal`: first bot-goal objective target, rerelease POI outside
    /// deathmatch, then Tag owner / DeathBall ball in deathmatch.
    pub fn goal(&self, actor: &ActorId) -> Option<Vec3> {
        let objectives = self.simulation.source_objectives();
        if let Some(objective) = objectives.iter().find(|objective| {
            objective.bot_goal
                && !objective.complete
                && objective
                    .target
                    .as_ref()
                    .is_some_and(|target| target != actor)
        }) {
            if let Some(target) = objective.target.as_ref() {
                return self.simulation.body_origin(target);
            }
        }
        if non_deathmatch_goal(self.simulation.simulation_mode() == "deathmatch") {
            return self.simulation.rerelease_poi_origin();
        }
        let target = match self.simulation.match_kind() {
            BotObjectivesMatchKind::Q2Tag => self.simulation.tag_owner(),
            BotObjectivesMatchKind::Q2DeathBall => self.simulation.deathball_ball(),
            _ => None,
        };
        match target {
            Some(target) if &target != actor => self.simulation.body_origin(&target),
            _ => None,
        }
    }
}
