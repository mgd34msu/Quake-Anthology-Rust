// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 commands kernels. Pure core of
//! `src/content/q3/team-arena/commands.ts` (g_cmds.c): vote/order/gametype
//! tables, chat sanitizers, and scoreboard math.

pub const EF_VOTED: i32 = 0x4000;
pub const EF_TEAMVOTED: i32 = 0x80000;
pub const MAX_VOTE_COUNT: i32 = 3;
pub const MAX_STRING_CHARS: usize = 1024;
pub const MAX_SAY_TEXT: usize = 150;
pub const MAX_NAME_CHARS: usize = 36;
pub const MOD_GAUNTLET: i32 = 2;
pub const MOD_SUICIDE: i32 = 20;
pub const PING_CAP: i32 = 999;

/// Bot order phrases.
pub const ORDERS: &[&str] = &[
    "hold your position",
    "hold this position",
    "come here",
    "cover me",
    "guard location",
    "search and destroy",
    "report",
];
/// Gametype display names (GT_FFA through GT_HARVESTER).
pub const GAME_NAMES: &[&str] = &[
    "Free For All",
    "Tournament",
    "Single Player",
    "Team Deathmatch",
    "Capture the Flag",
    "One Flag CTF",
    "Overload",
    "Harvester",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Bounded byte-string copy: cut at NUL, cap at capacity-1.
fn bounded(text: &str, capacity: usize) -> String {
    let nul = text.find('\0').unwrap_or(text.len());
    text[..nul].chars().take(capacity - 1).collect()
}

/// SanitizeString: ESC pairs skip one char, keep printable ASCII
/// lowercased.
pub fn sanitize(text: &str) -> String {
    let input = bounded(text, MAX_STRING_CHARS);
    let chars: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let code = chars[index] as u32;
        if code == 27 {
            if index + 1 == chars.len() {
                break;
            }
            index += 1;
        } else if (32..128).contains(&code) {
            result.push(chars[index].to_ascii_lowercase());
        }
        index += 1;
    }
    result
}

/// CleanName: caret escapes, printable range, lowercased, 35-char cap.
pub fn clean_name(text: &str) -> String {
    let input = bounded(text, MAX_NAME_CHARS);
    let chars: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let code = chars[index] as u32;
        let is_caret = chars[index] == '^' && index + 1 < chars.len() && chars[index + 1] != '^';
        if is_caret {
            index += 1;
        } else if (32..=126).contains(&code) {
            result.push(chars[index]);
        }
        index += 1;
    }
    result.to_ascii_lowercase()
}

/// Scoreboard accuracy percent: hits * 100 / shots (truncated, 0 if none).
pub fn accuracy_percent(hits: i32, shots: i32) -> i32 {
    if shots == 0 {
        0
    } else {
        hits.wrapping_mul(100) / shots
    }
}

/// Scoreboard ping: capped at 999.
pub fn scoreboard_ping(ping: i32) -> i32 {
    ping.min(PING_CAP)
}

/// Scoreboard play time in whole minutes.
pub fn play_minutes(time: i32, enter_time: i32) -> i32 {
    time.wrapping_sub(enter_time) / 60000
}

/// Concat args from a start index with single-space separators, capped
/// at 1023 chars.
pub fn concat_args(args: &[String], start: usize) -> String {
    let mut result = String::new();
    for (offset, arg) in args.iter().skip(start).enumerate() {
        if result.len() + arg.len() >= MAX_STRING_CHARS - 1 {
            break;
        }
        result.push_str(arg);
        if start + offset != args.len() - 1 {
            result.push(' ');
        }
    }
    result
}

#[cfg(test)]
mod q3_commands_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(EF_VOTED, 0x4000);
        assert_eq!(EF_TEAMVOTED, 0x80000);
        assert_eq!(MAX_VOTE_COUNT, 3);
        assert_eq!(MAX_SAY_TEXT, 150);
        assert_eq!(MOD_GAUNTLET, 2);
        assert_eq!(MOD_SUICIDE, 20);
        assert_eq!(ORDERS.len(), 7);
        assert_eq!(ORDERS[0], "hold your position");
        assert_eq!(ORDERS[6], "report");
        assert_eq!(GAME_NAMES.len(), 8);
        assert_eq!(GAME_NAMES[0], "Free For All");
        assert_eq!(GAME_NAMES[7], "Harvester");
    }

    #[test]
    fn sanitizers() {
        assert_eq!(sanitize("HELLO World"), "hello world");
        assert_eq!(sanitize("aZb"), "ab");
        assert_eq!(sanitize("x"), "x");
        assert_eq!(sanitize("tab\tnewline\nkeep"), "tabnewlinekeep");
        assert_eq!(clean_name("Player^7Name"), "playername");
        assert_eq!(clean_name("a^^b"), "a^");
        assert_eq!(clean_name(&"x".repeat(50)).len(), 35);
        assert_eq!(sanitize("Ā"), "");
    }

    #[test]
    fn scoreboard_math() {
        assert_eq!(accuracy_percent(3, 10), 30);
        assert_eq!(accuracy_percent(0, 0), 0);
        assert_eq!(accuracy_percent(7, 3), 233);
        assert_eq!(scoreboard_ping(1500), 999);
        assert_eq!(scoreboard_ping(50), 50);
        assert_eq!(play_minutes(90000, 30000), 1);
        assert_eq!(play_minutes(45000, 0), 0);
        let args = vec!["say".to_string(), "hello".to_string(), "world".to_string()];
        assert_eq!(concat_args(&args, 1), "hello world");
        assert_eq!(concat_args(&args, 0), "say hello world");
    }
}

// --- Live layer: GameCommandRuntime decisions ---
// Port of the pure command decisions in
// `src/content/q3/team-arena/commands.ts` (`GameCommandRuntime`) over
// the sanitizer/scoreboard kernels above. Entity-pool effects stay
// host-bound; this layer emits the `scores` payload and gates.

/// `scoreboard` entry formatting (`gameFormat " %i..."`).
pub fn scoreboard_entry(
    slot: i32,
    score: i32,
    ping: i32,
    minutes: i32,
    powerups: i32,
    accuracy: i32,
    impressive: i32,
    excellent: i32,
    gauntlet: i32,
    defend: i32,
    assist: i32,
    perfect: i32,
    captures: i32,
) -> String {
    format!(" {slot} {score} {ping} {minutes} {powerups} 0 {accuracy} {impressive} {excellent} {gauntlet} {defend} {assist} {perfect} {captures}")
}

/// `scores <count> <red> <blue><entries>` payload.
pub fn scores_payload(count: i32, red: i32, blue: i32, entries: &str) -> String {
    format!("scores {count} {red} {blue}{entries}")
}

/// `cheatsOk` gate.
pub fn cheats_allowed(enabled: bool, health: i32) -> Result<(), String> {
    if !enabled {
        return Err("Cheats are not enabled on this server.".to_string());
    }
    if health <= 0 {
        return Err("You must be alive to use this command.".to_string());
    }
    Ok(())
}

/// `clientNumberFromString` numeric arm guard.
pub fn client_slot_from_string(text: &str, max_clients: usize) -> Option<Result<usize, String>> {
    let first = text.chars().next().unwrap_or(' ');
    if first.is_ascii_digit() {
        let slot: i64 = text.parse().unwrap_or(0);
        if slot < 0 || slot >= max_clients as i64 {
            return Some(Err(format!("Bad client slot: {slot}")));
        }
        Some(Ok(slot as usize))
    } else {
        None
    }
}

/// `give` award index for medal awards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiveAward {
    Excellent,
    Impressive,
    Gauntlet,
    Defend,
    Assist,
}

pub fn give_award_key(key: &str) -> Option<GiveAward> {
    match key {
        "excellent" => Some(GiveAward::Excellent),
        "impressive" => Some(GiveAward::Impressive),
        "gauntletaward" => Some(GiveAward::Gauntlet),
        "defend" => Some(GiveAward::Defend),
        "assist" => Some(GiveAward::Assist),
        _ => None,
    }
}

/// `teamCommand` switch throttle: 5 seconds.
pub const SWITCH_TEAM_COOLDOWN: i32 = 5000;

/// `setTeam` balance check: diff greater than one rejects.
pub fn team_balance_rejects(team_red: bool, red_count: i32, blue_count: i32) -> bool {
    if team_red {
        red_count - blue_count > 1
    } else {
        blue_count - red_count > 1
    }
}

#[cfg(test)]
mod live_command_tests {
    use super::*;

    #[test]
    fn scoreboard_and_gates() {
        assert_eq!(
            scoreboard_entry(3, 10, 999, 1, 0, 30, 1, 2, 3, 4, 5, 1, 0),
            " 3 10 999 1 0 0 30 1 2 3 4 5 1 0"
        );
        assert_eq!(scores_payload(1, 5, 6, " entry"), "scores 1 5 6 entry");
        assert!(cheats_allowed(true, 100).is_ok());
        assert!(cheats_allowed(false, 100).is_err());
        assert!(cheats_allowed(true, 0).is_err());
        assert_eq!(client_slot_from_string("2", 64), Some(Ok(2usize)));
        assert!(matches!(client_slot_from_string("99", 64), Some(Err(_))));
        assert_eq!(client_slot_from_string("fred", 64), None);
        assert_eq!(give_award_key("excellent"), Some(GiveAward::Excellent));
        assert_eq!(give_award_key("unknown"), None);
        assert_eq!(SWITCH_TEAM_COOLDOWN, 5000);
        assert!(team_balance_rejects(true, 5, 2));
        assert!(!team_balance_rejects(true, 3, 2));
    }
}
