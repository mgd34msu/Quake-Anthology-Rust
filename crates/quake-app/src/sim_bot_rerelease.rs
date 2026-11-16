// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease bot population service (pure cores).
//!
//! Ports `src/app/bootstrap/simulation/bot-rerelease.ts`
//! (`ApplicationRereleaseBots`) and
//! `src/app/bootstrap/simulation/bot-rerelease-world.ts`
//! (`createRereleaseBotWorld`, `RereleaseFrameSnapshot`,
//! `nativeWeaponItem`) from the TypeScript source.
//!
//! The TS service owns live connections (`Connection`), the
//! `RereleaseBotBehavior` brain, and the `BotWorldT` world adapter over
//! `SharedSimulation`. Those are runtime-bound and stay behind the seam
//! traits here. This module ports every pure decision they depend on:
//! userinfo name extraction, default/round-robin skill selection,
//! `addbot` numeric-or-name skill parsing, observation-id allocation,
//! goal-status translation, weapon-name normalization, entity
//! classification, water-contents mapping, lift ground classes, chat
//! routing, cosmetic identity selection, checkpoint validation, and the
//! frame-snapshot rule. `SimulationRuntime` can adopt the `*Seam` traits
//! to drive a live population from these tables.

use std::collections::{HashMap, HashSet};

/// Bot sound heard by the population (`BotSoundT` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct BotSound {
    pub origin: [f64; 3],
    pub source_id: i64,
    pub time: f64,
    pub loudness: f64,
}

/// One saved population client (`RereleasePopulationCheckpoint`
/// `clients[]` row).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseClientSave {
    pub slot: usize,
    pub name: String,
    pub skill: String,
    pub sequence: i64,
    pub selection: i64,
}

/// Population checkpoint (`RereleasePopulationCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePopulationCheckpoint {
    pub assets: String,
    pub next_observation: i64,
    pub heard: Vec<BotSound>,
    pub clients: Vec<RereleaseClientSave>,
}

/// World snapshot of one observed entity (`BotEntityT` subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotEntityKind {
    Player,
    Monster,
    Item,
    Interactable,
}

impl BotEntityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BotEntityKind::Player => "player",
            BotEntityKind::Monster => "monster",
            BotEntityKind::Item => "item",
            BotEntityKind::Interactable => "interactable",
        }
    }
}

/// Water/solid contents kind (`BotContents` subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotContents {
    Lava,
    Slime,
    Water,
    Solid,
    Empty,
}

impl BotContents {
    pub fn as_str(self) -> &'static str {
        match self {
            BotContents::Lava => "lava",
            BotContents::Slime => "slime",
            BotContents::Water => "water",
            BotContents::Solid => "solid",
            BotContents::Empty => "empty",
        }
    }
}

/// Goal status (`RereleaseGoalStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalStatus {
    Idle,
    Pursuing,
    Complete,
}

impl GoalStatus {
    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(GoalStatus::Idle),
            1 => Some(GoalStatus::Pursuing),
            3 => Some(GoalStatus::Complete),
            _ => None,
        }
    }
    pub fn code(self) -> i64 {
        match self {
            GoalStatus::Idle => 0,
            GoalStatus::Pursuing => 1,
            GoalStatus::Complete => 3,
        }
    }
}

/// Vec3 alias for world projections.
pub type Vec3f = [f64; 3];

/// `name()` in bot-rerelease.ts: read `name` out of the backslash
/// userinfo, falling back to the first character's name or "Bot".
pub fn bot_name_from_userinfo(userinfo: &str, first_character: Option<&str>) -> String {
    let fallback = first_character.unwrap_or("Bot");
    let fields: Vec<&str> = userinfo.split('\\').collect();
    for (index, field) in fields.iter().enumerate() {
        if *field == "name" {
            return fields.get(index + 1).copied().unwrap_or("Bot").to_string();
        }
    }
    fallback.to_string()
}

/// `defaultSkill()` in bot-rerelease.ts: the skill at the simulation
/// difficulty, clamped to the knowledge table.
pub fn default_skill_index(sim_skill: i64, skill_count: usize) -> Option<usize> {
    if skill_count == 0 {
        return None;
    }
    let index = (sim_skill + 1).clamp(0, skill_count as i64 - 1);
    Some(index as usize)
}

/// Round-robin character index for `addbot` / minimum-bot fill:
/// `connections % max(1, characters.len())`.
pub fn round_robin_index(connections: usize, character_count: usize) -> usize {
    connections % character_count.max(1)
}

/// `addbot` skill resolution: a finite numeric argument selects by
/// clamped index, otherwise the raw argument (or the default) is the
/// skill name.
pub fn addbot_skill(raw: Option<&str>, skill_names: &[String], default: &str) -> String {
    let Some(raw) = raw else {
        return default.to_string();
    };
    if let Ok(value) = raw.parse::<f64>() {
        if value.is_finite() {
            let index = (value.trunc() as i64).clamp(0, skill_names.len().saturating_sub(1) as i64);
            return skill_names.get(index as usize).cloned().unwrap_or_else(|| default.to_string());
        }
    }
    raw.to_string()
}

/// Observation registry (`observations` + `observationNumbers` in
/// bot-rerelease.ts): dense per-actor numbers from 1, keyed by
/// `slot:generation`.
#[derive(Default)]
pub struct ObservationRegistry {
    next: i64,
    by_actor: HashMap<String, i64>,
    actors: HashMap<i64, String>,
}

impl ObservationRegistry {
    pub fn new() -> Self {
        Self {
            next: 1,
            by_actor: HashMap::new(),
            actors: HashMap::new(),
        }
    }

    pub fn actor_key(slot: i64, generation: i64) -> String {
        format!("{slot}:{generation}")
    }

    pub fn identify(&mut self, slot: i64, generation: i64) -> i64 {
        let key = Self::actor_key(slot, generation);
        if let Some(&known) = self.by_actor.get(&key) {
            return known;
        }
        let number = self.next;
        self.next += 1;
        self.by_actor.insert(key.clone(), number);
        self.actors.insert(number, key);
        number
    }

    pub fn on_release(&mut self, slot: i64, generation: i64) {
        let key = Self::actor_key(slot, generation);
        if let Some(number) = self.by_actor.remove(&key) {
            self.actors.remove(&number);
        }
    }

    pub fn observed(&self) -> usize {
        self.actors.len()
    }

    pub fn next(&self) -> i64 {
        self.next
    }

    /// Checkpoint restore validation: numbers must be in
    /// `[1, next)` with no duplicates.
    pub fn restore_valid(numbers: &[i64], next: i64) -> Result<(), String> {
        let mut seen = HashSet::new();
        for &number in numbers {
            if number < 1 || number >= next {
                return Err(format!("Invalid native bot observation sequence: {number}"));
            }
            if !seen.insert(number) {
                return Err(format!("Invalid native bot observation sequence: {number}"));
            }
        }
        Ok(())
    }
}

/// `moveToPoint` translation: within tolerance is complete;
/// otherwise the behavior transition maps idle/goals onto
/// idle/pursuing.
pub fn move_to_point_status(distance: f64, tolerance: f64, before: i64, after: i64) -> i64 {
    if distance <= tolerance {
        return 3;
    }
    translate_goal_status(before, after)
}

/// `followActor` translation (no distance gate).
pub fn goal_status_translation(before: i64, after: i64) -> i64 {
    translate_goal_status(before, after)
}

fn translate_goal_status(before: i64, after: i64) -> i64 {
    if after == 0 {
        return 0;
    }
    if after == 1 {
        return 3;
    }
    if before == 0 {
        1
    } else {
        2
    }
}

/// `normalized()` in bot-rerelease-world.ts: strip provider prefixes
/// and weapon prefixes, then drop separators.
pub fn normalize_name(name: &str) -> String {
    let mut value = name;
    if let Some(index) = value.rfind(':') {
        value = &value[index + 1..];
    }
    if let Some(index) = value.rfind("weapon/") {
        value = &value[index + 7..];
    } else if let Some(index) = value.rfind("weapon_") {
        value = &value[index + 7..];
    }
    value.replace('_', "").replace('/', "")
}

/// Match an inventory item id against a knowledge weapon name.
pub fn weapon_item_matches(item_id: &str, weapon_name: &str) -> bool {
    normalize_name(item_id) == normalize_name(weapon_name)
}

/// `nativeWeaponItem`: find the knowledge weapon's item id among the
/// player's items.
pub fn native_weapon_item<'a>(items: &[&'a str], weapon_name: &str) -> Option<&'a str> {
    items.iter().copied().find(|item| weapon_item_matches(item, weapon_name))
}

/// Entity classification in `createRereleaseBotWorld().entities`.
pub fn classify_entity(is_player: bool, classname: &str, is_item: bool) -> BotEntityKind {
    if is_player {
        BotEntityKind::Player
    } else if classname.starts_with("monster_") {
        BotEntityKind::Monster
    } else if is_item {
        BotEntityKind::Item
    } else {
        BotEntityKind::Interactable
    }
}

/// `pointContents`: Q2 contents bits map onto `BotContents`.
pub fn contents_from_bits(contents: i64) -> BotContents {
    if (contents & 8) != 0 {
        BotContents::Lava
    } else if (contents & 16) != 0 {
        BotContents::Slime
    } else if (contents & 32) != 0 {
        BotContents::Water
    } else if (contents & 1) != 0 {
        BotContents::Solid
    } else {
        BotContents::Empty
    }
}

/// `onLift`: ground classname marks a lift/train platform.
pub fn is_lift_ground(classname: Option<&str>) -> bool {
    matches!(classname, Some("func_plat") | Some("func_plat2") | Some("func_train"))
}

/// Center of a body bounds box.
pub fn body_center(origin: Vec3f, mins: Vec3f, maxs: Vec3f) -> Vec3f {
    [
        origin[0] + (mins[0] + maxs[0]) / 2.0,
        origin[1] + (mins[1] + maxs[1]) / 2.0,
        origin[2] + (mins[2] + maxs[2]) / 2.0,
    ]
}

/// Head (top) and feet (bottom) projection.
pub fn body_head(origin: Vec3f, maxs: Vec3f) -> Vec3f {
    [origin[0], origin[1], origin[2] + maxs[2]]
}
pub fn body_feet(origin: Vec3f, mins: Vec3f) -> Vec3f {
    [origin[0], origin[1], origin[2] + mins[2]]
}

/// Euclidean distance used by `humanTeammateNear` (< 256) and
/// `moveToPoint` tolerance gates.
pub fn distance(a: Vec3f, b: Vec3f) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub fn teammate_near(distance: f64) -> bool {
    distance < 256.0
}

/// Run speed by movement family: Q2 profiles run at 300, others 320.
pub fn run_speed(movement_kind: &str) -> f64 {
    if movement_kind.starts_with("q2") {
        300.0
    } else {
        320.0
    }
}

/// Jump air time from `540 / gravity`.
pub fn jump_air_seconds(gravity: f64) -> f64 {
    540.0 / gravity
}

/// Chat text routing: Q1 rerelease expands the locstring through
/// nickname text, Q2 passes the localized string through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChatSource {
    Q1Rerelease,
    Q2Rerelease,
}

pub fn chat_command(source: ChatSource, team_only: bool, text: &str) -> (String, Vec<String>) {
    let command = if team_only { "say_team" } else { "say" };
    (command.to_string(), vec![text.to_string()])
}

/// Cosmetic identity: only skinless match modes carry source skins;
/// Q1 carries shirt/pants colors, Q2 carries the character skin.
pub fn cosmetic_identity(source: ChatSource, has_teams: bool, skin: &str, shirt: i64, pants: i64) -> (Option<String>, Option<(i64, i64)>) {
    if has_teams {
        return (None, None);
    }
    match source {
        ChatSource::Q1Rerelease => (None, Some((shirt, pants))),
        ChatSource::Q2Rerelease => {
            if skin.is_empty() {
                (None, None)
            } else {
                (Some(skin.to_string()), None)
            }
        }
    }
}

/// Frame snapshot rule (`RereleaseFrameSnapshot`): within an open
/// frame the entity list is built once and shared by every bot.
#[derive(Default)]
pub struct FrameSnapshot {
    open: bool,
    frame: i64,
    built: bool,
}

impl FrameSnapshot {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn begin(&mut self) {
        self.open = true;
        self.frame += 1;
        self.built = false;
    }
    pub fn end(&mut self) {
        self.open = false;
        self.built = false;
    }
    pub fn active(&self) -> bool {
        self.open
    }
    pub fn frame(&self) -> i64 {
        self.frame
    }
    /// Returns true on the miss (caller builds), false on a hit.
    pub fn needs_build(&mut self) -> bool {
        if !self.open {
            return true;
        }
        if self.built {
            false
        } else {
            self.built = true;
            true
        }
    }
}

/// Population checkpoint validation (`restore()`): client rows and
/// transport connections must agree on the slot set.
pub fn validate_population_restore(transport_slots: &[usize], client_slots: &[usize]) -> Result<(), String> {
    if transport_slots.len() != client_slots.len() {
        return Err("Saved native bot decisions and transport clients differ".to_string());
    }
    let mut seen = HashSet::new();
    for &slot in client_slots {
        if !seen.insert(slot) {
            return Err("Saved native bot decisions and transport clients differ".to_string());
        }
    }
    Ok(())
}

/// Behavior/restore seam: the brain checkpoint round-trip is owned by
/// the `RereleaseBotBehavior` port; the population layer adopts these
/// saves verbatim.
pub trait BotBehaviorSeam {
    fn behavior_checkpoint(&self) -> Vec<u8>;
    fn behavior_restore(&mut self, bytes: &[u8]) -> Result<(), String>;
}

/// World-build seam: `SharedSimulation` provides bodies, movement,
/// combat, attributes, and scene; the populator projects them into
/// `BotSelfT`/`BotEntityT` rows.
pub trait RereleaseWorldSeam {
    fn bot_origin(&self, actor: &str) -> Option<Vec3f>;
    fn bot_health(&self, actor: &str) -> i64;
    fn bot_team(&self, actor: &str) -> i64;
    fn bot_carrying(&self, actor: &str) -> bool;
}

// ---------------------------------------------------------------------------
// bot-objectives.ts: objective logic (beyond the team legs in
// `bot_objectives.rs`): the full admit/mode/team/carrying/goal
// composition of `rereleaseBotObjectives`. Live match classes
// (`Q2Ctf` / `Q2Lmctf` / `Q2Tag` / `Q2DeathBall`) are carried as
// plain flags so the orchestration stays a pure port; the team
// strings still parse through `crate::bot_objectives`.
// ---------------------------------------------------------------------------

use crate::bot_objectives as objectives;

/// One `rereleaseBotObjectives` source objective row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BotSourceObjective {
    pub bot_goal: bool,
    pub complete: bool,
    pub target: Option<String>,
    pub carrier: Option<String>,
}

/// The five-leg objective composition of `rereleaseBotObjectives`.
/// Construction validates the source registry is available, like TS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BotObjectivesSnapshot {
    pub ctf_match: bool,
    pub q1_ctf: bool,
    pub deathball: bool,
    pub tag: bool,
    pub simulation_mode: String,
    pub horde: bool,
    pub game_type: String,
    pub has_teams: bool,
    pub actor: String,
    pub actor_team: i32,
    pub actor_combat_team: Option<String>,
    pub has_movement: bool,
    pub non_deathmatch_movement: bool,
    pub deathball_skin: Option<String>,
    pub deathball_team1_skin: Option<String>,
    pub deathball_team2_skin: Option<String>,
    pub lmctf_carried: bool,
    pub ctf_flag_count: i64,
    pub tag_owner: Option<String>,
    pub deathball_ball: Option<String>,
    pub poi_origin: Option<[f64; 3]>,
    pub body_origins: Vec<(String, [f64; 3])>,
    pub objectives: Vec<BotSourceObjective>,
}

impl BotObjectivesSnapshot {
    pub fn body(&self, actor: &str) -> Option<[f64; 3]> {
        self.body_origins.iter().find(|(id, _)| id == actor).map(|(_, o)| *o)
    }
}

/// Admit leg: only CTF/LMCTF matches admit, only for teamless actors,
/// joining the smaller tally. Returns the team assignment, if any.
pub fn objectives_admit(snap: &BotObjectivesSnapshot, player_teams: &[i32]) -> Option<String> {
    if !objectives::ctf_admits(snap.ctf_match, snap.actor_team) {
        return None;
    }
    Some(objectives::ctf_balanced_pick(player_teams).to_string())
}

/// Mode leg: CTF/LMCTF forces `ctf` with teams; coop/singleplayer
/// selects `horde` when the horde cvar is nonzero; deathball only
/// adds teams. Returns `(game_type, has_teams)`, falling back to the
/// knowledge game mode.
pub fn objectives_mode(snap: &BotObjectivesSnapshot) -> (String, bool) {
    let ctf = snap.ctf_match || snap.q1_ctf;
    if ctf {
        return ("ctf".to_string(), true);
    }
    if snap.simulation_mode == "coop" || snap.simulation_mode == "singleplayer" {
        return (if snap.horde { "horde".to_string() } else { "coop".to_string() }, true);
    }
    if snap.deathball {
        return (snap.game_type.clone(), true);
    }
    (snap.game_type.clone(), snap.has_teams)
}

/// Team leg: non-deathmatch movement players join team 1; CTF matches
/// use their own team; deathball compares skins; otherwise the combat
/// team string parses through `bot_objectives::team_of`.
pub fn objectives_team(snap: &BotObjectivesSnapshot) -> i32 {
    if snap.non_deathmatch_movement && snap.has_movement {
        return objectives::simulation_team(true, true);
    }
    if snap.ctf_match {
        return snap.actor_team;
    }
    if snap.deathball {
        if let (Some(skin), Some(t1), Some(t2)) = (
            snap.deathball_skin.as_deref(),
            snap.deathball_team1_skin.as_deref(),
            snap.deathball_team2_skin.as_deref(),
        ) {
            return objectives::deathball_team(skin, t1, t2);
        }
        return 0;
    }
    objectives::team_of(snap.actor_combat_team.as_deref())
}

/// Carrying leg: any source-objective carrier match, Q1 CTF carry,
/// LMCTF flag carry, CTF flag inventory, or tag ownership.
pub fn objectives_carrying(snap: &BotObjectivesSnapshot) -> bool {
    if snap.objectives.iter().any(|o| o.carrier.as_deref() == Some(snap.actor.as_str())) {
        return true;
    }
    if snap.q1_ctf && snap.lmctf_carried {
        return true;
    }
    if snap.ctf_match && snap.ctf_flag_count > 0 {
        return true;
    }
    if snap.tag && snap.tag_owner.as_deref() == Some(snap.actor.as_str()) {
        return true;
    }
    false
}

/// Goal leg: the first incomplete bot-goal objective whose target is
/// neither missing nor the actor wins (its body origin, or `None`
/// when that body is absent); non-deathmatch falls back to the POI;
/// otherwise tag owner / deathball ball, suppressed for self.
pub fn objectives_goal(snap: &BotObjectivesSnapshot) -> Option<[f64; 3]> {
    for objective in &snap.objectives {
        if let Some(target) = objective.target.as_deref() {
            if objectives::objective_goal_target(objective.bot_goal, objective.complete, Some(target), &snap.actor) {
                return snap.body(target);
            }
        }
    }
    if snap.simulation_mode != "deathmatch" {
        return snap.poi_origin;
    }
    let target = if snap.tag { snap.tag_owner.clone() } else if snap.deathball { snap.deathball_ball.clone() } else { None };
    let target = target?;
    if target == snap.actor {
        return None;
    }
    snap.body(&target)
}

/// Full five-leg objective turn, mirroring `RereleaseBotObjectives`.
/// Errors when the source cvar registry is unavailable, like TS.
pub fn objectives_turn(snap: &BotObjectivesSnapshot, player_teams: &[i32], registry_available: bool) -> Result<(Option<String>, (String, bool), i32, bool, Option<[f64; 3]>), String> {
    if !registry_available {
        return Err("Bot objective source registry unavailable".to_string());
    }
    Ok((
        objectives_admit(snap, player_teams),
        objectives_mode(snap),
        objectives_team(snap),
        objectives_carrying(snap),
        objectives_goal(snap),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn userinfo_name_extraction() {
        assert_eq!(bot_name_from_userinfo("\\name\\Bluto\\skill\\3\\", Some("Unused")), "Bluto");
        assert_eq!(bot_name_from_userinfo("\\skill\\3", Some("First")), "First");
        assert_eq!(bot_name_from_userinfo("", None), "Bot");
        assert_eq!(bot_name_from_userinfo("\\name", Some("First")), "Bot");
    }

    #[test]
    fn skill_selection_clamps() {
        assert_eq!(default_skill_index(0, 5), Some(1));
        assert_eq!(default_skill_index(3, 5), Some(4));
        assert_eq!(default_skill_index(9, 5), Some(4));
        assert_eq!(default_skill_index(0, 0), None);
        assert_eq!(round_robin_index(7, 4), 3);
        assert_eq!(round_robin_index(3, 0), 0);
    }

    #[test]
    fn addbot_numeric_and_name_skills() {
        let skills = vec!["rookie".to_string(), "pro".to_string(), "master".to_string()];
        assert_eq!(addbot_skill(Some("1"), &skills, "rookie"), "pro");
        assert_eq!(addbot_skill(Some("99"), &skills, "rookie"), "master");
        assert_eq!(addbot_skill(Some("-5"), &skills, "rookie"), "rookie");
        assert_eq!(addbot_skill(Some("custom"), &skills, "rookie"), "custom");
        assert_eq!(addbot_skill(None, &skills, "pro"), "pro");
    }

    #[test]
    fn observation_registry_dedups_and_releases() {
        let mut registry = ObservationRegistry::new();
        assert_eq!(registry.identify(2, 0), 1);
        assert_eq!(registry.identify(2, 0), 1);
        assert_eq!(registry.identify(5, 1), 2);
        assert_eq!(registry.observed(), 2);
        registry.on_release(2, 0);
        assert_eq!(registry.observed(), 1);
        assert_eq!(registry.identify(2, 0), 3);
        assert!(ObservationRegistry::restore_valid(&[1, 2, 3], 4).is_ok());
        assert!(ObservationRegistry::restore_valid(&[1, 1], 4).is_err());
        assert!(ObservationRegistry::restore_valid(&[0], 4).is_err());
        assert!(ObservationRegistry::restore_valid(&[4], 4).is_err());
    }

    #[test]
    fn goal_status_translation_cases() {
        assert_eq!(move_to_point_status(10.0, 4.0, 0, 1), 3);
        assert_eq!(move_to_point_status(1.0, 4.0, 0, 0), 3);
        assert_eq!(goal_status_translation(0, 0), 0);
        assert_eq!(goal_status_translation(0, 1), 3);
        assert_eq!(goal_status_translation(0, 2), 1);
        assert_eq!(goal_status_translation(3, 2), 2);
        assert_eq!(GoalStatus::from_code(3), Some(GoalStatus::Complete));
        assert_eq!(GoalStatus::from_code(2), None);
    }

    #[test]
    fn weapon_name_normalization() {
        assert!(weapon_item_matches("q1:weapon/rocketlauncher", "rocketlauncher"));
        assert!(weapon_item_matches("q2:weapon_railgun", "railgun"));
        assert!(!weapon_item_matches("q1:ammo/shells", "shotgun"));
        assert_eq!(
            native_weapon_item(&["q1:ammo/shells", "q1:weapon/super_shotgun"], "super shotgun"),
            None
        );
        assert_eq!(
            native_weapon_item(&["q1:ammo/shells", "q1:weapon/supershotgun"], "supershotgun"),
            Some("q1:weapon/supershotgun")
        );
    }

    #[test]
    fn entity_and_contents_classification() {
        assert_eq!(classify_entity(true, "player", false), BotEntityKind::Player);
        assert_eq!(classify_entity(false, "monster_grunt", false), BotEntityKind::Monster);
        assert_eq!(classify_entity(false, "item_armor", true), BotEntityKind::Item);
        assert_eq!(classify_entity(false, "func_door", false), BotEntityKind::Interactable);
        assert_eq!(contents_from_bits(8), BotContents::Lava);
        assert_eq!(contents_from_bits(16), BotContents::Slime);
        assert_eq!(contents_from_bits(32), BotContents::Water);
        assert_eq!(contents_from_bits(1), BotContents::Solid);
        assert_eq!(contents_from_bits(0), BotContents::Empty);
        assert!(is_lift_ground(Some("func_plat")));
        assert!(is_lift_ground(Some("func_train")));
        assert!(!is_lift_ground(Some("func_door")));
        assert!(!is_lift_ground(None));
    }

    #[test]
    fn body_projections_and_teammate_range() {
        assert_eq!(body_center([0.0, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]), [0.0, 0.0, 4.0]);
        assert_eq!(body_head([1.0, 2.0, 3.0], [0.0, 0.0, 32.0]), [1.0, 2.0, 35.0]);
        assert_eq!(body_feet([1.0, 2.0, 3.0], [0.0, 0.0, -24.0]), [1.0, 2.0, -21.0]);
        assert!(teammate_near(200.0));
        assert!(!teammate_near(256.0));
        assert_eq!(run_speed("q2-classic"), 300.0);
        assert_eq!(run_speed("q1-netquake"), 320.0);
        assert!((jump_air_seconds(800.0) - 0.675).abs() < 1e-9);
    }

    #[test]
    fn chat_and_cosmetics() {
        assert_eq!(chat_command(ChatSource::Q1Rerelease, true, "hi"), ("say_team".to_string(), vec!["hi".to_string()]));
        assert_eq!(chat_command(ChatSource::Q2Rerelease, false, "hi"), ("say".to_string(), vec!["hi".to_string()]));
        assert_eq!(cosmetic_identity(ChatSource::Q1Rerelease, true, "male", 2, 3), (None, None));
        assert_eq!(cosmetic_identity(ChatSource::Q1Rerelease, false, "", 2, 3), (None, Some((2, 3))));
        assert_eq!(
            cosmetic_identity(ChatSource::Q2Rerelease, false, "male/grunt", 0, 0),
            (Some("male/grunt".to_string()), None)
        );
        assert_eq!(cosmetic_identity(ChatSource::Q2Rerelease, false, "", 0, 0), (None, None));
    }

    #[test]
    fn frame_snapshot_builds_once_per_frame() {
        let mut snapshot = FrameSnapshot::new();
        snapshot.begin();
        assert!(snapshot.active());
        assert_eq!(snapshot.frame(), 1);
        assert!(snapshot.needs_build());
        assert!(!snapshot.needs_build());
        snapshot.end();
        assert!(!snapshot.active());
        assert!(snapshot.needs_build());
        snapshot.begin();
        assert_eq!(snapshot.frame(), 2);
    }

    #[test]
    fn population_restore_validation() {
        assert!(validate_population_restore(&[0, 1], &[0, 1]).is_ok());
        assert!(validate_population_restore(&[0], &[0, 1]).is_err());
        assert!(validate_population_restore(&[0, 1], &[0, 0]).is_err());
    }
}
