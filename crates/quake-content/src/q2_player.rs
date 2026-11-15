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
