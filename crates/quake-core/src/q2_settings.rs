// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 server setting collections.
//! Port of the collection builders in `src/settings/server/q2.ts`
//! (`q2LimitSettings`, `q2CombatSettings`, `q2SpawnSettings`,
//! `q2RereleaseSettings`, `q2DeathBallSettings`, `q2CtfCaptureSettings`)
//! and `q2ServerSettingCollections` from `q2-owner.ts`.

use crate::server_setting::ServerSettingKind;

/// Server setting target (`ServerSettingTarget`).
#[derive(Clone, Debug, PartialEq)]
pub enum SettingTarget {
    Value { name: String },
    Bit {
        name: String,
        mask: i64,
        inverted: bool,
    },
}

/// `ServerSettingDefinition` (kind-specific control fields).
#[derive(Clone, Debug)]
pub struct SettingDefinition {
    pub id: String,
    pub label: String,
    pub description: String,
    pub default_value: String,
    pub apply_at: String,
    pub target: SettingTarget,
    pub kind: ServerSettingKind,
}

/// `ServerSettingCollection`.
#[derive(Clone, Debug)]
pub struct SettingCollection {
    pub id: String,
    pub definitions: Vec<SettingDefinition>,
}

fn server_limit(
    id: &str,
    name: &str,
    label: &str,
    default_value: f64,
    description: &str,
    apply_at: &str,
    integer: bool,
) -> SettingDefinition {
    SettingDefinition {
        id: id.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        default_value: format!("{default_value}"),
        apply_at: apply_at.to_string(),
        target: SettingTarget::Value {
            name: name.to_string(),
        },
        kind: ServerSettingKind::Slider {
            minimum: 0.0,
            maximum: 2147483647.0,
            integer,
        },
    }
}

fn server_toggle(
    id: &str,
    target: SettingTarget,
    label: &str,
    default_value: bool,
    description: &str,
    apply_at: &str,
) -> SettingDefinition {
    SettingDefinition {
        id: id.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        default_value: if default_value {
            "1".to_string()
        } else {
            "0".to_string()
        },
        apply_at: apply_at.to_string(),
        target,
        kind: ServerSettingKind::Toggle,
    }
}

pub struct CollectionDefaults {
    pub time_limit_minutes: f64,
    pub frag_limit: i64,
    pub capture_limit: i64,
}

/// `q2LimitSettings`.
pub fn q2_limit_settings(d: &CollectionDefaults) -> SettingCollection {
    SettingCollection {
        id: "q2:limits".to_string(),
        definitions: vec![
            server_limit(
                "server:time-limit",
                "timelimit",
                "Time limit (minutes)",
                d.time_limit_minutes,
                "End the level after this many minutes. Zero disables the limit.",
                "live",
                false,
            ),
            server_limit(
                "server:frag-limit",
                "fraglimit",
                "Frag limit",
                d.frag_limit as f64,
                "End the level when a player reaches this score. Zero disables the limit.",
                "live",
                true,
            ),
        ],
    }
}

/// `q2CtfCaptureSettings`.
pub fn q2_ctf_capture_settings(d: &CollectionDefaults) -> SettingCollection {
    SettingCollection {
        id: "q2:ctf-captures".to_string(),
        definitions: vec![server_limit(
            "server:capture-limit",
            "capturelimit",
            "Capture limit",
            d.capture_limit as f64,
            "End the level when a team reaches this capture count. Zero disables the limit.",
            "live",
            true,
        )],
    }
}

/// `q2CombatSettings`.
pub fn q2_combat_settings() -> SettingCollection {
    SettingCollection {
        id: "q2:combat".to_string(),
        definitions: vec![server_toggle(
            "server:friendly-fire",
            SettingTarget::Bit {
                name: "dmflags".to_string(),
                mask: 256,
                inverted: true,
            },
            "Friendly fire",
            true,
            "Allow damage to teammates using the selected combat rules. Self-damage follows those rules.",
            "live",
        )],
    }
}

/// `q2DeathBallSettings`.
pub fn q2_death_ball_settings() -> SettingCollection {
    SettingCollection {
        id: "q2:deathball".to_string(),
        definitions: vec![server_limit(
            "server:goal-limit",
            "goallimit",
            "Goal limit",
            0.0,
            "End DeathBall when a team reaches this goal score. Zero disables the limit.",
            "live",
            true,
        )],
    }
}

/// `q2RereleaseSettings`.
pub fn q2_rerelease_settings() -> SettingCollection {
    let value = |name: &str| SettingTarget::Value {
        name: name.to_string(),
    };
    let toggle = |id: &str, name: &str, label: &str, default: bool, description: &str, apply: &str| {
        server_toggle(id, value(name), label, default, description, apply)
    };
    SettingCollection {
        id: "q2:rerelease".to_string(),
        definitions: vec![
            toggle(
                "server:q2.random-items",
                "g_dm_random_items",
                "Random item respawns",
                false,
                "Replace respawning pickups using the source item categories.",
                "live",
            ),
            toggle(
                "server:q2.no-quadfire-drop",
                "g_dm_no_quadfire_drop",
                "Prevent DualFire drop",
                false,
                "Do not drop active DualFire Damage on death.",
                "live",
            ),
            toggle(
                "server:q2.instant-switch",
                "g_instant_weapon_switch",
                "Instant weapon switching",
                false,
                "Skip weapon lowering and raising animations.",
                "next-map",
            ),
            server_limit(
                "server:q2.weapon-respawn",
                "g_weapon_respawn_time",
                "Weapon respawn seconds",
                30.0,
                "Delay before a collected deathmatch weapon returns.",
                "live",
                false,
            ),
            toggle(
                "server:q2.weapons-stay",
                "g_dm_weapons_stay",
                "Weapons stay",
                false,
                "Leave map weapons for other players.",
                "live",
            ),
            toggle(
                "server:q2.instant-items",
                "g_dm_instant_items",
                "Instant powerups",
                true,
                "Activate powerups on pickup.",
                "live",
            ),
            toggle(
                "server:q2.same-level",
                "g_dm_same_level",
                "Repeat current level",
                false,
                "Restart the same map after the match.",
                "live",
            ),
            toggle(
                "server:q2.no-quad-drop",
                "g_dm_no_quad_drop",
                "Prevent Quad drop",
                false,
                "Do not drop active Quad Damage on death.",
                "live",
            ),
            toggle(
                "server:q2.no-stack-double",
                "g_dm_no_stack_double",
                "Disable stacked Double Damage",
                false,
                "Do not stack Double Damage with other damage multipliers.",
                "live",
            ),
            toggle(
                "server:q2.strong-mines",
                "g_dm_strong_mines",
                "Strong proximity mines",
                false,
                "Use the source strong mine damage policy.",
                "live",
            ),
            toggle(
                "server:q2.squad-respawn",
                "g_coop_squad_respawn",
                "Respawn near teammates",
                true,
                "Use the source safe teammate respawn checks.",
                "next-map",
            ),
            toggle(
                "server:q2.instanced-items",
                "g_coop_instanced_items",
                "Individual cooperative pickups",
                true,
                "Each cooperative player can collect their own copy of an eligible pickup.",
                "next-map",
            ),
            toggle(
                "server:q2.coop-lives",
                "g_coop_enable_lives",
                "Limited cooperative lives",
                false,
                "Use source cooperative lives and all-dead restart rules.",
                "next-map",
            ),
            server_limit(
                "server:q2.coop-num-lives",
                "g_coop_num_lives",
                "Extra cooperative lives",
                2.0,
                "Additional lives per cooperative player.",
                "next-map",
                true,
            ),
            toggle(
                "server:q2.player-collision",
                "g_coop_player_collision",
                "Cooperative player collision",
                false,
                "Allow cooperative players to block one another.",
                "next-map",
            ),
            toggle(
                "server:q2.force-respawn",
                "g_dm_force_respawn",
                "Force deathmatch respawn",
                false,
                "Respawn dead players using the source respawn delay.",
                "live",
            ),
            server_limit(
                "server:q2.respawn-time",
                "g_dm_force_respawn_time",
                "Forced respawn delay",
                0.0,
                "Seconds before forced respawn. Zero uses source timing.",
                "live",
                false,
            ),
            toggle(
                "server:q2.no-fall-damage",
                "g_dm_no_fall_damage",
                "Disable deathmatch fall damage",
                false,
                "Suppress falling damage in deathmatch.",
                "live",
            ),
            toggle(
                "server:q2.farthest-spawn",
                "g_dm_spawn_farthest",
                "Farthest deathmatch spawn",
                true,
                "Prefer the spawn farthest from living players.",
                "live",
            ),
            toggle(
                "server:q2.allow-exit",
                "g_dm_allow_exit",
                "Allow deathmatch exits",
                false,
                "Allow players to activate authored level exits.",
                "live",
            ),
        ],
    }
}

/// `q2SpawnSettings`.
pub fn q2_spawn_settings() -> SettingCollection {
    let bit = |id: &str, mask: i64, label: &str, description: &str| {
        server_toggle(
            id,
            SettingTarget::Bit {
                name: "dmflags".to_string(),
                mask,
                inverted: false,
            },
            label,
            false,
            description,
            "next-map",
        )
    };
    SettingCollection {
        id: "q2:item-spawn".to_string(),
        definitions: vec![
            bit(
                "server:q2.no-health",
                1,
                "Exclude health items",
                "Remove health pickups when the next map is spawned.",
            ),
            bit(
                "server:q2.no-powerups",
                2,
                "Exclude powerups",
                "Remove powerup pickups when the next map is spawned.",
            ),
            bit(
                "server:q2.no-armor",
                2048,
                "Exclude armor items",
                "Remove armor pickups when the next map is spawned.",
            ),
        ],
    }
}


const LMCTF_RUNES: [(&str, i64, &str); 5] = [
    ("damage", 1, "Damage Artifact"),
    ("haste", 4, "Haste Artifact"),
    ("resist", 2, "Resist Artifact"),
    ("regen", 8, "Regen Artifact"),
    ("vampire", 16, "Vampire Artifact"),
];

/// `lmctfLimitSettings` (defaults host-provided).
pub fn lmctf_limit_settings(time_limit_minutes: i64, frag_limit: i64) -> SettingCollection {
    SettingCollection {
        id: "q2:lmctf-limits".to_string(),
        definitions: vec![
            server_limit(
                "server:time-limit",
                "timelimit",
                "Match time (minutes)",
                time_limit_minutes as f64,
                "Duration used when the next LMCTF match starts. Does not reset an active countdown.",
                "next-match",
                true,
            ),
            server_limit(
                "server:frag-limit",
                "fraglimit",
                "Frag limit",
                frag_limit as f64,
                "Start the final countdown when a player reaches this score. Zero disables the limit.",
                "live",
                true,
            ),
        ],
    }
}

/// `lmctfRuneSettings` (defaults host-provided).
pub fn lmctf_rune_settings(runes: i64) -> SettingCollection {
    SettingCollection {
        id: "q2:lmctf-runes".to_string(),
        definitions: LMCTF_RUNES
            .iter()
            .map(|(kind, bit, name)| {
                server_toggle(
                    &format!("server:lmctf.rune.{kind}"),
                    SettingTarget::Bit {
                        name: "runes".to_string(),
                        mask: *bit,
                        inverted: false,
                    },
                    name,
                    (runes & *bit) != 0,
                    &format!("Spawn the {name} on the next map."),
                    "next-map",
                )
            })
            .collect(),
    }
}

/// `lmctfWeaponSettings`.
pub fn lmctf_weapon_settings(fast_switch: bool) -> SettingCollection {
    SettingCollection {
        id: "q2:lmctf-weapons".to_string(),
        definitions: vec![server_toggle(
            "server:lmctf.fast-switch",
            SettingTarget::Value {
                name: "fastswitch".to_string(),
            },
            "Fast weapon switching",
            fast_switch,
            "Use the selected LMCTF weapon owner's fast switch behavior.",
            "live",
        )],
    }
}

/// `q2ServerSettingCollections` (lmctf collections stay host-side).
pub fn q2_server_setting_collections(
    match_kind: &str,
    combat: bool,
    rerelease: bool,
    defaults: &CollectionDefaults,
) -> Vec<SettingCollection> {
    let mut collections = vec![q2_spawn_settings()];
    if combat {
        collections.push(q2_combat_settings());
    }
    if match_kind != "q2:lmctf" {
        collections.push(q2_limit_settings(defaults));
    }
    if match_kind == "q2:ctf" {
        collections.push(q2_ctf_capture_settings(defaults));
    }
    if match_kind == "q2:deathball" {
        collections.push(q2_death_ball_settings());
    }
    if rerelease {
        collections.push(q2_rerelease_settings());
    }
    collections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> CollectionDefaults {
        CollectionDefaults {
            time_limit_minutes: 15.0,
            frag_limit: 10,
            capture_limit: 8,
        }
    }

    #[test]
    fn selects_collections() {
        let collections = q2_server_setting_collections("q2:ctf", true, false, &defaults());
        let ids: Vec<&str> = collections.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["q2:item-spawn", "q2:combat", "q2:limits", "q2:ctf-captures"]);
        let limits = &collections[2];
        assert_eq!(limits.definitions[0].id, "server:time-limit");
        assert_eq!(limits.definitions[0].default_value, "15");
        let combat = q2_combat_settings();
        assert_eq!(combat.definitions[0].default_value, "1");
        let rerelease = q2_rerelease_settings();
        assert_eq!(rerelease.definitions.len(), 20);
    }

    #[test]
    fn lmctf_collections() {
        let limits = lmctf_limit_settings(20, 10);
        assert_eq!(limits.id, "q2:lmctf-limits");
        assert_eq!(limits.definitions[0].apply_at, "next-match");
        let runes = lmctf_rune_settings(15);
        assert_eq!(runes.definitions.len(), 5);
        assert_eq!(runes.definitions[0].default_value, "1");
        assert_eq!(runes.definitions[4].default_value, "0");
        let weapons = lmctf_weapon_settings(true);
        assert_eq!(weapons.definitions[0].id, "server:lmctf.fast-switch");
        assert_eq!(weapons.definitions[0].default_value, "1");
    }
}
