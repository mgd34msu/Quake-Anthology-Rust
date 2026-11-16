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

// ---------------------------------------------------------------------------
// Live layer (`Q2Lmctf` in `runtime.ts`): the source-module orchestrator
// over `LmctfFlags` / `LmctfMatch` / `LmctfVote` / `LmctfRunes` /
// `LmctfWeapons`, driven through the shared [`Q2MpHost`] seam. Grapple
// state is owned by the grapple layer; grapple touches (abort, hook item,
// gravity) are documented no-ops pending that worker's wiring. Capture /
// restore is checkpoint-owned.
// ---------------------------------------------------------------------------

use crate::q2_lmctf_flags::{lmctf_name, lmctf_print, lmctf_score, LmctfFlags};
use crate::q2_lmctf_match::{LmctfMatch, MatchPhase as LmctfPhase};
use crate::q2_lmctf_presentation::{lmctf_menu, scoreboard_layout, LmctfScoreRow};
use crate::q2_lmctf_runes::LmctfRunes;
use crate::q2_lmctf_spawns::{better_spot, farthest_index, spawn_origin as lmctf_z_lift};
use crate::q2_lmctf_types::{lmctf_stat, lmctf_stat_get, LmctfPlayerState, LmctfRules};
use crate::q2_lmctf_vote::LmctfVote;
use crate::q2_lmctf_weapons::{lmctf_admin_command, LmctfWeapons};
use crate::q2_mp_ctf::{vlen, vsub, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Carried player row (`LmctfTravel.players`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LmctfCarriedPlayer {
    pub slot: i32,
    pub team: i32,
    pub observer_team: i32,
    pub extra_flags: i32,
}

/// `Q2Lmctf` source-module orchestrator (`runtime.ts`).
pub struct Q2Lmctf {
    pub states: HashMap<ActorId, LmctfPlayerState>,
    pub rules: LmctfRules,
    pub match_: LmctfMatch,
    pub vote: LmctfVote,
    pub flags: LmctfFlags,
    pub runes: LmctfRunes,
    pub weapons: LmctfWeapons,
    /// Travel-carried players (world change) keyed by player slot.
    pub travel_players: Vec<LmctfCarriedPlayer>,
    pub travel_countdown: bool,
    /// Native grapple enabled (hook-item regive).
    pub native_grapple: bool,
    /// Shared grapple selection disabled (hook-item suppression).
    pub grapple_disabled: bool,
}

impl Q2Lmctf {
    pub fn new(rules: LmctfRules) -> Self {
        Self {
            states: HashMap::new(),
            rules,
            match_: LmctfMatch::new(),
            vote: LmctfVote::new(),
            flags: LmctfFlags::new(),
            runes: LmctfRunes::new(),
            weapons: LmctfWeapons::new(),
            travel_players: Vec::new(),
            travel_countdown: false,
            native_grapple: false,
            grapple_disabled: false,
        }
    }

    pub fn think_callbacks() -> Vec<&'static str> {
        let mut out = LmctfFlags::think_callbacks().to_vec();
        out.extend(LmctfRunes::think_callbacks());
        out.extend(LmctfWeapons::think_callbacks());
        out
    }
    pub fn touch_callbacks() -> Vec<&'static str> {
        let mut out = LmctfFlags::touch_callbacks().to_vec();
        out.extend(LmctfRunes::touch_callbacks());
        out.extend(LmctfWeapons::touch_callbacks());
        out
    }

    fn can_score(&self) -> bool {
        self.match_.can_score()
    }
    /// Flags are touchable outside the countdown (`flagsTouchable`).
    pub fn flags_touchable(&self) -> bool {
        self.match_.phase != LmctfPhase::Countdown
    }

    /// `spawn`: classname renormalization + flag/rune routing.
    pub fn spawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let classname = host.entity(actor).map(|s| s.classname).unwrap_or_default();
        let renamed = renormalized(&classname).to_string();
        if renamed != classname {
            host.set_classname(actor, &renamed);
        }
        match renamed.as_str() {
            "info_player_red" | "info_player_blue" | "info_position" => {
                host.set_solid(actor, "none");
                return true;
            }
            _ => {}
        }
        if self.flags.spawn(host, actor) || LmctfRunes::spawn(host, actor) {
            return true;
        }
        if renamed == "item_invulnerability"
            && (self.rules.ctf_flags & 2) == 0
            && host.deathmatch_mode()
        {
            host.remove(actor);
            return true;
        }
        false
    }

    /// `postSpawn`: flags, runes and the travel countdown.
    pub fn post_spawn(&mut self, host: &mut impl Q2MpHost) {
        let rules = self.rules.clone();
        self.flags.post_spawn(host, &rules);
        let red_flag = self.flags.flag(host, 1);
        LmctfRunes::post_spawn(host, &rules, red_flag.as_ref());
        if self.travel_countdown {
            let countdown = rules.countdown_seconds as f64;
            let auto_lock = rules.auto_lock;
            let now = host.now();
            self.match_.start(countdown, now, auto_lock);
        }
    }

    /// `teamTotals`: per-team score sums over admitted states.
    pub fn team_totals(&self, host: &impl Q2MpHost) -> [i32; 2] {
        let pairs: Vec<(i32, i32)> = self
            .states
            .iter()
            .map(|(actor, state)| (state.team, host.player_score(actor)))
            .collect();
        let teams: Vec<i32> = pairs.iter().map(|(team, _)| *team).collect();
        let scores: Vec<i32> = pairs.iter().map(|(_, score)| *score).collect();
        team_totals(&teams, &scores)
    }

    /// `admitted`: travel restore, observer, or balanced join.
    pub fn admitted(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        if self.states.contains_key(actor) {
            return;
        }
        self.states.insert(actor.clone(), LmctfPlayerState::new());
        let slot = host.player_slot(actor);
        if let Some(carried) = self.travel_players.iter().find(|row| row.slot == slot).cloned() {
            if let Some(state) = self.states.get_mut(actor) {
                state.extra_flags = carried.extra_flags;
            }
            if carried.team == 0 {
                let team = carried.observer_team;
                self.observer(host, actor, team);
            } else {
                let team = carried.team;
                self.set_team(host, actor, team);
            }
            return;
        }
        if host.player_spectator(actor) || host.player_requested_spectator(actor) {
            self.observer(host, actor, 0);
            return;
        }
        let (red, blue) = {
            let mut red = 0;
            let mut blue = 0;
            for (id, member) in self.states.iter() {
                let _ = id;
                if member.team == 1 {
                    red += 1;
                } else if member.team == 2 {
                    blue += 1;
                }
            }
            (red, blue)
        };
        let [red_score, blue_score] = self.team_totals(host);
        let team = balanced_team(red, blue, red_score, blue_score);
        self.set_team(host, actor, team);
    }

    /// `playerSpawned`: hook item + combat team.
    pub fn player_spawned(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        // Grapple abort/hook-held is grapple-owned; hook item tracks it.
        host.inventory_configure(actor, "q2:weapon_hook", 0, 1);
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        if self.native_grapple && team != 0 {
            host.inventory_give(actor, "q2:weapon_hook", 1);
        }
        if self.grapple_disabled {
            host.inventory_configure(actor, "q2:weapon_hook", 0, 1);
        }
        let visible_team = if team == 0 || (self.rules.ctf_flags & 128) != 0 {
            None
        } else {
            Some(team_combat_name(team))
        };
        host.set_combat_traits(actor, visible_team, true, false);
    }

    /// `setTeam`: private team assignment + print (used by join/admitted).
    pub fn set_team(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, team: i32) {
        if let Some(state) = self.states.get_mut(actor) {
            state.team = team;
            state.observer_team = 0;
        }
        host.set_spectator(actor, false);
        host.set_noclip(actor, false);
        let visible_team = if (self.rules.ctf_flags & 128) != 0 {
            None
        } else {
            Some(team_combat_name(team))
        };
        host.set_combat_traits(actor, visible_team, true, false);
        let name = lmctf_name(host, actor);
        lmctf_print(host, &format!("{} is now on the {} team.\n", name, if team == 1 { "red" } else { "blue" }), None);
    }

    /// `join`: team switch with lock/flag gates and the death penalty.
    pub fn join(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, team: i32) {
        let current = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        if current == team || host.entity(actor).is_none() {
            return;
        }
        if self.match_.teams_locked {
            lmctf_print(host, "Teams are locked.\n", Some(actor));
            return;
        }
        if (self.rules.ctf_flags & NO_TEAM_SWITCH) != 0 {
            host.centerprint(actor, "Sorry.  Team switching has been turned\n off on this server.\n");
            return;
        }
        let spectator = host.player_spectator(actor);
        if !spectator {
            host.damage(actor, Some(actor), Some(actor), TEAM_CHANGE_DAMAGE as f64, TEAM_CHANGE_MEANS, TEAM_CHANGE_FLAGS);
            let can_score = self.can_score();
            lmctf_score(host, &mut self.states, can_score, actor, TEAM_CHANGE_SCORE, "Team Change", None);
            if let Some(state) = self.states.get_mut(actor) {
                lmctf_stat(can_score, state, "deaths", TEAM_CHANGE_DEATHS);
            }
        }
        self.drop_inventory(host, actor);
        self.set_team(host, actor, team);
        if let Some(state) = self.states.get_mut(actor) {
            state.spawn_state = 0;
        }
        host.spawn_player(actor);
        self.player_spawned(host, actor);
    }

    /// `observer`: park as observer (follow team retained).
    pub fn observer(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, team: i32) {
        self.drop_inventory(host, actor);
        if let Some(state) = self.states.get_mut(actor) {
            state.team = 0;
            state.observer_team = team;
        }
        host.set_spectator(actor, true);
        host.set_noclip(actor, true);
        host.set_combat_traits(actor, None, false, false);
        host.observer(actor);
    }

    fn player_range(host: &impl Q2MpHost, spot_origin: [f64; 3]) -> f64 {
        let mut best = f64::MAX;
        for player in host.players() {
            if let Some(body) = host.entity(&player) {
                best = best.min(vlen(vsub(body.origin, spot_origin)));
            }
        }
        if best == f64::MAX { 0.0 } else { best }
    }

    /// `lmctfTeamSpawn`: farthest team spot from any player.
    fn team_spawn(&self, host: &impl Q2MpHost, actor: &ActorId) -> Option<ActorId> {
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        let classname = if team == 1 { "info_player_red" } else { "info_player_blue" };
        let spots = host.find_classname(classname);
        if spots.is_empty() {
            return None;
        }
        let ranges: Vec<f64> = spots
            .iter()
            .map(|id| host.entity(id).map(|s| Self::player_range(host, s.origin)).unwrap_or(0.0))
            .collect();
        // `farthest_index` uses > 0 distance; a spot colocated with a player
        // holds distance 0 and never seeds the first maximum.
        let index = farthest_index(&ranges).unwrap_or(0);
        spots.get(index).cloned()
    }

    fn deathmatch_spawn(host: &impl Q2MpHost) -> Option<ActorId> {
        let spots = host.find_classname("info_player_deathmatch");
        if spots.is_empty() {
            return None;
        }
        let mut ranked: Vec<(ActorId, f64)> = spots
            .iter()
            .map(|id| (id.clone(), host.entity(id).map(|s| Self::player_range(host, s.origin)).unwrap_or(0.0)))
            .collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        ranked.into_iter().next().map(|(id, _)| id)
    }

    /// `selectSpawn`: team-first, deathmatch-vs-team, flag fallback.
    pub fn select_spawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> Option<([f64; 3], [f64; 3])> {
        let first = self.states.get(actor).map(|s| s.spawn_state) == Some(0);
        if let Some(state) = self.states.get_mut(actor) {
            state.spawn_state = 1;
        }
        let mut spot = if first { self.team_spawn(host, actor) } else { None };
        if spot.is_none() && !host.find_classname("info_player_deathmatch").is_empty() {
            let deathmatch = Self::deathmatch_spawn(host);
            let team = self.team_spawn(host, actor);
            spot = match (deathmatch, team) {
                (Some(death), Some(team_spot)) => {
                    let death_range = host.entity(&death).map(|s| Self::player_range(host, s.origin)).unwrap_or(0.0);
                    let team_range = host.entity(&team_spot).map(|s| Self::player_range(host, s.origin)).unwrap_or(0.0);
                    if better_spot(death_range, team_range) { Some(death) } else { Some(team_spot) }
                }
                (Some(death), None) => Some(death),
                (None, Some(team_spot)) => Some(team_spot),
                (None, None) => None,
            };
        }
        if spot.is_none() {
            spot = host.find_classname("info_flag_red").into_iter().next()
                .or_else(|| host.find_classname("info_flag_blue").into_iter().next());
        }
        if spot.is_none() {
            spot = Self::deathmatch_spawn(host);
        }
        spot.and_then(|id| host.entity(&id)).map(|body| (lmctf_z_lift(body.origin), body.angles))
    }

    /// `score`: shared score add + flag frag bonuses.
    pub fn score(
        &mut self,
        host: &mut impl Q2MpHost,
        victim: &ActorId,
        attacker: Option<&ActorId>,
        change: i32,
        recipient: &ActorId,
    ) {
        let can_score = self.can_score();
        let name = if change > 0 { "Kill" } else { "Suicide" };
        lmctf_score(host, &mut self.states, can_score, recipient, change, name, Some(victim));
        if let Some(attacker) = attacker {
            self.flags.frag(host, &mut self.states, can_score, victim, attacker);
        }
    }

    /// `dropInventory`: flag + rune drops (grapple abort is grapple-owned).
    pub fn drop_inventory(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let can_score = self.can_score();
        self.flags.drop(host, &mut self.states, can_score, actor);
        LmctfRunes::drop(host, &mut self.states, actor);
    }

    /// `playerDeath`: death stat + drops.
    pub fn player_death(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let can_score = self.can_score();
        if let Some(state) = self.states.get_mut(actor) {
            lmctf_stat(can_score, state, "deaths", 1);
        }
        self.drop_inventory(host, actor);
    }

    /// `disconnect`: drops + state removal.
    pub fn disconnect(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        self.drop_inventory(host, actor);
        self.states.remove(actor);
    }

    /// `canMove` (pause gate) / `gravityScale` (grapple-owned: neutral here).
    pub fn can_move(&self, actor: &ActorId) -> bool {
        !self.match_.paused || ((self.states.get(actor).map(|s| s.extra_flags).unwrap_or(0) & 2) != 0)
    }
    pub fn gravity_scale(&self) -> i32 {
        1
    }

    /// `playerFrame`: match/vote clocks + rune regen (grapple fire is
    /// grapple-owned and skipped here).
    pub fn player_frame(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let (red, blue, max_score) = {
            let mut red = 0i64;
            let mut blue = 0i64;
            let mut best = 0i64;
            for state in self.states.values() {
                let score = lmctf_stat_get(state, "score") as i64;
                if state.team == 1 {
                    red += score;
                } else if state.team == 2 {
                    blue += score;
                }
                best = best.max(score);
            }
            (red, blue, best)
        };
        let outcome = self.match_.frame(
            host.now(),
            red,
            blue,
            max_score,
            self.rules.frag_limit as i64,
            self.rules.time_limit_minutes as f64,
        );
        for line in &outcome.messages {
            lmctf_print(host, line, None);
        }
        if outcome.reset_players {
            for player in host.players() {
                if host.player_spectator(&player) || host.entity(&player).is_none() {
                    continue;
                }
                let victim = player.clone();
                host.damage(&victim, Some(&victim), Some(&victim), TEAM_CHANGE_DAMAGE as f64, TEAM_CHANGE_MEANS, TEAM_CHANGE_FLAGS);
                if let Some(state) = self.states.get_mut(&player) {
                    state.statistics.clear();
                    state.spawn_state = 0;
                }
                host.set_score(&player, 0);
            }
        }
        self.vote.frame_host(host, &self.states);
        LmctfRunes::player_frame(host, &mut self.states, actor);
    }

    /// `scoreboard`: connected rows + compact layout.
    pub fn scoreboard(&self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let mut rows: Vec<LmctfScoreRow> = self
            .states
            .iter()
            .filter_map(|(id, state)| {
                if !host.player_connected(id) {
                    return None;
                }
                Some(LmctfScoreRow {
                    slot: host.player_slot(id),
                    name: host.player_name(id),
                    team: state.team,
                    score: lmctf_stat_get(state, "score"),
                    ping: (host.player_ping(id)).min(999),
                })
            })
            .collect();
        rows.sort_by(|a, b| b.score.cmp(&a.score));
        let layout = scoreboard_layout(&rows);
        let mapped: Vec<crate::q2_mp_ctf::MpScoreRow> = rows
            .into_iter()
            .map(|row| crate::q2_mp_ctf::MpScoreRow {
                slot: row.slot,
                name: row.name,
                score: row.score,
                ping: row.ping,
                carried: None,
            })
            .collect();
        host.emit_scoreboard_lmctf(actor, &mapped, &layout);
    }

    /// `menu` (`lmctfMenu` presentation).
    pub fn menu(&self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let entries: Vec<(String, Option<String>)> = lmctf_menu(self.rules.ctf_flags)
            .into_iter()
            .map(|entry| (entry.label, entry.command))
            .collect();
        host.emit_menu_lmctf(actor, "LMCTF Menu", &entries);
    }

    /// `send` command dispatcher (`command` in `runtime.ts`).
    pub fn command(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, name: &str, args: &[&str]) -> bool {
        let name = name.to_lowercase();
        let issuer = host.player_name(actor);
        let mut extra = self.states.get(actor).map(|s| s.extra_flags).unwrap_or(0);
        let outcome = lmctf_admin_command(
            &self.rules,
            &mut self.match_,
            &mut extra,
            &name,
            args,
            host.now(),
            &issuer,
        );
        if let Some(state) = self.states.get_mut(actor) {
            state.extra_flags = extra;
        }
        if outcome.handled {
            if let Some(text) = outcome.actor_print.as_deref() {
                lmctf_print(host, text, Some(actor));
            }
            if let Some(text) = outcome.broadcast_print.as_deref() {
                lmctf_print(host, text, None);
            }
            return true;
        }
        let paused = self.match_.paused;
        let extra_flags = self.states.get(actor).map(|s| s.extra_flags).unwrap_or(0);
        if pause_blocks(paused, extra_flags, &name) {
            return true;
        }
        match name.as_str() {
            "ctfmenu" => self.menu(host, actor),
            "voteyes" => self.vote.ballot_host(host, &mut self.states, actor, true),
            "voteno" => self.vote.ballot_host(host, &mut self.states, actor, false),
            "lmctf-vote" => {
                if args.first() == Some(&"skip") {
                    self.vote.start_host(host, &mut self.states, actor);
                } else {
                    self.vote.menu_host(host, &self.states, actor);
                }
            }
            "score" => self.scoreboard(host, actor),
            "hook" | "+hook" | "unhook" | "-hook" => {
                // Grapple command is grapple-owned; handled upstream.
            }
            "team" => {
                let choice = args.first().map(|s| s.to_lowercase()).unwrap_or_default();
                if choice == "red" || choice == "blue" {
                    let team = if choice == "red" { 1 } else { 2 };
                    self.join(host, actor, team);
                } else {
                    let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
                    lmctf_print(host, &team_report(team), Some(actor));
                }
            }
            "observe" | "observe_red" | "observe_blue" => {
                let team = observe_team(&name).unwrap_or(0);
                self.observer(host, actor, team);
            }
            "drop" | "use" => {
                let requested = args.join(" ").to_lowercase();
                match drop_item(&requested) {
                    DropItem::Flag => {
                        let can_score = self.can_score();
                        self.flags.drop(host, &mut self.states, can_score, actor);
                    }
                    DropItem::Rune => {
                        LmctfRunes::drop(host, &mut self.states, actor);
                    }
                    DropItem::Unknown => return false,
                }
            }
            _ => return false,
        }
        true
    }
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
