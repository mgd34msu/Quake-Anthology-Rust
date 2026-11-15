// SPDX-License-Identifier: GPL-2.0-or-later
//! App wheel + Q3 map launch kernels. Pure core of
//! `app/bootstrap/q1-wheel.ts` and `q3-map-command.ts`. Asset/event plumbing
//! stays host-bound.

/// Base Q1 wheel items (impulse 1..8).
pub const BASE_ITEMS: [&str; 8] = [
    "q1:weapon/axe",
    "q1:weapon/shotgun",
    "q1:weapon/supershotgun",
    "q1:weapon/nailgun",
    "q1:weapon/supernailgun",
    "q1:weapon/grenadelauncher",
    "q1:weapon/rocketlauncher",
    "q1:weapon/lightning",
];
/// Rogue powered wheel items (impulse 60..64).
pub const ROGUE_POWERED: [&str; 5] = [
    "q1:weapon/rogue:lava-nailgun",
    "q1:weapon/rogue:lava-supernailgun",
    "q1:weapon/rogue:multi-grenade",
    "q1:weapon/rogue:multi-rocket",
    "q1:weapon/rogue:plasma",
];

/// Wheel item for a campaign impulse.
pub fn q1_wheel_item(impulse: i32, campaign: &str) -> Option<&'static str> {
    if (1..=8).contains(&impulse) {
        return BASE_ITEMS.get((impulse - 1) as usize).copied();
    }
    match campaign {
        "hipnotic" => match impulse {
            225 => Some("q1:weapon/hipnotic:laser"),
            226 => Some("q1:weapon/hipnotic:mjolnir"),
            227 => Some("q1:weapon/hipnotic:proximity"),
            228 => Some("q1:weapon/grenadelauncher"),
            _ => None,
        },
        "mg3" => {
            if impulse == 225 {
                Some("q1:weapon/mg3:laser")
            } else {
                None
            }
        }
        "ctf" => {
            if impulse == 22 {
                Some("q1:weapon/ctf:grapple")
            } else {
                None
            }
        }
        "rogue" => {
            if impulse == 22 {
                return Some("q1:weapon/rogue:grapple");
            }
            if (60..=64).contains(&impulse) {
                return ROGUE_POWERED.get((impulse - 60) as usize).copied();
            }
            if (65..=68).contains(&impulse) {
                return BASE_ITEMS.get((impulse - 62) as usize).copied();
            }
            None
        }
        _ => None,
    }
}

/// Q3 map launch plan.
#[derive(Debug, Clone, PartialEq)]
pub struct MapLaunch {
    pub game_type: i32,
    pub kill_bots: bool,
    pub single_player: bool,
    pub max_clients: Option<i32>,
    pub cvars: Vec<(String, String)>,
}

/// Q3 map launch: single-player sets game type 2 with max 8 clients.
pub fn q3_map_launch(command: &str, current_game_type: i32) -> MapLaunch {
    let single_player = command.starts_with("sp");
    let game_type = if single_player {
        2
    } else if current_game_type == 2 {
        0
    } else {
        current_game_type
    };
    let mut cvars = vec![
        ("g_gametype".to_string(), game_type.to_string()),
        (
            "sv_cheats".to_string(),
            if command == "devmap" {
                "1".to_string()
            } else {
                "0".to_string()
            },
        ),
    ];
    if single_player {
        cvars.push(("g_doWarmup".to_string(), "0".to_string()));
        cvars.push(("sv_maxclients".to_string(), "8".to_string()));
    }
    MapLaunch {
        game_type,
        kill_bots: single_player || command == "devmap",
        single_player,
        max_clients: if single_player { Some(8) } else { None },
        cvars,
    }
}

/// Level completion source: q1 intermission/level-completed, q2 end-of-unit.
pub fn source_level_completion(source_kind: &str, event_kind: &str) -> Option<&'static str> {
    if (source_kind == "q1" && event_kind == "intermission")
        || (source_kind == "q1-session" && event_kind == "level-completed")
    {
        return Some("q1");
    }
    if source_kind == "q2-rerelease" && event_kind == "end-of-unit" {
        return Some("q2");
    }
    None
}

#[cfg(test)]
mod wheel_tests {
    use super::*;

    #[test]
    fn wheel() {
        assert_eq!(q1_wheel_item(1, "rogue"), Some("q1:weapon/axe"));
        assert_eq!(q1_wheel_item(8, "hipnotic"), Some("q1:weapon/lightning"));
        assert_eq!(q1_wheel_item(9, "rogue"), None);
        assert_eq!(
            q1_wheel_item(225, "hipnotic"),
            Some("q1:weapon/hipnotic:laser")
        );
        assert_eq!(
            q1_wheel_item(228, "hipnotic"),
            Some("q1:weapon/grenadelauncher")
        );
        assert_eq!(q1_wheel_item(225, "mg3"), Some("q1:weapon/mg3:laser"));
        assert_eq!(q1_wheel_item(22, "ctf"), Some("q1:weapon/ctf:grapple"));
        assert_eq!(q1_wheel_item(22, "rogue"), Some("q1:weapon/rogue:grapple"));
        assert_eq!(
            q1_wheel_item(60, "rogue"),
            Some("q1:weapon/rogue:lava-nailgun")
        );
        assert_eq!(q1_wheel_item(64, "rogue"), Some("q1:weapon/rogue:plasma"));
        assert_eq!(q1_wheel_item(65, "rogue"), Some("q1:weapon/nailgun"));
        assert_eq!(q1_wheel_item(68, "rogue"), Some("q1:weapon/rocketlauncher"));
        assert_eq!(q1_wheel_item(60, "hipnotic"), None);
    }

    #[test]
    fn launch() {
        let sp = q3_map_launch("spdevmap", 3);
        assert!(sp.single_player);
        assert_eq!(sp.game_type, 2);
        assert_eq!(sp.max_clients, Some(8));
        assert!(sp.kill_bots);
        assert!(sp
            .cvars
            .contains(&("sv_cheats".to_string(), "0".to_string())));
        assert!(sp
            .cvars
            .contains(&("g_doWarmup".to_string(), "0".to_string())));
        let dm = q3_map_launch("devmap", 1);
        assert!(!dm.single_player);
        assert_eq!(dm.game_type, 1);
        assert!(dm.kill_bots);
        assert!(dm
            .cvars
            .contains(&("sv_cheats".to_string(), "1".to_string())));
        let leave = q3_map_launch("map", 2);
        assert_eq!(leave.game_type, 0);
        assert!(!leave.kill_bots);
        assert_eq!(source_level_completion("q1", "intermission"), Some("q1"));
        assert_eq!(
            source_level_completion("q1-session", "level-completed"),
            Some("q1")
        );
        assert_eq!(
            source_level_completion("q2-rerelease", "end-of-unit"),
            Some("q2")
        );
        assert_eq!(source_level_completion("q1", "other"), None);
    }
}
