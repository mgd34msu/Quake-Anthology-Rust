// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF type kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/types.ts` and the runtime class
//! renormalization: runes, rules, player state, and toss formulas.

/// Rune definitions: (kind, bit, classname, model, icon, name).
pub const LMCTF_RUNES: [(&str, i32, &str, &str, &str, &str); 5] = [
    (
        "damage",
        1,
        "damage_rune",
        "models/ctf/damage/tris.md2",
        "a_strength",
        "Damage Artifact",
    ),
    (
        "haste",
        4,
        "haste_rune",
        "models/ctf/haste/tris.md2",
        "a_haste",
        "Haste Artifact",
    ),
    (
        "resist",
        2,
        "resist_rune",
        "models/ctf/resist/tris.md2",
        "a_resist",
        "Resist Artifact",
    ),
    (
        "regen",
        8,
        "regen_rune",
        "models/ctf/regen/tris.md2",
        "a_regen",
        "Regen Artifact",
    ),
    (
        "vampire",
        16,
        "vampire_rune",
        "models/ctf/resist/tris.md2",
        "k_redkey",
        "Vampire Artifact",
    ),
];

/// `LmctfRules` defaults in `src/content/q2/multiplayer/lmctf/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfRules {
    pub ctf_flags: i32,
    pub ref_flags: i32,
    pub runes: i32,
    pub skin_set: i32,
    pub flag_init: bool,
    pub disabled_weapons: i32,
    pub time_limit_minutes: i32,
    pub frag_limit: i32,
    pub map_list: Vec<String>,
    pub rcon_password: String,
    pub fast_switch: bool,
    pub ref_password: String,
    pub auto_lock: bool,
    pub countdown_seconds: i32,
    pub quad_seconds: i32,
}

/// `createLmctfRules` defaults.
pub fn create_lmctf_rules() -> LmctfRules {
    LmctfRules {
        ctf_flags: 0,
        ref_flags: 0,
        runes: 15,
        skin_set: 0,
        flag_init: false,
        disabled_weapons: 0,
        time_limit_minutes: 0,
        frag_limit: 0,
        map_list: Vec::new(),
        rcon_password: String::new(),
        fast_switch: false,
        ref_password: String::new(),
        auto_lock: false,
        countdown_seconds: 15,
        quad_seconds: 30,
    }
}

/// Live LMCTF player state (`LmctfPlayerState` in `types.ts`).
/// Score, health, armor and item counts stay shared on the player state;
/// these fields are match-private.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LmctfPlayerState {
    /// Plasma bounce/spread mode (`plasmaMode`).
    pub plasma_mode: bool,
    /// Playing team 0/1/2.
    pub team: i32,
    /// Observer follow team.
    pub observer_team: i32,
    /// Held rune entity actor.
    pub rune: Option<quake_contracts::identity::ActorId>,
    /// Regen frame gate.
    pub regen_frame: i32,
    /// Last kill-flag-carrier time.
    pub kill_carrier_time: f64,
    /// Last hit-flag-carrier time.
    pub hit_carrier_time: f64,
    /// Last return-flag time.
    pub return_flag_time: f64,
    /// Last defend-flag time.
    pub defend_flag_time: f64,
    /// Referee/rcon/vote ballot bits (`extraFlags`, default 16 | 32).
    pub extra_flags: i32,
    /// Spawn routing state.
    pub spawn_state: i32,
    /// Per-player statistics (`score` drives frag limit / winner).
    pub statistics: std::collections::HashMap<String, i32>,
}

impl LmctfPlayerState {
    pub fn new() -> Self {
        Self {
            extra_flags: PLAYER_EXTRA_FLAGS,
            ..Default::default()
        }
    }
}

/// `lmctfStat` gated by `canScore` (match phase).
pub fn lmctf_stat(can_score: bool, state: &mut LmctfPlayerState, name: &str, amount: i32) {
    if can_score {
        *state.statistics.entry(name.to_string()).or_insert(0) += amount;
    }
}

/// `lmctfStat` read.
pub fn lmctf_stat_get(state: &LmctfPlayerState, name: &str) -> i32 {
    *state.statistics.get(name).unwrap_or(&0)
}

/// Rune kind by classname.
pub fn rune_kind(classname: &str) -> Option<&'static str> {
    LMCTF_RUNES
        .iter()
        .find(|(_, _, rune_class, _, _, _)| *rune_class == classname)
        .map(|v| v.0)
}

/// Default rune mask.
pub const DEFAULT_RUNES: i32 = 15;
/// Default countdown seconds.
pub const DEFAULT_COUNTDOWN: i32 = 15;
/// Default quad seconds.
pub const DEFAULT_QUAD_SECONDS: i32 = 30;
/// Player extra-flag defaults: 16 | 32.
pub const PLAYER_EXTRA_FLAGS: i32 = 48;
/// Rune flag bits: damage 1, resist 2, haste 4, regen 8, vampire 16.
pub const RUNE_BITS: [i32; 5] = [1, 2, 4, 8, 16];

/// Toss origin: +24 forward, -16 z.
pub fn toss_origin(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * 24.0,
        origin[1] + forward[1] * 24.0,
        origin[2] + forward[2] * 24.0 - 16.0,
    ]
}

/// Toss velocity: forward*200, z 300.
pub fn toss_velocity(forward: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * 200.0,
        forward[1] * 200.0,
        forward[2] * 200.0 + 300.0,
    ]
}

/// Toss trace mask.
pub const TOSS_MASK: i32 = 1;

/// Classname renormalization for the shared spawn module.
pub fn renormalized(classname: &str) -> &str {
    match classname {
        "item_flag_team1" => "info_flag_red",
        "item_flag_team2" => "info_flag_blue",
        "info_player_team1" => "info_player_red",
        "info_player_team2" => "info_player_blue",
        _ => classname,
    }
}

/// Team spawn classname.
pub fn team_spawn_classname(team: i32) -> &'static str {
    if team == 1 {
        "info_player_red"
    } else {
        "info_player_blue"
    }
}

/// Flag spot classname.
pub fn flag_spot_classname(team: i32) -> &'static str {
    if team == 1 {
        "info_flag_red"
    } else {
        "info_flag_blue"
    }
}

/// Rcon referee password check (empty never matches).
pub fn password_match(given: &str, stored: &str) -> bool {
    !stored.is_empty() && given == stored
}

/// Active check: connected, not spectator, teamed in deathmatch, live.
pub fn is_active(
    connected: bool,
    spectator: bool,
    team: i32,
    deathmatch: bool,
    live: bool,
) -> bool {
    connected && !spectator && (team != 0 || !deathmatch) && live
}

#[cfg(test)]
mod q2_lmctf_types_tests {
    use super::*;

    #[test]
    fn runes() {
        assert_eq!(LMCTF_RUNES.len(), 5);
        assert_eq!(
            LMCTF_RUNES[0],
            (
                "damage",
                1,
                "damage_rune",
                "models/ctf/damage/tris.md2",
                "a_strength",
                "Damage Artifact"
            )
        );
        assert_eq!(LMCTF_RUNES[1].0, "haste");
        assert_eq!(LMCTF_RUNES[4].0, "vampire");
        assert_eq!(rune_kind("damage_rune"), Some("damage"));
        assert_eq!(rune_kind("haste_rune"), Some("haste"));
        assert_eq!(rune_kind("unknown"), None);
        assert_eq!(DEFAULT_RUNES, 15);
        assert_eq!(DEFAULT_COUNTDOWN, 15);
        assert_eq!(DEFAULT_QUAD_SECONDS, 30);
        assert_eq!(PLAYER_EXTRA_FLAGS, 48);
        assert_eq!(RUNE_BITS, [1, 2, 4, 8, 16]);
    }

    #[test]
    fn toss_and_names() {
        assert_eq!(
            toss_origin([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [24.0, 0.0, -16.0]
        );
        assert_eq!(toss_velocity([1.0, 0.0, 0.0]), [200.0, 0.0, 300.0]);
        assert_eq!(renormalized("item_flag_team1"), "info_flag_red");
        assert_eq!(renormalized("item_flag_team2"), "info_flag_blue");
        assert_eq!(renormalized("info_player_team1"), "info_player_red");
        assert_eq!(renormalized("info_player_team2"), "info_player_blue");
        assert_eq!(renormalized("info_player_start"), "info_player_start");
        assert_eq!(team_spawn_classname(1), "info_player_red");
        assert_eq!(team_spawn_classname(2), "info_player_blue");
        assert_eq!(flag_spot_classname(2), "info_flag_blue");
        assert!(password_match("pw", "pw"));
        assert!(!password_match("", ""));
        let rules = create_lmctf_rules();
        assert_eq!(rules.runes, 15);
        assert_eq!(rules.countdown_seconds, 15);
        assert_eq!(rules.quad_seconds, 30);
        assert!(rules.map_list.is_empty());
        assert!(is_active(true, false, 1, true, true));
        assert!(!is_active(true, true, 1, true, true));
        assert!(!is_active(true, false, 0, true, true));
        assert!(is_active(true, false, 0, false, true));
    }
}
