// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player index kernels. Pure core of
//! `src/content/q2/base/player/index.ts` (userinfo parsing and admission
//! types). The `Q2Players` class lifecycle stays host-bound.

/// Parse Quake userinfo into key/value pairs (first occurrence wins).
pub fn q2_userinfo(source: &str) -> Vec<(String, String)> {
    let stripped = source.strip_prefix('\\').unwrap_or(source);
    let tokens: Vec<&str> = stripped.split('\\').collect();
    let mut result: Vec<(String, String)> = Vec::new();
    let mut index = 0;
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

/// Userinfo integer read (parseInt base 10, NaN -> 0).
pub fn info_number(value: Option<&str>) -> i32 {
    value.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)
}

/// Connection admission result.
#[derive(Debug, Clone, PartialEq)]
pub enum Connection {
    Allowed { userinfo: String },
    Refused { userinfo: String, reason: String },
}

/// Player admission request.
#[derive(Debug, Clone, PartialEq)]
pub struct Admission {
    pub slot: usize,
    pub userinfo: String,
    pub initialize_inventory: bool,
    pub use_q2_weapons: bool,
    pub use_q2_inventory: bool,
}

/// Intermission state.
#[derive(Debug, Clone, PartialEq)]
pub enum Intermission {
    Playing,
    Intermission {
        map: String,
        started: f64,
        exit: bool,
    },
}

// ---------------------------------------------------------------------------
// Lifecycle execution kernels (`Q2Players` / `Q2RereleasePlayers`
// admission/connection/intermission). The director in `q2_player` owns
// the live state table; these pure helpers carry the exact branch math
// (rerelease connect bypass, rerelease userinfo caps, intermission exit,
// deathmatch rotation) so both the director and other hosts share one
// implementation.
// ---------------------------------------------------------------------------

use crate::q2_player::userinfo_get;

/// Rerelease userinfo execution (`Q2RereleasePlayers.userinfoChanged`).
#[derive(Debug, Clone, PartialEq)]
pub struct RereleaseUserinfoState {
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub requested_spectator: bool,
    pub fov: i32,
    pub hand: String,
    pub bob_skip: bool,
    pub auto_switch: i32,
    pub auto_shield: i32,
    pub dogtag: String,
    pub display_name: String,
}

/// Rerelease connect (`Q2RereleasePlayers.connect`): no ban check,
/// password bypassed for bots (`(spectator || !isBot)` gate).
/// `spectator_count` is the live requested-spectator count.
pub fn connect_rerelease(
    mode: &str,
    userinfo: &str,
    password: &str,
    spectator_password: &str,
    max_spectators: i32,
    is_bot: bool,
    spectator_count: i32,
) -> Connection {
    let info = q2_userinfo(userinfo);
    let spectator = mode == "deathmatch"
        && userinfo_get(&info, "spectator").is_some_and(|v| !v.is_empty() && v != "0");
    let want = if spectator {
        spectator_password
    } else {
        password
    };
    let got = userinfo_get(&info, if spectator { "spectator" } else { "password" });
    let mut reason = String::new();
    if (spectator || !is_bot) && !want.is_empty() && want != "none" && got != Some(want) {
        reason = if spectator {
            "Spectator password required or incorrect.".to_string()
        } else {
            "Password required or incorrect.".to_string()
        };
    } else if spectator && spectator_count >= max_spectators {
        reason = "Server spectator limit is full.".to_string();
    }
    if reason.is_empty() {
        Connection::Allowed {
            userinfo: userinfo.to_string(),
        }
    } else {
        let mut pairs: Vec<(String, String)> = info
            .into_iter()
            .filter(|(k, _)| k != "rejmsg")
            .collect();
        pairs.push(("rejmsg".to_string(), reason.clone()));
        let joined = pairs
            .iter()
            .map(|(k, v)| format!("\\{}\\{}", k, v))
            .collect::<Vec<_>>()
            .join("");
        Connection::Refused {
            userinfo: joined,
            reason,
        }
    }
}

/// Rerelease userinfo (`Q2RereleasePlayers.userinfoChanged`): 2047 cap,
/// name 31 (default `badinfo`), skin default `male/grunt`, fov clamp
/// 1..160 (`max(1, min(160, ...))`), hand clamp 0..2, extras
/// `bobskip`/`autoswitch`/`autoshield`/`dogtag`, display name `##Pslot`
/// unless server-flagged (flag 16).
pub fn userinfo_changed_rerelease(
    source: &str,
    mode: &str,
    slot: i32,
    server_flagged: bool,
) -> RereleaseUserinfoState {
    let userinfo: String = source.chars().take(2047).collect();
    let info = q2_userinfo(&userinfo);
    let raw_name = userinfo_get(&info, "name").unwrap_or("badinfo");
    let name: String = raw_name.chars().take(31).collect();
    let name = if name.is_empty() {
        "badinfo".to_string()
    } else {
        name
    };
    let skin = userinfo_get(&info, "skin").unwrap_or("male/grunt").to_string();
    let requested_spectator = mode == "deathmatch"
        && userinfo_get(&info, "spectator").is_some_and(|v| !v.is_empty() && v != "0");
    let fov_raw = info_number(userinfo_get(&info, "fov"));
    let fov = fov_raw.clamp(1, 160);
    let hand_raw = info_number(userinfo_get(&info, "hand")).clamp(0, 2);
    let hand = match hand_raw {
        1 => "left".to_string(),
        2 => "center".to_string(),
        _ => "right".to_string(),
    };
    let bob_skip = userinfo_get(&info, "bobskip").is_some_and(|v| v.starts_with('1'));
    let auto_switch = match info_number(userinfo_get(&info, "autoswitch")).clamp(0, 3) {
        1 => 1,
        2 => 2,
        3 => 3,
        _ => 0,
    };
    let auto_shield = if info.iter().any(|(k, _)| k == "autoshield") {
        info_number(userinfo_get(&info, "autoshield"))
    } else {
        -1
    };
    let dogtag = userinfo_get(&info, "dogtag").unwrap_or("").to_string();
    let display_name = if server_flagged {
        name.clone()
    } else {
        format!("##P{slot}")
    };
    RereleaseUserinfoState {
        userinfo,
        name,
        skin,
        requested_spectator,
        fov,
        hand,
        bob_skip,
        auto_switch,
        auto_shield,
        dogtag,
        display_name,
    }
}

/// `needPassword` bitmask (classic hook).
pub fn need_password(password: &str, spectator_password: &str) -> i32 {
    let mut need = 0;
    if !password.is_empty() && password.to_ascii_lowercase() != "none" {
        need |= 1;
    }
    if !spectator_password.is_empty() && spectator_password.to_ascii_lowercase() != "none" {
        need |= 2;
    }
    need
}

/// Intermission exit flag (`beginIntermission`): `!endUnit && mode !=
/// deathmatch` where `endUnit` is `map.contains('*')`.
pub fn intermission_exit(map: &str, mode: &str) -> bool {
    let end_unit = map.contains('*');
    !end_unit && mode != "deathmatch"
}

/// Intermission camera index (`beginIntermission` authored spot pick):
/// `(floor(random * 4) & 3) % len`; None when no spots.
pub fn intermission_camera_index(count: usize, random: f64) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let pick = (random * 4.0).floor() as i64 & 3;
    Some((pick as usize) % count)
}

/// Whether the intermission exit must still run `endFrame` sweeps
/// before the level transition (`checkRules` intermission leg).
/// Live `landmark` gates the first sweep; both sweeps run before
/// `prepareLevelChange`.
pub fn intermission_exit_sweeps(hit_landmark: bool) -> (bool, bool) {
    // (first_sweep_without_landmark, second_sweep_after_clear). The
    // source runs the sweep first when `landmark !== null`, clears the
    // intermission, then runs it again when `landmark === null`.
    (hit_landmark, !hit_landmark)
}

/// `endDeathmatchLevel` next-map step with the rerelease shuffle tail
/// swap (first/last swap when the shuffled first equals current).
/// `shuffled` is the Fisher-Yates order (host random).
pub fn deathmatch_shuffle_next(
    current: &str,
    map_list: &[String],
    shuffle: bool,
    shuffled: Option<Vec<String>>,
) -> (Vec<String>, String) {
    if !shuffle {
        return (map_list.to_vec(), current.to_string());
    }
    if let Some(mut order) = shuffled {
        if !order.is_empty() && order[0] == current {
            if order.len() > 1 {
                let last = order.pop().unwrap();
                order.insert(0, last);
            }
        }
        let next = order.first().cloned().unwrap_or_else(|| current.to_string());
        (order, next)
    } else {
        (map_list.to_vec(), current.to_string())
    }
}

/// `scoreboard` row sort + top-12 slice over a snapshot table.
/// `rows` is `(slot, name, score, ping, entered_at, spectator, connected)`.
pub fn scoreboard_snapshot(
    rows: &[(i32, &str, i32, i32, f64, bool, bool)],
    now: f64,
    limit: usize,
) -> Vec<(i32, String, i32, i32, i32, bool)> {
    let mut table: Vec<(i32, String, i32, i32, i32, bool)> = rows
        .iter()
        .filter(|(_, _, _, _, _, spectator, connected)| *connected && !*spectator)
        .map(|(slot, name, score, ping, entered_at, spectator, _)| {
            (
                *slot,
                (*name).to_string(),
                *score,
                (*ping).min(999),
                ((now - entered_at) / 60.0).trunc() as i32,
                *spectator,
            )
        })
        .collect();
    table.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    table.truncate(limit.max(0));
    table
}

#[cfg(test)]
mod player_index_tests {
    use super::*;

    #[test]
    fn userinfo() {
        let pairs = q2_userinfo("\\name\\Foo\\dm\\1\\skin\\male");
        assert_eq!(
            pairs,
            vec![
                ("name".to_string(), "Foo".to_string()),
                ("dm".to_string(), "1".to_string()),
                ("skin".to_string(), "male".to_string()),
            ]
        );
        // First occurrence wins.
        let pairs = q2_userinfo("\\name\\A\\name\\B");
        assert_eq!(pairs, vec![("name".to_string(), "A".to_string())]);
        // No leading backslash also parses.
        let pairs = q2_userinfo("name\\Foo");
        assert_eq!(pairs, vec![("name".to_string(), "Foo".to_string())]);
        assert!(q2_userinfo("").is_empty());
        assert_eq!(info_number(Some("42")), 42);
        assert_eq!(info_number(Some("abc")), 0);
        assert_eq!(info_number(None), 0);
        assert_eq!(info_number(Some("0")), 0);
    }

    #[test]
    fn admission() {
        let admitted = Admission {
            slot: 3,
            userinfo: "\\name\\X".to_string(),
            initialize_inventory: true,
            use_q2_weapons: true,
            use_q2_inventory: false,
        };
        assert_eq!(admitted.slot, 3);
        let connection = Connection::Allowed {
            userinfo: "\\name\\X".to_string(),
        };
        assert!(matches!(connection, Connection::Allowed { .. }));
        let refused = Connection::Refused {
            userinfo: String::new(),
            reason: "full".to_string(),
        };
        assert!(matches!(refused, Connection::Refused { ref reason, .. } if reason == "full"));
        let game = Intermission::Playing;
        assert!(matches!(game, Intermission::Playing));
        let over = Intermission::Intermission {
            map: "q2dm1".to_string(),
            started: 5.0,
            exit: true,
        };
        assert!(matches!(over, Intermission::Intermission { map, .. } if map == "q2dm1"));
    }
}
