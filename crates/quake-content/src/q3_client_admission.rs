// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client admission kernels. Pure core of
//! `src/content/q3/team-arena/client-admission.ts` (g_client.c):
//! userinfo parsing, netname cleaning, and health/team rules.

pub const MAX_INFO_STRING: usize = 1024;
pub const MAX_QPATH: usize = 64;
pub const MAX_NETNAME: usize = 36;
pub const CS_PLAYERS: i32 = 544;
pub const DEFAULT_NAME: &str = "UnnamedPlayer";
pub const GUARD_HEALTH: i32 = 200;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Bounded byte buffer: cut at NUL, cap at capacity-1.
pub fn byte_buffer(value: &str, capacity: usize) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul].chars().take(capacity - 1).collect()
}

/// ASCII case-insensitive equality.
pub fn case_insensitive_equal(first: &str, second: &str) -> bool {
    first
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .eq(second.chars().map(|c| c.to_ascii_uppercase()))
}

/// Info_ValueForKey: first matching key in a backslash-pair string,
/// ASCII case-insensitive keys.
pub fn value_for_key(info: &str, wanted: &str) -> String {
    let bounded = byte_buffer(info, MAX_INFO_STRING);
    let chars: Vec<char> = bounded.chars().collect();
    let mut cursor = if !chars.is_empty() && chars[0] == '\\' {
        1
    } else {
        0
    };
    loop {
        let key_start = cursor;
        while cursor < chars.len() && chars[cursor] != '\\' {
            cursor += 1;
        }
        if cursor == chars.len() {
            return String::new();
        }
        let key: String = chars[key_start..cursor].iter().collect();
        cursor += 1;
        let value_start = cursor;
        while cursor < chars.len() && chars[cursor] != '\\' {
            cursor += 1;
        }
        let value: String = chars[value_start..cursor].iter().collect();
        if case_insensitive_equal(wanted, &key) {
            return value;
        }
        if cursor == chars.len() {
            return String::new();
        }
        cursor += 1;
    }
}

/// Userinfo validity: no quote or semicolon.
pub fn valid_info(info: &str) -> bool {
    !info.contains('"') && !info.contains(';')
}

/// CleanName: strips color digits, collapses runs past three spaces,
/// caps at 35 chars, falls back to UnnamedPlayer.
pub fn clean_client_name(input: &str) -> String {
    let source = byte_buffer(input, MAX_INFO_STRING);
    let chars: Vec<char> = source.chars().collect();
    let output_cap = MAX_NETNAME - 1;
    let mut output = String::new();
    let mut colorless_length = 0usize;
    let mut spaces = 0usize;
    let mut cursor = 0usize;
    while cursor < chars.len() {
        let character = chars[cursor] as u32;
        cursor += 1;
        if output.is_empty() && character == 32 {
            continue;
        }
        if character == 94 {
            if cursor == chars.len() {
                break;
            }
            let color = chars[cursor] as u32;
            if ((color as i32 - 48) & 7) == 0 {
                cursor += 1;
                continue;
            }
            if output.len() > output_cap - 2 {
                break;
            }
            output.push('^');
            output.push(chars[cursor]);
            cursor += 1;
            continue;
        }
        if character == 32 {
            spaces += 1;
            if spaces > 3 {
                continue;
            }
        } else {
            spaces = 0;
        }
        if output.len() > output_cap - 1 {
            break;
        }
        output.push(chars[cursor - 1]);
        colorless_length += 1;
    }
    if output.is_empty() || colorless_length == 0 {
        DEFAULT_NAME.to_string()
    } else {
        output
    }
}

/// Handicap max health: guard powerup forces 200, else clamp 1..=100.
pub fn handicap_health(handicap: i32, guard: bool) -> i32 {
    if guard {
        GUARD_HEALTH
    } else if (1..=100).contains(&handicap) {
        handicap
    } else {
        100
    }
}

/// Bot team request parsing: red/r (case-insensitive) or blue/b.
pub fn bot_team_request(requested: &str) -> Option<i32> {
    if case_insensitive_equal(requested, "red") || case_insensitive_equal(requested, "r") {
        Some(1)
    } else if case_insensitive_equal(requested, "blue") || case_insensitive_equal(requested, "b") {
        Some(2)
    } else {
        None
    }
}

/// Team overlay visibility: empty or nonzero means visible.
pub fn team_overlay_visible(overlay: &str, value: i32) -> bool {
    overlay.is_empty() || value != 0
}

#[cfg(test)]
mod q3_client_admission_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_INFO_STRING, 1024);
        assert_eq!(MAX_QPATH, 64);
        assert_eq!(MAX_NETNAME, 36);
        assert_eq!(CS_PLAYERS, 544);
        assert_eq!(DEFAULT_NAME, "UnnamedPlayer");
    }

    #[test]
    fn info_parsing() {
        assert_eq!(value_for_key("\\name\\Foo\\team\\s", "name"), "Foo");
        assert_eq!(value_for_key("\\name\\Foo\\team\\s", "TEAM"), "s");
        assert_eq!(value_for_key("name\\Bar", "name"), "Bar");
        assert_eq!(value_for_key("\\a\\1\\a\\2", "a"), "1");
        assert_eq!(value_for_key("\\x\\y", "missing"), "");
        assert_eq!(value_for_key("", "name"), "");
        assert!(valid_info("\\name\\ok"));
        assert!(!valid_info("\\name\\a\"b"));
        assert!(!valid_info("\\name\\a;b"));
        assert!(case_insensitive_equal("RED", "red"));
        assert!(case_insensitive_equal("r", "R"));
        assert!(!case_insensitive_equal("red", "blue"));
        assert_eq!(byte_buffer("a\0b", 1024), "a");
    }

    #[test]
    fn names() {
        assert_eq!(clean_client_name("Foo"), "Foo");
        assert_eq!(clean_client_name("  Foo"), "Foo");
        assert_eq!(clean_client_name(""), "UnnamedPlayer");
        assert_eq!(clean_client_name("   "), "UnnamedPlayer");
        assert_eq!(clean_client_name("A^0B"), "AB");
        assert_eq!(clean_client_name("A^8B"), "AB");
        assert_eq!(clean_client_name("A^1B"), "A^1B");
        assert_eq!(clean_client_name("A^9B"), "A^9B");
        assert_eq!(clean_client_name("^7"), "UnnamedPlayer");
        assert_eq!(clean_client_name(&"x".repeat(60)).len(), 35);
        assert_eq!(handicap_health(50, false), 50);
        assert_eq!(handicap_health(0, false), 100);
        assert_eq!(handicap_health(200, false), 100);
        assert_eq!(handicap_health(50, true), 200);
        assert_eq!(bot_team_request("red"), Some(1));
        assert_eq!(bot_team_request("R"), Some(1));
        assert_eq!(bot_team_request("BLUE"), Some(2));
        assert_eq!(bot_team_request(""), None);
        assert!(team_overlay_visible("", 0));
        assert!(team_overlay_visible("x", 1));
        assert!(!team_overlay_visible("x", 0));
    }
}
