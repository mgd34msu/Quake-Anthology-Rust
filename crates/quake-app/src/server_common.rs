// SPDX-License-Identifier: GPL-2.0-or-later
//! Common server setting constructors.
//! Port of `src/settings/server/common.ts` (`serverLimit`,
//! `serverToggle`, `serverFriendlyFire`).

/// Server setting target.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerSettingTarget {
    Value { name: String },
    Bit { name: String, mask: i64, inverted: bool },
}

/// One choice option (`{ id, label }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceOption {
    pub id: String,
    pub label: String,
}

/// Server setting definition.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerSettingDefinition {
    Slider {
        id: String,
        name: String,
        label: String,
        default_value: String,
        description: String,
        apply_at: String,
        minimum: i64,
        maximum: i64,
        step: f64,
        integer: bool,
    },
    Toggle {
        id: String,
        target: ServerSettingTarget,
        label: String,
        default_value: String,
        description: String,
        apply_at: String,
    },
    TextEntry {
        id: String,
        target: ServerSettingTarget,
        label: String,
        default_value: String,
        description: String,
        apply_at: String,
        maximum_length: usize,
    },
    Choice {
        id: String,
        target: ServerSettingTarget,
        label: String,
        default_value: String,
        description: String,
        apply_at: String,
        choices: Vec<ChoiceOption>,
    },
}

/// `serverLimit`: slider with 0..=i32::MAX bounds.
pub fn server_limit(
    id: &str,
    name: &str,
    label: &str,
    default_value: f64,
    description: &str,
    apply_at: Option<&str>,
    integer: bool,
) -> ServerSettingDefinition {
    ServerSettingDefinition::Slider {
        id: id.to_string(),
        name: name.to_string(),
        label: label.to_string(),
        default_value: format!("{default_value}"),
        description: description.to_string(),
        apply_at: apply_at.unwrap_or("live").to_string(),
        minimum: 0,
        maximum: 2147483647,
        step: if integer { 1.0 } else { 0.25 },
        integer,
    }
}

/// `serverToggle`: boolean setting written `1`/`0`.
pub fn server_toggle(
    id: &str,
    target: ServerSettingTarget,
    label: &str,
    default_value: bool,
    description: &str,
    apply_at: Option<&str>,
) -> ServerSettingDefinition {
    ServerSettingDefinition::Toggle {
        id: id.to_string(),
        target,
        label: label.to_string(),
        default_value: if default_value {
            "1".to_string()
        } else {
            "0".to_string()
        },
        description: description.to_string(),
        apply_at: apply_at.unwrap_or("live").to_string(),
    }
}

/// `serverFriendlyFire`: friendly-fire toggle.
pub fn server_friendly_fire(
    target: ServerSettingTarget,
    default_value: bool,
) -> ServerSettingDefinition {
    server_toggle(
        "server:friendly-fire",
        target,
        "Friendly fire",
        default_value,
        "Allow damage to teammates using the selected combat rules. Self-damage follows those rules.",
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_defaults() {
        match server_limit("server:maxplayers", "maxplayers", "Max players", 16.0, "desc", None, true) {
            ServerSettingDefinition::Slider {
                default_value,
                minimum,
                maximum,
                step,
                integer,
                ..
            } => {
                assert_eq!(default_value, "16");
                assert_eq!(minimum, 0);
                assert_eq!(maximum, 2147483647);
                assert_eq!(step, 1.0);
                assert!(integer);
            }
            _ => panic!("expected slider"),
        }
    }

    #[test]
    fn limit_fractional_step() {
        match server_limit("id", "name", "label", 1.5, "desc", Some("next-map"), false) {
            ServerSettingDefinition::Slider { step, apply_at, .. } => {
                assert_eq!(step, 0.25);
                assert_eq!(apply_at, "next-map");
            }
            _ => panic!("expected slider"),
        }
    }

    #[test]
    fn toggle_values() {
        match server_toggle(
            "id",
            ServerSettingTarget::Value {
                name: "x".to_string(),
            },
            "label",
            true,
            "desc",
            None,
        ) {
            ServerSettingDefinition::Toggle { default_value, apply_at, .. } => {
                assert_eq!(default_value, "1");
                assert_eq!(apply_at, "live");
            }
            _ => panic!("expected toggle"),
        }
    }

    #[test]
    fn friendly_fire_definition() {
        match server_friendly_fire(
            ServerSettingTarget::Value {
                name: "ff".to_string(),
            },
            false,
        ) {
            ServerSettingDefinition::Toggle { id, label, default_value, .. } => {
                assert_eq!(id, "server:friendly-fire");
                assert_eq!(label, "Friendly fire");
                assert_eq!(default_value, "0");
            }
            _ => panic!("expected toggle"),
        }
    }
}
