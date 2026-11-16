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
        self.levels.values().map(|entry| entry.visit_order).max().unwrap_or(0).max(0)
    }

    /// Port of `enterQ2RereleaseLevel`. `hub_map` is the worldspawn
    /// `hub_map` field, `world_message` the worldspawn `message`,
    /// `changelevel_maps` the `map` values of `target_changelevel`
    /// entities (in entity order), and `lives` the per-player coop lives
    /// (host slice in TS `rereleaseStates` order).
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
        if self.level(map_name).map(|entry| entry.name.is_empty()).unwrap_or(false) {
            let label = if world_message.is_empty() { map_name } else { world_message };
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
/// change counter when goals are authored.
pub fn goals_worldspawn(state: &mut GoalsState, campaign: &mut CampaignState, hub_map: bool, goals: Option<&str>) {
    if hub_map {
        campaign.mission = CampaignMission::default();
    }
    state.goals = goals.map(|value| value.to_string());
    if goals.is_some() {
        campaign.mission.primary_changes += 1;
    }
}

/// Help use outcome (`helpUse`): mission text update plus whether the
/// host emits the help slot event and forwards to the POI use.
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
        text,
        forward_to_poi: (spawnflags & 2) != 0,
    }
}

/// Goal-use outcome (`goalUse`): counter attribution and music track.
/// The host owns the found-secrets/goals counters, sounds, and removal.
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
    Talk { text: String },
    Primary { text: String },
    Secondary { text: String },
}

/// Notify outcome (`notify`).
#[derive(Clone, Debug, PartialEq)]
pub enum NotifyOutcome {
    Emitted { emissions: Vec<NotifyEmission> },
    None,
    /// Authored-goal list index exceeded (`notify` throws in TS).
    InvalidGoal,
}

/// Port of the `notify` decision. `spawned` is the extra-state flag,
/// `entered_at`/`now` the spawn-age gate (0.3s), `game_help1_changed`/
/// `game_help2_changed` the per-player synced counters. The returned
/// `(help1_changed, help2_changed, help_changed, help_time)` tuple is the
/// new per-player sync state for the host to store. On a change, TS
/// always advances `helpChanged` to 1 with a 5s window but only emits
/// when the mission text is non-empty.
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
) -> (NotifyOutcome, (i32, i32, i32, f64)) {
    let sync = (game_help1_changed, game_help2_changed, 0, 0.0);
    if mode_deathmatch || !admitted || !spawned || now - entered_at < 0.3 {
        return (NotifyOutcome::None, sync);
    }
    if let Some(goals) = goals {
        let goal = goals.split('\t').nth(state.goal_number as usize);
        let goal = match goal {
            Some(value) => value,
            None => return (NotifyOutcome::InvalidGoal, sync),
        };
        if game_help1_changed != campaign.primary_changes {
            return (
                NotifyOutcome::Emitted { emissions: vec![NotifyEmission::Talk { text: help_text(goal) }] },
                (campaign.primary_changes, game_help2_changed, 0, 0.0),
            );
        }
        return (NotifyOutcome::None, sync);
    }
    let mut emissions = Vec::new();
    let mut help1 = game_help1_changed;
    let mut help2 = game_help2_changed;
    let mut help_changed = 0;
    let mut help_time = 0.0;
    if help1 != campaign.primary_changes {
        help1 = campaign.primary_changes;
        help_changed = 1;
        help_time = now + 5.0;
        if !campaign.primary.is_empty() {
            emissions.push(NotifyEmission::Primary { text: campaign.primary.clone() });
        }
    }
    if help2 != campaign.secondary_changes {
        help2 = campaign.secondary_changes;
        help_changed = 1;
        help_time = now + 5.0;
        if !campaign.secondary.is_empty() {
            emissions.push(NotifyEmission::Secondary { text: campaign.secondary.clone() });
        }
    }
    let outcome = if emissions.is_empty() { NotifyOutcome::None } else { NotifyOutcome::Emitted { emissions } };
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
        chime = help_chime(changed);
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
pub fn help_toggle(show_help: bool, game_help1_changed: i32, game_help2_changed: i32, campaign: &CampaignMission) -> HelpToggleOutcome {
    let hidden = show_help && (game_help1_changed == campaign.primary_changes || game_help2_changed == campaign.secondary_changes);
    if hidden {
        HelpToggleOutcome { show_help: false, new_help_changed: 0 }
    } else {
        HelpToggleOutcome { show_help: true, new_help_changed: 0 }
    }
}

#[cfg(test)]
mod q2_rerelease_campaign_tests {
    use super::*;

    #[test]
    fn campaign() {
        assert_eq!(MAX_LEVELS, 8);
        assert!(level_capacity(8));
        assert!(!level_capacity(7));
        assert_eq!(report_order(3, false), 3);
        assert_eq!(report_order(0, true), 9);
        assert_eq!(report_order(0, false), 10);
        assert_eq!(next_visit_order(0), 1);
        assert_eq!(next_visit_order(5), 6);
        assert_eq!(coop_lives(2, 3), 3);
        assert_eq!(coop_lives(5, 3), 4);
        assert_eq!(destination_map("hub+base1$abc"), Some("base1".to_string()));
        assert_eq!(destination_map("hub+intro.cin"), None);
        assert_eq!(destination_map("hub+*self"), None);
        assert_eq!(destination_map("hub"), None);
        assert_eq!(destination_map("hub+"), None);
    }

    #[test]
    fn goals() {
        assert_eq!(HELP_TEXT_CAP, 511);
        assert_eq!(help_text(&"x".repeat(600)).chars().count(), 511);
        assert_eq!(help_slot(1), 1);
        assert_eq!(help_slot(0), 2);
        assert!(help_icon_visible(10.25));
        assert!(!help_icon_visible(10.75));
        assert!(help_chime(1));
        assert!(help_chime(3));
        assert!(!help_chime(4));
        assert!(!help_chime(0));
        assert!(status_icon_visible(1, 10.25));
        assert!(!status_icon_visible(3, 10.25));
        assert!(!status_icon_visible(1, 10.75));
    }
}
