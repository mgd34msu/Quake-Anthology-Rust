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
