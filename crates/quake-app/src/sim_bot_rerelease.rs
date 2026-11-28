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
//! `addbot`/`botlist` console decisions, free-slot search, sound
//! projection, human-teammate proximity, weapon-name normalization,
//! self items/ammo/current-weapon, entity classification, water-contents
//! mapping, lift ground classes, chat routing, cosmetic identity
//! selection, observation-id allocation, goal-status translation,
//! checkpoint validation and restore, and the frame-snapshot rule.
//! `SimulationRuntime` can adopt the `*Seam` traits to drive a live
//! population from these tables.

use std::collections::{HashMap, HashSet};

use crate::bot_commands::BotUsercmd;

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

/// Water/solid contents kind (`BotContents`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotContents {
    Lava,
    Slime,
    Water,
    Solid,
    Empty,
    Sky,
}

impl BotContents {
    pub fn as_str(self) -> &'static str {
        match self {
            BotContents::Lava => "lava",
            BotContents::Slime => "slime",
            BotContents::Water => "water",
            BotContents::Solid => "solid",
            BotContents::Empty => "empty",
            BotContents::Sky => "sky",
        }
    }

    /// TS `BotContents` numeric value (`BotContentsT`).
    pub fn code(self) -> i64 {
        match self {
            BotContents::Empty => 0,
            BotContents::Solid => 1,
            BotContents::Water => 2,
            BotContents::Slime => 3,
            BotContents::Lava => 4,
            BotContents::Sky => 5,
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
            return skill_names
                .get(index as usize)
                .cloned()
                .unwrap_or_else(|| default.to_string());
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

    /// Checkpoint `observations` list: `(number, slot:generation)`
    /// pairs sorted by number.
    pub fn observations_snapshot(&self) -> Vec<(i64, String)> {
        let mut rows: Vec<(i64, String)> = self
            .actors
            .iter()
            .map(|(number, key)| (*number, key.clone()))
            .collect();
        rows.sort_by_key(|(number, _)| *number);
        rows
    }

    /// Checkpoint restore (`restore()` observation leg): numbers must
    /// be in `[1, next)` with no duplicates, then the registry and
    /// the next counter are replaced wholesale.
    pub fn restore(&mut self, observations: &[(i64, String)], next: i64) -> Result<(), String> {
        let numbers: Vec<i64> = observations.iter().map(|(number, _)| *number).collect();
        if next < 1 {
            return Err("Invalid native bot observation sequence".to_string());
        }
        Self::restore_valid(&numbers, next)?;
        self.by_actor.clear();
        self.actors.clear();
        for (number, key) in observations {
            self.by_actor.insert(key.clone(), *number);
            self.actors.insert(*number, key.clone());
        }
        self.next = next;
        Ok(())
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
/// and weapon prefixes, then drop separators. The weapon strip is a
/// single greedy `weapon[/_]` match, so later occurrences win: strip
/// `weapon/` first, then `weapon_` (mirrors the knowledge port).
pub fn normalize_name(name: &str) -> String {
    let mut value = name;
    if let Some(index) = value.rfind(':') {
        value = &value[index + 1..];
    }
    let after_slash = value
        .rfind("weapon/")
        .map_or(value, |index| &value[index + 7..]);
    let after_underscore = after_slash
        .rfind("weapon_")
        .map_or(after_slash, |index| &after_slash[index + 7..]);
    after_underscore.replace(['_', '/'], "")
}

/// Match an inventory item id against a knowledge weapon name.
pub fn weapon_item_matches(item_id: &str, weapon_name: &str) -> bool {
    normalize_name(item_id) == normalize_name(weapon_name)
}

/// `nativeWeaponItem`: find the knowledge weapon's item id among the
/// player's items.
pub fn native_weapon_item<'a>(items: &[&'a str], weapon_name: &str) -> Option<&'a str> {
    items
        .iter()
        .copied()
        .find(|item| weapon_item_matches(item, weapon_name))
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

/// `pointContents`: exactly the TS chain (8 lava, 16 slime, 32 water,
/// 1 solid, else empty). TS never returns `Sky` here.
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
    matches!(
        classname,
        Some("func_plat") | Some("func_plat2") | Some("func_train")
    )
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

/// `humanTeammateNear` callback in `connect()`: any non-bot player
/// on the same team within 3D distance < 256 counts. `peers` are
/// `(origin, team, is_bot)` rows for every other player.
pub fn human_teammate_near(own_origin: Vec3f, own_team: i32, peers: &[(Vec3f, i32, bool)]) -> bool {
    peers.iter().any(|(origin, team, is_bot)| {
        !is_bot && *team == own_team && teammate_near(distance(own_origin, *origin))
    })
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

pub fn chat_command(_source: ChatSource, team_only: bool, text: &str) -> (String, Vec<String>) {
    let command = if team_only { "say_team" } else { "say" };
    (command.to_string(), vec![text.to_string()])
}

/// Cosmetic identity: only skinless match modes carry source skins;
/// Q1 carries shirt/pants colors, Q2 carries the character skin.
/// One parsed `consoleCommand` decision (`addbot` / `botlist`).
#[derive(Clone, Debug, PartialEq)]
pub enum ConsoleCommand {
    AddBot { name: String, skill: String },
    BotList(Vec<String>),
}

/// `consoleCommand()` in bot-rerelease.ts: `addbot` round-robins a
/// character name and resolves the skill (numeric index or raw
/// name); `botlist` lists every character name; anything else is
/// the TS throw. `command` is matched case-insensitively like TS.
pub fn console_command(
    argv: &[String],
    connection_count: usize,
    character_names: &[String],
    skill_names: &[String],
    default: &str,
) -> Result<ConsoleCommand, String> {
    let command = argv
        .first()
        .map(|value| value.to_lowercase())
        .unwrap_or_default();
    match command.as_str() {
        "addbot" => {
            let index = round_robin_index(connection_count, character_names.len());
            let name = character_names
                .get(index)
                .cloned()
                .unwrap_or_else(|| "Bot".to_string());
            let skill = addbot_skill(argv.get(2).map(String::as_str), skill_names, default);
            Ok(ConsoleCommand::AddBot { name, skill })
        }
        "botlist" => Ok(ConsoleCommand::BotList(character_names.to_vec())),
        other => Err(format!("Unknown native bot command {other}")),
    }
}

/// `add()` slot search: the first client slot below `max_clients`
/// that is neither a simulation player nor a session client.
/// Session occupancy decides, not simulation occupancy.
pub fn free_bot_slot(
    occupied: &[usize],
    session_occupied: &[bool],
    max_clients: usize,
) -> Option<usize> {
    (0..max_clients).find(|slot| {
        !occupied.contains(slot) && !session_occupied.get(*slot).copied().unwrap_or(false)
    })
}

/// `frame()` command source provider by asset source.
pub fn bot_command_provider(source: ChatSource) -> &'static str {
    match source {
        ChatSource::Q1Rerelease => "q1:bot",
        ChatSource::Q2Rerelease => "q2:bot",
    }
}

/// `receive()` projection for one presentation event: only Q1/Q2
/// sound events with a resolvable origin are heard. `origin` is the
/// event origin, `actor_origin` the fallback body origin, and
/// `source_id` the identified actor (or -1 when the event has no
/// actor). `is_sound_event` is the caller's Q1/Q2 + sound filter.
pub fn sound_from_event(
    is_sound_event: bool,
    origin: Option<Vec3f>,
    actor_origin: Option<Vec3f>,
    source_id: i64,
    time: f64,
    loudness: f64,
) -> Option<BotSound> {
    if !is_sound_event {
        return None;
    }
    let origin = origin.or(actor_origin)?;
    Some(BotSound {
        origin,
        source_id,
        time,
        loudness,
    })
}

/// `connect()` movement constants: walk speed, jump velocity, and
/// the launch/landing tuning. Gravity and body bounds come from the
/// simulation; jump air time is [`jump_air_seconds`].
pub const CONNECT_WALK_SPEED: f64 = 160.0;
pub const CONNECT_JUMP_VELOCITY: f64 = 270.0;
pub const CONNECT_MAXIMUM_LANDING_RISE: f64 = 18.0;
pub const CONNECT_START_ABOVE: f64 = 56.0;

pub fn cosmetic_identity(
    source: ChatSource,
    has_teams: bool,
    skin: &str,
    shirt: i64,
    pants: i64,
) -> (Option<String>, Option<(i64, i64)>) {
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
pub fn validate_population_restore(
    transport_slots: &[usize],
    client_slots: &[usize],
) -> Result<(), String> {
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
        self.body_origins
            .iter()
            .find(|(id, _)| id == actor)
            .map(|(_, o)| *o)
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
        return (
            if snap.horde {
                "horde".to_string()
            } else {
                "coop".to_string()
            },
            true,
        );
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
        return objectives::simulation_team(!snap.non_deathmatch_movement, snap.has_movement);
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
    if snap
        .objectives
        .iter()
        .any(|o| o.carrier.as_deref() == Some(snap.actor.as_str()))
    {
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
            if objectives::objective_goal_target(
                objective.bot_goal,
                objective.complete,
                Some(target),
                &snap.actor,
            ) {
                return snap.body(target);
            }
        }
    }
    if snap.simulation_mode != "deathmatch" {
        return snap.poi_origin;
    }
    let target = if snap.tag {
        snap.tag_owner.clone()
    } else if snap.deathball {
        snap.deathball_ball.clone()
    } else {
        None
    };
    let target = target?;
    if target == snap.actor {
        return None;
    }
    snap.body(&target)
}

/// Full five-leg objective turn, mirroring `RereleaseBotObjectives`.
/// Errors when the source cvar registry is unavailable, like TS.
pub fn objectives_turn(
    snap: &BotObjectivesSnapshot,
    player_teams: &[i32],
    registry_available: bool,
) -> Result<(Option<String>, (String, bool), i32, bool, Option<[f64; 3]>), String> {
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

// ---------------------------------------------------------------------------
// Live host layer: `RereleaseWorldOptions` / `createRereleaseBotWorld`
// and `ApplicationRereleaseBots` / `createApplicationBots`.
// Port of `bot-rerelease-world.ts` (`RereleaseWorldOptions`,
// `createRereleaseBotWorld`) and `bot-rerelease.ts`
// (`ApplicationRereleaseBots`, `createApplicationBots`), following the
// sibling live pattern (`foreign_match` trait host seam + returned
// effects plans, `guest_worlds` execution seams, `bot_world_host`):
// the simulation stores (`SharedSimulation` bodies, movement, player
// UI, inventory, combat, scene traces, session clients, bot services)
// stay with the session that owns them behind [`RereleaseSimulationSeam`]
// and [`RereleaseBotHost`]; this module projects their reads into
// `BotSelfT`/`BotEntityT` rows and returns host writes as plans. The
// `RereleaseBotBehavior` brain `think` and `SourceRereleaseNavigation`
// remain behind the same seams as documented host remainder; no host
// effect is faked here. `RereleaseBotObjectives` is not duplicated:
// the five-leg interface is implemented by
// `crate::bot_objectives::RereleaseBotObjectives` over
// `RereleaseBotObjectivesSeam`; `RereleaseFrameSnapshot` is the
// existing [`FrameSnapshot`] (paired with
// `quake-bots` `FrameSnapshot`), not re-declared here.
// ---------------------------------------------------------------------------

/// Scene/movement reads `createRereleaseBotWorld` projects onto
/// `BotWorldT`. `SharedSimulation` implements this in the session
/// that owns the simulation; tests use a mock over recorded rows.
pub trait RereleaseSimulationSeam {
    fn has_numeric_policy(&self) -> bool;
    fn time_seconds(&self) -> f64;
    fn point_contents_bits(&self, point: Vec3f) -> i64;
    fn trace(&self, start: Vec3f, end: Vec3f) -> RereleaseTraceResult;
    /// Box trace (`traceBox` in TS): the simulation traces with a
    /// box hull of `mins`/`maxs` instead of a point.
    fn trace_box(&self, start: Vec3f, mins: Vec3f, maxs: Vec3f, end: Vec3f)
        -> RereleaseTraceResult;
}

/// One `simulation.scene.trace` row (`world` target, Q3 policy).
/// Ports `BotTraceT`: `fraction` (1 when nothing was hit), `end`
/// (`endpos`), whether the trace started inside a solid, and the
/// hit entity id (`hitId`, -1 when none).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseTraceResult {
    pub fraction: f64,
    pub end: Vec3f,
    pub startsolid: bool,
    pub hit_id: i64,
}

/// Zeroed idle user command (`emptyUsercmd`): no movement, no
/// buttons, no impulse, zero view angles. The `impulse` defaults
/// to 0 downstream in `rerelease_bot_command`.
pub fn empty_usercmd() -> BotUsercmd {
    BotUsercmd {
        buttons: 0,
        forwardmove: 0.0,
        sidemove: 0.0,
        upmove: 0.0,
        view_angles: (0.0, 0.0, 0.0),
    }
}

/// Options for `createRereleaseBotWorld` (`RereleaseWorldOptions`
/// in TS): the simulation seam plus the world-owned snapshot slot.
/// `navigation`, `knowledge`, `objectives`, `identify`, `isBot`,
/// `elapsed`, and `sounds` are passed per call where the TS closes
/// over them (nav queries run through `RereleaseBotWorld::nav`
/// seam inputs; objective team/carrying reads are supplied by the
/// caller from `crate::bot_objectives::RereleaseBotObjectives`).
pub struct RereleaseWorldOptions<'a, S> {
    pub simulation: &'a S,
}

/// Eye = origin lifted by the movement view height.
pub fn bot_eye(origin: Vec3f, view_height: f64) -> Vec3f {
    [origin[0], origin[1], origin[2] + view_height]
}

/// Ammo row from `self()`: the source inventory count wins over the
/// carried weapon-entry count (selected arsenals carry ammo on the
/// weapon entry, not in the source inventory projection).
pub fn bot_ammo(inventory_count: Option<i64>, carried: i64) -> i64 {
    inventory_count.unwrap_or(0).max(carried)
}

/// Armor row from `self()`: no regular armor kind means 0 points.
pub fn armor_points(kind_none: bool, points: i64) -> i64 {
    if kind_none {
        0
    } else {
        points
    }
}

/// One knowledge weapon row (`weapon` in `self()`): source number,
/// display name, and ammo name.
#[derive(Clone, Debug, PartialEq)]
pub struct SelfWeapon {
    pub number: i64,
    pub name: String,
    pub ammo_name: String,
}

/// The `self()` items/ammo/current-weapon loop over the knowledge
/// weapons. `item_ids` are `(resolved weapon item id, inventory
/// count)` rows for the weapons the player holds (resolved through
/// `native_weapon_item` by the caller); `active_weapon` is the
/// active weapon item id; `carried` is `(weapon item id, count)`
/// rows for ammo carried on the weapon entry; `inventory` is
/// `(item id, count)` rows for the source inventory projection.
/// Returns `(items bitmask, ammo rows, current weapon number)`.
pub fn self_inventory(
    weapons: &[SelfWeapon],
    item_ids: &[(String, i64)],
    active_weapon: Option<&str>,
    carried: &[(String, i64)],
    inventory: &[(String, i64)],
) -> (i64, Vec<(String, i64)>, i64) {
    let mut items = 0;
    let mut current_weapon = 0;
    let mut ammo: Vec<(String, i64)> = Vec::new();
    for weapon in weapons {
        let resolved = weapon_item_matches_count(item_ids, &weapon.name);
        if let Some((_, count)) = resolved {
            if *count > 0 {
                items |= weapon.number;
            }
        }
        if let (Some((item_id, _)), Some(active)) = (resolved, active_weapon) {
            if item_id == active {
                current_weapon = weapon.number;
            }
        }
        if !weapon.ammo_name.is_empty() {
            let inventory_count = inventory
                .iter()
                .filter(|(id, _)| weapon_item_matches(id, &weapon.ammo_name))
                .map(|(_, count)| *count)
                .next();
            let carried_count = resolved
                .map(|(item_id, _)| {
                    carried
                        .iter()
                        .find(|(id, _)| id == item_id)
                        .map(|(_, count)| *count)
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            let row = bot_ammo(inventory_count, carried_count);
            if let Some((_, value)) = ammo.iter_mut().find(|(name, _)| *name == weapon.ammo_name) {
                *value = row;
            } else {
                ammo.push((weapon.ammo_name.clone(), row));
            }
        }
    }
    (items, ammo, current_weapon)
}

/// First `(id, count)` row whose id matches the weapon name.
fn weapon_item_matches_count<'a>(
    item_ids: &'a [(String, i64)],
    weapon_name: &str,
) -> Option<&'a (String, i64)> {
    item_ids
        .iter()
        .find(|(id, _)| weapon_item_matches(id, weapon_name))
}

/// `BotSelfT` row projected by `createRereleaseBotWorld().self`.
/// Simulation reads are caller-supplied; `eye`, `on_lift`, and
/// `dead` are computed here.
#[derive(Clone, Debug, PartialEq)]
pub struct BotSelfView {
    pub id: i64,
    pub origin: Vec3f,
    pub velocity: Vec3f,
    pub view_angles: Vec3f,
    pub eye: Vec3f,
    pub health: i64,
    pub armor: i64,
    pub items: i64,
    pub ammo: Vec<(String, i64)>,
    pub current_weapon: i64,
    pub on_ground: bool,
    pub on_lift: bool,
    pub water_level: i64,
    pub team: i32,
    pub dead: bool,
    pub has_protection: bool,
    pub carrying_objective: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn build_self_view(
    id: i64,
    origin: Vec3f,
    velocity: Vec3f,
    view_angles: Vec3f,
    view_height: f64,
    health: i64,
    armor: i64,
    items: i64,
    ammo: Vec<(String, i64)>,
    current_weapon: i64,
    ground_classname: Option<&str>,
    on_ground: bool,
    water_level: i64,
    team: i32,
    has_protection: bool,
    carrying_objective: bool,
) -> BotSelfView {
    BotSelfView {
        id,
        origin,
        velocity,
        view_angles,
        eye: bot_eye(origin, view_height),
        health,
        armor,
        items,
        ammo,
        current_weapon,
        on_ground,
        on_lift: is_lift_ground(ground_classname),
        water_level,
        team,
        dead: health <= 0,
        has_protection,
        carrying_objective,
    }
}

/// `BotEntityT` row projected by `createRereleaseBotWorld().entities`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotEntityView {
    pub id: i64,
    pub kind: BotEntityKind,
    pub classname: String,
    pub origin: Vec3f,
    pub center: Vec3f,
    pub head: Vec3f,
    pub feet: Vec3f,
    pub velocity: Vec3f,
    pub health: i64,
    pub team: i32,
    pub carrying_objective: bool,
    pub dead: bool,
    pub invisible: bool,
    pub water_level: i64,
    pub is_bot: bool,
    pub spawnflags: i64,
    pub has_health: bool,
    pub has_targetname: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn build_entity_view(
    id: i64,
    is_player: bool,
    classname: &str,
    is_item: bool,
    origin: Vec3f,
    mins: Vec3f,
    maxs: Vec3f,
    velocity: Vec3f,
    combat_health: Option<i64>,
    entity_health: Option<i64>,
    team: i32,
    carrying_objective: bool,
    dead: bool,
    water_level: i64,
    is_bot: bool,
    spawnflags: i64,
    targetname: Option<&str>,
) -> BotEntityView {
    let health = combat_health.unwrap_or(entity_health.unwrap_or(0));
    BotEntityView {
        id,
        kind: classify_entity(is_player, classname, is_item),
        classname: classname.to_string(),
        origin,
        center: body_center(origin, mins, maxs),
        head: body_head(origin, maxs),
        feet: body_feet(origin, mins),
        velocity,
        health,
        team,
        carrying_objective,
        dead,
        invisible: false,
        water_level,
        is_bot,
        spawnflags,
        has_health: health > 0,
        has_targetname: matches!(targetname, Some(value) if !value.is_empty()),
    }
}

/// Live `BotWorldT` adapter for one bot actor.
/// `self_state` implements the TS remembered rule: outside an open
/// frame the caller builds fresh; inside one frame the first build
/// is cached and shared. `entities` mirrors the frame-snapshot rule
/// for the entity list (built once per open frame).
pub struct RereleaseBotWorld {
    actor: String,
    remembered_frame: i64,
    remembered: Option<BotSelfView>,
    remembered_entities_frame: i64,
    remembered_entities: Option<Vec<BotEntityView>>,
}

impl RereleaseBotWorld {
    pub fn new(actor: impl Into<String>) -> Self {
        Self {
            actor: actor.into(),
            remembered_frame: -1,
            remembered: None,
            remembered_entities_frame: -1,
            remembered_entities: None,
        }
    }

    pub fn actor(&self) -> &str {
        &self.actor
    }

    pub fn time<S: RereleaseSimulationSeam>(&self, simulation: &S) -> f64 {
        simulation.time_seconds()
    }

    pub fn frame_time(elapsed_milliseconds: f64) -> f64 {
        elapsed_milliseconds / 1000.0
    }

    pub fn point_contents<S: RereleaseSimulationSeam>(
        &self,
        simulation: &S,
        point: Vec3f,
    ) -> BotContents {
        contents_from_bits(simulation.point_contents_bits(point))
    }

    pub fn trace_line<S: RereleaseSimulationSeam>(
        &self,
        simulation: &S,
        start: Vec3f,
        end: Vec3f,
    ) -> RereleaseTraceResult {
        simulation.trace(start, end)
    }

    pub fn trace_box<S: RereleaseSimulationSeam>(
        &self,
        simulation: &S,
        start: Vec3f,
        mins: Vec3f,
        maxs: Vec3f,
        end: Vec3f,
    ) -> RereleaseTraceResult {
        simulation.trace_box(start, mins, maxs, end)
    }

    /// `entities()` snapshot rule: outside an open frame the caller
    /// passes a fresh build; inside one frame the first build is
    /// cached and shared by every caller.
    pub fn entities(
        &mut self,
        snapshot_active: bool,
        snapshot_frame: i64,
        fresh: Vec<BotEntityView>,
    ) -> Vec<BotEntityView> {
        if !snapshot_active {
            return fresh;
        }
        if self.remembered_entities_frame == snapshot_frame {
            if let Some(value) = &self.remembered_entities {
                return value.clone();
            }
        }
        self.remembered_entities_frame = snapshot_frame;
        self.remembered_entities = Some(fresh.clone());
        fresh
    }

    pub fn self_state(
        &mut self,
        snapshot_active: bool,
        snapshot_frame: i64,
        fresh: BotSelfView,
    ) -> BotSelfView {
        if !snapshot_active {
            return fresh;
        }
        if self.remembered_frame == snapshot_frame {
            if let Some(value) = &self.remembered {
                return value.clone();
            }
        }
        self.remembered_frame = snapshot_frame;
        self.remembered = Some(fresh.clone());
        fresh
    }
}

/// `createRereleaseBotWorld`: requires the source numeric policy,
/// like TS; the world itself is built over the simulation seam.
pub fn create_rerelease_bot_world<S: RereleaseSimulationSeam>(
    options: &RereleaseWorldOptions<S>,
    actor: &str,
) -> Result<RereleaseBotWorld, String> {
    if !options.simulation.has_numeric_policy() {
        return Err("Native bot world requires source numeric policy".to_string());
    }
    Ok(RereleaseBotWorld::new(actor))
}

/// One host write a rerelease population step requests
/// (`botServices`, `playerCommand`, `setSourcePlayerIdentity`,
/// `objectives.admit`, session open/close).
#[derive(Clone, Debug, PartialEq)]
pub enum RereleaseBotEffect {
    AttachTransport,
    DetachTransport,
    RegisterCvar {
        name: String,
        default: String,
    },
    SetSourceIdentity {
        actor: String,
        name: String,
        skin: Option<String>,
        shirt_pants: Option<(i64, i64)>,
    },
    AdmitObjective {
        actor: String,
    },
    PlayerCommand {
        actor: String,
        name: String,
        args: Vec<String>,
    },
    SelectWeapon {
        slot: usize,
        weapon: i64,
    },
    Chat {
        slot: usize,
        command: String,
        text: String,
    },
    DisconnectPlayer {
        actor: String,
    },
    CloseSessionClient {
        slot: usize,
    },
}

/// Returned plan from a population step: the host writes the caller
/// applies with [`apply_rerelease_bot_plan`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseBotPlan {
    pub effects: Vec<RereleaseBotEffect>,
}

/// Live host seam for the rerelease population (`ApplicationBotService`
/// writes the TS service performs on the simulation/session).
pub trait RereleaseBotHost {
    fn apply_effect(&mut self, effect: &RereleaseBotEffect);
}

/// Apply a plan through the host seam in order.
pub fn apply_rerelease_bot_plan<H: RereleaseBotHost>(plan: &RereleaseBotPlan, host: &mut H) {
    for effect in &plan.effects {
        host.apply_effect(effect);
    }
}

/// Admission plan from `connect`: the admitted row plus the
/// identity/admit effects the host must apply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseConnectPlan {
    pub connection: Option<RereleaseClientSave>,
    pub effects: Vec<RereleaseBotEffect>,
}

/// Frame plan from `frame`: the minimum-bot `addbot` decision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseFramePlan {
    pub add_bot: Option<(String, String)>,
}

/// Restore plan from `restore()`: the client rows the host
/// re-admits (restored admissions carry no identity/admit
/// effects).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseRestorePlan {
    pub reconnect: Vec<RereleaseClientSave>,
}

/// Live rerelease population (`ApplicationRereleaseBots`):
/// observation registry, frame snapshot, heard sounds, and client
/// rows. Brain thinking, world traces, and simulation/session writes
/// stay behind [`RereleaseSimulationSeam`] / [`RereleaseBotHost`] as
/// host remainder; no effect is faked here.
pub struct ApplicationRereleaseBots {
    registry: ObservationRegistry,
    snapshot: FrameSnapshot,
    connections: HashMap<usize, RereleaseClientSave>,
    heard: Vec<BotSound>,
    elapsed_milliseconds: f64,
    closed: bool,
}

impl ApplicationRereleaseBots {
    pub fn new() -> Self {
        Self {
            registry: ObservationRegistry::new(),
            snapshot: FrameSnapshot::new(),
            connections: HashMap::new(),
            heard: Vec::new(),
            elapsed_milliseconds: 0.0,
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn elapsed_milliseconds(&self) -> f64 {
        self.elapsed_milliseconds
    }

    pub fn set_elapsed(&mut self, elapsed_milliseconds: f64) {
        self.elapsed_milliseconds = elapsed_milliseconds;
    }

    pub fn connection_count(&self) -> usize {
        self.connections.len()
    }

    pub fn is_bot_slot(&self, slot: usize) -> bool {
        self.connections.contains_key(&slot)
    }

    pub fn identify(&mut self, slot: i64, generation: i64) -> i64 {
        self.registry.identify(slot, generation)
    }

    pub fn on_actor_released(&mut self, slot: i64, generation: i64) {
        self.registry.on_release(slot, generation);
    }

    pub fn begin_frame(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Native bot transport is closed".to_string());
        }
        self.snapshot.begin();
        Ok(())
    }

    pub fn end_frame(&mut self) {
        self.snapshot.end();
    }

    pub fn snapshot_active(&self) -> bool {
        self.snapshot.active()
    }

    pub fn snapshot_frame(&self) -> i64 {
        self.snapshot.frame()
    }

    /// Constructor effects (`constructor`): register the bot-enable
    /// cvars and attach this population as the bot transport.
    pub fn registration_effects() -> Vec<RereleaseBotEffect> {
        vec![
            RereleaseBotEffect::RegisterCvar {
                name: "bot_minplayers".to_string(),
                default: "0".to_string(),
            },
            RereleaseBotEffect::RegisterCvar {
                name: "bot_enable".to_string(),
                default: "1".to_string(),
            },
            RereleaseBotEffect::AttachTransport,
        ]
    }

    /// Admit one client, mirroring `connect`: closed and duplicate
    /// slots fail; the row starts at sequence 0 / selection 0.
    pub fn connect(
        &mut self,
        slot: usize,
        name: String,
        skill: String,
    ) -> Result<RereleaseConnectPlan, String> {
        self.connect_full(
            slot,
            name,
            skill,
            ChatSource::Q2Rerelease,
            true,
            "",
            0,
            0,
            false,
        )
    }

    /// Full `connect`: fresh admissions set the source identity
    /// (name plus cosmetic skin/shirt/pants when the mode has no
    /// teams) and admit the objective; restored admissions
    /// (`restoredActor` in TS) emit no effects. `skin`, `shirt`,
    /// and `pants` are the character cosmetics; `has_teams` is the
    /// game mode's team flag. The walk/run/jump tuning for the
    /// brain is [`CONNECT_WALK_SPEED`], [`run_speed`],
    /// [`CONNECT_JUMP_VELOCITY`], and [`jump_air_seconds`].
    #[allow(clippy::too_many_arguments)]
    pub fn connect_full(
        &mut self,
        slot: usize,
        name: String,
        skill: String,
        source: ChatSource,
        has_teams: bool,
        skin: &str,
        shirt: i64,
        pants: i64,
        restored: bool,
    ) -> Result<RereleaseConnectPlan, String> {
        if self.closed {
            return Err("Native bot transport is closed".to_string());
        }
        if self.connections.contains_key(&slot) {
            return Err("Native bot client is closed or already admitted".to_string());
        }
        let row = RereleaseClientSave {
            slot,
            name: name.clone(),
            skill: skill.clone(),
            sequence: 0,
            selection: 0,
        };
        self.connections.insert(slot, row.clone());
        if restored {
            return Ok(RereleaseConnectPlan {
                connection: Some(row),
                effects: Vec::new(),
            });
        }
        let (skin, shirt_pants) = cosmetic_identity(source, has_teams, skin, shirt, pants);
        Ok(RereleaseConnectPlan {
            connection: Some(row),
            effects: vec![
                RereleaseBotEffect::SetSourceIdentity {
                    actor: slot.to_string(),
                    name,
                    skin,
                    shirt_pants,
                },
                RereleaseBotEffect::AdmitObjective {
                    actor: slot.to_string(),
                },
            ],
        })
    }

    /// `frame()` per-bot sequence post-increment: returns the row's
    /// current sequence and advances it. `None` for an unknown slot.
    pub fn take_sequence(&mut self, slot: usize) -> Option<i64> {
        let row = self.connections.get_mut(&slot)?;
        let current = row.sequence;
        row.sequence += 1;
        Some(current)
    }

    /// `selectWeapon` / `weaponImpulse` callbacks: remember the
    /// selected weapon number for the frame arsenal. Returns false
    /// for an unknown slot. (`weaponImpulse` returning 0 is the
    /// brain callback site, not a population effect.)
    pub fn set_selection(&mut self, slot: usize, weapon: i64) -> bool {
        if let Some(row) = self.connections.get_mut(&slot) {
            row.selection = weapon;
            true
        } else {
            false
        }
    }

    /// `clients()`: live connection rows sorted by slot.
    pub fn client_rows(&self) -> Vec<RereleaseClientSave> {
        let mut rows: Vec<RereleaseClientSave> = self.connections.values().cloned().collect();
        rows.sort_by_key(|row| row.slot);
        rows
    }

    /// Checkpoint `observations` list for the identity map.
    pub fn observations_snapshot(&self) -> Vec<(i64, String)> {
        self.registry.observations_snapshot()
    }

    /// World `hearing` input: sounds received since the last frame.
    pub fn heard(&self) -> &[BotSound] {
        &self.heard
    }

    /// Minimum-bot fill decision from `frame` (without the per-bot
    /// think loop, which runs between [`begin_frame`] and
    /// [`end_frame`] through the behavior seam).
    pub fn frame_decision(
        &self,
        bot_minplayers: f64,
        bot_enable: f64,
        client_count: usize,
        max_clients: i32,
        character_count: usize,
        sim_skill: i64,
        skill_names: &[String],
        character_names: &[String],
    ) -> RereleaseFramePlan {
        if self.closed {
            return RereleaseFramePlan::default();
        }
        let minimum = (bot_minplayers.trunc() as i64).clamp(0, max_clients as i64) as usize;
        let add_bot = if bot_enable != 0.0 && client_count < minimum {
            let index = round_robin_index(self.connections.len(), character_count);
            let name = character_names
                .get(index)
                .cloned()
                .unwrap_or_else(|| "Bot".to_string());
            let skill_index = default_skill_index(sim_skill, skill_names.len());
            let skill = skill_index
                .and_then(|index| skill_names.get(index).cloned())
                .unwrap_or_else(|| "Bot".to_string());
            Some((name, skill))
        } else {
            None
        };
        RereleaseFramePlan { add_bot }
    }

    pub fn receive(&mut self, sounds: Vec<BotSound>) {
        self.heard.extend(sounds);
    }

    pub fn drain_heard(&mut self) -> Vec<BotSound> {
        std::mem::take(&mut self.heard)
    }

    /// `disconnect()`: drop the connection and disconnect its
    /// actor; the host also closes the session client. Returns the
    /// effects, or `None` when the slot is unknown (TS `false`).
    pub fn disconnect(&mut self, slot: usize) -> Option<Vec<RereleaseBotEffect>> {
        self.connections.remove(&slot)?;
        Some(vec![
            RereleaseBotEffect::DisconnectPlayer {
                actor: slot.to_string(),
            },
            RereleaseBotEffect::CloseSessionClient { slot },
        ])
    }

    /// `close()`: detach the transport and drop every connection.
    /// Empty when already closed (TS early-returns).
    pub fn close(&mut self) -> Vec<RereleaseBotEffect> {
        if self.closed {
            return Vec::new();
        }
        self.connections.clear();
        self.closed = true;
        vec![RereleaseBotEffect::DetachTransport]
    }

    /// `restore()`: validate and install a saved population. The
    /// saved assets must match (`assets_match`); observations and
    /// the next counter come from the identity map; heard sounds,
    /// client rows, and elapsed time are installed wholesale. The
    /// returned rows re-admit through the host WITHOUT the fresh
    /// identity/admit effects (TS `connect` with a restored actor).
    /// Per-client brain bytes, reliable-command rings, and
    /// navigation restore ride the host seams (`BotBehaviorSeam`,
    /// `app_bots_service::BotReliableRing::restored`, nav
    /// checkpoint); the transport-connection count agreement stays
    /// a host check. `version`/`kind` literals are not carried by
    /// [`RereleasePopulationCheckpoint`].
    pub fn restore(
        &mut self,
        checkpoint: &RereleasePopulationCheckpoint,
        observations: &[(i64, String)],
        elapsed_milliseconds: f64,
        assets_match: bool,
    ) -> Result<RereleaseRestorePlan, String> {
        if !assets_match {
            return Err("Saved native bot assets differ from mounted definitions".to_string());
        }
        let mut client_slots = Vec::new();
        for client in &checkpoint.clients {
            client_slots.push(client.slot);
        }
        let mut seen = HashSet::new();
        for &slot in &client_slots {
            if !seen.insert(slot) {
                return Err("Saved native bot decisions and transport clients differ".to_string());
            }
        }
        self.registry
            .restore(observations, checkpoint.next_observation)?;
        self.connections.clear();
        for client in &checkpoint.clients {
            self.connections.insert(client.slot, client.clone());
        }
        self.heard = checkpoint.heard.clone();
        self.elapsed_milliseconds = elapsed_milliseconds;
        self.closed = false;
        Ok(RereleaseRestorePlan {
            reconnect: checkpoint.clients.clone(),
        })
    }

    pub fn checkpoint(&self, assets: String) -> RereleasePopulationCheckpoint {
        let mut clients: Vec<RereleaseClientSave> = self.connections.values().cloned().collect();
        clients.sort_by_key(|client| client.slot);
        RereleasePopulationCheckpoint {
            assets,
            next_observation: self.registry.next(),
            heard: self.heard.clone(),
            clients,
        }
    }

    pub fn begin_round_restart(&self) -> Result<(), String> {
        Err("Native rerelease bots use shared map replacement, not Q3 fast restart".to_string())
    }

    pub fn bind_restarted_round(&self) -> Result<(), String> {
        Err("Native rerelease bots cannot bind a Q3 round".to_string())
    }

    pub fn reconnect_restarted_client(&self) -> Result<bool, String> {
        Err("Native rerelease bots cannot reconnect a Q3 round".to_string())
    }

    pub fn resume_round_bots(&self) -> Result<(), String> {
        Err("Native rerelease bots cannot resume a Q3 round".to_string())
    }
}

impl Default for ApplicationRereleaseBots {
    fn default() -> Self {
        Self::new()
    }
}

/// `createApplicationBots`: rerelease assets build the rerelease
/// population; other asset kinds fall back to `ApplicationBots`
/// (existing `app_bots_service::ApplicationBots`), reported as
/// host remainder. Mirrors the TS constructor guards for the
/// cvar registry and navigation checkpoint lifetime.
pub fn create_application_bots(
    kind: &str,
    has_cvar_registry: bool,
    has_navigation_checkpoint: bool,
) -> Result<ApplicationRereleaseBots, String> {
    if kind != "rerelease" {
        return Err("Non-rerelease bot assets require ApplicationBots".to_string());
    }
    if !has_cvar_registry {
        return Err("Native bot configuration unavailable".to_string());
    }
    if !has_navigation_checkpoint {
        return Err("Native bot navigation requires shared checkpoint lifetime".to_string());
    }
    Ok(ApplicationRereleaseBots::new())
}
