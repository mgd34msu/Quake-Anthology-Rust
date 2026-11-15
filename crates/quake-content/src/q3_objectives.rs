// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 objective placement kernels. Pure core of
//! `src/content/q3/team-arena/objective-placement.ts` and the alias table
//! of `foreign-objectives.ts`: required objective classnames per mode and
//! foreign classname translation.

pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;

/// Required objective classnames for a mode, or None for unsupported
/// product/mode combinations.
pub fn required_objectives(missionpack: bool, game_type: i32) -> Option<&'static [&'static str]> {
    match game_type {
        GT_FFA | GT_TOURNAMENT | GT_SINGLE_PLAYER | GT_TEAM => Some(&[]),
        GT_CTF => Some(&["team_CTF_redflag", "team_CTF_blueflag"]),
        GT_1FCTF => {
            if missionpack {
                Some(&[
                    "team_CTF_redflag",
                    "team_CTF_blueflag",
                    "team_CTF_neutralflag",
                ])
            } else {
                None
            }
        }
        GT_OBELISK => {
            if missionpack {
                Some(&["team_redobelisk", "team_blueobelisk"])
            } else {
                None
            }
        }
        GT_HARVESTER => {
            if missionpack {
                Some(&["team_redobelisk", "team_blueobelisk", "team_neutralobelisk"])
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Missing objective classnames from a placement set.
pub fn missing_objectives(required: &[&str], present: &[&str]) -> Vec<String> {
    required
        .iter()
        .filter(|classname| !present.contains(classname))
        .map(|classname| classname.to_string())
        .collect()
}

/// Whether obelisk modes use obelisk classnames for flags.
pub fn uses_obelisks(game_type: i32) -> bool {
    game_type == GT_OBELISK || game_type == GT_HARVESTER
}

/// Foreign classname translation: returns the replacement for known
/// aliases (flag/spawn roles) or the input when unmapped.
pub fn foreign_alias(classname: &str, obelisks: bool) -> Option<&'static str> {
    match classname {
        "item_flag_team1" => Some(if obelisks {
            "team_redobelisk"
        } else {
            "team_CTF_redflag"
        }),
        "item_flag_team2" => Some(if obelisks {
            "team_blueobelisk"
        } else {
            "team_CTF_blueflag"
        }),
        "info_player_team1" => Some("team_CTF_redplayer"),
        "info_player_team2" => Some("team_CTF_blueplayer"),
        "info_player_coop" => Some("info_player_deathmatch"),
        "info_player_start2" => Some("info_player_deathmatch"),
        "info_player_start" => Some("info_player_deathmatch"),
        _ => None,
    }
}

/// Spawn companion for a translated team player classname.
pub fn spawn_companion(player_classname: &str) -> Option<&'static str> {
    match player_classname {
        "team_CTF_redplayer" => Some("team_CTF_redspawn"),
        "team_CTF_blueplayer" => Some("team_CTF_bluespawn"),
        _ => None,
    }
}

#[cfg(test)]
mod q3_objective_placement_tests {
    use super::*;

    #[test]
    fn required_sets() {
        assert_eq!(required_objectives(false, GT_FFA), Some(&[][..]));
        assert_eq!(required_objectives(false, GT_TEAM), Some(&[][..]));
        assert_eq!(
            required_objectives(false, GT_CTF),
            Some(&["team_CTF_redflag", "team_CTF_blueflag"][..])
        );
        assert_eq!(required_objectives(false, GT_1FCTF), None);
        assert_eq!(
            required_objectives(true, GT_1FCTF),
            Some(
                &[
                    "team_CTF_redflag",
                    "team_CTF_blueflag",
                    "team_CTF_neutralflag"
                ][..]
            )
        );
        assert_eq!(
            required_objectives(true, GT_OBELISK),
            Some(&["team_redobelisk", "team_blueobelisk"][..])
        );
        assert_eq!(
            required_objectives(true, GT_HARVESTER),
            Some(&["team_redobelisk", "team_blueobelisk", "team_neutralobelisk"][..])
        );
        assert_eq!(required_objectives(false, GT_HARVESTER), None);
        assert_eq!(required_objectives(true, 99), None);
        assert!(uses_obelisks(GT_OBELISK));
        assert!(uses_obelisks(GT_HARVESTER));
        assert!(!uses_obelisks(GT_CTF));
    }

    #[test]
    fn missing_and_aliases() {
        assert!(missing_objectives(&["a", "b"], &["a", "b"]).is_empty());
        assert_eq!(missing_objectives(&["a", "b"], &["a"]), vec!["b"]);
        assert_eq!(missing_objectives(&["a", "b"], &[]), vec!["a", "b"]);
        assert_eq!(
            foreign_alias("item_flag_team1", false),
            Some("team_CTF_redflag")
        );
        assert_eq!(
            foreign_alias("item_flag_team1", true),
            Some("team_redobelisk")
        );
        assert_eq!(
            foreign_alias("item_flag_team2", true),
            Some("team_blueobelisk")
        );
        assert_eq!(
            foreign_alias("info_player_team1", false),
            Some("team_CTF_redplayer")
        );
        assert_eq!(
            foreign_alias("info_player_coop", false),
            Some("info_player_deathmatch")
        );
        assert_eq!(
            foreign_alias("info_player_start", false),
            Some("info_player_deathmatch")
        );
        assert_eq!(foreign_alias("team_CTF_redflag", false), None);
        assert_eq!(
            spawn_companion("team_CTF_redplayer"),
            Some("team_CTF_redspawn")
        );
        assert_eq!(
            spawn_companion("team_CTF_blueplayer"),
            Some("team_CTF_bluespawn")
        );
        assert_eq!(spawn_companion("other"), None);
    }
}
