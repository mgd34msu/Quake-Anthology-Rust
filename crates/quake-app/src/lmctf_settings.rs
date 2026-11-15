// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF setting collections.
//! Port of `src/settings/server/lmctf.ts` (`lmctfLimitSettings`,
//! `lmctfRuneSettings`, `lmctfWeaponSettings`).

use quake_content::q2_lmctf_types::{DEFAULT_RUNES, LMCTF_RUNES};

use crate::server_common::{server_limit, server_toggle, ServerSettingDefinition, ServerSettingTarget};

/// One server setting collection.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSettingCollection {
    pub id: &'static str,
    pub definitions: Vec<ServerSettingDefinition>,
}

/// Limit settings: time and frag limits.
pub fn lmctf_limit_settings() -> ServerSettingCollection {
    // createLmctfRules defaults.
    let (time_limit_minutes, frag_limit) = (0, 0);
    ServerSettingCollection {
        id: "q2:lmctf-limits",
        definitions: vec![
            server_limit(
                "server:time-limit",
                "timelimit",
                "Match time (minutes)",
                time_limit_minutes as f64,
                "Duration used when the next LMCTF match starts. Does not reset an active countdown.",
                Some("next-match"),
                true,
            ),
            server_limit(
                "server:frag-limit",
                "fraglimit",
                "Frag limit",
                frag_limit as f64,
                "Start the final countdown when a player reaches this score. Zero disables the limit.",
                None,
                true,
            ),
        ],
    }
}

/// Rune toggles.
pub fn lmctf_rune_settings() -> ServerSettingCollection {
    let runes = DEFAULT_RUNES;
    ServerSettingCollection {
        id: "q2:lmctf-runes",
        definitions: LMCTF_RUNES
            .iter()
            .map(|(kind, bit, _, _, _, name)| {
                server_toggle(
                    &format!("server:lmctf.rune.{kind}"),
                    ServerSettingTarget::Bit {
                        name: "runes".to_string(),
                        mask: *bit as i64,
                        inverted: false,
                    },
                    name,
                    (runes & bit) != 0,
                    &format!("Spawn the {name} on the next map."),
                    Some("next-map"),
                )
            })
            .collect(),
    }
}

/// Weapon settings.
pub fn lmctf_weapon_settings() -> ServerSettingCollection {
    ServerSettingCollection {
        id: "q2:lmctf-weapons",
        definitions: vec![server_toggle(
            "server:lmctf.fast-switch",
            ServerSettingTarget::Value {
                name: "fastswitch".to_string(),
            },
            "Fast weapon switching",
            false,
            "Use the selected LMCTF weapon owner's fast switch behavior.",
            None,
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_collection() {
        let collection = lmctf_limit_settings();
        assert_eq!(collection.id, "q2:lmctf-limits");
        assert_eq!(collection.definitions.len(), 2);
        match &collection.definitions[0] {
            ServerSettingDefinition::Slider { id, apply_at, .. } => {
                assert_eq!(id, "server:time-limit");
                assert_eq!(apply_at, "next-match");
            }
            _ => panic!("expected slider"),
        }
    }

    #[test]
    fn rune_toggles() {
        let collection = lmctf_rune_settings();
        assert_eq!(collection.definitions.len(), 5);
        match &collection.definitions[0] {
            ServerSettingDefinition::Toggle { id, target, default_value, .. } => {
                assert_eq!(id, "server:lmctf.rune.damage");
                assert_eq!(
                    target,
                    &ServerSettingTarget::Bit {
                        name: "runes".to_string(),
                        mask: 1,
                        inverted: false,
                    }
                );
                assert_eq!(default_value, "1");
            }
            _ => panic!("expected toggle"),
        }
        // Vampire bit 16 is outside the default rune mask 15.
        match &collection.definitions[4] {
            ServerSettingDefinition::Toggle { default_value, .. } => {
                assert_eq!(default_value, "0");
            }
            _ => panic!("expected toggle"),
        }
    }

    #[test]
    fn weapon_collection() {
        let collection = lmctf_weapon_settings();
        assert_eq!(collection.definitions.len(), 1);
        match &collection.definitions[0] {
            ServerSettingDefinition::Toggle { id, label, default_value, .. } => {
                assert_eq!(id, "server:lmctf.fast-switch");
                assert_eq!(label, "Fast weapon switching");
                assert_eq!(default_value, "0");
            }
            _ => panic!("expected toggle"),
        }
    }
}
