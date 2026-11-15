// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 owner collections and rule defaults.
//! Pure core of `src/settings/server/q2-owner.ts`: rerelease combat
//! defaults, collection selection, deathball skins, needpass bits,
//! and maplist splitting.

/// Rerelease combat defaults (cvar, value, latch flag).
pub const RERELEASE_COMBAT_DEFAULTS: &[(&str, &str, bool)] = &[
    ("g_instant_weapon_switch", "0", true),
    ("g_weapon_respawn_time", "30", false),
    ("g_dm_weapons_stay", "0", false),
    ("g_infinite_ammo", "0", false),
    ("g_instagib", "0", true),
    ("g_no_health", "0", false),
    ("g_no_armor", "0", false),
    ("g_no_items", "0", false),
    ("g_dm_instant_items", "1", false),
    ("g_dm_same_level", "0", false),
    ("g_no_mines", "0", false),
    ("g_no_nukes", "0", false),
    ("g_no_spheres", "0", false),
    ("g_dm_random_items", "0", false),
    ("g_dm_no_quadfire_drop", "0", false),
    ("g_dm_no_quad_drop", "0", false),
    ("g_dm_no_stack_double", "0", false),
    ("g_dm_strong_mines", "0", false),
];

/// Collection selection (`q2ServerSettingCollections`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerCollection {
    Spawn,
    Combat,
    LmctfLimits,
    Limits,
    CtfCapture,
    DeathBall,
    Rerelease,
}

/// Ordered collection ids for a match.
pub fn collection_ids(match_content: &str, combat: bool, rerelease: bool) -> Vec<ServerCollection> {
    let mut out = vec![ServerCollection::Spawn];
    if combat {
        out.push(ServerCollection::Combat);
    }
    if match_content == "q2:lmctf" {
        out.push(ServerCollection::LmctfLimits);
    } else {
        out.push(ServerCollection::Limits);
    }
    if match_content == "q2:ctf" {
        out.push(ServerCollection::CtfCapture);
    }
    if match_content == "q2:deathball" {
        out.push(ServerCollection::DeathBall);
    }
    if rerelease {
        out.push(ServerCollection::Rerelease);
    }
    out
}

/// Deathball team skins.
pub const DEATHBALL_SKINS: &[(&str, &str)] = &[
    ("dball_team1_skin", "male/ctf_r"),
    ("dball_team2_skin", "male/ctf_b"),
];

/// `needpass` bits: password (1) | spectator password (2).
/// Empty or "none" (any case) means unset.
pub fn needpass_bits(password: &str, spectator_password: &str) -> i32 {
    let required = |value: &str| !(value.is_empty() || value.to_lowercase() == "none");
    (required(password) as i32) | ((required(spectator_password) as i32) << 1)
}

/// Maplist split: classic commas+whitespace, rerelease whitespace.
pub fn split_maplist(value: &str, rerelease: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in value.chars() {
        let boundary = if rerelease {
            c.is_whitespace()
        } else {
            c.is_whitespace() || c == ','
        };
        if boundary {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Gun offsets, always zeroed on join.
pub const GUN_AXES: &[&str] = &["x", "y", "z"];

#[cfg(test)]
mod server_q2_owner_tests {
    use super::*;

    #[test]
    fn combat_defaults() {
        assert_eq!(RERELEASE_COMBAT_DEFAULTS.len(), 18);
        assert_eq!(RERELEASE_COMBAT_DEFAULTS[0].0, "g_instant_weapon_switch");
        assert!(RERELEASE_COMBAT_DEFAULTS[0].2);
        assert_eq!(RERELEASE_COMBAT_DEFAULTS[8].1, "1");
    }

    #[test]
    fn collections() {
        let base = collection_ids("q2:dm", false, false);
        assert_eq!(base, vec![ServerCollection::Spawn, ServerCollection::Limits]);
        let ctf = collection_ids("q2:ctf", true, true);
        assert!(ctf.contains(&ServerCollection::CtfCapture));
        assert!(ctf.contains(&ServerCollection::Rerelease));
        let lmctf = collection_ids("q2:lmctf", false, false);
        assert!(lmctf.contains(&ServerCollection::LmctfLimits));
        assert!(!lmctf.contains(&ServerCollection::Limits));
        assert_eq!(DEATHBALL_SKINS[0].1, "male/ctf_r");
    }

    #[test]
    fn passwords_and_maps() {
        assert_eq!(needpass_bits("", ""), 0);
        assert_eq!(needpass_bits("secret", "none"), 1);
        assert_eq!(needpass_bits("", "spec"), 2);
        assert_eq!(needpass_bits("a", "b"), 3);
        assert_eq!(split_maplist("a,b c", false), vec!["a".to_string(), "b".to_string(), "c".to_string()]);
        assert_eq!(split_maplist("a,b c", true), vec!["a,b".to_string(), "c".to_string()]);
        assert_eq!(GUN_AXES, ["x", "y", "z"]);
    }
}
