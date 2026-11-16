// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player module kernels. Port of the pure core of
//! `src/content/q2/base/player/index.ts` (g_cmds.c / p_client.c). Host
//! lifecycle (entity/combat/inventory) stays in the host.

/// Port of `q2Userinfo`: backslash-separated key/value pairs, first wins.
pub fn q2_userinfo(source: &str) -> Vec<(String, String)> {
    let source = source.strip_prefix('\\').unwrap_or(source);
    let tokens: Vec<&str> = source.split('\\').collect();
    let mut result: Vec<(String, String)> = Vec::new();
    let mut index = 0usize;
    while index + 1 < tokens.len() {
        let key = tokens[index];
        let value = tokens[index + 1];
        if !result.iter().any(|(k, _)| k == key) {
            result.push((key.to_string(), value.to_string()));
        }
        index += 2;
    }
    result
}

/// Lookup in a parsed userinfo table.
pub fn userinfo_get<'a>(info: &'a [(String, String)], key: &str) -> Option<&'a str> {
    info.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Port of `infoNumber` (parseInt base 10, NaN -> 0).
pub fn info_number(value: Option<&str>) -> i32 {
    match value {
        None => 0,
        Some(text) => {
            let trimmed = text.trim_start();
            let mut digits = trimmed;
            if let Some(rest) = digits.strip_prefix('-') {
                digits = rest;
            } else if let Some(rest) = digits.strip_prefix('+') {
                digits = rest;
            }
            let mut end = 0usize;
            for c in digits.chars() {
                if c.is_ascii_digit() {
                    end += 1;
                } else {
                    break;
                }
            }
            if end == 0 {
                0
            } else {
                let sign = if trimmed.starts_with('-') { -1 } else { 1 };
                sign * digits[..end].parse::<i64>().unwrap_or(0) as i32
            }
        }
    }
}

/// Spectator request: deathmatch mode with a nonzero spectator field.
pub fn is_spectator(mode: &str, info: &[(String, String)]) -> bool {
    mode == "deathmatch"
        && userinfo_get(info, "spectator").is_some_and(|v| !v.is_empty() && v != "0")
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionCheck {
    pub allowed: bool,
    pub userinfo: String,
    pub reason: String,
}

/// Port of `Q2Players.connect`: ban, then password, then spectator limit.
/// `banned` and `spectator_count` are host-supplied.
pub fn connect_check(
    mode: &str,
    userinfo: &str,
    password: &str,
    spectator_password: &str,
    max_spectators: i32,
    banned: bool,
    spectator_count: i32,
) -> ConnectionCheck {
    let info = q2_userinfo(userinfo);
    let spectator = is_spectator(mode, &info);
    let pass = if spectator {
        spectator_password
    } else {
        password
    };
    let supplied =
        userinfo_get(&info, if spectator { "spectator" } else { "password" }).unwrap_or("");
    let mut reason = String::new();
    if banned {
        reason = "Banned.".to_string();
    } else if !pass.is_empty() && pass != "none" && pass != supplied {
        reason = if spectator {
            "Spectator password required or incorrect.".to_string()
        } else {
            "Password required or incorrect.".to_string()
        };
    } else if spectator && spectator_count >= max_spectators {
        reason = "Server spectator limit is full.".to_string();
    }
    if !reason.is_empty() {
        let mut pairs: Vec<(String, String)> = info
            .into_iter()
            .filter(|(key, _)| key != "rejmsg")
            .collect();
        pairs.push(("rejmsg".to_string(), reason.clone()));
        let joined = pairs
            .iter()
            .map(|(k, v)| format!("\\{}\\{}", k, v))
            .collect::<Vec<_>>()
            .join("");
        ConnectionCheck {
            allowed: false,
            userinfo: joined,
            reason,
        }
    } else {
        ConnectionCheck {
            allowed: true,
            userinfo: userinfo.to_string(),
            reason,
        }
    }
}

/// Port of `userinfoChanged` derivation: validation, caps, gender, fov, hand.
#[derive(Clone, Debug, PartialEq)]
pub struct UserinfoState {
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub gender: String,
    pub requested_spectator: bool,
    pub fov: i32,
    pub hand: String,
}

pub fn userinfo_changed(source: &str, mode: &str, deathmatch_flags: i32) -> UserinfoState {
    let valid = !source.contains('"') && !source.contains(';');
    let userinfo = if valid {
        source.to_string()
    } else {
        "\\name\\badinfo\\skin\\male/grunt".to_string()
    };
    let userinfo: String = userinfo.chars().take(511).collect();
    let info = q2_userinfo(&userinfo);
    let name: String = userinfo_get(&info, "name")
        .unwrap_or("")
        .chars()
        .take(15)
        .collect();
    let skin = userinfo_get(&info, "skin").unwrap_or("").to_string();
    let gender = userinfo_get(&info, "gender")
        .map(|g| g.chars().next().unwrap_or(' ').to_ascii_lowercase())
        .unwrap_or(' ');
    let gender = if gender == 'f' {
        "female".to_string()
    } else if gender == 'm' {
        "male".to_string()
    } else {
        "neutral".to_string()
    };
    let requested_spectator = is_spectator(mode, &info);
    let fov = info_number(userinfo_get(&info, "fov"));
    let fov = if (mode == "deathmatch" && deathmatch_flags & 32768 != 0) || fov < 1 {
        90
    } else {
        fov.min(160)
    };
    let hand_raw = info_number(userinfo_get(&info, "hand"));
    let hand = if hand_raw == 1 {
        "left".to_string()
    } else if hand_raw == 2 {
        "center".to_string()
    } else {
        "right".to_string()
    };
    UserinfoState {
        userinfo,
        name,
        skin,
        gender,
        requested_spectator,
        fov,
        hand,
    }
}

/// Death animation cycle: index advances mod 3 per death.
pub fn death_animation_frame(ducked: bool, index: i32) -> (i32, i32) {
    crate::q2_view::q2_death_animation_frames(ducked, index)
}

/// Toss spread for dropped items: quad drop 22.5, quadfire 12.5, else 0.
pub fn toss_spread(drop_quad: bool, drop_quad_fire: bool) -> f64 {
    if drop_quad {
        22.5
    } else if drop_quad_fire {
        12.5
    } else {
        0.0
    }
}

/// Weapon toss eligibility: q2 weapons on, not the blaster, ammo free or held.
pub fn toss_eligible(
    mode: &str,
    use_q2_weapons: bool,
    closedblaster: bool,
    has_ammo: bool,
) -> bool {
    mode == "deathmatch" && use_q2_weapons && !closedblaster && has_ammo
}

/// Carry flag mask saved on coop respawn (16 | 32 | 4096).
pub const CARRY_FLAGS: i32 = 16 | 32 | 4096;

// ---------------------------------------------------------------------------
// Q2Players live lifecycle (`Q2Players` in `base/player/index.ts`).
// Pure-Rust subset: admission, spawn/view composition over existing kernels.
// Host entity/combat/inventory writes stay a seam (`Q2PlayersLiveHost`).
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Host seam for player lifecycle (entity/combat/inventory/movement).
pub trait Q2PlayersLiveHost {
    fn max_clients(&self) -> i32;
    fn now(&self) -> f64;
}

/// Player view composition inputs (pure part of `q2BuildView`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerViewInputs {
    pub view_angles: [f64; 3],
    pub old_view_angles: [f64; 3],
    pub velocity: [f64; 3],
    pub ducked: bool,
    pub dead: bool,
    pub killer_yaw: f64,
    pub bob_time: f64,
    pub kick: [f64; 3],
}

/// Player view output (kernel composition, no host emit).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerViewOutput {
    pub angles: [f64; 3],
    pub kick_angles: [f64; 3],
    pub gun_angles: [f64; 3],
    pub gun_offset: [f64; 3],
    pub bob: f64,
}

/// Admission plan (`Q2Players::attach` without host writes).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAdmission {
    pub slot: i32,
    pub name: String,
    pub skin: String,
    pub fov: i32,
    pub hand: String,
    pub requested_spectator: bool,
    pub respawn_delay: f64,
}

/// Live player lifecycle over the pure kernels.
#[derive(Clone, Debug, Default)]
pub struct Q2PlayersLive {
    states: HashMap<u32, UserinfoState>,
    slots: HashMap<u32, i32>,
}

impl Q2PlayersLive {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attach(
        &mut self,
        host: &dyn Q2PlayersLiveHost,
        actor: u32,
        slot: i32,
        userinfo: &str,
        mode: &str,
        deathmatch_flags: i32,
    ) -> Result<PlayerAdmission, String> {
        if slot < 0 || slot >= host.max_clients() {
            return Err("Q2 player slot is outside maxclients".to_string());
        }
        if self.states.contains_key(&actor) {
            return Err("Q2 player lifecycle already bound".to_string());
        }
        let info = userinfo_changed(userinfo, mode, deathmatch_flags);
        let admission = PlayerAdmission {
            slot,
            name: info.name.clone(),
            skin: info.skin.clone(),
            fov: info.fov,
            hand: info.hand.clone(),
            requested_spectator: info.requested_spectator,
            respawn_delay: crate::q2_character::RESPAWN_DELAY,
        };
        self.slots.insert(actor, slot);
        self.states.insert(actor, info);
        Ok(admission)
    }

    /// `spawnPlacement` composition: classname, spectator flag, initial weapon.
    /// `spawn_point` is the rules spawn point (`rules.spawnPoint`).
    pub fn spawn_spec(&self, mode: &str, requested_spectator: bool, coop_weapon: Option<&'static str>, spawn_point: &str) -> Option<PlayerSpawnSpec> {
        player_spawn(mode, requested_spectator, coop_weapon, spawn_point)
    }

    /// `q2BuildView` pure composition: bob, kicks, gun offsets via `q2_view`.
    pub fn build_view(&self, inputs: &PlayerViewInputs, rules: crate::q2_view::ViewRules) -> PlayerViewOutput {
        use crate::q2_view::{angle_difference, bob_amplitude, bob_time, bob_cycle, gun_angles, gun_offset};
        let bt = bob_time(inputs.ducked, inputs.bob_time);
        let bob = bob_amplitude(bt);
        let cycle = bob_cycle(bt);
        let speed = (inputs.velocity[0].powi(2) + inputs.velocity[1].powi(2)).sqrt();
        let angles = if inputs.dead {
            [-15.0, inputs.killer_yaw, 40.0]
        } else {
            inputs.view_angles
        };
        let yaw_delta = angle_difference(inputs.old_view_angles[1], angles[1]);
        let kicks = if inputs.dead {
            [0.0, 0.0, 0.0]
        } else {
            crate::q2_view::view_kick_angles(
                inputs.kick,
                inputs.view_angles,
                inputs.velocity,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                bob,
                cycle,
                speed,
                if inputs.ducked { 6.0 } else { 1.0 },
                rules,
            )
        };
        let gun_a = gun_angles(speed, bob, cycle, inputs.old_view_angles, angles, yaw_delta);
        let gun_o = gun_offset(inputs.view_angles, rules);
        PlayerViewOutput {
            angles,
            kick_angles: kicks,
            gun_angles: gun_a,
            gun_offset: gun_o,
            bob,
        }
    }

    pub fn userinfo(&self, actor: u32) -> Option<&UserinfoState> {
        self.states.get(&actor)
    }
}

// ---------------------------------------------------------------------------
// Live player spawn dispatch (`Q2Players::spawn` in
// `src/content/q2/base/player/index.ts` delegating to
// `q2PlayerSpawns`/`selectQ2Spawn` in
// `src/content/q2/base/player/spawns.ts`). Spot geometry stays
// host-owned; this layer routes the mode to the spawn classname,
// resolves spectator vs active placement, and the initial weapon.

// ---------------------------------------------------------------------------

/// Player spawn classnames (`selectQ2Spawn` spot families).
pub const SPAWN_CLASSNAMES: &[&str] = &[
    "info_player_start",
    "info_player_deathmatch",
    "info_player_coop",
    "info_player_intermission",
];

/// Spawn classname for a game mode: deathmatch and coop keep their own
/// families, everything else (singleplayer) uses the start spots.
pub fn spawn_classname_for(mode: &str) -> Option<&'static str> {
    match mode {
        "deathmatch" => Some("info_player_deathmatch"),
        "coop" => Some("info_player_coop"),
        "singleplayer" => Some("info_player_start"),
        _ => None,
    }
}

/// Game mode served by a spawn classname, None for unknown classnames.
pub fn player_spawn_mode(classname: &str) -> Option<&'static str> {
    match classname {
        "info_player_deathmatch" => Some("deathmatch"),
        "info_player_coop" => Some("coop"),
        "info_player_start" => Some("singleplayer"),
        "info_player_intermission" => Some("intermission"),
        _ => None,
    }
}

/// Placement decision for a (re)spawn (`spawnPlacement`): which spot
/// family, spectator or active placement, the initial weapon
/// (deathmatch always blaster, otherwise the coop carry or blaster),
/// and the respawn delay (`RESPAWN_DELAY` = 1s).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSpawnSpec {
    pub classname: &'static str,
    pub spectator: bool,
    pub initial_weapon: &'static str,
    pub respawn_delay: f64,
    pub spawn_point: String,
}

/// Route a spawn request. Unknown modes fail closed (None).
pub fn player_spawn(
    mode: &str,
    requested_spectator: bool,
    coop_weapon: Option<&'static str>,
    spawn_point: &str,
) -> Option<PlayerSpawnSpec> {
    let classname = spawn_classname_for(mode)?;
    let spectator = mode == "deathmatch" && requested_spectator;
    let initial_weapon = if mode == "deathmatch" {
        "blaster"
    } else {
        coop_weapon.unwrap_or("blaster")
    };
    Some(PlayerSpawnSpec {
        classname,
        spectator,
        initial_weapon,
        respawn_delay: crate::q2_character::RESPAWN_DELAY,
        spawn_point: spawn_point.to_string(),
    })
}

/// `Q2Players::spawn` routing decision: player classnames dispatch to
/// the spawn families; intermission spots dispatch to the camera path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerSpawnRoute {
    Start,
    Deathmatch,
    Coop,
    Intermission,
    Unsupported,
}

/// Spawn routing for a classname.
pub fn player_spawn_route(classname: &str) -> PlayerSpawnRoute {
    match classname {
        "info_player_start" => PlayerSpawnRoute::Start,
        "info_player_deathmatch" => PlayerSpawnRoute::Deathmatch,
        "info_player_coop" => PlayerSpawnRoute::Coop,
        "info_player_intermission" => PlayerSpawnRoute::Intermission,
        _ => PlayerSpawnRoute::Unsupported,
    }
}

/// `spawn` registration guard: duplicates and unknown classnames fail
/// closed. Spot entities themselves are authored map data (host rows).
pub fn register_player_spawn(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 player spawn already registered: {}", classname));
    }
    if player_spawn_mode(classname).is_none() {
        return Err(format!("Q2 player spawn is not registered: {}", classname));
    }
    Ok(())
}

#[cfg(test)]
mod player_players_live_tests {
    use super::*;

    struct TestHost { max: i32, now: f64 }
    impl Q2PlayersLiveHost for TestHost {
        fn max_clients(&self) -> i32 { self.max }
        fn now(&self) -> f64 { self.now }
    }

    #[test]
    fn attach_and_view() {
        let host = TestHost { max: 8, now: 0.0 };
        let mut live = Q2PlayersLive::new();
        let adm = live.attach(&host, 7, 0, "\\name\\Alice\\skin\\male/grunt\\fov\\100", "coop", 0).unwrap();
        assert_eq!(adm.name, "Alice");
        assert_eq!(adm.fov, 100);
        assert_eq!(adm.respawn_delay, 1.0);
        // duplicate slot check
        assert!(live.attach(&host, 7, 0, "\\name\\Bob", "coop", 0).is_err());
        let spec = live.spawn_spec("deathmatch", false, None, "").unwrap();
        assert_eq!(spec.classname, "info_player_deathmatch");
        let view = live.build_view(
            &PlayerViewInputs {
                view_angles: [0.0, 0.0, 0.0],
                old_view_angles: [0.0, 0.0, 0.0],
                velocity: [10.0, 0.0, 0.0],
                ducked: false,
                dead: false,
                killer_yaw: 0.0,
                bob_time: 0.5,
                kick: [0.0, 0.0, 0.0],
            },
            crate::q2_view::ViewRules {
                run_pitch: 0.002,
                run_roll: 0.005,
                bob_pitch: 0.002,
                bob_roll: 0.002,
                bob_up: 0.005,
                gun_offset: [0.0, 0.0, 0.0],
            },
        );
        assert!(view.bob >= 0.0);
        assert_eq!(view.angles, [0.0, 0.0, 0.0]);
    }
}

#[cfg(test)]
mod player_live_tests {
    use super::*;

    #[test]
    fn spawn_routing() {
        assert_eq!(SPAWN_CLASSNAMES.len(), 4);
        assert_eq!(spawn_classname_for("deathmatch"), Some("info_player_deathmatch"));
        assert_eq!(spawn_classname_for("coop"), Some("info_player_coop"));
        assert_eq!(spawn_classname_for("singleplayer"), Some("info_player_start"));
        assert_eq!(spawn_classname_for("ctf"), None);
        assert_eq!(player_spawn_mode("info_player_coop"), Some("coop"));
        assert_eq!(player_spawn_mode("info_player_intermission"), Some("intermission"));
        assert_eq!(player_spawn_mode("func_plat"), None);
        assert_eq!(player_spawn_route("info_player_start"), PlayerSpawnRoute::Start);
        assert_eq!(player_spawn_route("info_player_deathmatch"), PlayerSpawnRoute::Deathmatch);
        assert_eq!(player_spawn_route("monster_berserk"), PlayerSpawnRoute::Unsupported);
    }

    #[test]
    fn spawn_specs() {
        let spec = player_spawn("deathmatch", false, Some("railgun"), "").unwrap();
        assert_eq!(spec.classname, "info_player_deathmatch");
        assert!(!spec.spectator);
        // Deathmatch always opens with the blaster.
        assert_eq!(spec.initial_weapon, "blaster");
        assert_eq!(spec.respawn_delay, 1.0);
        let spec = player_spawn("deathmatch", true, None, "").unwrap();
        assert!(spec.spectator);
        let spec = player_spawn("coop", false, Some("railgun"), "spot-a").unwrap();
        assert_eq!(spec.classname, "info_player_coop");
        assert_eq!(spec.initial_weapon, "railgun");
        assert_eq!(spec.spawn_point, "spot-a");
        let spec = player_spawn("singleplayer", false, None, "").unwrap();
        assert_eq!(spec.initial_weapon, "blaster");
        assert!(player_spawn("ctf", false, None, "").is_none());
        assert_eq!(
            register_player_spawn(&["info_player_start"], "info_player_start"),
            Err("Q2 player spawn already registered: info_player_start".to_string())
        );
        assert_eq!(
            register_player_spawn(&[], "nope"),
            Err("Q2 player spawn is not registered: nope".to_string())
        );
        assert_eq!(register_player_spawn(&[], "info_player_coop"), Ok(()));
    }
}

#[cfg(test)]
mod player_tests {
    use super::*;

    #[test]
    fn userinfo_cases() {
        let info = q2_userinfo("\\name\\Bob\\skin\\male/grunt");
        assert_eq!(userinfo_get(&info, "name"), Some("Bob"));
        assert_eq!(userinfo_get(&info, "skin"), Some("male/grunt"));
        // duplicates keep the first
        let info = q2_userinfo("\\name\\A\\name\\B");
        assert_eq!(userinfo_get(&info, "name"), Some("A"));
        // no leading backslash
        let info = q2_userinfo("name\\X");
        assert_eq!(userinfo_get(&info, "name"), Some("X"));
        assert_eq!(info_number(None), 0);
        assert_eq!(info_number(Some("110")), 110);
        assert_eq!(info_number(Some("abc")), 0);
        assert_eq!(info_number(Some("12x")), 12);
        assert_eq!(info_number(Some("-5")), -5);
        assert!(is_spectator("deathmatch", &q2_userinfo("\\spectator\\1")));
        assert!(!is_spectator("deathmatch", &q2_userinfo("\\spectator\\0")));
        assert!(!is_spectator("coop", &q2_userinfo("\\spectator\\1")));
    }

    #[test]
    fn connect_cases() {
        let ok = connect_check("coop", "\\name\\X", "", "", 4, false, 0);
        assert!(ok.allowed);
        let bad = connect_check("coop", "\\name\\X", "pw", "", 4, true, 0);
        assert!(!bad.allowed && bad.reason == "Banned.");
        assert!(bad.userinfo.contains("\\rejmsg\\Banned."));
        let bad = connect_check("coop", "\\name\\X\\password\\no", "pw", "", 4, false, 0);
        assert_eq!(bad.reason, "Password required or incorrect.");
        let bad = connect_check("deathmatch", "\\spectator\\1", "", "spw", 4, false, 0);
        assert_eq!(bad.reason, "Spectator password required or incorrect.");
        let full = connect_check("deathmatch", "\\spectator\\1", "", "", 2, false, 2);
        assert_eq!(full.reason, "Server spectator limit is full.");
    }

    #[test]
    fn changed_cases() {
        let state = userinfo_changed(
            "\\name\\LongNameThatExceedsFifteen\\fov\\100\\hand\\1\\gender\\f",
            "coop",
            0,
        );
        assert_eq!(state.name.len(), 15);
        assert_eq!(state.fov, 100);
        assert_eq!(state.hand, "left");
        assert_eq!(state.gender, "female");
        // invalid source falls back
        let state = userinfo_changed("bad;semicolon", "coop", 0);
        assert_eq!(state.name, "badinfo");
        // fov clamps
        assert_eq!(userinfo_changed("\\fov\\500", "coop", 0).fov, 160);
        assert_eq!(userinfo_changed("\\fov\\0", "coop", 0).fov, 90);
        assert_eq!(userinfo_changed("\\fov\\120", "deathmatch", 32768).fov, 90);
        assert_eq!(userinfo_changed("\\hand\\2", "coop", 0).hand, "center");
        assert_eq!(userinfo_changed("\\hand\\9", "coop", 0).hand, "right");
        assert!(userinfo_changed("\\spectator\\1", "deathmatch", 0).requested_spectator);
        assert_eq!(death_animation_frame(false, 0), (177, 183));
        assert_eq!(toss_spread(true, false), 22.5);
        assert_eq!(toss_spread(false, true), 12.5);
        assert!(toss_eligible("deathmatch", true, false, true));
        assert_eq!(CARRY_FLAGS, 4144);
    }
}

// ---------------------------------------------------------------------------
// Live wiring (`src/content/q2/base/player/spawns.ts` + `index.ts` host seams).
// ---------------------------------------------------------------------------

/// `q2SpawnOrigin`: spot origin plus 10 units up.
pub fn spawn_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 10.0]
}

/// Source-slot ordering for `q2EntitiesNamed` (ascending slot).
pub fn order_by_source_slot(entries: &mut Vec<(i32, String)>) {
    entries.sort_by(|a, b| a.0.cmp(&b.0));
}

/// Closest live-player distance to a spot (`q2PlayersRange`).
/// `player_origins` holds only live, connected origins; empty -> 9999999.
pub fn players_range(spot: [f64; 3], player_origins: &[[f64; 3]]) -> f64 {
    if player_origins.is_empty() {
        return 9999999.0;
    }
    let mut closest = f64::INFINITY;
    for &o in player_origins {
        let d = ((o[0] - spot[0]).powi(2) + (o[1] - spot[1]).powi(2) + (o[2] - spot[2]).powi(2)).sqrt();
        if d < closest {
            closest = d;
        }
    }
    if closest.is_infinite() {
        9999999.0
    } else {
        closest
    }
}

/// Deathmatch spot selection (`selectQ2Spawn`).
/// `ranges` one per spot in source order. `dm512` is the `& 512` flag.
/// Returns the chosen index, or None when no spots.
pub fn select_deathmatch_spot(ranges: &[f64], dm512: bool, random: f64) -> Option<usize> {
    if ranges.is_empty() {
        return None;
    }
    if dm512 {
        // Farthest spot wins; first spot is the fallback.
        let mut best = 0.0;
        let mut chosen = 0usize;
        for (i, &r) in ranges.iter().enumerate() {
            if r > best {
                best = r;
                chosen = i;
            }
        }
        return Some(chosen);
    }
    // Non-512 path: exclude the two closest, then random among the rest.
    let mut first_idx = 0usize;
    let mut second_idx = 0usize;
    let mut first_range = 99999.0;
    let mut second_range = 99999.0;
    for (i, &r) in ranges.iter().enumerate() {
        if r < first_range {
            first_range = r;
            first_idx = i;
        } else if r < second_range {
            second_range = r;
            second_idx = i;
        }
    }
    let len = ranges.len();
    let count = if len <= 2 { len } else { len - 2 };
    if count == 0 {
        return None;
    }
    let mut selection = (random * count as f64).floor() as usize;
    for i in 0..len {
        if len > 2 && (i == first_idx || i == second_idx) {
            selection += 1;
        }
        if selection == 0 {
            return Some(i);
        }
        selection -= 1;
    }
    ranges.first().map(|_| 0)
}

/// Coop spot index for a player slot (`slot - 1`), None when out of range.
pub fn select_coop_spot(slot: i32, count: usize) -> Option<usize> {
    if slot <= 0 {
        return None;
    }
    let idx = (slot - 1) as usize;
    if idx < count {
        Some(idx)
    } else {
        None
    }
}

/// `SP_CreateCoopSpots` authored origins (source values).
pub const COOP_SPOT_ORIGINS: [[f64; 3]; 3] = [
    [124.0, -164.0, 80.0],
    [252.0, -164.0, 80.0],
    [316.0, -164.0, 80.0],
];

/// One `q2KillBox` trace iteration outcome (host supplies the trace).
/// `Finish(result)` is the loop return (`!startSolid` on a miss,
/// `false` when the damaged target is still solid); `Damage(actor)` applies
/// the 100000/21/32 hit, then the host calls `kill_box_after_damage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxStep {
    Finish(bool),
    Damage(u32),
}

/// `q2KillBox` trace step.
pub fn kill_box_step(hit_actor: Option<u32>, start_solid: bool) -> KillBoxStep {
    match hit_actor {
        None => KillBoxStep::Finish(!start_solid),
        Some(actor) => KillBoxStep::Damage(actor),
    }
}

/// `q2KillBox` verdict after the damage: stop with `false` when the target
/// is still live as a non-`none` solid (or has no entity), else loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxVerdict {
    Stop(bool),
    Loop,
}

/// Post-damage `q2KillBox` check (`isLive` + solid query, host-supplied).
pub fn kill_box_after_damage(is_live: bool, has_entity: bool, solid_is_none: bool) -> KillBoxVerdict {
    if is_live && (!has_entity || !solid_is_none) {
        KillBoxVerdict::Stop(false)
    } else {
        KillBoxVerdict::Loop
    }
}

// ---------------------------------------------------------------------------
// Spawn placement + per-frame lifecycle (`index.ts`).
// ---------------------------------------------------------------------------

/// Host-selected spawn override (`hooks.selectSpawn`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectedSpawn {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// Resolved landmark landing (`placeQ2Landmark`, host-composed over the
/// landmark traces; see `q2_landmarks::place_q2_landmark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkLanding {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
}

/// `spawnPlacement` result: final origin, face angles, velocity, and
/// whether the frame arrived by landmark free-fall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnPlacement {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub from_landmark: bool,
}

/// `spawnPlacement` sequencing: a selected override wins with zero velocity
/// and no landmark state; otherwise the spot (or landmark) origin lifts one
/// more unit with angle normalization (spot yaw only, or pitch / 3).
pub fn spawn_placement(
    selected: Option<SelectedSpawn>,
    spot_origin: [f64; 3],
    spot_angles: [f64; 3],
    landmark: Option<LandmarkLanding>,
) -> SpawnPlacement {
    if let Some(picked) = selected {
        return SpawnPlacement {
            origin: picked.origin,
            angles: picked.angles,
            velocity: [0.0, 0.0, 0.0],
            from_landmark: false,
        };
    }
    match landmark {
        Some(landing) => SpawnPlacement {
            origin: [landing.origin[0], landing.origin[1], landing.origin[2] + 1.0],
            angles: [landing.angles[0] / 3.0, landing.angles[1], landing.angles[2]],
            velocity: landing.velocity,
            from_landmark: true,
        },
        None => SpawnPlacement {
            origin: crate::q2_spawns::q2_spawn_origin(spot_origin),
            angles: [0.0, spot_angles[1], 0.0],
            velocity: [0.0, 0.0, 0.0],
            from_landmark: false,
        },
    }
}

/// Per-frame plan (`beginFrame` routing; weapon ticks, respawns and trail
/// emits are host actions). All applicable flags fire, in TS order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeginFramePlan {
    pub intermission: bool,
    pub spectator_respawn: bool,
    pub weapon_tick: bool,
    pub dead_respawn: bool,
    pub trail: bool,
    pub clear_latch: bool,
}

/// `Q2Players::beginFrame` decision ordering.
#[allow(clippy::too_many_arguments)]
pub fn begin_frame_plan(
    mode: &str,
    intermission: bool,
    requested_spectator: bool,
    spectator: bool,
    now: f64,
    respawn_time: f64,
    dead: bool,
    use_q2_weapons: bool,
    deathmatch_flags: i32,
    latched_buttons: i32,
) -> BeginFramePlan {
    let mut plan = BeginFramePlan::default();
    if intermission {
        plan.intermission = true;
        return plan;
    }
    if mode == "deathmatch" && requested_spectator != spectator && (now - respawn_time) >= 5.0 {
        plan.spectator_respawn = true;
        return plan;
    }
    plan.weapon_tick = use_q2_weapons && !spectator;
    if dead {
        plan.dead_respawn = now > respawn_time
            && crate::q2_character::respawn_ready(mode == "deathmatch", deathmatch_flags, latched_buttons);
        return plan;
    }
    // Non-deathmatch emits a trail, then clears the button latch.
    plan.trail = mode != "deathmatch";
    plan.clear_latch = true;
    plan
}

/// `disconnect` print + state plan. The logout effect, entity hide/solid
/// writes and map removal are host actions.
#[derive(Clone, Debug, PartialEq)]
pub struct DisconnectPlan {
    pub print_message: String,
    pub emit_userinfo_blank: bool,
    pub entity_visible: bool,
}

/// `Q2Players::disconnect` plan.
pub fn disconnect_plan(name: &str) -> DisconnectPlan {
    DisconnectPlan {
        print_message: format!("{name} disconnected\n"),
        emit_userinfo_blank: true,
        entity_visible: false,
    }
}

/// `copyToBodyQueue` corpse index advance (mod 8).
pub fn next_corpse_index(current: i32) -> i32 {
    (current + 1) % 8
}

/// `death` gib gate: health < -40 with flag 0x10000 clear.
pub fn gib_gate(health: f64, flags: i32) -> bool {
    health < -40.0 && (flags & 0x10000) == 0
}

/// `recordDeath` respawn time (`now + 1`).
pub fn death_respawn_time(now: f64) -> f64 {
    now + 1.0
}

/// Killer yaw from attacker/inflictor origins (`recordDeath`).
pub fn killer_yaw(victim: [f64; 3], killer: [f64; 3], fallback_yaw: f64) -> f64 {
    let dy = killer[1] - victim[1];
    let dx = killer[0] - victim[0];
    if dx == 0.0 && dy == 0.0 {
        return fallback_yaw;
    }
    let deg = (dy.atan2(dx) * 180.0 / std::f64::consts::PI + 360.0) % 360.0;
    deg
}

/// Chase next target by slot (`chase`): steps from the old target's slot.
pub fn chase_next_slot(
    candidates: &[(i32, u32)],
    old_slot: Option<i32>,
    direction: i32,
) -> Option<u32> {
    if candidates.is_empty() {
        return None;
    }
    let mut sorted = candidates.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    match old_slot {
        None => {
            if direction > 0 {
                sorted.first().map(|&(_, a)| a)
            } else {
                sorted.last().map(|&(_, a)| a)
            }
        }
        Some(slot) => {
            if direction > 0 {
                sorted.iter().find(|(s, _)| *s > slot).map(|&(_, a)| a).or_else(|| sorted.first().map(|&(_, a)| a))
            } else {
                sorted
                    .iter()
                    .rev()
                    .find(|(s, _)| *s < slot)
                    .map(|&(_, a)| a)
                    .or_else(|| sorted.last().map(|&(_, a)| a))
            }
        }
    }
}

/// `putInServer` reset plan (host locates bodies/solid/motion).
#[derive(Clone, Debug, PartialEq)]
pub struct PutInServerReset {
    pub dead: bool,
    pub gibbed: bool,
    pub old_water_level: i32,
    pub air_finished_offset: f64,
    pub drown_damage: i32,
    pub damage_alpha: f64,
    pub bonus_alpha: f64,
    pub fall_time: f64,
    pub bob_time: f64,
    pub animation_priority: i32,
    pub animation_end: i32,
    pub spectator: bool,
    pub noclip: bool,
    pub visible: bool,
    pub view_height: f64,
    pub frame: i32,
    pub old_frame: i32,
    pub effects: i32,
}

/// `putInServer` pure reset defaults (`index.ts` `putInServer`).
pub fn put_in_server_reset(spectator: bool, rerelease: bool) -> PutInServerReset {
    PutInServerReset {
        dead: false,
        gibbed: false,
        old_water_level: 0,
        air_finished_offset: 12.0,
        drown_damage: 2,
        damage_alpha: 0.0,
        bonus_alpha: 0.0,
        fall_time: 0.0,
        bob_time: 0.0,
        animation_priority: 0,
        animation_end: 39,
        spectator,
        noclip: spectator,
        visible: !spectator,
        view_height: 22.0,
        frame: 0,
        old_frame: -1,
        effects: 0,
    }
    .with_render_flags(rerelease)
}

impl PutInServerReset {
    fn with_render_flags(mut self, rerelease: bool) -> Self {
        let _ = rerelease; // render flags are host-side (`rerelease ? 32768 : 0`)
        self
    }
}

/// `endDeathmatchLevel` map rotation (classic vs rerelease shuffle).
/// Host supplies the shuffled list when rerelease shuffle applies.
pub fn next_deathmatch_map(
    current: &str,
    map_list: &[String],
    shuffle_after: Option<Vec<String>>,
    next_map_fallback: String,
) -> String {
    if let Some(shuffled) = shuffle_after {
        return shuffled.first().cloned().unwrap_or_else(|| current.to_string());
    }
    if let Some(pos) = map_list.iter().position(|m| m.to_lowercase() == current.to_lowercase()) {
        if !map_list.is_empty() {
            return map_list[(pos + 1) % map_list.len()].clone();
        }
    }
    if !next_map_fallback.is_empty() {
        next_map_fallback
    } else {
        current.to_string()
    }
}
