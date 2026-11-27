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
    "misc_ctf_banner",
    "misc_ctf_small_banner",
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

/// `drop`/`use` item parse (`lmctf60/g_cmds.c:653-658,712-743`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropItem {
    Flag,
    Rune,
    Ammo,
    Hook,
    Unknown,
}

/// `drop`/`use` item routing: accepts `"artifact"` and `"tech"` as rune drop aliases,
/// `"ammo"` for current weapon ammo drop, and `"hook"`/`"grapple"` for grapple use alias.
pub fn drop_item(args: &str) -> DropItem {
    let lower = args.trim().to_lowercase();
    if lower == "flag" || lower == "enemy flag" {
        DropItem::Flag
    } else if lower == "rune"
        || lower == "artifact"
        || lower == "tech"
        || lower.ends_with(" artifact")
    {
        DropItem::Rune
    } else if lower == "ammo" {
        DropItem::Ammo
    } else if lower == "hook" || lower == "grapple" || lower == "grappling hook" {
        DropItem::Hook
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

use crate::q2_callbacks::CallbackFamily;
use crate::q2_ctf_runtime::{banner_frame, banner_model, banner_skin, BANNER_INTERVAL};
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_lmctf_flags::{lmctf_name, lmctf_print, lmctf_score, LmctfFlags};
use crate::q2_lmctf_grapple::{HookTouchContact, LmctfGrappleEquipment};
use crate::q2_lmctf_match::{
    compute_lmctf_mvps, LmctfMatch, LmctfMvpCandidate, MatchPhase as LmctfPhase,
};
use crate::q2_lmctf_presentation::{lmctf_menu, scoreboard_layout, LmctfScoreRow};
use crate::q2_lmctf_runes::LmctfRunes;
use crate::q2_lmctf_spawns::{better_spot, farthest_index, spawn_origin as lmctf_z_lift};
use crate::q2_lmctf_types::{
    lmctf_quad_respawn_seconds, lmctf_stat, lmctf_stat_get, lmctf_weapon_disabled,
    select_random_map_by_player_count, LmctfPlayerState, LmctfRules, LmctfSkinAllowlist,
    CTF_RANDOM_MAPS, CTF_TEAM_RESET,
};
use crate::q2_lmctf_vote::LmctfVote;
use crate::q2_lmctf_weapons::{lmctf_admin_command, lmctf_quadtime_command, LmctfWeapons};
use crate::q2_mp_ctf::{vlen, vsub, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Carried-flag 6-unit trailing offset (`lmctf60/p_client.c`: `origin - normalize(forward) * 6`).
pub fn carried_flag_trailing_origin(origin: [f64; 3], angles: [f64; 3]) -> [f64; 3] {
    let fwd = crate::q2_entities::movedir(angles);
    let len = (fwd[0] * fwd[0] + fwd[1] * fwd[1] + fwd[2] * fwd[2]).sqrt();
    if len == 0.0 {
        origin
    } else {
        [
            origin[0] - (fwd[0] / len) * 6.0,
            origin[1] - (fwd[1] / len) * 6.0,
            origin[2] - (fwd[2] / len) * 6.0,
        ]
    }
}

/// LMCTF `ClientSetSkin` (`skinset` 0..=3 -> `rb`/`lm`/`cr`/`w`, `lmctf60/p_client.c:1164-1172`).
pub fn lmctf_team_skin(
    skin_set: i32,
    team: i32,
    model_prefix: &str,
    requested: &str,
    allowlist: &LmctfSkinAllowlist,
) -> String {
    if !requested.is_empty() && allowlist.allowed(team, requested) {
        return requested.to_string();
    }
    if let Some(fb) = allowlist.fallback(team) {
        return fb.to_string();
    }
    let prefix = match skin_set {
        1 => "lm",
        2 => "cr",
        3 => "w",
        _ => "rb",
    };
    let color = if team == 1 { "red" } else { "blue" };
    let model = if model_prefix.is_empty() {
        "male"
    } else {
        model_prefix
    };
    format!("{model}/ctf_{prefix}_{color}")
}

/// LMCTF `want_funky_gravity` (`lmctf60/p_client.c`: `-800` when `origin[2] > 0`, else `+800`).
pub fn lmctf_funky_gravity(origin_z: f64) -> f64 {
    if origin_z > 0.0 {
        -800.0
    } else {
        800.0
    }
}

/// GibStats Standard Logging MOD label (`lmctf60/gslog.c:27-289`).
pub fn stdlog_mod_label(means_of_death: i32, weapon_pickup_name: Option<&str>) -> String {
    match means_of_death {
        22 => "Fell".to_string(),
        20 => "Crushed".to_string(),
        17 => "Drowned".to_string(),
        18 => "Melted".to_string(),
        19 => "Lava".to_string(),
        25 | 26 => "Explosion".to_string(),
        30 => "Lasered".to_string(),
        33 => "Blasted".to_string(),
        21 => "Telefrag".to_string(),
        _ => weapon_pickup_name.unwrap_or("Unknown").to_string(),
    }
}

/// GibStats Standard Logging (`lmctf60/gslog.c`) in-memory log writer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfStdLog {
    pub enabled: bool,
    pub log_name: String,
    pub records: Vec<String>,
}

impl LmctfStdLog {
    pub fn log_version(&mut self, patch: &str, dmflags: i32) {
        if !self.enabled {
            return;
        }
        self.records.push("\t\tStdLog\t1.22".to_string());
        self.records.push(format!("\t\tPatchName\t{patch}"));
        self.records.push(format!("\t\tDMFlags\t{dmflags}"));
    }

    pub fn game_start(&mut self, map: &str, now: f64) {
        if !self.enabled {
            return;
        }
        self.records.push(format!("\t\tMap\t{map}"));
        self.records.push(format!("\t\tGameStart\t\t\t{now:.1}"));
    }

    pub fn game_end(&mut self, now: f64) {
        if !self.enabled {
            return;
        }
        self.records.push(format!("\t\tGameEnd\t\t\t{now:.1}"));
    }

    pub fn player_entered(&mut self, name: &str, team: i32, now: f64) {
        if !self.enabled {
            return;
        }
        let team_label = match team {
            1 => "Red",
            2 => "Blue",
            _ => "Observer",
        };
        self.records
            .push(format!("\t\tPlayerConnect\t{name}\t{team_label}\t{now:.1}"));
    }

    pub fn player_disconnect(&mut self, name: &str, now: f64) {
        if !self.enabled {
            return;
        }
        self.records
            .push(format!("\t\tPlayerLeft\t{name}\t\t{now:.1}"));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn write_death(
        &mut self,
        attacker: Option<&str>,
        victim: &str,
        means_of_death: i32,
        weapon_pickup_name: Option<&str>,
        score_delta: i32,
        now: f64,
        ping: i32,
    ) {
        if !self.enabled {
            return;
        }
        let label = stdlog_mod_label(means_of_death, weapon_pickup_name);
        match attacker {
            Some(att) if att != victim => {
                self.records.push(format!(
                    "{att}\t{victim}\tKill\t{label}\t{score_delta}\t{now:.1}\t{ping}"
                ));
            }
            _ => {
                self.records.push(format!(
                    "\t{victim}\tSuicide\t{label}\t{score_delta}\t{now:.1}\t{ping}"
                ));
            }
        }
    }
}

/// Persisted dropped-player record for reconnect stat/team restoration (`p_stats.c`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LmctfDroppedRecord {
    pub team: i32,
    pub score: i32,
    pub statistics: HashMap<String, i32>,
}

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
    /// Owned LMCTF grapple equipment (`lmctf:Grapple_Bolt_Think`, `hook_touch`, `hook_die`).
    pub grapple: LmctfGrappleEquipment,
    /// Parsed `skins.txt` `[red]`/`[blue]` allowlist (`g_skins.c`).
    pub skin_allowlist: LmctfSkinAllowlist,
    /// GibStats StdLog writer (`gslog.c`).
    pub stdlog: LmctfStdLog,
    /// Dropped player score/team/stats keyed by netname for reconnect restoration (`p_stats.c`).
    pub dropped_players: HashMap<String, LmctfDroppedRecord>,
    /// 20-frame ping samples per player for `playerstats`/`statsall`/`PingAlert`.
    pub ping_samples: HashMap<ActorId, Vec<i32>>,
    /// Join MOTD expiration clock per player (`ClientShowMOD`, 6s).
    pub motd_until: HashMap<ActorId, f64>,
    /// Crosshair ID popup expiration clock per player (`ClientShowID`, 1s).
    pub id_until: HashMap<ActorId, f64>,
    /// `want_funky_gravity` map flag (`z > 0 -> -800`, else `+800`).
    pub want_funky_gravity: bool,
    /// Frame counter for 20-frame ping sampling.
    pub frame_counter: i64,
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
            grapple: LmctfGrappleEquipment::new(),
            skin_allowlist: LmctfSkinAllowlist::default(),
            stdlog: LmctfStdLog::default(),
            dropped_players: HashMap::new(),
            ping_samples: HashMap::new(),
            motd_until: HashMap::new(),
            id_until: HashMap::new(),
            want_funky_gravity: false,
            frame_counter: 0,
            travel_players: Vec::new(),
            travel_countdown: false,
            native_grapple: false,
            grapple_disabled: false,
        }
    }

    /// Select the next map honoring `CTF_RANDOM_MAPS (4096)` (`getRandomMapByPlayerCount`).
    pub fn select_next_map(&self, host: &mut impl Q2MpHost) -> Option<String> {
        if self.rules.map_list.is_empty() {
            return None;
        }
        if (self.rules.ctf_flags & CTF_RANDOM_MAPS) != 0 {
            let count = host.players().len() as i32;
            let r = host.random();
            select_random_map_by_player_count(&self.rules.map_list, count, r)
        } else {
            self.rules
                .map_list
                .first()
                .and_then(|s| s.split_whitespace().next())
                .map(ToString::to_string)
        }
    }

    /// Honor `CTF_TEAM_RESET (4)` on map transitions (resetting active players' teams while
    /// preserving observers, `p_client.c:2077-2086`).
    pub fn apply_team_reset_on_transition(&mut self) {
        if (self.rules.ctf_flags & CTF_TEAM_RESET) == 0 {
            return;
        }
        for carried in &mut self.travel_players {
            if carried.team != 0 {
                carried.team = 0;
            }
        }
        for state in self.states.values_mut() {
            if state.team != 0 {
                state.team = 0;
            }
        }
    }

    /// Compute `item_quad` DM respawn delay (`rules.quad_seconds` or `50..=80` under `CTF_RANDOM_QUAD`).
    pub fn quad_respawn_seconds(&self, host: &mut impl Q2MpHost) -> i32 {
        let r = (host.random() * 31.0).floor() as u32;
        lmctf_quad_respawn_seconds(&self.rules, r)
    }

    /// Format `playerstats` / `statsall` report with average ping (`p_stats.c`).
    pub fn format_player_stats(&self, host: &impl Q2MpHost, actor: &ActorId) -> String {
        let name = host.player_name(actor);
        let state = self.states.get(actor);
        let frags = state.map(|s| lmctf_stat_get(s, "frags")).unwrap_or(0);
        let deaths = state.map(|s| lmctf_stat_get(s, "deaths")).unwrap_or(0);
        let score = state.map(|s| lmctf_stat_get(s, "score")).unwrap_or(0);
        let avg_ping = self
            .ping_samples
            .get(actor)
            .filter(|v| !v.is_empty())
            .map(|v| v.iter().sum::<i32>() / v.len() as i32)
            .unwrap_or_else(|| host.player_ping(actor));
        format!("{name}: Score {score} Frags {frags} Deaths {deaths} AvgPing {avg_ping}\n")
    }

    pub fn think_callbacks() -> Vec<&'static str> {
        let mut out = LmctfFlags::think_callbacks().to_vec();
        out.extend(LmctfRunes::think_callbacks());
        out.push("lmctf:Grapple_Bolt_Think");
        out.extend(LmctfWeapons::think_callbacks());
        out
    }
    pub fn touch_callbacks() -> Vec<&'static str> {
        let mut out = LmctfFlags::touch_callbacks().to_vec();
        out.extend(LmctfRunes::touch_callbacks());
        out.push("lmctf:hook_touch");
        out.extend(LmctfWeapons::touch_callbacks());
        out
    }
    /// Die names (`callbacks.die`): the grapple hook death, executed by
    /// the grapple layer (`Q2Ctf::die_callbacks` mirror).
    pub fn die_callbacks() -> [&'static str; 1] {
        ["lmctf:hook_die"]
    }

    fn can_score(&self) -> bool {
        self.match_.can_score()
    }
    /// Flags are touchable outside the countdown (`flagsTouchable`).
    pub fn flags_touchable(&self) -> bool {
        self.match_.phase != LmctfPhase::Countdown
    }

    /// `spawn`: classname renormalization + disabled weapons + banners + flag/rune routing.
    pub fn spawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let classname = host.entity(actor).map(|s| s.classname).unwrap_or_default();
        let renamed = renormalized(&classname).to_string();
        if renamed != classname {
            host.set_classname(actor, &renamed);
        }
        // `lmctf60/g_items.c:1267-1321`: inhibit weapons whose bit is set in `disabled_weps`.
        if host.deathmatch_mode() && lmctf_weapon_disabled(&renamed, self.rules.disabled_weapons) {
            host.remove(actor);
            return true;
        }
        match renamed.as_str() {
            "info_player_red" | "info_player_blue" => {
                host.set_solid(actor, "none");
                // `lmctf60/p_client.c:194-224`: auto-rotate `angles[1]` toward team flag when `angles[1] == 0`.
                if let Some(spot) = host.entity(actor) {
                    if spot.angles[1] == 0.0 {
                        let flag_class = if renamed == "info_player_red" {
                            "info_flag_red"
                        } else {
                            "info_flag_blue"
                        };
                        if let Some(flag_id) = host.find_classname(flag_class).into_iter().next() {
                            if let Some(flag_ent) = host.entity(&flag_id) {
                                let dx = flag_ent.origin[0] - spot.origin[0];
                                let dy = flag_ent.origin[1] - spot.origin[1];
                                if dx != 0.0 || dy != 0.0 {
                                    let yaw = dy.atan2(dx).to_degrees();
                                    host.set_angles(actor, [spot.angles[0], yaw, spot.angles[2]]);
                                }
                            }
                        }
                    }
                }
                return true;
            }
            "info_position" => {
                host.set_solid(actor, "none");
                return true;
            }
            "misc_ctf_banner" | "misc_ctf_small_banner" => {
                if let Some(snapshot) = host.entity(actor) {
                    let model = banner_model(&renamed).unwrap_or("");
                    let random_frame = host.random();
                    host.set_model(actor, model);
                    host.set_entity_skin(actor, banner_skin(snapshot.spawnflags));
                    host.set_frame(actor, (random_frame * 16.0).floor() as i32);
                    host.set_solid(actor, "none");
                    host.set_motion(actor, "stationary");
                    host.show(actor);
                    host.schedule(actor, BANNER_INTERVAL, "misc_ctf_banner_think");
                }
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

    /// `postSpawn`: flags, runes, team-reset, StdLog game start, and travel countdown.
    pub fn post_spawn(&mut self, host: &mut impl Q2MpHost) {
        self.apply_team_reset_on_transition();
        let rules = self.rules.clone();
        self.flags.post_spawn(host, &rules);
        let red_flag = self.flags.flag(host, 1);
        LmctfRunes::post_spawn(host, &rules, red_flag.as_ref());
        self.stdlog
            .log_version("LMCTF 6.0", host.deathmatch_flags());
        self.stdlog.game_start("lmctf", host.now());
        if self.travel_countdown {
            let countdown = rules.countdown_seconds as f64;
            let auto_lock = rules.auto_lock;
            let now = host.now();
            self.match_.start(countdown, now, auto_lock);
        }
    }

    /// Think dispatch (`callbacks.think`): flag/rune/weapon/grapple/banner thinks by name.
    pub fn think(&mut self, host: &mut impl Q2MpHost, name: &str, actor: &ActorId) -> bool {
        match name {
            "lmctf:ctf_flagwave" => self.flags.wave(host, &self.states, actor),
            "lmctf:Drop_Flag_Think" => LmctfFlags::dropped_think(host, actor),
            "lmctf:Rune_Think" => {
                let red_flag = self.flags.flag(host, 1);
                self.runes.think(host, actor, red_flag.as_ref());
            }
            "lmctf:Drop_Rune_Think" => LmctfRunes::dropped_think(host, actor),
            "lmctf:plasma_free" => LmctfWeapons::free(host, actor),
            "lmctf:Grapple_Bolt_Think" => self.grapple.bolt_think(host, actor),
            "misc_ctf_banner_think" => {
                if let Some(snapshot) = host.entity(actor) {
                    host.set_frame(actor, banner_frame(snapshot.frame as i64) as i32);
                }
                host.show(actor);
                host.schedule(actor, BANNER_INTERVAL, "misc_ctf_banner_think");
            }
            _ => return false,
        }
        true
    }

    /// Touch dispatch (`callbacks.touch`): flag/rune/hook/plasma touches by name.
    pub fn touch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
        other: &ActorId,
    ) -> bool {
        match name {
            "lmctf:ctf_flagtouch" => {
                let rules = self.rules.clone();
                let touchable = self.flags_touchable();
                let can_score = self.can_score();
                self.flags.touch(
                    host,
                    &mut self.states,
                    &rules,
                    touchable,
                    can_score,
                    actor,
                    other,
                    false,
                );
            }
            "lmctf:Flag_DropTouch" => {
                let rules = self.rules.clone();
                let touchable = self.flags_touchable();
                let can_score = self.can_score();
                self.flags.touch(
                    host,
                    &mut self.states,
                    &rules,
                    touchable,
                    can_score,
                    actor,
                    other,
                    true,
                );
            }
            "lmctf:Rune_Touch" => {
                LmctfRunes::touch(host, &mut self.states, actor, other, false);
            }
            "lmctf:Rune_DropTouch" => {
                LmctfRunes::touch(host, &mut self.states, actor, other, true);
            }
            "lmctf:hook_touch" => {
                let raw = host.touch_contact(actor, other);
                let contact = HookTouchContact {
                    crush_surface: (raw.surface_flags & 4) != 0,
                    can_attach: true,
                    can_damage: (self.rules.ctf_flags & 64) == 0 || !host.is_player(other),
                    player_hit: host.is_player(other),
                    normal: raw.normal_or_zero(),
                    grounded: false,
                };
                self.grapple.hook_touch(host, actor, other, &contact);
            }
            "lmctf:plasma_reflect_touch" | "lmctf:plasma_spread_touch" => {
                let reflect = name == "lmctf:plasma_reflect_touch";
                let raw = host.touch_contact(actor, other);
                self.weapons.impact(
                    host,
                    actor,
                    raw.other.as_ref().or(Some(other)),
                    raw.surface_flags,
                    raw.normal_or_zero(),
                    reflect,
                );
            }
            _ => return false,
        }
        true
    }

    /// Die dispatch (`callbacks.die`): routes `lmctf:hook_die` to grapple hook death.
    pub fn die_dispatch(&mut self, host: &mut impl Q2MpHost, name: &str, actor: &ActorId) -> bool {
        if name == "lmctf:hook_die" {
            self.grapple.hook_die(host, actor, false);
            return true;
        }
        false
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
        if let Some(carried) = self
            .travel_players
            .iter()
            .find(|row| row.slot == slot)
            .cloned()
        {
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
        lmctf_print(
            host,
            &format!(
                "{} is now on the {} team.\n",
                name,
                if team == 1 { "red" } else { "blue" }
            ),
            None,
        );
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
            host.centerprint(
                actor,
                "Sorry.  Team switching has been turned\n off on this server.\n",
            );
            return;
        }
        let spectator = host.player_spectator(actor);
        if !spectator {
            host.damage(
                actor,
                Some(actor),
                Some(actor),
                TEAM_CHANGE_DAMAGE as f64,
                TEAM_CHANGE_MEANS,
                TEAM_CHANGE_FLAGS,
            );
            let can_score = self.can_score();
            lmctf_score(
                host,
                &mut self.states,
                can_score,
                actor,
                TEAM_CHANGE_SCORE,
                "Team Change",
                None,
            );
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
        if best == f64::MAX {
            0.0
        } else {
            best
        }
    }

    /// `lmctfTeamSpawn`: farthest team spot from any player.
    fn team_spawn(&self, host: &impl Q2MpHost, actor: &ActorId) -> Option<ActorId> {
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        let classname = if team == 1 {
            "info_player_red"
        } else {
            "info_player_blue"
        };
        let spots = host.find_classname(classname);
        if spots.is_empty() {
            return None;
        }
        let ranges: Vec<f64> = spots
            .iter()
            .map(|id| {
                host.entity(id)
                    .map(|s| Self::player_range(host, s.origin))
                    .unwrap_or(0.0)
            })
            .collect();
        // `farthest_index` uses > 0 distance; a spot colocated with a player
        // holds distance 0 and never seeds the first maximum.
        let index = farthest_index(&ranges).unwrap_or(0);
        spots.get(index).cloned()
    }

    fn deathmatch_spawn(host: &mut impl Q2MpHost) -> Option<ActorId> {
        let spots = host.find_classname("info_player_deathmatch");
        if spots.is_empty() {
            return None;
        }
        let mut ranked: Vec<(ActorId, f64)> = spots
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    host.entity(id)
                        .map(|s| Self::player_range(host, s.origin))
                        .unwrap_or(0.0),
                )
            })
            .collect();
        if (host.deathmatch_flags() & 512) != 0 {
            ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            ranked.into_iter().next().map(|(id, _)| id)
        } else {
            // `SelectRandomDeathmatchSpawnPoint`: random excluding the 2 closest spots.
            ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            let mut candidates = spots.clone();
            if spots.len() > 2 && ranked.len() >= 2 {
                candidates.retain(|id| *id != ranked[0].0 && *id != ranked[1].0);
            }
            let idx = (host.random() * candidates.len() as f64).floor() as usize;
            candidates.get(idx).cloned()
        }
    }

    /// `selectSpawn` (`lmctf60/p_client.c:1497-1553`):
    /// team spawn on entry -> any/deathmatch -> coop -> `info_flag_red` -> `info_flag_blue` -> `info_player_start`.
    pub fn select_spawn(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &ActorId,
    ) -> Option<([f64; 3], [f64; 3])> {
        let first = self.states.get(actor).map(|s| s.spawn_state) == Some(0);
        if let Some(state) = self.states.get_mut(actor) {
            state.spawn_state = 1;
        }
        let mut spot = if first {
            self.team_spawn(host, actor)
        } else {
            None
        };
        if spot.is_none() && !host.find_classname("info_player_deathmatch").is_empty() {
            let deathmatch = Self::deathmatch_spawn(host);
            let team = self.team_spawn(host, actor);
            spot = match (deathmatch, team) {
                (Some(death), Some(team_spot)) => {
                    let death_range = host
                        .entity(&death)
                        .map(|s| Self::player_range(host, s.origin))
                        .unwrap_or(0.0);
                    let team_range = host
                        .entity(&team_spot)
                        .map(|s| Self::player_range(host, s.origin))
                        .unwrap_or(0.0);
                    if better_spot(death_range, team_range) {
                        Some(death)
                    } else {
                        Some(team_spot)
                    }
                }
                (Some(death), None) => Some(death),
                (None, Some(team_spot)) => Some(team_spot),
                (None, None) => None,
            };
        }
        if spot.is_none() {
            spot = Self::deathmatch_spawn(host);
        }
        if spot.is_none() {
            spot = host.find_classname("info_player_coop").into_iter().next();
        }
        if spot.is_none() {
            spot = host
                .find_classname("info_flag_red")
                .into_iter()
                .next()
                .or_else(|| host.find_classname("info_flag_blue").into_iter().next())
                .or_else(|| host.find_classname("info_player_start").into_iter().next());
        }
        spot.and_then(|id| host.entity(&id))
            .map(|body| (lmctf_z_lift(body.origin), body.angles))
    }

    /// `score`: shared score add + `frags`/`deaths` stats (`p_client.c:483,625,641`)
    /// + Railgun Match friendly-kill penalty + flag frag bonuses + GibStats StdLog.
    pub fn score(
        &mut self,
        host: &mut impl Q2MpHost,
        victim: &ActorId,
        attacker: Option<&ActorId>,
        change: i32,
        recipient: &ActorId,
    ) {
        let can_score = self.can_score();
        let railgun_inplay = self.match_.phase == LmctfPhase::RailgunInPlay;
        let friendly_kill = attacker.is_some_and(|att| {
            att != victim
                && self.states.get(att).map(|s| s.team).unwrap_or(0) != 0
                && self.states.get(att).map(|s| s.team) == self.states.get(victim).map(|s| s.team)
        });
        let effective_change = if railgun_inplay && friendly_kill {
            -1
        } else {
            change
        };
        let name = if effective_change > 0 {
            "Kill"
        } else {
            "Suicide"
        };
        lmctf_score(
            host,
            &mut self.states,
            can_score,
            recipient,
            effective_change,
            name,
            Some(victim),
        );
        if let Some(state) = self.states.get_mut(recipient) {
            if effective_change > 0 {
                lmctf_stat(can_score, state, "frags", 1);
            } else {
                lmctf_stat(can_score, state, "deaths", 1);
            }
        }
        if railgun_inplay {
            // Killed players respawn as noclip/non-solid observers with health = 0 (`p_client.c:1623-1631`).
            host.set_spectator(victim, true);
            host.set_noclip(victim, true);
            host.set_solid(victim, "none");
            host.set_health(victim, 0);
        }
        let attacker_name = attacker.map(|a| host.player_name(a));
        let victim_name = host.player_name(victim);
        self.stdlog.write_death(
            attacker_name.as_deref(),
            &victim_name,
            0,
            attacker.and_then(|a| host.selected_weapon(a)).as_deref(),
            effective_change,
            host.now(),
            host.player_ping(recipient),
        );
        if let Some(attacker) = attacker {
            self.flags
                .frag(host, &mut self.states, can_score, victim, attacker);
        }
    }

    /// `dropInventory`: flag + rune drops.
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

    /// `disconnect`: persist dropped player stats/team for reconnect restoration (`p_stats.c`),
    /// log StdLog disconnect, drop inventory, and clean up state.
    pub fn disconnect(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let name = host.player_name(actor);
        if let Some(state) = self.states.get(actor) {
            self.dropped_players.insert(
                name.clone(),
                LmctfDroppedRecord {
                    team: state.team,
                    score: host.player_score(actor),
                    statistics: state.statistics.clone(),
                },
            );
        }
        self.stdlog.player_disconnect(&name, host.now());
        self.drop_inventory(host, actor);
        self.ping_samples.remove(actor);
        self.motd_until.remove(actor);
        self.id_until.remove(actor);
        self.states.remove(actor);
    }

    /// Restore a reconnecting player's team/score/statistics if present (`stats_find_dropped_player`).
    pub fn restore_dropped_player(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let name = host.player_name(actor);
        let Some(rec) = self.dropped_players.remove(&name) else {
            return false;
        };
        if let Some(state) = self.states.get_mut(actor) {
            state.team = rec.team;
            state.statistics = rec.statistics;
        }
        host.set_score(actor, rec.score);
        self.stdlog.player_entered(&name, rec.team, host.now());
        self.motd_until.insert(actor.clone(), host.now() + 6.0);
        true
    }

    /// `canMove` (pause gate) / `gravityScale` (grapple-owned: neutral here).
    pub fn can_move(&self, actor: &ActorId) -> bool {
        !self.match_.paused
            || ((self.states.get(actor).map(|s| s.extra_flags).unwrap_or(0) & 2) != 0)
    }
    pub fn gravity_scale(&self) -> i32 {
        1
    }

    /// `playerFrame`: match/vote clocks, countdown/victory audio, MVPs, Railgun Shootout,
    /// funky gravity, 20-frame ping sampling, and rune regen.
    pub fn player_frame(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        self.frame_counter += 1;
        if self.frame_counter % 20 == 0 {
            let ping = host.player_ping(actor);
            let samples = self.ping_samples.entry(actor.clone()).or_default();
            samples.push(ping);
            if samples.len() > 64 {
                samples.remove(0);
            }
        }
        if self.want_funky_gravity {
            if let Some(body) = host.entity(actor) {
                host.set_gravity(actor, lmctf_funky_gravity(body.origin[2]));
            }
        }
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
        for snd in &outcome.sounds {
            host.entity_sound(actor, snd, 5, 1.0, 0);
        }
        if outcome.announce_mvp {
            let candidates: Vec<LmctfMvpCandidate> = self
                .states
                .iter()
                .map(|(id, st)| LmctfMvpCandidate {
                    name: host.player_name(id),
                    team: st.team,
                    captures: lmctf_stat_get(st, "captures"),
                    assists: lmctf_stat_get(st, "assists"),
                    returns: lmctf_stat_get(st, "returns"),
                    offense_carrier: lmctf_stat_get(st, "offense-carrier"),
                    defense_flag: lmctf_stat_get(st, "defense-flag"),
                    defense_carrier: lmctf_stat_get(st, "defense-carrier"),
                    defense_base: lmctf_stat_get(st, "defense-base"),
                })
                .collect();
            let awards = compute_lmctf_mvps(&candidates);
            if let Some((name, score)) = awards.defense_mvp {
                lmctf_print(host, &format!("Defense MVP: {name} ({score} pts)\n"), None);
            }
            if let Some((name, score)) = awards.offense_mvp {
                lmctf_print(host, &format!("Offense MVP: {name} ({score} pts)\n"), None);
            }
            self.stdlog.game_end(host.now());
        }
        if outcome.reset_players {
            for player in host.players() {
                if host.player_spectator(&player) || host.entity(&player).is_none() {
                    continue;
                }
                let victim = player.clone();
                if outcome.railgun_equip_players {
                    host.set_health(&player, 100);
                    host.inventory_configure(&player, "q2:weapon_railgun", 0, 1);
                    host.inventory_give(&player, "q2:weapon_railgun", 1);
                    host.inventory_configure(&player, "q2:ammo_slugs", 0, 1000);
                    host.inventory_give(&player, "q2:ammo_slugs", 1000);
                } else {
                    host.damage(
                        &victim,
                        Some(&victim),
                        Some(&victim),
                        TEAM_CHANGE_DAMAGE as f64,
                        TEAM_CHANGE_MEANS,
                        TEAM_CHANGE_FLAGS,
                    );
                }
                if let Some(state) = self.states.get_mut(&player) {
                    state.statistics.clear();
                    state.spawn_state = 0;
                }
                host.set_score(&player, 0);
            }
        }
        if outcome.railgun_reveal_positions {
            for player in host.players() {
                if host.player_spectator(&player) || host.health(&player) <= 0 {
                    continue;
                }
                host.entity_sound(&player, "weapons/bfg__l1a.wav", 5, 1.0, 0);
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
        rows.sort_by_key(|a| std::cmp::Reverse(a.score));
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
    pub fn command(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &ActorId,
        name: &str,
        args: &[&str],
    ) -> bool {
        let name = name.to_lowercase();
        let issuer = host.player_name(actor);
        let mut extra = self.states.get(actor).map(|s| s.extra_flags).unwrap_or(0);
        if name == "quadtime" {
            let outcome = lmctf_quadtime_command(&mut self.rules, extra, args);
            if let Some(text) = outcome.actor_print.as_deref() {
                lmctf_print(host, text, Some(actor));
            }
            return true;
        }
        if name == "railtime" {
            if (extra & (1 | 2)) == 0 {
                lmctf_print(host, "You are not a Referee\n", Some(actor));
            } else {
                let secs = args
                    .first()
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(10.0);
                self.match_.start_railgun_shootout(secs, host.now());
                lmctf_print(host, "Railgun Shootout countdown started.\n", None);
            }
            return true;
        }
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
                // `lmctf60/g_cmds.c:1771-1814`: `Cmd_Referee_f` opens `Ctf_Menu(ent)` on grant.
                if name == "referee"
                    && (text.contains("You are now a Referee")
                        || text.contains("You are now an Rcon"))
                {
                    self.menu(host, actor);
                }
            }
            if let Some(text) = outcome.broadcast_print.as_deref() {
                if matches!(name.as_str(), "pausematch" | "unpausematch" | "pause_match") {
                    // `lmctf60/g_tourney.c`: pause/unpause uses `gi.centerprintf`.
                    for player in host.players() {
                        host.centerprint(&player, text);
                    }
                } else {
                    lmctf_print(host, text, None);
                }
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
            "playerstats" => {
                let report = self.format_player_stats(host, actor);
                lmctf_print(host, &report, Some(actor));
            }
            "statsall" => {
                let mut report = String::new();
                for player in host.players() {
                    report.push_str(&self.format_player_stats(host, &player));
                }
                lmctf_print(host, &report, Some(actor));
            }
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
                let key = (actor.slot() as i32, actor.generation() as i32);
                if matches!(name.as_str(), "unhook" | "-hook") {
                    self.grapple.abort_live(host, actor, false);
                } else {
                    self.grapple.state(key).hook_held = true;
                }
            }
            "team" => {
                let choice = args.first().map(|s| s.to_lowercase()).unwrap_or_default();
                if choice == "red" || choice == "blue" {
                    let team = if choice == "red" { 1 } else { 2 };
                    self.join(host, actor, team);
                } else if !choice.is_empty() {
                    // `lmctf60/g_cmds.c:1155-1183`: unknown non-empty arg assigns a random team.
                    let team = if host.random() < 0.5 { 1 } else { 2 };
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
                    DropItem::Ammo if name == "drop" => {
                        if let Some(weapon) = host.selected_weapon(actor) {
                            let ammo_item = match weapon.as_str() {
                                "shotgun" | "supershotgun" => Some("q2:ammo_shells"),
                                "machinegun" | "chaingun" => Some("q2:ammo_bullets"),
                                "grenadelauncher" => Some("q2:ammo_grenades"),
                                "rocketlauncher" => Some("q2:ammo_rockets"),
                                "hyperblaster" | "bfg" | "weapon_plasma" | "plasma" => {
                                    Some("q2:ammo_cells")
                                }
                                "railgun" => Some("q2:ammo_slugs"),
                                _ => None,
                            };
                            if let Some(ammo) = ammo_item {
                                let _ = host.drop_item(actor, ammo, false);
                            }
                        }
                    }
                    DropItem::Hook if name == "use" => {
                        let key = (actor.slot() as i32, actor.generation() as i32);
                        self.grapple.state(key).hook_held = true;
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }
}

/// Whether a callback name belongs to the LMCTF think set (TS
/// `callbacks.think` spread). Mirrors `q2_deathball::is_deathball_think`.
pub fn is_lmctf_think(name: &str) -> bool {
    Q2Lmctf::think_callbacks().contains(&name)
}

/// Whether a callback name belongs to the LMCTF touch set (TS
/// `callbacks.touch` spread). Mirrors `q2_deathball::is_deathball_touch`.
pub fn is_lmctf_touch(name: &str) -> bool {
    Q2Lmctf::touch_callbacks().contains(&name)
}

/// Whether a callback name belongs to the LMCTF die set (`callbacks.die`).
/// Mirrors `q2_deathball::is_deathball_die`.
pub fn is_lmctf_die(name: &str) -> bool {
    Q2Lmctf::die_callbacks().contains(&name)
}

/// Live callback role for the host loop. Mirrors
/// `q2_deathball::DeathballCallbackKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LmctfCallbackKind {
    FlagWave,
    DropFlagThink,
    RuneThink,
    DropRuneThink,
    GrappleBoltThink,
    PlasmaFree,
    FlagTouch,
    DropFlagTouch,
    RuneTouch,
    DropRuneTouch,
    HookTouch,
    PlasmaReflectTouch,
    PlasmaSpreadTouch,
    HookDie,
}

/// Callback role for a name, or `None` when this class does not own it.
/// Mirrors `q2_doppleganger::live_callback_kind`.
pub fn live_callback_kind(name: &str) -> Option<LmctfCallbackKind> {
    match name {
        "lmctf:ctf_flagwave" => Some(LmctfCallbackKind::FlagWave),
        "lmctf:Drop_Flag_Think" => Some(LmctfCallbackKind::DropFlagThink),
        "lmctf:Rune_Think" => Some(LmctfCallbackKind::RuneThink),
        "lmctf:Drop_Rune_Think" => Some(LmctfCallbackKind::DropRuneThink),
        "lmctf:Grapple_Bolt_Think" => Some(LmctfCallbackKind::GrappleBoltThink),
        "lmctf:plasma_free" => Some(LmctfCallbackKind::PlasmaFree),
        "lmctf:ctf_flagtouch" => Some(LmctfCallbackKind::FlagTouch),
        "lmctf:Flag_DropTouch" => Some(LmctfCallbackKind::DropFlagTouch),
        "lmctf:Rune_Touch" => Some(LmctfCallbackKind::RuneTouch),
        "lmctf:Rune_DropTouch" => Some(LmctfCallbackKind::DropRuneTouch),
        "lmctf:hook_touch" => Some(LmctfCallbackKind::HookTouch),
        "lmctf:plasma_reflect_touch" => Some(LmctfCallbackKind::PlasmaReflectTouch),
        "lmctf:plasma_spread_touch" => Some(LmctfCallbackKind::PlasmaSpreadTouch),
        "lmctf:hook_die" => Some(LmctfCallbackKind::HookDie),
        _ => None,
    }
}

/// Register the LMCTF callbacks (TS `callbacks` getter via
/// `game.sourceCallbacks.register(this.callbacks)`, `runtime.ts`).
/// Mirrors `q2_deathball::register_deathball_live`. Idempotent:
/// re-registering the same names is `Ok`.
pub fn register_lmctf_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in Q2Lmctf::think_callbacks() {
        registry.register_family(CallbackFamily::Think, &[(name, name)])?;
    }
    for name in Q2Lmctf::touch_callbacks() {
        registry.register_family(CallbackFamily::Touch, &[(name, name)])?;
    }
    for name in Q2Lmctf::die_callbacks() {
        registry.register_family(CallbackFamily::Die, &[(name, name)])?;
    }
    Ok(())
}
