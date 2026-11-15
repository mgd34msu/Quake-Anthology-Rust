// SPDX-License-Identifier: GPL-2.0-or-later
//! App server bootstrap kernels. Pure core of
//! `src/app/bootstrap/q3-common-cvars.ts`, `seat-profile.ts`,
//! `q1-session-actions.ts`, `team-arena-demo.ts`, `frame-loop.ts`.

/// Q3 protocol version.
pub const Q3_PROTOCOL: i32 = 68;
/// Server cvar flags bits (CvarFlag subset).
pub const FLAG_NONE: i32 = 0;
pub const FLAG_ARCHIVE: i32 = 1;
pub const FLAG_SERVER_INFO: i32 = 4;
pub const FLAG_SYSTEM_INFO: i32 = 8;
pub const FLAG_LATCH: i32 = 32;
pub const FLAG_READ_ONLY: i32 = 64;
pub const FLAG_TEMPORARY: i32 = 256;

/// Q3 server cvar definitions: (name, default, flags).
pub const Q3_SERVER_CVARS: [(&str, &str, i32); 22] = [
    ("protocol", "68", FLAG_SERVER_INFO | FLAG_READ_ONLY),
    ("sv_pure", "1", FLAG_SYSTEM_INFO),
    ("sv_allowDownload", "0", FLAG_SERVER_INFO),
    ("sv_maxRate", "0", FLAG_SERVER_INFO),
    ("sv_fps", "20", FLAG_NONE),
    ("sv_serverid", "0", FLAG_SYSTEM_INFO | FLAG_READ_ONLY),
    ("sv_paks", "", FLAG_SYSTEM_INFO | FLAG_READ_ONLY),
    ("sv_pakNames", "", FLAG_SYSTEM_INFO | FLAG_READ_ONLY),
    ("sv_referencedPaks", "", FLAG_SYSTEM_INFO | FLAG_READ_ONLY),
    (
        "sv_referencedPakNames",
        "",
        FLAG_SYSTEM_INFO | FLAG_READ_ONLY,
    ),
    ("sv_maxclients", "0", FLAG_SERVER_INFO | FLAG_LATCH),
    ("mapname", "", FLAG_SERVER_INFO | FLAG_READ_ONLY),
    ("sv_mapname", "", FLAG_SERVER_INFO | FLAG_READ_ONLY),
    ("sv_privateClients", "0", FLAG_SERVER_INFO),
    ("sv_privatePassword", "", FLAG_TEMPORARY),
    ("sv_reconnectlimit", "3", FLAG_NONE),
    ("sv_minPing", "0", FLAG_ARCHIVE | FLAG_SERVER_INFO),
    ("sv_maxPing", "0", FLAG_ARCHIVE | FLAG_SERVER_INFO),
    ("sv_floodProtect", "1", FLAG_ARCHIVE | FLAG_SERVER_INFO),
    ("sv_strictAuth", "1", FLAG_ARCHIVE),
    ("bot_enable", "1", FLAG_NONE),
    ("logfile", "0", FLAG_TEMPORARY),
];

/// sv_maxclients default.
pub fn max_clients_value(max_clients: usize) -> String {
    max_clients.to_string()
}
/// Seat file path.
pub fn seat_path(index: usize) -> String {
    format!("input/seat-{}.json", index + 1)
}
/// Global tuning path.
pub const GLOBAL_TUNING_PATH: &str = "input/global-tuning.json";
/// Tuning version.
pub const TUNING_VERSION: i32 = 1;
/// Source level completion: ("q1", "q2", or None).
pub fn level_completion(source: &str, event: &str) -> Option<&'static str> {
    if (source == "q1" && event == "intermission")
        || (source == "q1-session" && event == "level-completed")
    {
        Some("q1")
    } else if source == "q2-rerelease" && event == "end-of-unit" {
        Some("q2")
    } else {
        None
    }
}

/// Team-arena demo validity + name/path.
pub fn team_arena_demo(map: &str, game_type: i32, protocol: i32) -> Option<(String, String)> {
    let valid_map = !map.is_empty()
        && map
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-')
        && !map.split('/').any(|part| part.is_empty() || part == "..");
    if !valid_map || game_type < 0 || protocol < 0 {
        return None;
    }
    let name = format!("{map}_{game_type}");
    Some((name.clone(), format!("demos/{name}.dm_{protocol}")))
}
/// Frame-loop sleep: max(1, minimum - elapsed).
pub fn frame_sleep(elapsed: f64, minimum: f64) -> f64 {
    (minimum - elapsed).max(1.0)
}

#[cfg(test)]
mod server_tests {
    use super::*;

    #[test]
    fn cvars() {
        assert_eq!(Q3_SERVER_CVARS.len(), 22);
        assert_eq!(
            Q3_SERVER_CVARS[0],
            ("protocol", "68", FLAG_SERVER_INFO | FLAG_READ_ONLY)
        );
        assert_eq!(Q3_SERVER_CVARS[4], ("sv_fps", "20", FLAG_NONE));
        assert_eq!(Q3_SERVER_CVARS[21], ("logfile", "0", FLAG_TEMPORARY));
        assert_eq!(max_clients_value(24), "24");
        assert_eq!(seat_path(0), "input/seat-1.json");
        assert_eq!(GLOBAL_TUNING_PATH, "input/global-tuning.json");
        assert_eq!(TUNING_VERSION, 1);
    }

    #[test]
    fn sources() {
        assert_eq!(level_completion("q1", "intermission"), Some("q1"));
        assert_eq!(
            level_completion("q1-session", "level-completed"),
            Some("q1")
        );
        assert_eq!(level_completion("q2-rerelease", "end-of-unit"), Some("q2"));
        assert_eq!(level_completion("q2", "end-of-unit"), None);
        assert_eq!(level_completion("q1", "x"), None);
    }

    #[test]
    fn demos_and_frames() {
        assert_eq!(
            team_arena_demo("maps/q3ta_1", 2, 68),
            Some((
                "maps/q3ta_1_2".to_string(),
                "demos/maps/q3ta_1_2.dm_68".to_string()
            ))
        );
        assert_eq!(team_arena_demo("", 0, 68), None);
        assert_eq!(team_arena_demo("a/../b", 0, 68), None);
        assert_eq!(team_arena_demo("ok", -1, 68), None);
        assert_eq!(frame_sleep(5.0, 16.0), 11.0);
        assert_eq!(frame_sleep(20.0, 16.0), 1.0);
    }
}
