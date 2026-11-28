// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease campaign + goals kernels. Pure core of
//! `src/content/q2/rerelease/campaign.ts` and `goals.ts`.

/// Max tracked levels per unit.
pub const MAX_LEVELS: usize = 8;
/// Hub-map reset marker.
pub const HUB_RESET: i32 = 0;
/// Help text cap.
pub const HELP_TEXT_CAP: usize = 511;
/// Help icon blink: visible in the first 500ms of each second.
pub const HELP_ICON_WINDOW: f64 = 500.0;
/// Help flag route: slot 1 primary, slot 2 secondary.
pub const HELP_SLOT_PRIMARY: i32 = 1;
pub const HELP_SLOT_SECONDARY: i32 = 2;
/// Unvisited level order keys.
pub const ORDER_UNNAMED: i32 = 10;
pub const ORDER_NAMED: i32 = 9;

/// Campaign level entry: (map, name, visit_order, counters).
#[derive(Clone, Debug, PartialEq)]
pub struct LevelEntry {
    pub map: String,
    pub name: String,
    pub visit_order: i32,
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub total_monsters: i32,
    pub killed_monsters: i32,
    pub time: f64,
}

impl LevelEntry {
    /// Fresh entry for a map, as `addLevel` constructs it.
    pub fn new(map: &str) -> Self {
        Self {
            map: map.to_string(),
            name: String::new(),
            visit_order: 0,
            total_secrets: 0,
            found_secrets: 0,
            total_monsters: 0,
            killed_monsters: 0,
            time: 0.0,
        }
    }
}

/// Max level capacity check.
pub fn level_capacity(size: usize) -> bool {
    size >= MAX_LEVELS
}

/// Report ordering: visited first, then named, then unnamed.
pub fn report_order(visit_order: i32, named: bool) -> i32 {
    if visit_order != 0 {
        visit_order
    } else if named {
        ORDER_NAMED
    } else {
        ORDER_UNNAMED
    }
}

/// Next visit order (1-based after the current maximum).
pub fn next_visit_order(maximum: i32) -> i32 {
    maximum.max(0) + 1
}

/// Coop lives after a level enter: +1 up to the cap.
pub fn coop_lives(lives: i32, cap: i32) -> i32 {
    (lives + 1).min(cap + 1)
}

/// Destination map from a target_changelevel `map` value: after `+`,
/// cut at `$`.
pub fn destination_map(value: &str) -> Option<String> {
    let plus = value.find('+')?;
    let after = &value[plus + 1..];
    if after.contains(".cin") || after.contains(".pcx") || after.contains('*') {
        return None;
    }
    let map = after.split('$').next().unwrap_or("");
    if map.is_empty() {
        None
    } else {
        Some(map.to_string())
    }
}

/// Help message truncation to 511 chars.
pub fn help_text(message: &str) -> String {
    message.chars().take(HELP_TEXT_CAP).collect()
}

/// Help slot from spawnflags: bit 1 -> primary.
pub fn help_slot(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        HELP_SLOT_PRIMARY
    } else {
        HELP_SLOT_SECONDARY
    }
}

/// Help icon visibility: blink window in the current second.
pub fn help_icon_visible(now: f64) -> bool {
    ((now * 1000.0).trunc() as i64 % 1000) < 500
}

/// Help chime: pc_up while helpChanged is 1..=3.
pub fn help_chime(help_changed: i32) -> bool {
    (1..=3).contains(&help_changed)
}

/// Mission status icon: helpChanged 1..=2 blinking.
pub fn status_icon_visible(help_changed: i32, now: f64) -> bool {
    (1..=2).contains(&help_changed) && help_icon_visible(now)
}

// ---------------------------------------------------------------------------
// Live wiring (`campaign.ts` `enterQ2RereleaseLevel` /
// `updateQ2RereleaseLevel` / `q2RereleaseUnitReport`, `goals.ts`
// `Q2RereleaseGoals` decisions). Kernels above are the pure checks; this
// layer owns the campaign/goal mutation order. Entity lookups, emission
// and counter stores stay host seams; values arrive as slices.
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

use crate::q2_missionpack_state::Q2RereleaseGoalsCheckpoint;

/// Campaign mission text (`Q2RereleaseCampaignState["mission"]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CampaignMission {
    pub primary: String,
    pub secondary: String,
    pub primary_changes: i32,
    pub secondary_changes: i32,
}

/// Campaign state (`createQ2RereleaseCampaignState`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CampaignState {
    pub cross_unit_flags: i32,
    pub visited_maps: HashSet<String>,
    pub levels: HashMap<String, LevelEntry>,
    pub mission: CampaignMission,
}

/// Campaign enter outcome (`enterQ2RereleaseLevel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CampaignEnter {
    SkippedDeathmatch,
    SkippedHub,
    CapReached,
    Entered,
}

impl CampaignState {
    /// Tracked level for `map`, if present.
    pub fn level(&self, map: &str) -> Option<&LevelEntry> {
        self.levels.get(map)
    }

    /// `addLevel`: existing map returns immediately; unmapped maps are
    /// inserted until the [`MAX_LEVELS`] cap, after which `false` signals
    /// the host diagnostic ("More than 8 maps in unit...").
    pub fn add_level(&mut self, map: &str) -> bool {
        if self.levels.contains_key(map) {
            return true;
        }
        if level_capacity(self.levels.len()) {
            return false;
        }
        self.levels.insert(map.to_string(), LevelEntry::new(map));
        true
    }

    /// Visit-order maximum over tracked levels (`Math.max(0, ...)`).
    fn visit_maximum(&self) -> i32 {
        self.levels
            .values()
            .map(|entry| entry.visit_order)
            .max()
            .unwrap_or(0)
            .max(0)
    }

    /// Port of `enterQ2RereleaseLevel`. `hub_map` is the worldspawn
    /// `hub_map` field, `world_message` the worldspawn `message`,
    /// `changelevel_maps` the `map` values of `target_changelevel`
    /// entities (in entity order), and `lives` the per-player coop lives
    /// (host slice in TS `rereleaseStates` order). `CapReached` maps to
    /// the host diagnostic "More than 8 maps in unit; cannot track
    /// remaining levels".
    pub fn enter_level(
        &mut self,
        mode_deathmatch: bool,
        hub_map: bool,
        map_name: &str,
        world_message: &str,
        changelevel_maps: &[&str],
        coop_lives_enabled: bool,
        coop_num_lives: i32,
        lives: &mut [i32],
    ) -> CampaignEnter {
        if mode_deathmatch {
            return CampaignEnter::SkippedDeathmatch;
        }
        if hub_map {
            return CampaignEnter::SkippedHub;
        }
        if !self.add_level(map_name) {
            return CampaignEnter::CapReached;
        }
        if self
            .level(map_name)
            .map(|entry| entry.name.is_empty())
            .unwrap_or(false)
        {
            let label = if world_message.is_empty() {
                map_name
            } else {
                world_message
            };
            let order = next_visit_order(self.visit_maximum());
            if let Some(entry) = self.levels.get_mut(map_name) {
                entry.name = label.to_string();
                entry.visit_order = order;
            }
            self.visited_maps.insert(map_name.to_string());
            if coop_lives_enabled {
                for life in lives.iter_mut() {
                    *life = coop_lives(*life, coop_num_lives);
                }
            }
        }
        for value in changelevel_maps {
            if value.contains('*') {
                continue;
            }
            let after = match value.find('+') {
                Some(index) => &value[index + 1..],
                None => value,
            };
            if after.contains(".cin") || after.contains(".pcx") {
                continue;
            }
            let map = after.split('$').next().unwrap_or("");
            if !map.is_empty() && !self.add_level(map) {
                return CampaignEnter::CapReached;
            }
        }
        CampaignEnter::Entered
    }

    /// Port of `updateQ2RereleaseLevel`: copies the host counters into
    /// the tracked entry when the current map is known.
    pub fn update_level(
        &mut self,
        map_name: &str,
        found_secrets: i32,
        total_secrets: i32,
        killed_monsters: i32,
        total_monsters: i32,
    ) {
        if let Some(entry) = self.levels.get_mut(map_name) {
            entry.found_secrets = found_secrets;
            entry.total_secrets = total_secrets;
            entry.killed_monsters = killed_monsters;
            entry.total_monsters = total_monsters;
        }
    }

    /// Port of `q2RereleaseUnitReport`: stable sort by [`report_order`].
    pub fn unit_report(&self) -> Vec<LevelEntry> {
        let mut report: Vec<LevelEntry> = self.levels.values().cloned().collect();
        report.sort_by_key(|entry| report_order(entry.visit_order, !entry.name.is_empty()));
        report
    }
}

/// Goals state (`Q2RereleaseGoals`): authored goal list and counter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalsState {
    pub goals: Option<String>,
    pub goal_number: i32,
}

impl GoalsState {
    /// `capture`: current goals field + counter as the module checkpoint
    /// type (`Q2RereleaseGoalsCheckpoint` in `q2_missionpack_state`, also
    /// the `goals` leg of `Q2RereleaseModuleCheckpoint` there — not
    /// duplicated here).
    pub fn capture(&self) -> Q2RereleaseGoalsCheckpoint {
        Q2RereleaseGoalsCheckpoint {
            goals: self.goals.clone(),
            goal_number: self.goal_number,
        }
    }

    /// `restore`: replace the goals field + counter from the checkpoint.
    pub fn restore(&mut self, checkpoint: Q2RereleaseGoalsCheckpoint) {
        self.goals = checkpoint.goals;
        self.goal_number = checkpoint.goal_number;
    }
}

/// Goals spawn routing (`Q2RereleaseGoals::spawn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalsSpawn {
    Worldspawn,
    Help,
    Secret,
    Goal,
    /// Deathmatch removal of `target_help`/`target_secret`/`target_goal`.
    RemovedDeathmatch,
    Unsupported,
}

/// `Q2RereleaseGoals::spawn` routing over the classname and mode gate
/// (entity writes and removal are host actions).
pub fn goals_spawn_dispatch(classname: &str, mode_deathmatch: bool) -> GoalsSpawn {
    match classname {
        "worldspawn" => GoalsSpawn::Worldspawn,
        "target_help" | "target_secret" | "target_goal" => {
            if mode_deathmatch {
                GoalsSpawn::RemovedDeathmatch
            } else {
                match classname {
                    "target_help" => GoalsSpawn::Help,
                    "target_secret" => GoalsSpawn::Secret,
                    _ => GoalsSpawn::Goal,
                }
            }
        }
        _ => GoalsSpawn::Unsupported,
    }
}

/// Worldspawn scan (`Q2RereleaseGoals::spawn`): resets the mission on
/// hub maps, adopts the authored `goals` field, and bumps the primary
/// change counter when goals are authored. The hub-map per-player leg
/// (zeroing `gameHelp1Changed`/`gameHelp2Changed`) is
/// [`reset_help_sync`].
pub fn goals_worldspawn(
    state: &mut GoalsState,
    campaign: &mut CampaignState,
    hub_map: bool,
    goals: Option<&str>,
) {
    if hub_map {
        campaign.mission = CampaignMission::default();
    }
    state.goals = goals.map(|value| value.to_string());
    if goals.is_some() {
        campaign.mission.primary_changes += 1;
    }
}

/// Help use outcome (`helpUse`): mission text update plus whether the
/// host emits the help slot event and forwards to the POI use. `text`
/// is the emitted help event text (TS emits the full `entity.message`;
/// the mission stores the [`HELP_TEXT_CAP`]-truncated copy).
#[derive(Clone, Debug, PartialEq)]
pub struct HelpUseOutcome {
    pub slot: Option<i32>,
    pub text: String,
    pub forward_to_poi: bool,
}

/// Port of the `helpUse` mission update: `spawnflags` bit 1 selects the
/// primary slot (see [`help_slot`]); texts are truncated to
/// [`HELP_TEXT_CAP`].
pub fn help_use(mission: &mut CampaignMission, spawnflags: i32, message: &str) -> HelpUseOutcome {
    let slot = help_slot(spawnflags);
    let text = help_text(message);
    let changed = if slot == HELP_SLOT_PRIMARY {
        if mission.primary != message {
            mission.primary = text.clone();
            mission.primary_changes += 1;
            true
        } else {
            false
        }
    } else if mission.secondary != message {
        mission.secondary = text.clone();
        mission.secondary_changes += 1;
        true
    } else {
        false
    };
    HelpUseOutcome {
        slot: changed.then_some(slot),
        // TS `helpUse` emits `{ kind: "help", slot, text: entity.message }`:
        // the full message, not the truncated mission copy.
        text: message.to_string(),
        forward_to_poi: (spawnflags & 2) != 0,
    }
}

/// Goal-use outcome (`goalUse`): counter attribution and music track.
/// The host owns the found-secrets/goals counters, the noise/secret
/// sound, target firing (`useTargets`) and removal.
#[derive(Clone, Debug, PartialEq)]
pub struct GoalUseOutcome {
    pub found_secret: bool,
    pub found_goal: bool,
    pub achieved_all_goals: bool,
    pub music_track: Option<String>,
    /// Notify every player after a goal when goals are authored.
    pub notify_players: bool,
}

/// Port of the `goalUse` decisions. `secret` selects the classname,
/// `found_goals`/`total_goals` are the host counters after the increment,
/// `spawnflags_bit0` the goal entity flag, and `sounds` its `sounds`
/// field.
pub fn goal_use(
    state: &mut GoalsState,
    campaign: &mut CampaignState,
    secret: bool,
    found_goals: i32,
    total_goals: i32,
    spawnflags_bit0: bool,
    sounds: i32,
) -> GoalUseOutcome {
    if secret {
        return GoalUseOutcome {
            found_secret: true,
            found_goal: false,
            achieved_all_goals: false,
            music_track: None,
            notify_players: false,
        };
    }
    let achieved_all_goals = found_goals == total_goals;
    let music_track = if achieved_all_goals && !spawnflags_bit0 {
        Some(sounds.to_string())
    } else {
        None
    };
    let notify_players = if state.goals.is_some() {
        state.goal_number += 1;
        campaign.mission.primary_changes += 1;
        true
    } else {
        false
    };
    GoalUseOutcome {
        found_secret: false,
        found_goal: true,
        achieved_all_goals,
        music_track,
        notify_players,
    }
}

/// One `notify` emission.
#[derive(Clone, Debug, PartialEq)]
pub enum NotifyEmission {
    /// Authored goals: talk-sound objective carrying the goal text.
    Talk {
        text: String,
    },
    Primary {
        text: String,
    },
    Secondary {
        text: String,
    },
}

/// Notify outcome (`notify`).
#[derive(Clone, Debug, PartialEq)]
pub enum NotifyOutcome {
    Emitted {
        emissions: Vec<NotifyEmission>,
    },
    None,
    /// Authored-goal list index exceeded (`notify` throws in TS).
    InvalidGoal,
}

/// Port of the `notify` decision. `spawned` is the extra-state flag,
/// `entered_at`/`now` the spawn-age gate (0.3s), `game_help1_changed`/
/// `game_help2_changed`/`game_help_changed`/`game_help_time` the
/// per-player sync state. The returned `(help1_changed, help2_changed,
/// help_changed, help_time)` tuple is the new per-player sync state for
/// the host to store; TS leaves `helpChanged`/`helpTime` untouched
/// whenever the mission-change counters already match, so the current
/// values pass through there. On a change, TS always advances
/// `helpChanged` to 1 with a 5s window but only emits when the mission
/// text is non-empty. Authored goals: the host applies
/// [`goals_authored_mission_sync`] first (TS order), which adopts the
/// goal text into the mission when the change counters differ; the
/// emission below mirrors the same branch without mutating.
pub fn goal_notify(
    state: &GoalsState,
    campaign: &CampaignMission,
    goals: Option<&str>,
    mode_deathmatch: bool,
    admitted: bool,
    spawned: bool,
    entered_at: f64,
    now: f64,
    game_help1_changed: i32,
    game_help2_changed: i32,
    game_help_changed: i32,
    game_help_time: f64,
) -> (NotifyOutcome, (i32, i32, i32, f64)) {
    let unchanged = (
        game_help1_changed,
        game_help2_changed,
        game_help_changed,
        game_help_time,
    );
    if mode_deathmatch || !admitted || !spawned || now - entered_at < 0.3 {
        return (NotifyOutcome::None, unchanged);
    }
    if let Some(goals) = goals {
        // TS only looks the goal up (and throws) when the mission change
        // counters differ; otherwise the emission carries the existing
        // mission primary.
        let goal = if campaign.primary_changes != campaign.secondary_changes {
            match goals.split('\t').nth(state.goal_number as usize) {
                Some(value) => help_text(value),
                None => return (NotifyOutcome::InvalidGoal, unchanged),
            }
        } else {
            campaign.primary.clone()
        };
        if game_help1_changed != campaign.primary_changes {
            return (
                NotifyOutcome::Emitted {
                    emissions: vec![NotifyEmission::Talk { text: goal }],
                },
                (
                    campaign.primary_changes,
                    game_help2_changed,
                    game_help_changed,
                    game_help_time,
                ),
            );
        }
        return (NotifyOutcome::None, unchanged);
    }
    let mut emissions = Vec::new();
    let mut help1 = game_help1_changed;
    let mut help2 = game_help2_changed;
    let mut help_changed = game_help_changed;
    let mut help_time = game_help_time;
    if help1 != campaign.primary_changes {
        help1 = campaign.primary_changes;
        help_changed = 1;
        help_time = now + 5.0;
        if !campaign.primary.is_empty() {
            emissions.push(NotifyEmission::Primary {
                text: campaign.primary.clone(),
            });
        }
    }
    if help2 != campaign.secondary_changes {
        help2 = campaign.secondary_changes;
        help_changed = 1;
        help_time = now + 5.0;
        if !campaign.secondary.is_empty() {
            emissions.push(NotifyEmission::Secondary {
                text: campaign.secondary.clone(),
            });
        }
    }
    let outcome = if emissions.is_empty() {
        NotifyOutcome::None
    } else {
        NotifyOutcome::Emitted { emissions }
    };
    (outcome, (help1, help2, help_changed, help_time))
}

/// End-player-frame outcome (`endPlayerFrame` help chime + status).
#[derive(Clone, Debug, PartialEq)]
pub struct HelpFrameOutcome {
    pub play_chime: bool,
    pub new_help_changed: i32,
    pub new_help_time: f64,
    pub icon_visible: bool,
}

/// Port of the `endPlayerFrame` help progression: while `helpChanged`
/// is 1..=3 and the help time elapsed, an optional chime plays (at 1),
/// the counter advances, and the next window starts 5s later. The
/// mission-status icon blinks per [`status_icon_visible`].
pub fn help_frame(help_changed: i32, help_time: f64, now: f64) -> HelpFrameOutcome {
    let mut changed = help_changed;
    let mut time = help_time;
    let mut chime = false;
    if changed != 0 && changed <= 3 && time < now {
        // TS chimes `misc/pc_up.wav` only on the 1 -> 2 transition.
        chime = changed == 1;
        changed += 1;
        time = now + 5.0;
    }
    HelpFrameOutcome {
        play_chime: chime,
        new_help_changed: changed,
        new_help_time: time,
        icon_visible: status_icon_visible(changed, now),
    }
}

/// Help-toggle outcome (`help` client command via the extension).
#[derive(Clone, Debug, PartialEq)]
pub struct HelpToggleOutcome {
    pub show_help: bool,
    pub new_help_changed: i32,
}

/// Port of the `help` toggle: toggling off happens only when already
/// shown and either help slot is in sync with the mission changes.
/// Hiding leaves `helpChanged` untouched; showing resets it to 0.
/// Host remainder: the playing-only route (TS no-ops outside
/// intermission `playing`), the `showInventory`/`showScores` clears,
/// and the `help` + `help-computer` (primary/secondary,
/// `slowTime = showHelp`) emissions.
pub fn help_toggle(
    show_help: bool,
    game_help1_changed: i32,
    game_help2_changed: i32,
    help_changed: i32,
    campaign: &CampaignMission,
) -> HelpToggleOutcome {
    let hidden = show_help
        && (game_help1_changed == campaign.primary_changes
            || game_help2_changed == campaign.secondary_changes);
    if hidden {
        HelpToggleOutcome {
            show_help: false,
            new_help_changed: help_changed,
        }
    } else {
        HelpToggleOutcome {
            show_help: true,
            new_help_changed: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Registration + spawn/think orchestration (`Q2RereleaseGoals::callbacks`,
// `Q2RereleaseGoals::spawn`, `verifyTarget`). The host executes entity
// writes (use callbacks, visibility, flags), counter increments, removal,
// diagnostics and scheduling; this layer returns the decision. TS
// defines no touch/pain/die/fire callbacks for this module.
// ---------------------------------------------------------------------------

/// Verify-target think callback (`Q2RereleaseGoals::callbacks`).
pub const GOAL_VERIFY_TARGET_THINK: &str = "rr.G_VerifyTargetted";
/// Help use callback (`Q2RereleaseGoals::callbacks`).
pub const GOAL_HELP_USE_CALLBACK: &str = "rr.Use_Target_Help";
/// Secret/goal use callback (`Q2RereleaseGoals::callbacks`).
pub const GOAL_GOAL_USE_CALLBACK: &str = "rr.use_target_goal_or_secret";

/// Goals callback tables (`Q2RereleaseGoals::callbacks`): think + use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoalsCallbacks {
    pub think: &'static [&'static str],
    pub use_: &'static [&'static str],
}

/// Goals callback tables.
pub const GOALS_CALLBACKS: GoalsCallbacks = GoalsCallbacks {
    think: &[GOAL_VERIFY_TARGET_THINK],
    use_: &[GOAL_HELP_USE_CALLBACK, GOAL_GOAL_USE_CALLBACK],
};

/// Live registration (`Q2RereleaseGoals::callbacks` getter).
pub fn goals_callbacks() -> GoalsCallbacks {
    GOALS_CALLBACKS
}

/// Live spawn plan for `Q2RereleaseGoals::spawn`. The host executes:
///
/// - `WorldspawnObserved`: apply [`goals_worldspawn`] (+
///   [`reset_help_sync`] on hub maps); `spawn` returns `false`, so the
///   module chain continues.
/// - `RemovedDeathmatch`: `game.remove(entity)`; handled.
/// - `HelpNoMessage`: diagnostic "target_help has no message" +
///   `game.remove(entity)`; handled.
/// - `Help`: `entity.use = helpUse`; handled.
/// - `Secret` / `Goal`: `visible = false`, `serverFlags |= 1`,
///   `entity.use = goalUse`, `totalSecrets++` / `totalGoals++`, and for
///   secrets `game.schedule(entity, 0.01, verifyTarget)` (delay
///   [`crate::q2_rerelease_module::GOAL_VERIFY_DELAY`]);
///   handled.
/// - `NotHandled`: unhandled classname (`spawn` returns `false`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalsSpawnPlan {
    WorldspawnObserved,
    NotHandled,
    RemovedDeathmatch,
    HelpNoMessage,
    Help,
    Secret,
    Goal,
}

/// Live spawn dispatch for one entity.
pub fn goals_spawn_plan(classname: &str, deathmatch: bool, message_empty: bool) -> GoalsSpawnPlan {
    match classname {
        "worldspawn" => GoalsSpawnPlan::WorldspawnObserved,
        "target_help" => {
            if deathmatch {
                GoalsSpawnPlan::RemovedDeathmatch
            } else if message_empty {
                GoalsSpawnPlan::HelpNoMessage
            } else {
                GoalsSpawnPlan::Help
            }
        }
        "target_secret" | "target_goal" => {
            if deathmatch {
                GoalsSpawnPlan::RemovedDeathmatch
            } else if classname == "target_secret" {
                GoalsSpawnPlan::Secret
            } else {
                GoalsSpawnPlan::Goal
            }
        }
        _ => GoalsSpawnPlan::NotHandled,
    }
}

/// Whether `spawn` returns `true` for the plan.
pub fn goals_spawn_handled(plan: GoalsSpawnPlan) -> bool {
    !matches!(
        plan,
        GoalsSpawnPlan::WorldspawnObserved | GoalsSpawnPlan::NotHandled
    )
}

/// Whether the spawn removes the entity (`game.remove`).
pub fn goals_spawn_removes(plan: GoalsSpawnPlan) -> bool {
    matches!(
        plan,
        GoalsSpawnPlan::RemovedDeathmatch | GoalsSpawnPlan::HelpNoMessage
    )
}

/// Use callback assigned on kept plans.
pub fn goals_spawn_use_callback(plan: GoalsSpawnPlan) -> Option<&'static str> {
    match plan {
        GoalsSpawnPlan::Help => Some(GOAL_HELP_USE_CALLBACK),
        GoalsSpawnPlan::Secret | GoalsSpawnPlan::Goal => Some(GOAL_GOAL_USE_CALLBACK),
        _ => None,
    }
}

/// Counter incremented on kept secret/goal plans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalsSpawnCounter {
    TotalSecrets,
    TotalGoals,
}

/// Counter to increment for a kept plan (`None` otherwise).
pub fn goals_spawn_counter(plan: GoalsSpawnPlan) -> Option<GoalsSpawnCounter> {
    match plan {
        GoalsSpawnPlan::Secret => Some(GoalsSpawnCounter::TotalSecrets),
        GoalsSpawnPlan::Goal => Some(GoalsSpawnCounter::TotalGoals),
        _ => None,
    }
}

/// Whether the plan schedules `verifyTarget` (secret only).
pub fn goals_spawn_schedules_verify(plan: GoalsSpawnPlan) -> bool {
    plan == GoalsSpawnPlan::Secret
}

/// Whether the plan hides the entity (`visible = false`,
/// `serverFlags |= 1`).
pub fn goals_spawn_hidden(plan: GoalsSpawnPlan) -> bool {
    matches!(plan, GoalsSpawnPlan::Secret | GoalsSpawnPlan::Goal)
}

/// Hub-map worldspawn per-player leg: zeroes `gameHelp1Changed` /
/// `gameHelp2Changed` for every player in `rereleaseStates` order
/// (`helpChanged`/`helpTime` untouched, in the same per-player sync
/// tuple shape as [`goal_notify`]).
pub fn reset_help_sync(players: &mut [(i32, i32, i32, f64)]) {
    for player in players.iter_mut() {
        player.0 = 0;
        player.1 = 0;
    }
}

/// `verifyTarget` think outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyTarget {
    /// Targeted: no diagnostic.
    Ok,
    /// `targetname` empty.
    MissingTargetname,
    /// No entity targets this one.
    Untargeted,
}

/// `verifyTarget` decision. `any_target` is whether some other entity's
/// `target` equals this entity's `targetname` (host iteration seam).
pub fn verify_target(targetname: &str, any_target: bool) -> VerifyTarget {
    if targetname.is_empty() {
        VerifyTarget::MissingTargetname
    } else if !any_target {
        VerifyTarget::Untargeted
    } else {
        VerifyTarget::Ok
    }
}

/// Diagnostic line for `verifyTarget` (`None` when none).
pub fn verify_target_diagnostic(
    kind: VerifyTarget,
    classname: &str,
    targetname: &str,
) -> Option<String> {
    match kind {
        VerifyTarget::Ok => None,
        VerifyTarget::MissingTargetname => {
            Some(format!("WARNING: missing targetname on {classname}"))
        }
        VerifyTarget::Untargeted => {
            Some(format!("WARNING: nothing targets {classname} {targetname}"))
        }
    }
}

/// Authored-goal mission sync: the `notify` preamble in TS. When the
/// mission change counters differ, adopts goal `goal_number` into
/// `mission.primary` (truncated to [`HELP_TEXT_CAP`]) and copies
/// `primaryChanges` into `secondaryChanges`. Returns `false` when the
/// counters already match (no lookup, no throw);
/// `Err(NotifyOutcome::InvalidGoal)` when the goal index exceeds the
/// authored list (TS throws). Apply this before [`goal_notify`]
/// (TS order).
pub fn goals_authored_mission_sync(
    mission: &mut CampaignMission,
    goals: &str,
    goal_number: i32,
) -> Result<bool, NotifyOutcome> {
    if mission.primary_changes == mission.secondary_changes {
        return Ok(false);
    }
    let goal = goals.split('\t').nth(goal_number as usize);
    let goal = match goal {
        Some(value) => value,
        None => return Err(NotifyOutcome::InvalidGoal),
    };
    mission.primary = help_text(goal);
    mission.secondary_changes = mission.primary_changes;
    Ok(true)
}
