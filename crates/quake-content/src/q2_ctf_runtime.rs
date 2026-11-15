// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF runtime kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/index.ts` (Q2Ctf source module over the
//! shared player/game services). Host inventory/trace/schema wiring stays
//! out; the spawn routing, skin, team, join, spawn-select and command
//! kernels that the live module delegates to are exact. Flags/techs route
//! to `q2_ctf`/`q2_ctf_techs` spawn parameters and register into
//! `Q2Foundation` via [`register_ctf_classnames`]. Reuses `q2_ctf` (rules/
//! flags) and `q2_ctf_match` (match plumbing).

use crate::q2_ctf::{create_q2_ctf_rules, flag_effect, flag_team, Q2CtfRules, FLAG_FRAME_BASE};
use crate::q2_ctf_match::{DM_INSTANT_ITEMS, DM_QUAD_DROP, DM_WEAPONS_STAY};
use crate::q2_ctf_techs::TECHS;
use crate::q2_runtime::{Q2Foundation, Q2Host};

/// `misc_ctf_banner` model by classname.
pub const BANNER_MODEL: &str = "models/ctf/banner/tris.md2";
pub const SMALL_BANNER_MODEL: &str = "models/ctf/banner/small.md2";
/// CTF teleporter loop sound.
pub const TELEPORT_SOUND: &str = "world/hum1.wav";
/// Teleporter destination z lift.
pub const TELEPORT_LIFT: f64 = 16.0;
/// Banner animation period.
pub const BANNER_PERIOD: i64 = 16;
/// Banner think interval.
pub const BANNER_INTERVAL: f64 = 0.1;
/// Banner frame draw.
pub fn banner_frame(frame: i64) -> i64 {
    (frame + 1).rem_euclid(BANNER_PERIOD)
}

/// Banner model for a classname.
pub fn banner_model(classname: &str) -> Option<&'static str> {
    match classname {
        "misc_ctf_banner" => Some(BANNER_MODEL),
        "misc_ctf_small_banner" => Some(SMALL_BANNER_MODEL),
        _ => None,
    }
}

/// Banner skin: spawnflag 1 picks skin 1.
pub fn banner_skin(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        1
    } else {
        0
    }
}

/// Teleporter destination origin (z lift).
pub fn teleport_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + TELEPORT_LIFT]
}

/// CTF flag models (`CTF_FLAGS` in `types.ts`).
pub const FLAG_MODEL_RED: &str = "players/male/flag1.md2";
pub const FLAG_MODEL_BLUE: &str = "players/male/flag2.md2";
/// Flag spawn render bit (`Q2CtfFlags::spawn` sets 512).
pub const FLAG_RENDER: i32 = 512;
/// Tech spawn sound (`Q2CtfTechs::register`).
pub const TECH_SOUND: &str = "items/pkup.wav";

/// Flag spawn parameters (`Q2CtfFlags::spawn`: model default, team effect,
/// render 512, frame 173, then a setup trace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtfFlagSpawn {
    pub team: i32,
    pub model: &'static str,
    pub effect: i32,
    pub render: i32,
    pub frame: i32,
}

/// Flag spawn parameters for a flag classname.
pub fn flag_spawn(classname: &str) -> Option<CtfFlagSpawn> {
    let team = flag_team(classname)?;
    Some(CtfFlagSpawn {
        team,
        model: if team == 1 {
            FLAG_MODEL_RED
        } else {
            FLAG_MODEL_BLUE
        },
        effect: flag_effect(team),
        render: FLAG_RENDER,
        frame: FLAG_FRAME_BASE,
    })
}

/// Tech spawn parameters (`Q2CtfTechs::spawn`: the tech item definition).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtfTechSpawn {
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub sound: &'static str,
}

/// Tech spawn parameters for a tech classname.
pub fn tech_spawn(classname: &str) -> Option<CtfTechSpawn> {
    for (cls, model, icon, name) in TECHS {
        if cls == classname {
            let full = match model {
                "resistance" => "models/ctf/resistance/tris.md2",
                "strength" => "models/ctf/strength/tris.md2",
                "haste" => "models/ctf/haste/tris.md2",
                "regeneration" => "models/ctf/regeneration/tris.md2",
                _ => "",
            };
            return Some(CtfTechSpawn {
                model: full,
                icon,
                name,
                sound: TECH_SOUND,
            });
        }
    }
    None
}

/// `spawn` routing decision (`Q2Ctf::spawn`: flags and techs delegate to
/// `Q2CtfFlags`/`Q2CtfTechs` before the module switch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtfSpawnRoute {
    Banner,
    InfoTeleportDestination,
    TriggerTeleport,
    TeamSpawn,
    Flag,
    Tech,
    Unsupported,
}

/// Spawn routing: banners, destinations, teleporters, flags and techs are
/// handled (`item_flag_team*`/`item_tech*` are the CTF item classnames).
pub fn ctf_spawn_route(classname: &str) -> CtfSpawnRoute {
    match classname {
        "misc_ctf_banner" | "misc_ctf_small_banner" => CtfSpawnRoute::Banner,
        "info_teleport_destination" => CtfSpawnRoute::InfoTeleportDestination,
        "trigger_teleport" => CtfSpawnRoute::TriggerTeleport,
        "info_player_team1" | "info_player_team2" => CtfSpawnRoute::TeamSpawn,
        "item_flag_team1" | "item_flag_team2" => CtfSpawnRoute::Flag,
        "item_tech1" | "item_tech2" | "item_tech3" | "item_tech4" => CtfSpawnRoute::Tech,
        _ => CtfSpawnRoute::Unsupported,
    }
}

/// Every classname the CTF spawn modules register, so `Q2Foundation` admits
/// them without an "unsupported" diagnostic (`Q2CtfFlags::register`,
/// `Q2CtfTechs::register`, plus the module-switch rows).
pub const CTF_CLASSNAMES: &[&str] = &[
    "item_flag_team1",
    "item_flag_team2",
    "item_tech1",
    "item_tech2",
    "item_tech3",
    "item_tech4",
    "misc_ctf_banner",
    "misc_ctf_small_banner",
    "info_teleport_destination",
    "trigger_teleport",
    "info_player_team1",
    "info_player_team2",
];

/// Register every CTF classname into `Q2Foundation`.
pub fn register_ctf_classnames<H: Q2Host>(foundation: &mut Q2Foundation<H>) {
    for classname in CTF_CLASSNAMES {
        foundation.register_classname(classname);
    }
}

/// Trigger teleport hidden bits: invisible + serverFlags 1.
pub const TELEPORT_SERVER_FLAG: i32 = 1;

/// CTF skin rewrite: `male/ctf_r` / `male/ctf_b` (team 0 keeps the original).
pub fn ctf_skin(original: &str, team: i32) -> String {
    if team == 0 {
        original.to_string()
    } else {
        let slash = original.rfind('/');
        let model = match slash {
            Some(index) => &original[..index + 1],
            None => "male/",
        };
        format!("{}{}", model, if team == 1 { "ctf_r" } else { "ctf_b" })
    }
}

/// Admitted team: the side with fewer players wins; a tie picks randomly.
pub fn admitted_team(count1: i32, count2: i32, random: f64) -> i32 {
    if count1 < count2 {
        1
    } else if count2 < count1 {
        2
    } else if random < 0.5 {
        1
    } else {
        2
    }
}

/// Admitted fast path: deathmatchFlags 131072 and no running match join.
pub const DM_FAST_JOIN: i32 = 131072;

/// Fast-join eligibility for a common player.
pub fn fast_join(deathmatch_flags: i32, phase: &str, requested_spectator: bool) -> bool {
    (deathmatch_flags & DM_FAST_JOIN) != 0 && phase == "none" && !requested_spectator
}

/// `join` gate: match lock (pregame/game) or forced team.
pub fn join_allowed(
    match_lock: bool,
    phase: &str,
    force_join: &str,
    team: i32,
    ghost: bool,
) -> bool {
    if ghost {
        return true;
    }
    if match_lock && (phase == "pregame" || phase == "game") {
        return false;
    }
    if force_join == "red" && team != 1 {
        return false;
    }
    if force_join == "blue" && team != 2 {
        return false;
    }
    true
}

/// `teamCommand` parse: red/blue case-insensitive, else invalid.
pub fn parse_team(word: &str) -> Option<i32> {
    let lower = word.to_lowercase();
    match lower.as_str() {
        "red" => Some(1),
        "blue" => Some(2),
        _ => None,
    }
}

/// `teamCommand` messages for each state.
pub fn team_message(
    team: i32,
    phase: &str,
    word: &str,
    parsed: Option<i32>,
    same: bool,
) -> Option<String> {
    if word.is_empty() {
        return Some(format!("You are on the {} team.\n", team_name(team)));
    }
    if phase != "none" && phase != "setup" {
        return Some("Can't change teams in a match.\n".to_string());
    }
    match parsed {
        None => Some(format!("Unknown team {}.\n", word)),
        Some(_) if same => Some(format!(
            "You are already on the {} team.\n",
            team_name(team)
        )),
        Some(_) => None,
    }
}

/// `selectSpawn` candidate filter: the two nearest starts are excluded when
/// more than two starts exist.
pub fn spawn_candidates(count: usize) -> bool {
    count > 2
}

/// Filtered candidate count (indexes after removing the two nearest).
pub fn candidate_count(starts: usize) -> usize {
    if starts > 2 {
        starts - 2
    } else {
        starts
    }
}

/// `sameTeam`: both sides nonzero and equal.
pub fn same_team(first: Option<i32>, second: i32) -> bool {
    match first {
        Some(team) => team != 0 && team == second,
        None => false,
    }
}

/// `matchSetup`: setup/pregame phases stop pickups.
pub fn match_setup(phase: &str) -> bool {
    phase == "setup" || phase == "pregame"
}

/// Pickups gate (inverse of match setup).
pub fn pickups_allowed(phase: &str) -> bool {
    !match_setup(phase)
}

/// Respawn due: match-scheduled first, else the player respawn time.
pub fn respawn_due(match_at: Option<f64>, player_time: f64, now: f64) -> bool {
    match match_at {
        Some(at) => at <= now,
        None => player_time < now,
    }
}

/// `weaponInput` merge: CTF haste and instant-weapons OR into the base input.
pub fn weapon_input(
    haste: bool,
    tech_haste: bool,
    instant: bool,
    instant_weapons: bool,
) -> (bool, bool) {
    (haste || tech_haste, instant || instant_weapons)
}

/// Grapple re-give gate: native grapple, teamed, alive, ungrappled.
pub fn grapple_regive(
    native_enabled: bool,
    team: i32,
    use_weapons: bool,
    dead: bool,
    count: i32,
) -> bool {
    native_enabled && team != 0 && use_weapons && !dead && count == 0
}

/// Observer flag set.
pub const OBSERVER_SERVER_FLAG: i32 = 1;
/// Team-switch kill: 100000 damage, MOD 23, flags 32.
pub const TEAM_SWITCH_DAMAGE: f64 = 100000.0;
pub const TEAM_SWITCH_MOD: i32 = 23;
pub const TEAM_SWITCH_FLAGS: i32 = 32;

/// `ctf-settings` boolean spellings.
pub fn settings_bool(value: &str) -> Option<bool> {
    match value {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// `ctf-settings` number validation: non-empty, finite, positive.
pub fn settings_number(value: &str) -> Option<f64> {
    if value.trim().is_empty() {
        return None;
    }
    match value.parse::<f64>() {
        Ok(number) if number.is_finite() && number > 0.0 => Some(number),
        _ => None,
    }
}

/// `ctf-settings` key names.
pub const SETTINGS_NUMERIC: [&str; 3] = ["matchMinutes", "setupMinutes", "startSeconds"];
pub const SETTINGS_BOOLEAN: [&str; 5] = [
    "weaponsStay",
    "instantItems",
    "quadDrop",
    "instantWeapons",
    "matchLock",
];

/// Admin DM flags for weaponsStay/instantItems/quadDrop.
pub fn admin_dm_flags(
    current: i32,
    weapons_stay: bool,
    instant_items: bool,
    quad_drop: bool,
) -> i32 {
    let mut flags = current;
    if weapons_stay {
        flags |= DM_WEAPONS_STAY;
    } else {
        flags &= !DM_WEAPONS_STAY;
    }
    if instant_items {
        flags |= DM_INSTANT_ITEMS;
    } else {
        flags &= !DM_INSTANT_ITEMS;
    }
    if quad_drop {
        flags |= DM_QUAD_DROP;
    } else {
        flags &= !DM_QUAD_DROP;
    }
    flags
}

/// Playerlist line width cap.
pub const PLAYERLIST_CAP: usize = 1399;

/// `menuAction` validity for team-less players (join/chase/match).
pub fn menu_opens_for(action: &str, team: i32) -> bool {
    match action {
        "join-red" | "join-blue" | "chase" | "match" => team == 0,
        _ => true,
    }
}

/// Match menu gate: competition required and no running match.
pub fn match_menu_allowed(competition: i32, phase: &str) -> bool {
    competition != 0 && phase == "none"
}

/// Default rules re-export (q2_ctf::create_q2_ctf_rules).
pub fn default_rules() -> Q2CtfRules {
    create_q2_ctf_rules()
}

/// Team display name for command messages.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}

#[cfg(test)]
mod ctf_runtime_tests {
    use super::*;

    #[test]
    fn spawn_and_skin() {
        assert_eq!(banner_model("misc_ctf_banner"), Some(BANNER_MODEL));
        assert_eq!(
            banner_model("misc_ctf_small_banner"),
            Some(SMALL_BANNER_MODEL)
        );
        assert_eq!(banner_model("info_flag_red"), None);
        assert_eq!(banner_skin(1), 1);
        assert_eq!(banner_skin(0), 0);
        assert_eq!(banner_frame(3), 4);
        assert_eq!(banner_frame(15), 0);
        assert_eq!(teleport_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 19.0]);
        assert_eq!(ctf_spawn_route("misc_ctf_banner"), CtfSpawnRoute::Banner);
        assert_eq!(
            ctf_spawn_route("trigger_teleport"),
            CtfSpawnRoute::TriggerTeleport
        );
        assert_eq!(ctf_spawn_route("info_flag_red"), CtfSpawnRoute::Unsupported);
        assert_eq!(ctf_skin("male/andre", 1), "male/ctf_r");
        assert_eq!(ctf_skin("male/andre", 2), "male/ctf_b");
        assert_eq!(ctf_skin("andre", 1), "male/ctf_r");
        assert_eq!(ctf_skin("male/andre", 0), "male/andre");
    }

    #[test]
    fn teams_and_joins() {
        assert_eq!(admitted_team(1, 3, 0.5), 1);
        assert_eq!(admitted_team(3, 1, 0.5), 2);
        assert_eq!(admitted_team(2, 2, 0.4), 1);
        assert_eq!(admitted_team(2, 2, 0.6), 2);
        assert!(fast_join(DM_FAST_JOIN, "none", false));
        assert!(!fast_join(DM_FAST_JOIN, "game", false));
        assert!(join_allowed(true, "none", "", 1, false));
        assert!(!join_allowed(true, "game", "", 1, false));
        assert!(!join_allowed(false, "game", "red", 2, false));
        assert!(join_allowed(true, "game", "red", 2, true));
        assert_eq!(parse_team("RED"), Some(1));
        assert_eq!(parse_team("blue"), Some(2));
        assert_eq!(parse_team("green"), None);
        assert!(team_message(1, "none", "red", Some(1), true).is_some());
        assert!(team_message(1, "game", "blue", Some(2), false).is_some());
        assert!(spawn_candidates(3));
        assert!(!spawn_candidates(2));
        assert_eq!(candidate_count(5), 3);
        assert_eq!(candidate_count(2), 2);
        assert!(same_team(Some(1), 1));
        assert!(!same_team(Some(0), 1));
        assert!(!same_team(None, 1));
        assert!(match_setup("setup"));
        assert!(!match_setup("game"));
        assert!(pickups_allowed("game"));
        assert!(!pickups_allowed("setup"));
        assert!(respawn_due(Some(1.0), 0.0, 2.0));
        assert!(respawn_due(None, 1.0, 2.0));
        assert!(!respawn_due(None, 3.0, 2.0));
    }

    #[test]
    fn input_and_commands() {
        assert_eq!(weapon_input(false, true, false, false), (true, false));
        assert_eq!(weapon_input(false, false, false, true), (false, true));
        assert!(grapple_regive(true, 1, true, false, 0));
        assert!(!grapple_regive(false, 1, true, false, 0));
        assert!(!grapple_regive(true, 1, true, true, 0));
        assert_eq!(settings_bool("true"), Some(true));
        assert_eq!(settings_bool("0"), Some(false));
        assert_eq!(settings_bool("yes"), None);
        assert_eq!(settings_number("10"), Some(10.0));
        assert_eq!(settings_number("0"), None);
        assert_eq!(settings_number(""), None);
        assert_eq!(settings_number("abc"), None);
        let flags = admin_dm_flags(0, true, true, false);
        assert_eq!(flags, DM_WEAPONS_STAY | DM_INSTANT_ITEMS);
        assert!(menu_opens_for("join-red", 0));
        assert!(!menu_opens_for("join-red", 1));
        assert!(match_menu_allowed(1, "none"));
        assert!(!match_menu_allowed(1, "game"));
        assert_eq!(default_rules().election_percentage, 66);
        assert_eq!(TEAM_SWITCH_MOD, 23);
        assert_eq!(TEAM_SWITCH_FLAGS, 32);
        assert_eq!(OBSERVER_SERVER_FLAG, 1);
    }

    #[test]
    fn flag_tech_spawns_and_roster() {
        assert_eq!(ctf_spawn_route("item_flag_team1"), CtfSpawnRoute::Flag);
        assert_eq!(ctf_spawn_route("item_flag_team2"), CtfSpawnRoute::Flag);
        assert_eq!(ctf_spawn_route("item_tech1"), CtfSpawnRoute::Tech);
        assert_eq!(ctf_spawn_route("item_tech4"), CtfSpawnRoute::Tech);
        assert_eq!(ctf_spawn_route("misc_ctf_banner"), CtfSpawnRoute::Banner);
        let red = flag_spawn("item_flag_team1").unwrap();
        assert_eq!(red.team, 1);
        assert_eq!(red.model, FLAG_MODEL_RED);
        assert_eq!(red.effect, 0x40000);
        assert_eq!(red.render, 512);
        assert_eq!(red.frame, 173);
        let blue = flag_spawn("item_flag_team2").unwrap();
        assert_eq!(blue.model, FLAG_MODEL_BLUE);
        assert_eq!(blue.effect, 0x80000);
        assert!(flag_spawn("item_tech1").is_none());
        let tech = tech_spawn("item_tech3").unwrap();
        assert_eq!(tech.model, "models/ctf/haste/tris.md2");
        assert_eq!(tech.icon, "tech3");
        assert_eq!(tech.name, "Time Accel");
        assert_eq!(tech.sound, "items/pkup.wav");
        let all = tech_spawn("item_tech1").unwrap();
        assert_eq!(all.model, "models/ctf/resistance/tris.md2");
        assert!(tech_spawn("item_flag_team1").is_none());
        assert!(tech_spawn("unknown").is_none());
        assert_eq!(CTF_CLASSNAMES.len(), 12);
        for name in ["item_flag_team1", "item_tech2", "trigger_teleport"] {
            assert!(CTF_CLASSNAMES.contains(&name));
        }
    }
}
