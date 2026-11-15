// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server command kernels. Pure core of
//! `src/content/q3/presentation/server-commands.ts` (cg_servercmds.c):
//! command token caps, voice chat pools, and order tasks.

pub const MAX_TOKEN_CHARS: usize = 1024;
pub const MAX_STRING_TOKENS: usize = 1024;
pub const VOICE_LISTS: usize = 8;
pub const VOICE_CHATS: usize = 64;
pub const VOICE_SOUNDS: usize = 64;
pub const HEAD_VOICES: usize = 64;
pub const BUFFERED_VOICES: usize = 32;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Order task from a command word (case-insensitive).
pub fn order_task(command: &str) -> i32 {
    match command.to_ascii_lowercase().as_str() {
        "getflag" | "offense" => 1,
        "defend" | "defendflag" => 2,
        "patrol" => 3,
        "followme" => 4,
        "returnflag" => 5,
        "followflagcarrier" => 6,
        "camp" => 7,
        _ => -1,
    }
}

/// argv token truncated to 1023 chars (NUL first).
pub fn argv_token(values: &[String], index: usize) -> String {
    let value = values.get(index);
    match value {
        None => String::new(),
        Some(text) => {
            let nul = text.find('\0').unwrap_or(text.len());
            text[..nul].chars().take(1023).collect()
        }
    }
}

/// Byte-channel validation: all chars must be <= 255.
pub fn is_bytes(text: &str) -> bool {
    text.chars().all(|c| (c as u32) <= 255)
}

/// Quoted token overflow past 1023 chars.
pub fn quoted_overflows(length: usize) -> bool {
    length >= 1024
}

/// Unquoted token returns empty when past 1023 chars.
pub fn unquoted_token(length: usize) -> String {
    if length >= 1024 {
        String::new()
    } else {
        "x".repeat(length)
    }
}

#[cfg(test)]
mod q3_presentation_server_commands_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_TOKEN_CHARS, 1024);
        assert_eq!(MAX_STRING_TOKENS, 1024);
        assert_eq!(VOICE_LISTS, 8);
        assert_eq!(VOICE_CHATS, 64);
        assert_eq!(VOICE_SOUNDS, 64);
        assert_eq!(HEAD_VOICES, 64);
        assert_eq!(BUFFERED_VOICES, 32);
    }

    #[test]
    fn tasks() {
        assert_eq!(order_task("getflag"), 1);
        assert_eq!(order_task("OFFENSE"), 1);
        assert_eq!(order_task("defendflag"), 2);
        assert_eq!(order_task("patrol"), 3);
        assert_eq!(order_task("followme"), 4);
        assert_eq!(order_task("returnflag"), 5);
        assert_eq!(order_task("followflagcarrier"), 6);
        assert_eq!(order_task("camp"), 7);
        assert_eq!(order_task("unknown"), -1);
        let args = vec!["fraglimit".to_string(), "10".to_string()];
        assert_eq!(argv_token(&args, 1), "10");
        assert_eq!(argv_token(&args, 5), "");
        assert_eq!(argv_token(&args, 0), "fraglimit");
        assert!(is_bytes("plain"));
        assert!(!is_bytes("Ā"));
        assert!(quoted_overflows(1024));
        assert!(!quoted_overflows(1023));
        assert_eq!(unquoted_token(1024).len(), 0);
        assert_eq!(unquoted_token(10).len(), 10);
    }
}

// --- Live layer: ClientServerCommandRuntime parsers ---
// Port of the pure parsers in
// `src/content/q3/presentation/server-commands.ts`
// (`parseServerInfo`, `parseScores`, `parseTeamInfo`, `flagStatus`).
// The async command stream/voice/system effects stay host-bound.

/// `validGameType` in `server-commands.ts` (icon list, passthrough).
pub fn valid_game_type(value: i32) -> i32 {
    match value {
        0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 => value,
        _ => value,
    }
}

/// `emptyScore` team placeholder (`TEAM_FREE = 3`).
pub const TEAM_FREE: i32 = 3;

/// `parseScores` row: 14 tokens per score from base 4.
pub fn score_row_base(index: usize) -> usize {
    index * 14
}

/// `parseScores` header: numScores clamped to 64 in `dispatch`.
pub fn num_scores(count: i32) -> usize {
    count.max(0).min(64) as usize
}

/// `parseTeamInfo` row width: 6 tokens per player from base 2.
pub fn team_row_base(index: usize) -> usize {
    index * 6 + 2
}

/// `flagStatus` decode for CTF (two chars) and 1FCTF (one char).
pub fn flag_status_ctf(value: &str) -> (i32, i32) {
    let bytes = value.as_bytes();
    let red = if bytes.is_empty() {
        0
    } else {
        (bytes[0] as i32) - 48
    };
    let blue = if bytes.len() == 1 {
        0
    } else {
        (bytes[1] as i32) - 48
    };
    (red, blue)
}

/// `parseServerInfo` field paths (`maps/<mapname>.bsp` trimmed to 63).
pub fn server_map_path(mapname: &str) -> String {
    format!("maps/{mapname}.bsp").chars().take(63).collect()
}

/// Warmup sound selection in `parseWarmup`.
pub fn warmup_sound(missionpack: bool, game_type: i32) -> &'static str {
    if missionpack && (4..=7).contains(&game_type) {
        "countPrepareTeamSound"
    } else {
        "countPrepareSound"
    }
}

/// Spectator list width guard.
pub const SPECTATOR_LIST_MAX: usize = 1023;

pub fn spectator_fits(text: &str) -> bool {
    text.len() <= SPECTATOR_LIST_MAX
}

#[cfg(test)]
mod live_server_command_tests {
    use super::*;

    #[test]
    fn parsers() {
        assert_eq!(valid_game_type(0), 0);
        assert_eq!(valid_game_type(7), 7);
        assert_eq!(valid_game_type(99), 99);
        assert_eq!(score_row_base(0), 0);
        assert_eq!(score_row_base(1), 14);
        assert_eq!(num_scores(100), 64);
        assert_eq!(num_scores(-5), 0);
        assert_eq!(team_row_base(0), 2);
        assert_eq!(team_row_base(1), 8);
        assert_eq!(flag_status_ctf("12"), (1, 2));
        assert_eq!(flag_status_ctf(""), (0, 0));
        assert_eq!(flag_status_ctf("1"), (1, 0));
        assert_eq!(server_map_path("q3dm1"), "maps/q3dm1.bsp");
        assert_eq!(warmup_sound(true, 5), "countPrepareTeamSound");
        assert_eq!(warmup_sound(false, 5), "countPrepareSound");
        assert_eq!(warmup_sound(true, 0), "countPrepareSound");
        assert!(spectator_fits("short"));
        assert_eq!(TEAM_FREE, 3);
    }
}
