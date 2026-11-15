// SPDX-License-Identifier: GPL-2.0-or-later
//! App match modes. Pure core of `app/bootstrap/match-modes.ts`.
//! Map availability is a pure classname check; richer geometry validation
//! stays host-bound.

/// Match mode selection.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeSelection {
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub mode: String,
    pub rules: String,
}

/// Match mode availability error, if any.
pub fn match_mode_unavailable(selection: &ModeSelection) -> Option<&'static str> {
    let family = selection.family.as_str();
    let mode = selection.mode.as_str();
    match selection.rules.as_str() {
        "standard" | "tag" | "deathball" => None,
        "horde" => {
            if family == "q3" {
                None
            } else if mode == "deathmatch" {
                Some("Horde requires single player or cooperative mode")
            } else {
                None
            }
        }
        "ctf" | "lmctf" => {
            if family == "q3" || family == "q1" {
                None
            } else if family != "q2" {
                Some("These match rules require a Quake II source game")
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Map availability error for a mode, if any.
pub fn match_map_unavailable(selection: &ModeSelection, classnames: &[&str]) -> Option<String> {
    if let Some(unavailable) = match_mode_unavailable(selection) {
        return Some(unavailable.to_string());
    }
    let has = |name: &str| classnames.contains(&name);
    let family = selection.family.as_str();
    let rules = selection.rules.as_str();
    if rules == "deathball" && family != "q2" {
        if !has("info_player_deathmatch") {
            return Some("DeathBall map is missing: info_player_deathmatch".to_string());
        }
    } else if rules == "deathball" {
        let required = [
            "dm_dball_ball",
            "dm_dball_ball_start",
            "dm_dball_goal",
            "dm_dball_team1_start",
            "dm_dball_team2_start",
        ];
        let missing: Vec<&str> = required.iter().filter(|name| !has(name)).copied().collect();
        if !missing.is_empty() {
            return Some(format!("DeathBall map is missing: {}", missing.join(", ")));
        }
    }
    if rules == "horde"
        && family != "q3"
        && (!has("horde_manager")
            || !classnames
                .iter()
                .any(|name| name.starts_with("info_monster_start")))
    {
        return Some(
            "Horde requires an authored horde_manager and monster spawn points".to_string(),
        );
    }
    if rules == "lmctf" && family != "q2" {
        if !has("info_player_deathmatch") {
            return Some("LMCTF map is missing: info_player_deathmatch".to_string());
        }
    } else if rules == "ctf" || rules == "lmctf" {
        let flags: [&str; 2] = if family == "q3" {
            ["team_CTF_redflag", "team_CTF_blueflag"]
        } else {
            ["item_flag_team1", "item_flag_team2"]
        };
        let missing: Vec<&str> = flags.iter().filter(|name| !has(name)).copied().collect();
        if !missing.is_empty() && !has("info_player_deathmatch") {
            return Some(format!("CTF map is missing: {}", missing.join(", ")));
        }
    }
    if selection.mode == "deathmatch"
        && rules != "deathball"
        && !has("info_player_deathmatch")
        && !(family == "q3" && has("team_CTF_redplayer") && has("team_CTF_blueplayer"))
    {
        return Some("Deathmatch requires an authored player spawn".to_string());
    }
    None
}

#[cfg(test)]
mod mode_tests {
    use super::*;

    fn selection(family: &str, mode: &str, rules: &str) -> ModeSelection {
        ModeSelection {
            family: family.to_string(),
            edition: "rerelease".to_string(),
            campaign: "base".to_string(),
            mode: mode.to_string(),
            rules: rules.to_string(),
        }
    }

    #[test]
    fn mode_gates() {
        assert_eq!(
            match_mode_unavailable(&selection("q1", "deathmatch", "standard")),
            None
        );
        assert_eq!(
            match_mode_unavailable(&selection("q1", "deathmatch", "horde")),
            Some("Horde requires single player or cooperative mode")
        );
        assert_eq!(
            match_mode_unavailable(&selection("q3", "deathmatch", "horde")),
            None
        );
        assert_eq!(
            match_mode_unavailable(&selection("q1", "deathmatch", "ctf")),
            None
        );
        assert_eq!(
            match_mode_unavailable(&selection("q3", "deathmatch", "lmctf")),
            None
        );
        assert_eq!(
            match_mode_unavailable(&selection("q2", "deathmatch", "ctf")),
            None
        );
        assert_eq!(
            match_mode_unavailable(&selection("q1", "deathmatch", "tag")),
            None
        );
    }

    #[test]
    fn map_gates() {
        let deathball = selection("q2", "deathmatch", "deathball");
        assert!(match_map_unavailable(
            &deathball,
            &[
                "dm_dball_ball",
                "dm_dball_ball_start",
                "dm_dball_goal",
                "dm_dball_team1_start",
                "dm_dball_team2_start",
            ]
        )
        .is_none());
        let missing = match_map_unavailable(&deathball, &["dm_dball_ball"]).unwrap();
        assert!(missing.contains("dm_dball_goal"));
        let ctf = selection("q2", "deathmatch", "ctf");
        assert!(match_map_unavailable(&ctf, &["info_player_deathmatch"]).is_none());
        let dm = selection("q2", "deathmatch", "standard");
        assert!(match_map_unavailable(&dm, &["info_player_deathmatch"]).is_none());
        let missing = match_map_unavailable(&dm, &[]).unwrap();
        assert_eq!(missing, "Deathmatch requires an authored player spawn");
    }
}
