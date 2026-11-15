// SPDX-License-Identifier: GPL-2.0-or-later
//! Match mode and map admission.
//! Pure core of `src/app/bootstrap/match-modes.ts`: which rule sets a
//! game family supports, and which authored classnames a map needs.

/// Match mode selection.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchModeSelection {
    pub family: String,
    pub mode: String,
    pub rules: String,
}

/// `matchModeUnavailable`.
pub fn match_mode_unavailable(selection: &MatchModeSelection) -> Option<String> {
    let MatchModeSelection { family, mode, rules } = selection;
    let family = family.as_str();
    let mode = mode.as_str();
    let rules = rules.as_str();
    if rules == "standard" {
        return None;
    }
    if rules == "horde" {
        return if family == "q3" {
            None
        } else if mode == "deathmatch" {
            Some("Horde requires single player or cooperative mode".to_string())
        } else {
            None
        };
    }
    if rules == "tag" || rules == "deathball" {
        return None;
    }
    if (rules == "ctf" || rules == "lmctf") && (family == "q3" || family == "q1") {
        return None;
    }
    if family != "q2" {
        return Some("These match rules require a Quake II source game".to_string());
    }
    None
}

/// `matchMapUnavailable`.
pub fn match_map_unavailable(selection: &MatchModeSelection, classnames: &[&str]) -> Option<String> {
    let unavailable = match_mode_unavailable(selection);
    if unavailable.is_some() {
        return unavailable;
    }
    let has = |name: &str| classnames.iter().any(|entry| *entry == name);
    if selection.rules == "deathball" && selection.family != "q2" {
        if !has("info_player_deathmatch") {
            return Some("DeathBall map is missing: info_player_deathmatch".to_string());
        }
    } else if selection.rules == "deathball" {
        let required = ["dm_dball_ball", "dm_dball_ball_start", "dm_dball_goal", "dm_dball_team1_start", "dm_dball_team2_start"];
        let missing: Vec<&str> = required.iter().copied().filter(|name| !has(name)).collect();
        if !missing.is_empty() {
            return Some(format!("DeathBall map is missing: {}", missing.join(", ")));
        }
    }
    if selection.rules == "horde"
        && selection.family != "q3"
        && (!has("horde_manager") || !classnames.iter().any(|name| name.starts_with("info_monster_start")))
    {
        return Some("Horde requires an authored horde_manager and monster spawn points".to_string());
    }
    if selection.rules == "lmctf" && selection.family != "q2" {
        if !has("info_player_deathmatch") {
            return Some("LMCTF map is missing: info_player_deathmatch".to_string());
        }
    } else if selection.rules == "ctf" || selection.rules == "lmctf" {
        let flags: &[&str] = if selection.family == "q3" {
            &["team_CTF_redflag", "team_CTF_blueflag"]
        } else {
            &["item_flag_team1", "item_flag_team2"]
        };
        let missing: Vec<&str> = flags.iter().copied().filter(|name| !has(name)).collect();
        if !missing.is_empty() && !has("info_player_deathmatch") {
            return Some(format!("CTF map is missing: {}", missing.join(", ")));
        }
    }
    if selection.mode == "deathmatch"
        && selection.rules != "deathball"
        && !has("info_player_deathmatch")
        && !(selection.family == "q3" && has("team_CTF_redplayer") && has("team_CTF_blueplayer"))
    {
        return Some("Deathmatch requires an authored player spawn".to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(family: &str, mode: &str, rules: &str) -> MatchModeSelection {
        MatchModeSelection { family: family.to_string(), mode: mode.to_string(), rules: rules.to_string() }
    }

    #[test]
    fn mode_admission_matrix() {
        assert_eq!(match_mode_unavailable(&selection("q1", "deathmatch", "standard")), None);
        assert_eq!(match_mode_unavailable(&selection("q3", "deathmatch", "horde")), None);
        assert_eq!(
            match_mode_unavailable(&selection("q2", "deathmatch", "horde")),
            Some("Horde requires single player or cooperative mode".to_string())
        );
        assert_eq!(match_mode_unavailable(&selection("q2", "coop", "horde")), None);
        assert_eq!(match_mode_unavailable(&selection("q1", "deathmatch", "ctf")), None);
        // horde on q1 deathmatch: the horde branch returns the single/coop message first? no —
        // TS: horde requires q3 OR (mode != deathmatch) ... recheck: family q1 + deathmatch -> message
        assert_eq!(
            match_mode_unavailable(&selection("q1", "deathmatch", "horde")),
            Some("Horde requires single player or cooperative mode".to_string())
        );
        // singleplayer horde on q2: mode is not deathmatch, so no message
        assert_eq!(match_mode_unavailable(&selection("q2", "singleplayer", "horde")), None);
        // foreign families without q3 admission require Q2
        let message = match_mode_unavailable(&selection("q1", "singleplayer", "ctf"));
        assert_eq!(message, None);
    }

    #[test]
    fn deathball_maps() {
        let q2 = selection("q2", "deathmatch", "deathball");
        assert!(match_map_unavailable(&q2, &["dm_dball_ball", "dm_dball_ball_start", "dm_dball_goal", "dm_dball_team1_start"]).is_some());
        assert_eq!(
            match_map_unavailable(&q2, &["dm_dball_ball", "dm_dball_ball_start", "dm_dball_goal", "dm_dball_team1_start", "dm_dball_team2_start"]),
            None
        );
        let foreign = selection("q1", "deathmatch", "deathball");
        assert_eq!(
            match_map_unavailable(&foreign, &[]),
            Some("DeathBall map is missing: info_player_deathmatch".to_string())
        );
        assert_eq!(match_map_unavailable(&foreign, &["info_player_deathmatch"]), None);
    }

    #[test]
    fn horde_and_ctf_maps() {
        let horde = selection("q1", "coop", "horde");
        assert!(match_map_unavailable(&horde, &["horde_manager"]).is_some());
        assert_eq!(match_map_unavailable(&horde, &["horde_manager", "info_monster_start"]), None);
        let ctf = selection("q3", "deathmatch", "ctf");
        // flags present: mode check still runs for deathmatch (flags are not spawns)
        assert_eq!(match_map_unavailable(&ctf, &["team_CTF_redflag", "team_CTF_blueflag", "info_player_deathmatch"]), None);
        assert_eq!(match_map_unavailable(&ctf, &["info_player_deathmatch"]), None);
        assert!(match_map_unavailable(&ctf, &[]).is_some());
        assert_eq!(
            match_map_unavailable(&selection("q3", "deathmatch", "standard"), &[]),
            Some("Deathmatch requires an authored player spawn".to_string())
        );
    }
}
