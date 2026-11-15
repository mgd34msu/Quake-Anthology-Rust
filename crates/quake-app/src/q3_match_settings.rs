// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server setting collections.
//! Port of `src/settings/server/q3.ts` (`q3LimitSettings`,
//! `q3CombatSettings`, `q3MatchSettings`).

use quake_core::q3_game_cvars::q3_game_cvar_definitions;

use crate::lmctf_settings::ServerSettingCollection;
use crate::server_common::{
    server_friendly_fire, server_limit, ChoiceOption, ServerSettingDefinition, ServerSettingTarget,
};

fn source_default(missionpack: bool, name: &str) -> String {
    q3_game_cvar_definitions(missionpack)
        .into_iter()
        .find(|definition| definition.name == name)
        .map(|definition| definition.value.to_string())
        .unwrap_or_default()
}

fn source_default_number(missionpack: bool, name: &str) -> f64 {
    source_default(missionpack, name).parse::<f64>().unwrap_or(0.0)
}

/// `q3LimitSettings`: time, frag, and capture limits.
pub fn q3_limit_settings(missionpack: bool) -> ServerSettingCollection {
    ServerSettingCollection {
        id: "q3:limits",
        definitions: vec![
            server_limit(
                "server:time-limit",
                "timelimit",
                "Time limit (minutes)",
                source_default_number(missionpack, "timelimit"),
                "End play after this many minutes. Zero disables the limit.",
                None,
                true,
            ),
            server_limit(
                "server:frag-limit",
                "fraglimit",
                "Frag limit",
                source_default_number(missionpack, "fraglimit"),
                "End applicable matches at this score. Zero disables the limit.",
                None,
                true,
            ),
            server_limit(
                "server:capture-limit",
                "capturelimit",
                "Capture limit",
                source_default_number(missionpack, "capturelimit"),
                "End applicable team matches at this capture count. Zero disables the limit.",
                None,
                true,
            ),
        ],
    }
}

/// `q3CombatSettings`: friendly-fire toggle.
pub fn q3_combat_settings(missionpack: bool) -> ServerSettingCollection {
    ServerSettingCollection {
        id: "q3:combat",
        definitions: vec![server_friendly_fire(
            ServerSettingTarget::Value {
                name: "g_friendlyFire".to_string(),
            },
            source_default_number(missionpack, "g_friendlyFire") != 0.0,
        )],
    }
}

/// `q3MatchSettings`: gametype choices; missionpack adds one-flag,
/// overload, and harvester.
pub fn q3_match_settings(missionpack: bool) -> ServerSettingCollection {
    let modes: [(i32, &str); 8] = [
        (0, "Free for all"),
        (1, "Tournament"),
        (2, "Single player"),
        (3, "Team deathmatch"),
        (4, "Capture the flag"),
        (5, "One flag CTF"),
        (6, "Overload"),
        (7, "Harvester"),
    ];
    let count = if missionpack { modes.len() } else { 5 };
    ServerSettingCollection {
        id: "q3:match",
        definitions: vec![ServerSettingDefinition::Choice {
            id: "server:q3.game-type".to_string(),
            target: ServerSettingTarget::Value {
                name: "g_gametype".to_string(),
            },
            label: "Q3 match type".to_string(),
            default_value: source_default(missionpack, "g_gametype"),
            description: "Select source match rules for the next map. Equipment selections stay independent.".to_string(),
            apply_at: "next-map".to_string(),
            choices: modes[..count]
                .iter()
                .map(|(value, label)| ChoiceOption {
                    id: value.to_string(),
                    label: label.to_string(),
                })
                .collect(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_use_cvar_defaults() {
        let collection = q3_limit_settings(false);
        assert_eq!(collection.id, "q3:limits");
        assert_eq!(collection.definitions.len(), 3);
        let ServerSettingDefinition::Slider {
            id,
            default_value,
            integer,
            ..
        } = &collection.definitions[0]
        else {
            unreachable!()
        };
        assert_eq!(id, "server:time-limit");
        assert_eq!(default_value, "0");
        assert!(integer);
        let ServerSettingDefinition::Slider { default_value, .. } = &collection.definitions[1] else {
            unreachable!()
        };
        assert_eq!(default_value, "20");
    }

    #[test]
    fn combat_follows_cvar_default() {
        let collection = q3_combat_settings(false);
        assert_eq!(collection.id, "q3:combat");
        let ServerSettingDefinition::Toggle { id, default_value, .. } = &collection.definitions[0] else {
            unreachable!()
        };
        assert_eq!(id, "server:friendly-fire");
        assert_eq!(default_value, "0");
    }

    #[test]
    fn match_choices_extend_for_missionpack() {
        let base = q3_match_settings(false);
        assert_eq!(base.id, "q3:match");
        let ServerSettingDefinition::Choice { id, default_value, apply_at, choices, .. } =
            &base.definitions[0]
        else {
            unreachable!()
        };
        assert_eq!(id, "server:q3.game-type");
        assert_eq!(default_value, "0");
        assert_eq!(apply_at, "next-map");
        assert_eq!(choices.len(), 5);
        let pack = q3_match_settings(true);
        let ServerSettingDefinition::Choice { choices, .. } = &pack.definitions[0] else {
            unreachable!()
        };
        assert_eq!(choices.len(), 8);
        assert_eq!(choices[7].label, "Harvester");
        assert_eq!(choices[7].id, "7");
    }
}
