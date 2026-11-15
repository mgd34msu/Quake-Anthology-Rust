// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF server settings.
//! Pure core of `src/settings/server/lmctf.ts` and
//! `src/settings/server/lmctf-cvars.ts` (console-name order, limits)
//! plus `src/settings/server/library.ts` (profile filename pattern).

/// Console names bound to LMCTF rules, in table order, plus maplist.
pub const LMCTF_CONSOLE_NAMES: &[&str] = &[
    "ctfflags",
    "refset",
    "runes",
    "skinset",
    "disabled_weps",
    "timelimit",
    "fraglimit",
    "countdown_time",
    "flag_init",
    "fastswitch",
    "autolock",
    "refpassword",
    "rcon_password",
    "maplist_file",
];

/// LMCTF limit apply timing: time at next match, frags live.
pub fn lmctf_limit_apply_at(id: &str) -> &'static str {
    if id == "server:time-limit" {
        "next-match"
    } else {
        "live"
    }
}

/// Profile filename pattern: 1..=32 alphanumerics/`_`/`-`, `.json`.
pub fn valid_profile_filename(name: &str) -> bool {
    let stem = match name.strip_suffix(".json") {
        Some(stem) => stem,
        None => return false,
    };
    if stem.is_empty() || stem.len() > 32 {
        return false;
    }
    let mut chars = stem.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Profile name (stem) for a filename.
pub fn profile_name(filename: &str) -> Option<String> {
    if valid_profile_filename(filename) {
        Some(filename[..filename.len() - 5].to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod server_lmctf_tests {
    use super::*;

    #[test]
    fn console_names() {
        assert_eq!(LMCTF_CONSOLE_NAMES.len(), 14);
        assert_eq!(LMCTF_CONSOLE_NAMES[0], "ctfflags");
        assert_eq!(LMCTF_CONSOLE_NAMES[13], "maplist_file");
        assert_eq!(lmctf_limit_apply_at("server:time-limit"), "next-match");
        assert_eq!(lmctf_limit_apply_at("server:frag-limit"), "live");
    }

    #[test]
    fn filenames() {
        assert!(valid_profile_filename("arena.json"));
        assert!(valid_profile_filename("my-match_1.json"));
        assert!(!valid_profile_filename(".json"));
        assert!(!valid_profile_filename("bad name.json"));
        assert!(!valid_profile_filename("arena.cfg"));
        assert_eq!(profile_name("arena.json"), Some("arena".to_string()));
        assert_eq!(profile_name("bad!.json"), None);
        assert!(valid_profile_filename(&format!("{}.json", "a".repeat(32))));
        assert!(!valid_profile_filename(&format!("{}.json", "a".repeat(33))));
    }
}
