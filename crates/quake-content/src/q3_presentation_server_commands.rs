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
