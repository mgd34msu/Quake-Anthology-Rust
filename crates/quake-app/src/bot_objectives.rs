// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot objective teams.
//! Port of the team legs in
//! `src/app/bootstrap/simulation/bot-objectives.ts`:
//! team-string parsing and CTF admission balancing.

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
pub fn objective_goal_target(bot_goal: bool, complete: bool, target: Option<&str>, actor: &str) -> bool {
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
        Err(format!("Invalid native bot definitions: {}", errors.join("; ")))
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
    let row = |damage: f64, count: i32, cycle: f64, ammo: i32, speed: f64, range: f64, radius: f64, spread_x: f64, spread_y: f64, forward: f64, side: f64| Q1BotShot {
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
                Ok(row(4.0, 14, 0.7, 2, 0.0, 2048.0, 0.0, 0.14, 0.08, 10.0, 0.0))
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
                Ok(row(18.0, 1, 0.1, 2, nail_speed, nail_speed * 6.0, 0.0, 0.0, 0.0, 0.0, 0.0))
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
        "rocketlauncher" => Ok(row(110.0, 1, 0.8, 1, 1000.0, 5000.0, 160.0, 0.0, 0.0, 8.0, 0.0)),
        "lightning" => Ok(row(30.0, 1, 0.1, 1, 0.0, 600.0, 0.0, 0.0, 0.0, 0.0, 0.0)),
        "grenadelauncher" => Err("Q1 grenade trajectories are not admitted by bot weapon knowledge".to_string()),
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
    let shot = |damage: f64, speed: f64, range: f64, radius: f64, horizontal: f64, vertical: f64, count: i32, cycle: f64| Q2BotBallistics {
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
        "blaster" => Some(shot(if rerelease || deathmatch { 15.0 } else { 10.0 }, if rerelease { 1500.0 } else { 1000.0 }, if rerelease { 3000.0 } else { 2000.0 }, 0.0, 0.0, 0.0, 1, 0.5)),
        "shotgun" => Some(shot(4.0, 0.0, 8192.0, 0.0, 500.0, 500.0, 12, 1.2)),
        "supershotgun" => Some(shot(6.0, 0.0, 8192.0, 0.0, 1000.0, 500.0, 20, 1.2)),
        "machinegun" => Some(shot(8.0, 0.0, 8192.0, 0.0, 300.0, 500.0, 1, 0.1)),
        "chaingun" => Some(shot(if deathmatch { 6.0 } else { 8.0 }, 0.0, 8192.0, 0.0, 300.0, 500.0, 3, 0.1)),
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
        "hyperblaster" => Some(shot(if deathmatch { 15.0 } else { 20.0 }, 1000.0, 2000.0, 0.0, 0.0, 0.0, 1, 0.1)),
        "railgun" => Some(shot(if deathmatch { 100.0 } else if rerelease { 125.0 } else { 150.0 }, 0.0, 8192.0, 0.0, 0.0, 0.0, 1, 1.6)),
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
        "etf_rifle" => Some(shot(10.0, if rerelease { 1150.0 } else { 750.0 }, 8000.0, 0.0, 0.0, 0.0, 1, 0.1)),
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
    weapon >= 1 && weapon <= 10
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
        (0.0, if name == "phalanx" { 8.0 } else if rerelease { 0.0 } else { 8.0 }, -8.0)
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
    if !is_deathmatch && has_movement { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_teams() {
        assert_eq!(team_of(Some("team:red")), 1);
        assert_eq!(team_of(Some("blue")), 2);
        assert_eq!(team_of(Some("3")), 0);
        assert_eq!(team_of(None), 0);
        assert_eq!(balanced_team(1, 1), "red");
        assert_eq!(balanced_team(2, 1), "blue");
        assert_eq!(deathball_team("s1", "s1", "s2"), 1);
        assert_eq!(deathball_team("s2", "s1", "s2"), 2);
        assert_eq!(deathball_team("s3", "s1", "s2"), 0);
        assert_eq!(simulation_team(false, true), 1);
        assert_eq!(simulation_team(true, true), 0);
        assert!(ctf_admits(true, 0));
        assert!(!ctf_admits(true, 1));
        assert!(!ctf_admits(false, 0));
        assert_eq!(ctf_balanced_pick(&[1, 2, 2]), "red");
        assert_eq!(ctf_balanced_pick(&[2, 2, 1]), "red");
        assert_eq!(ctf_balanced_pick(&[1, 1, 2]), "blue");
        assert_eq!(mode_game_type(true, "deathmatch", false), Some("ctf"));
        assert_eq!(mode_game_type(false, "coop", true), Some("horde"));
        assert_eq!(mode_game_type(false, "singleplayer", false), Some("coop"));
        assert_eq!(mode_game_type(false, "deathmatch", false), None);
        assert!(carrying(true, 0));
        assert!(carrying(false, 1));
        assert!(!carrying(false, 0));
        assert!(objective_goal_target(true, false, Some("a"), "b"));
        assert!(!objective_goal_target(true, false, Some("b"), "b"));
        assert!(!objective_goal_target(true, true, Some("a"), "b"));
        assert!(!objective_goal_target(false, false, Some("a"), "b"));
        assert!(deathmatch_goal_target(Some("a"), "b"));
        assert!(!deathmatch_goal_target(Some("b"), "b"));
        assert!(!deathmatch_goal_target(None, "b"));
        assert!(non_deathmatch_goal(false));
        assert!(!non_deathmatch_goal(true));
        assert_eq!(bot_asset_family(true, true), "q3");
        assert_eq!(bot_asset_family(false, true), "q1");
        assert_eq!(bot_asset_family(false, false), "q2");
        assert_eq!(rerelease_sibling("q1"), "q1-rerelease-id1");
        assert_eq!(rerelease_sibling("q2"), "q2-rerelease-baseq2");
        assert_eq!(rerelease_asset_source(true), "q1-rerelease");
        assert_eq!(rerelease_asset_source(false), "q2-rerelease");
        assert_eq!(arsenal_family("q3:weapon"), "q3");
        assert_eq!(arsenal_family("q1:weapon"), "q1");
        assert_eq!(arsenal_family("q2:weapon"), "q2");
        assert_eq!(arsenal_sibling("q1:weapon"), "q1-rerelease-id1");
        assert_eq!(arsenal_sibling("q2:weapon"), "q2-rerelease-baseq2");
        assert_eq!(arsenal_provenance("q3:p", "c", "d"), "q3:p\nc\nd");
        assert_eq!(bot_asset_kind(true), BotAssetKind::Q3);
        assert_eq!(bot_asset_kind(false), BotAssetKind::Rerelease);
        assert!(sibling_fallback(false, true));
        assert!(!sibling_fallback(true, true));
        assert!(knowledge_valid(&[]).is_ok());
        assert!(knowledge_valid(&["e".to_string()]).is_err());
        assert!(knowledge_present(true).is_ok());
        assert!(knowledge_present(false).is_err());
        assert!(weapon_knowledge_valid(3).is_ok());
        assert!(weapon_knowledge_valid(0).is_err());
        assert!(native_definitions_missing(true).is_ok());
        assert!(native_definitions_missing(false).is_err());
        let axe = q1_bot_shot("axe", 0, 0, 1000.0, 1.0).unwrap();
        assert_eq!(axe.damage, 20.0);
        let double = q1_bot_shot("supershotgun", 0, 2, 1000.0, 1.0).unwrap();
        assert_eq!(double.count, 14);
        assert_eq!(double.ammo, 2);
        let single = q1_bot_shot("supershotgun", 0, 1, 1000.0, 1.0).unwrap();
        assert_eq!(single.count, 6);
        let rockets = q1_bot_shot("rocketlauncher", 0, 0, 1000.0, 1.0).unwrap();
        assert_eq!(rockets.radius, 160.0);
        assert!(q1_bot_shot("grenadelauncher", 0, 0, 1000.0, 1.0).is_err());
        assert!((spread_degrees(0.04) - 0.3819).abs() < 0.001);
        assert!((bullet_muzzle_height(-24.0, 32.0, true) - 15.2).abs() < 0.001);
        assert_eq!(default_muzzle_height(true), 15.2);
        assert_eq!(default_muzzle_height(false), 16.0);
        assert!(!q1_uncovered(true, false));
        assert!(q1_uncovered(true, true));
        assert!(q1_uncovered(false, false));
        let blaster = q2_bot_ballistics("blaster", true, false).unwrap();
        assert_eq!(blaster.damage, 15.0);
        assert_eq!(blaster.speed, 1500.0);
        let rail = q2_bot_ballistics("railgun", true, false).unwrap();
        assert_eq!(rail.damage, 125.0);
        let grenade = q2_bot_ballistics("grenadelauncher", false, false).unwrap();
        assert_eq!(grenade.gravity, 1.0);
        assert!(q2_uncovered(Some(&grenade)));
        assert!(q2_uncovered(None));
        assert!(!q2_uncovered(Some(&blaster)));
        assert!(q2_usable(1, Some(5), 1));
        assert!(!q2_usable(0, Some(5), 1));
        assert!(!q2_usable(1, Some(0), 1));
        assert_eq!(q2_bot_offset("blaster", false), (24.0, 8.0, -8.0));
        assert_eq!(q2_bot_offset("grenadelauncher", true), (8.0, 0.0, -8.0));
        let population = RereleasePopulation {
            version: 1,
            kind: "rerelease".to_string(),
            assets: "a".to_string(),
            next_observation: 3,
            heard_count: 0,
            client_slots: vec![0, 1],
            observation_numbers: vec![1],
        };
        assert!(validate_rerelease_population(&population, "a", 2, 10.0).is_ok());
        assert!(validate_rerelease_population(&population, "b", 2, 10.0).is_err());
        let bad = RereleasePopulation {
            next_observation: 1,
            ..population.clone()
        };
        assert!(validate_rerelease_population(&bad, "a", 2, 10.0).is_err());
        assert!(validate_rerelease_population(&population, "a", 2, -1.0).is_err());
        assert_eq!(rerelease_goal_status(0, 0), 0);
        assert_eq!(rerelease_goal_status(0, 1), 3);
        assert_eq!(rerelease_goal_status(0, 2), 1);
        assert_eq!(rerelease_goal_status(1, 2), 2);
        assert!(goal_within_tolerance([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 5.0));
        assert!(!goal_within_tolerance([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 4.0));
        assert_eq!(mg3_monster_profile_step(), 18.0);
        assert_eq!(mg3_monster_profile_floor(), 0.7);
        assert_eq!(mg3_monster_profile_drop(), 18.0);
        assert!(mg3_monster_admitted("walk"));
        assert!(mg3_monster_admitted("drop"));
        assert!(mg3_monster_admitted("swim"));
        assert!(!mg3_monster_admitted("jump"));
        assert!(mg3_monster_connected(2.0));
        assert!(!mg3_monster_connected(2.5));
        assert!(mg3_monster_reached(2.0));
        assert_eq!(mg3_monster_steps(0.0), 2);
        assert_eq!(mg3_monster_steps(16.0), 4);
        assert!(mg3_requires_q1("q1-netquake"));
        assert!(!mg3_requires_q1("q3"));
        assert_eq!(round_robin_index(3, 2), 1);
        assert_eq!(round_robin_index(3, 0), 0);
        assert_eq!(addbot_numeric_skill(Some(1.9), 3, 0), 1);
        assert_eq!(addbot_numeric_skill(Some(99.0), 3, 0), 2);
        assert_eq!(addbot_numeric_skill(Some(-2.0), 3, 0), 0);
        assert_eq!(addbot_numeric_skill(None, 3, 1), 1);
        assert!(minimum_bot_fill(true, 1, 2));
        assert!(!minimum_bot_fill(true, 2, 2));
        assert!(!minimum_bot_fill(false, 0, 2));
        assert_eq!(clamped_minimum(4, 10), 4);
        assert_eq!(clamped_minimum(4, -1), 0);
        assert_eq!(q3_bot_max_range(1), Some(60));
        assert_eq!(q3_bot_max_range(2), None);
        assert!(q3_bot_melee(1));
        assert!(!q3_bot_melee(2));
        assert!(q3_bot_weapon_included(10));
        assert!(!q3_bot_weapon_included(11));
        assert!(q3_resolve_weapon(1, Some(1)));
        assert!(!q3_resolve_weapon(1, Some(0)));
        assert!(q3_resolve_weapon(1, None));
        assert!(!q3_resolve_weapon(0, Some(1)));
    }
}
