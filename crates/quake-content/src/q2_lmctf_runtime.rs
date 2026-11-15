// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF runtime kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/runtime.ts`: team balancing and switch
//! gating, plus flag/rune spawn dispatch registering into `Q2Foundation`
//! via [`register_lmctf_classnames`].

/// Team-switch block flag.
pub const NO_TEAM_SWITCH: i32 = 8;
/// Anonymous-team flag.
pub const ANON_TEAMS: i32 = 128;
/// Team-change damage.
pub const TEAM_CHANGE_DAMAGE: i32 = 100000;
/// Team-change means.
pub const TEAM_CHANGE_MEANS: i32 = 23;
/// Team-change flags.
pub const TEAM_CHANGE_FLAGS: i32 = 32;
/// Team-change score.
pub const TEAM_CHANGE_SCORE: i32 = 1;

/// Balanced team choice: fewer players wins, ties go to the lower
/// score; a dead tie goes to red.
pub fn balanced_team(red: i32, blue: i32, red_score: i32, blue_score: i32) -> i32 {
    if red < blue {
        1
    } else if blue < red || red_score > blue_score {
        2
    } else {
        1
    }
}

/// Team-switch lock: locked or the no-switch flag.
pub fn switch_locked(locked: bool, ctf_flags: i32) -> bool {
    locked || (ctf_flags & NO_TEAM_SWITCH) != 0
}

/// Combat team visibility: anonymous hides the team.
pub fn team_visible(ctf_flags: i32) -> bool {
    (ctf_flags & ANON_TEAMS) == 0
}

/// Combat team name for a team.
pub fn team_combat_name(team: i32) -> &'static str {
    if team == 1 {
        "RED"
    } else {
        "BLUE"
    }
}

/// Team-change stat: deaths -1.
pub const TEAM_CHANGE_DEATHS: i32 = -1;

// ---------------------------------------------------------------------------
// Q2Lmctf live-runtime kernels. Port of
// `src/content/q2/multiplayer/lmctf/runtime.ts` (Q2Lmctf source module).
// Host inventory/trace/schema wiring stays out; the spawn routing, team,
// join, death and command kernels that the live module delegates to are
// exact. Reuses `q2_lmctf_types::renormalized` and
// `q2_lmctf_spawns::spawn_origin`.

use crate::q2_lmctf_runes::rune_definition;
use crate::q2_lmctf_spawns::spawn_origin as lmctf_spawn_origin;
use crate::q2_lmctf_types::renormalized;
use crate::q2_runtime::{Q2Foundation, Q2Host};

/// Spawn routing decision (`Q2Lmctf::spawn`: renormalize, then flags, runes,
/// and the invulnerability drop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LmctfSpawnRoute {
    TeamSpawn,
    Position,
    Flag,
    Rune,
    DropInvulnerability,
    Unsupported,
}

/// Classname renormalization is the shared first step.
pub fn lmctf_renormalize(classname: &str) -> &str {
    renormalized(classname)
}

/// `LmctfFlags::spawn` team from the entity `count` (`flag` classname only).
pub fn flag_entity_team(count: i32) -> Option<i32> {
    if count == 1 || count == 2 {
        Some(count)
    } else {
        None
    }
}

/// Rune spawn parameters (`LmctfRunes::spawn`: model/count from the table,
/// vampire aura bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LmctfRuneSpawn {
    pub kind: &'static str,
    pub bit: i32,
    pub model: &'static str,
    pub count: i32,
    pub effects: i32,
    pub render: i32,
}

/// Rune spawn parameters for a rune classname.
pub fn rune_spawn(classname: &str) -> Option<LmctfRuneSpawn> {
    let definition = rune_definition(classname)?;
    let (effects, render) = if definition.kind == "vampire" {
        (0x400, 1024)
    } else {
        (0, 0)
    };
    Some(LmctfRuneSpawn {
        kind: definition.kind,
        bit: definition.bit,
        model: definition.model,
        count: definition.bit,
        effects,
        render,
    })
}

/// Spawn routing after renormalization: `flag` is the `LmctfFlags` entity,
/// rune classnames go to `LmctfRunes`.
pub fn lmctf_spawn_route(classname: &str) -> LmctfSpawnRoute {
    match classname {
        "info_player_red" | "info_player_blue" => LmctfSpawnRoute::TeamSpawn,
        "info_position" => LmctfSpawnRoute::Position,
        "info_flag_red" | "info_flag_blue" | "flag" => LmctfSpawnRoute::Flag,
        "item_invulnerability" => LmctfSpawnRoute::DropInvulnerability,
        _ => {
            if rune_definition(classname).is_some() {
                LmctfSpawnRoute::Rune
            } else {
                LmctfSpawnRoute::Unsupported
            }
        }
    }
}

/// Every classname the LMCTF spawn modules register. Raw `item_flag_team*`
/// and `info_player_team*` names renormalize at spawn, so both spellings are
/// listed; `flag` is the `LmctfFlags` entity and the five runes are the
/// `LmctfRunes` table.
pub const LMCTF_CLASSNAMES: &[&str] = &[
    "item_flag_team1",
    "item_flag_team2",
    "info_player_team1",
    "info_player_team2",
    "info_flag_red",
    "info_flag_blue",
    "info_player_red",
    "info_player_blue",
    "info_position",
    "flag",
    "item_invulnerability",
    "damage_rune",
    "haste_rune",
    "resist_rune",
    "regen_rune",
    "vampire_rune",
];

/// Register every LMCTF classname into `Q2Foundation`.
pub fn register_lmctf_classnames<H: Q2Host>(foundation: &mut Q2Foundation<H>) {
    for classname in LMCTF_CLASSNAMES {
        foundation.register_classname(classname);
    }
}

/// Team/position spawns are solid-none.
pub fn spawn_solid(classname: &str) -> Option<&'static str> {
    match classname {
        "info_player_red" | "info_player_blue" | "info_position" => Some("none"),
        _ => None,
    }
}

/// Invulnerability removal gate: flag bit 1 clear in deathmatch removes it.
pub fn drop_invulnerability(ctf_flags: i32, deathmatch: bool) -> bool {
    (ctf_flags & 2) == 0 && deathmatch
}

/// `teamTotals`: per-team score sums over admitted states.
#[allow(clippy::too_many_arguments)]
pub fn team_totals(teams: &[i32], scores: &[i32]) -> [i32; 2] {
    let mut red = 0;
    let mut blue = 0;
    for (index, team) in teams.iter().enumerate() {
        let score = *scores.get(index).unwrap_or(&0);
        if *team == 1 {
            red += score;
        } else if *team == 2 {
            blue += score;
        }
    }
    [red, blue]
}

/// `admitted` spectator fast path.
pub fn admitted_observer(spectator: bool, requested: bool) -> bool {
    spectator || requested
}

/// `admitted` count without the new member.
pub fn admitted_counts(teams: &[i32], new_team: i32) -> (i32, i32) {
    let mut red = 0;
    let mut blue = 0;
    for team in teams {
        if *team == 1 {
            red += 1;
        } else if *team == 2 {
            blue += 1;
        }
    }
    let _ = new_team;
    (red, blue)
}

/// `join` early outs: same team, locked, or no-switch flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinGate {
    SameTeam,
    Locked,
    NoSwitch,
    Allowed,
}

/// `join` gate evaluation.
pub fn join_gate(current_team: i32, team: i32, teams_locked: bool, ctf_flags: i32) -> JoinGate {
    if current_team == team {
        JoinGate::SameTeam
    } else if teams_locked {
        JoinGate::Locked
    } else if (ctf_flags & NO_TEAM_SWITCH) != 0 {
        JoinGate::NoSwitch
    } else {
        JoinGate::Allowed
    }
}

/// `join` penalty applies to playing (non-spectator) members only.
pub fn join_penalty_applies(spectator: bool) -> bool {
    !spectator
}

/// `score` log name: positive changes are kills, others suicides.
pub fn score_name(change: i32) -> &'static str {
    if change > 0 {
        "Kill"
    } else {
        "Suicide"
    }
}

/// `playerDeath` statistic.
pub const DEATH_STAT: &str = "deaths";
/// `playerDeath` statistic amount.
pub const DEATH_STAT_AMOUNT: i32 = 1;
/// `playerFrame` grapple hook refire gate.
pub fn hook_fires(hook_state: i32) -> bool {
    hook_state != 0
}

/// `canMove`: paused unless the extra-flags admin bit is set.
pub const PAUSE_ADMIN_BIT: i32 = 2;
/// `canMove` evaluation.
pub fn can_move(paused: bool, extra_flags: i32) -> bool {
    !paused || ((extra_flags & PAUSE_ADMIN_BIT) != 0)
}

/// `captureTravel` countdown source: a pending map change carries countdown.
pub fn travel_countdown(pending_countdown: Option<bool>) -> bool {
    pending_countdown.unwrap_or(false)
}

/// Commands allowed while paused.
pub const PAUSE_OK_COMMANDS: [&str; 8] = [
    "ctfmenu",
    "voteyes",
    "voteno",
    "lmctf-vote",
    "score",
    "say",
    "say_team",
    "players",
];

/// Pause gate: blocked names return true (handled), else false.
pub fn pause_blocks(paused: bool, extra_flags: i32, command: &str) -> bool {
    !can_move(paused, extra_flags)
        && !PAUSE_OK_COMMANDS.contains(&command)
        && command != "playerlist"
}

/// Hook command aliases.
pub fn hook_command(command: &str, enable: bool) -> Option<bool> {
    match command {
        "hook" | "+hook" => Some(true),
        "unhook" | "-hook" => Some(false),
        _ => {
            let _ = enable;
            None
        }
    }
}

/// Observe team parse: bare/observe variants.
pub fn observe_team(command: &str) -> Option<i32> {
    match command {
        "observe" => Some(0),
        "observe_red" => Some(1),
        "observe_blue" => Some(2),
        _ => None,
    }
}

/// `drop`/`use` item parse: flag vs rune.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropItem {
    Flag,
    Rune,
    Unknown,
}

/// `drop`/`use` item routing.
pub fn drop_item(args: &str) -> DropItem {
    let lower = args.to_lowercase();
    if lower == "flag" || lower == "enemy flag" {
        DropItem::Flag
    } else if lower == "rune" || lower.ends_with(" artifact") {
        DropItem::Rune
    } else {
        DropItem::Unknown
    }
}

/// Spawn origin lift (+9 z).
pub fn lmctf_spawn_lift(origin: [f64; 3]) -> [f64; 3] {
    lmctf_spawn_origin(origin)
}

/// `team` command parse (case-insensitive red/blue).
pub fn parse_team_word(word: &str) -> Option<i32> {
    match word.to_lowercase().as_str() {
        "red" => Some(1),
        "blue" => Some(2),
        _ => None,
    }
}

/// `team` command report message for the current team.
pub fn team_report(team: i32) -> String {
    format!(
        "You are currently on the {} team.\nUse 'team red' or 'team blue' to change teams.\n",
        if team == 1 { "red" } else { "blue" }
    )
}

#[cfg(test)]
mod q2_lmctf_live_tests {
    use super::*;

    #[test]
    fn spawn_and_teams() {
        assert_eq!(lmctf_renormalize("item_flag_team1"), "info_flag_red");
        assert_eq!(lmctf_renormalize("info_player_team2"), "info_player_blue");
        assert_eq!(lmctf_renormalize("monster_soldier"), "monster_soldier");
        assert_eq!(
            lmctf_spawn_route("info_player_red"),
            LmctfSpawnRoute::TeamSpawn
        );
        assert_eq!(
            lmctf_spawn_route("item_invulnerability"),
            LmctfSpawnRoute::DropInvulnerability
        );
        assert_eq!(spawn_solid("info_position"), Some("none"));
        assert_eq!(spawn_solid("info_flag_red"), None);
        assert!(drop_invulnerability(0, true));
        assert!(!drop_invulnerability(2, true));
        assert!(!drop_invulnerability(0, false));
        assert_eq!(team_totals(&[1, 2, 2, 0], &[10, 20, 5, 99]), [10, 25]);
        assert_eq!(admitted_counts(&[1, 1, 2], 2), (2, 1));
        assert!(admitted_observer(true, false));
        assert!(admitted_observer(false, true));
        assert!(!admitted_observer(false, false));
        assert_eq!(join_gate(1, 1, false, 0), JoinGate::SameTeam);
        assert_eq!(join_gate(1, 2, true, 0), JoinGate::Locked);
        assert_eq!(join_gate(1, 2, false, NO_TEAM_SWITCH), JoinGate::NoSwitch);
        assert_eq!(join_gate(1, 2, false, 0), JoinGate::Allowed);
        assert!(join_penalty_applies(false));
        assert!(!join_penalty_applies(true));
        assert_eq!(score_name(1), "Kill");
        assert_eq!(score_name(-1), "Suicide");
        assert_eq!(score_name(0), "Suicide");
    }

    #[test]
    fn frame_and_commands() {
        assert!(hook_fires(1));
        assert!(!hook_fires(0));
        assert!(can_move(false, 0));
        assert!(!can_move(true, 0));
        assert!(can_move(true, PAUSE_ADMIN_BIT));
        assert!(travel_countdown(Some(true)));
        assert!(!travel_countdown(None));
        assert!(pause_blocks(true, 0, "team"));
        assert!(!pause_blocks(true, 0, "score"));
        assert!(!pause_blocks(false, 0, "team"));
        assert_eq!(hook_command("hook", true), Some(true));
        assert_eq!(hook_command("-hook", false), Some(false));
        assert_eq!(hook_command("team", true), None);
        assert_eq!(observe_team("observe_red"), Some(1));
        assert_eq!(observe_team("observe"), Some(0));
        assert_eq!(observe_team("team"), None);
        assert_eq!(drop_item("flag"), DropItem::Flag);
        assert_eq!(drop_item("enemy flag"), DropItem::Flag);
        assert_eq!(drop_item("rune"), DropItem::Rune);
        assert_eq!(drop_item("magic artifact"), DropItem::Rune);
        assert_eq!(drop_item("rock"), DropItem::Unknown);
        assert_eq!(lmctf_spawn_lift([0.0, 0.0, 1.0]), [0.0, 0.0, 10.0]);
        assert_eq!(parse_team_word("RED"), Some(1));
        assert_eq!(parse_team_word("blue"), Some(2));
        assert_eq!(parse_team_word("green"), None);
        assert!(team_report(1).contains("red"));
        assert!(team_report(2).contains("blue"));
        assert_eq!(DEATH_STAT, "deaths");
    }

    #[test]
    fn flag_rune_spawns_and_roster() {
        assert_eq!(lmctf_spawn_route("flag"), LmctfSpawnRoute::Flag);
        assert_eq!(lmctf_spawn_route("info_flag_red"), LmctfSpawnRoute::Flag);
        assert_eq!(lmctf_spawn_route("damage_rune"), LmctfSpawnRoute::Rune);
        assert_eq!(lmctf_spawn_route("vampire_rune"), LmctfSpawnRoute::Rune);
        assert_eq!(
            lmctf_spawn_route("monster_soldier"),
            LmctfSpawnRoute::Unsupported
        );
        assert_eq!(flag_entity_team(1), Some(1));
        assert_eq!(flag_entity_team(2), Some(2));
        assert_eq!(flag_entity_team(0), None);
        let damage = rune_spawn("damage_rune").unwrap();
        assert_eq!(damage.kind, "damage");
        assert_eq!(damage.bit, 1);
        assert_eq!(damage.count, 1);
        assert_eq!(damage.model, "models/ctf/damage/tris.md2");
        assert_eq!((damage.effects, damage.render), (0, 0));
        let vampire = rune_spawn("vampire_rune").unwrap();
        assert_eq!((vampire.effects, vampire.render), (0x400, 1024));
        assert!(rune_spawn("item_flag_team1").is_none());
        assert_eq!(LMCTF_CLASSNAMES.len(), 16);
        for name in ["flag", "info_flag_blue", "regen_rune"] {
            assert!(LMCTF_CLASSNAMES.contains(&name));
        }
    }
}

#[cfg(test)]
mod q2_lmctf_runtime_tests {
    use super::*;

    #[test]
    fn balancing() {
        assert_eq!(balanced_team(1, 3, 100, 0), 1);
        assert_eq!(balanced_team(3, 1, 0, 100), 2);
        assert_eq!(balanced_team(2, 2, 50, 30), 2);
        assert_eq!(balanced_team(2, 2, 30, 50), 1);
        assert_eq!(balanced_team(2, 2, 40, 40), 1);
        assert_eq!(balanced_team(0, 0, 0, 0), 1);
    }

    #[test]
    fn gating() {
        assert!(switch_locked(true, 0));
        assert!(switch_locked(false, NO_TEAM_SWITCH));
        assert!(!switch_locked(false, 0));
        assert!(team_visible(0));
        assert!(!team_visible(ANON_TEAMS));
        assert_eq!(team_combat_name(1), "RED");
        assert_eq!(team_combat_name(2), "BLUE");
        assert_eq!(TEAM_CHANGE_DAMAGE, 100000);
        assert_eq!(TEAM_CHANGE_MEANS, 23);
        assert_eq!(TEAM_CHANGE_FLAGS, 32);
        assert_eq!(TEAM_CHANGE_SCORE, 1);
        assert_eq!(TEAM_CHANGE_DEATHS, -1);
    }
}
