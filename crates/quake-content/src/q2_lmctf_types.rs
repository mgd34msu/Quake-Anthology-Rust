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
        quad_seconds: DEFAULT_QUAD_SECONDS,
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
/// Default quad seconds (`LM_QUAD_DEFAULT_TIME = 60` in `lmctf60/g_local.h:1367`).
pub const DEFAULT_QUAD_SECONDS: i32 = 60;
/// `ctfflags` bits (`lmctf60/q_shared.h:1055-1075`).
pub const CTF_TEAM_RESET: i32 = 4;
pub const CTF_RANDOM_MAPS: i32 = 4096;
pub const CTF_RANDOM_QUAD: i32 = 8192;
pub const CTF_RANDOM_DEATH_MSG: i32 = 16384;

/// `disabled_weps` bitmask (`lmctf60/g_local.h:136-138`):
/// `DIS_BFG=1`, `DIS_HYPERBLASTER=2`, `DIS_RAILGUN=4`, `DIS_ROCKETLAUNCHER=8`,
/// `DIS_GRENADELAUNCHER=16`, `DIS_CHAINGUN=32`, `DIS_MACHINEGUN=64`,
/// `DIS_SUPERSHOTGUN=128`, `DIS_SHOTGUN=256`, `DIS_PLASMA=512`.
pub fn lmctf_disabled_weapon_bit(classname: &str) -> Option<i32> {
    match classname {
        "weapon_bfg" => Some(1),
        "weapon_hyperblaster" => Some(2),
        "weapon_railgun" => Some(4),
        "weapon_rocketlauncher" => Some(8),
        "weapon_grenadelauncher" => Some(16),
        "weapon_chaingun" => Some(32),
        "weapon_machinegun" => Some(64),
        "weapon_supershotgun" => Some(128),
        "weapon_shotgun" => Some(256),
        "weapon_plasma" => Some(512),
        _ => None,
    }
}

/// Whether `classname` is inhibited by `disabled_weapons` in LMCTF DM (`g_items.c:1267-1321`).
pub fn lmctf_weapon_disabled(classname: &str, disabled_weapons: i32) -> bool {
    lmctf_disabled_weapon_bit(classname).is_some_and(|bit| (disabled_weapons & bit) != 0)
}

/// Compute `item_quad` DM respawn delay (`g_items.c:184,1207-1208`):
/// when `CTF_RANDOM_QUAD (8192)` is set, `50 + (rand_u32 % 31)` (50..=80s); else `rules.quad_seconds`.
pub fn lmctf_quad_respawn_seconds(rules: &LmctfRules, rand_u32: u32) -> i32 {
    if (rules.ctf_flags & CTF_RANDOM_QUAD) != 0 {
        50 + (rand_u32 % 31) as i32
    } else {
        rules.quad_seconds.clamp(1, 1199)
    }
}

/// Maplist entry with optional min/max player bounds (`lmctf60/g_main.c:558-563,662-664`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LmctfMapEntry {
    pub map: String,
    pub min_players: i32,
    pub max_players: i32,
}

/// Parse one `maplist` entry (`"mapname"` or `"mapname min max"`).
pub fn parse_maplist_entry(line: &str) -> Option<LmctfMapEntry> {
    let mut parts = line.split_whitespace();
    let map = parts.next()?.to_string();
    let min_players = parts
        .next()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    let max_players = parts
        .next()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(i32::MAX);
    Some(LmctfMapEntry {
        map,
        min_players,
        max_players,
    })
}

/// `getRandomMapByPlayerCount(playerCount())` (`lmctf60/g_main.c:558-563,662-664`):
/// filters `map_list` entries whose `[min_players, max_players]` covers `player_count`
/// (falling back to all entries if none match) and picks one using `random01`.
pub fn select_random_map_by_player_count(
    map_list: &[String],
    player_count: i32,
    random01: f64,
) -> Option<String> {
    let entries: Vec<LmctfMapEntry> = map_list
        .iter()
        .filter_map(|s| parse_maplist_entry(s))
        .collect();
    if entries.is_empty() {
        return None;
    }
    let eligible: Vec<&LmctfMapEntry> = entries
        .iter()
        .filter(|e| player_count >= e.min_players && player_count <= e.max_players)
        .collect();
    let pool: Vec<&LmctfMapEntry> = if eligible.is_empty() {
        entries.iter().collect()
    } else {
        eligible
    };
    let idx =
        ((random01.clamp(0.0, 0.999999) * pool.len() as f64).floor() as usize).min(pool.len() - 1);
    Some(pool[idx].map.clone())
}

/// Parsed `skins.txt` `[red]`/`[blue]` team skin allowlist (`lmctf60/g_skins.c:27-257`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfSkinAllowlist {
    pub red: Vec<String>,
    pub blue: Vec<String>,
}

impl LmctfSkinAllowlist {
    /// `SkinsReadFile`: parse `[red]` and `[blue]` `model/skin` sections, ignoring `#`/`//` comments.
    pub fn parse(contents: &str) -> Self {
        let mut list = Self::default();
        let mut section = 0i32;
        for raw in contents.lines() {
            let line = raw
                .split("//")
                .next()
                .unwrap_or("")
                .split('#')
                .next()
                .unwrap_or("")
                .trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower == "[red]" {
                section = 1;
            } else if lower == "[blue]" {
                section = 2;
            } else if section == 1 {
                list.red.push(lower);
            } else if section == 2 {
                list.blue.push(lower);
            }
        }
        list
    }

    /// `SkinAllowed(team, skin)`: true if the team's list is empty or contains `model/skin` (case-insensitive).
    pub fn allowed(&self, team: i32, skin: &str) -> bool {
        let target = match team {
            1 => &self.red,
            2 => &self.blue,
            _ => return true,
        };
        if target.is_empty() {
            return true;
        }
        let lower = skin.trim().to_ascii_lowercase();
        target.iter().any(|allowed| allowed == &lower)
    }

    /// First allowed fallback skin for a team when the requested skin is disallowed.
    pub fn fallback(&self, team: i32) -> Option<&str> {
        let target = match team {
            1 => &self.red,
            2 => &self.blue,
            _ => return None,
        };
        target.first().map(String::as_str)
    }
}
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

/// Toss velocity (`ctf_TossEnt`): `VectorScale(forward, 200, vel); vel[2] = 300;`.
pub fn toss_velocity(forward: [f64; 3]) -> [f64; 3] {
    [forward[0] * 200.0, forward[1] * 200.0, 300.0]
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
mod tests {
    use super::*;

    #[test]
    fn lmctf_quad_disabled_weapons_maplist_and_skins() {
        let mut rules = create_lmctf_rules();
        assert_eq!(rules.quad_seconds, 60);
        assert_eq!(lmctf_quad_respawn_seconds(&rules, 10), 60);
        rules.ctf_flags |= CTF_RANDOM_QUAD;
        assert_eq!(lmctf_quad_respawn_seconds(&rules, 10), 60);
        assert_eq!(lmctf_quad_respawn_seconds(&rules, 0), 50);
        assert_eq!(lmctf_quad_respawn_seconds(&rules, 30), 80);

        assert!(lmctf_weapon_disabled("weapon_bfg", 1));
        assert!(lmctf_weapon_disabled("weapon_plasma", 512));
        assert!(!lmctf_weapon_disabled("weapon_railgun", 1));

        let maps = vec!["small 0 4".to_string(), "big 5 16".to_string()];
        assert_eq!(
            select_random_map_by_player_count(&maps, 2, 0.5).as_deref(),
            Some("small")
        );
        assert_eq!(
            select_random_map_by_player_count(&maps, 8, 0.5).as_deref(),
            Some("big")
        );

        let skins = LmctfSkinAllowlist::parse("[red]\nmale/ctf_r\n[blue]\nmale/ctf_b\n");
        assert!(skins.allowed(1, "male/ctf_r"));
        assert!(!skins.allowed(1, "male/ctf_b"));
        assert!(skins.allowed(2, "male/ctf_b"));
    }
}
