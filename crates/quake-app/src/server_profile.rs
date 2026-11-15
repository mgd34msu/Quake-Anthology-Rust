// SPDX-License-Identifier: GPL-2.0-or-later
//! Server profile parse/capture/apply.
//! Port of `src/settings/server/profile.ts` (pure parts; the
//! `ConfigStore` file IO stays host-bound, see
//! `save_server_profile_text`/`load_server_profile_text`).

use serde_json::{json, Value};

use crate::server_common::ServerSettingDefinition;
use crate::server_settings_owner::{server_setting_read, server_setting_write};
use quake_core::cvars::CvarRegistry;

/// One saved override (`{ id, value }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ServerProfileOverride {
    pub id: String,
    pub value: String,
}

/// `ServerProfile` (`{ version: 1, overrides }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ServerProfile {
    pub overrides: Vec<ServerProfileOverride>,
}

fn definition_id(definition: &ServerSettingDefinition) -> &str {
    match definition {
        ServerSettingDefinition::Slider { id, .. }
        | ServerSettingDefinition::Toggle { id, .. }
        | ServerSettingDefinition::TextEntry { id, .. }
        | ServerSettingDefinition::Choice { id, .. } => id,
    }
}

fn definition_label(definition: &ServerSettingDefinition) -> &str {
    match definition {
        ServerSettingDefinition::Slider { label, .. }
        | ServerSettingDefinition::Toggle { label, .. }
        | ServerSettingDefinition::TextEntry { label, .. }
        | ServerSettingDefinition::Choice { label, .. } => label,
    }
}

fn definition_default(definition: &ServerSettingDefinition) -> &str {
    match definition {
        ServerSettingDefinition::Slider { default_value, .. }
        | ServerSettingDefinition::Toggle { default_value, .. }
        | ServerSettingDefinition::TextEntry { default_value, .. }
        | ServerSettingDefinition::Choice { default_value, .. } => default_value,
    }
}

fn definition_apply_at(definition: &ServerSettingDefinition) -> &str {
    match definition {
        ServerSettingDefinition::Slider { apply_at, .. }
        | ServerSettingDefinition::Toggle { apply_at, .. }
        | ServerSettingDefinition::TextEntry { apply_at, .. }
        | ServerSettingDefinition::Choice { apply_at, .. } => apply_at,
    }
}

/// `collectServerSettings`.
pub fn collect_server_settings(
    collections: &[Vec<ServerSettingDefinition>],
) -> Result<Vec<ServerSettingDefinition>, String> {
    let mut definitions: Vec<ServerSettingDefinition> = Vec::new();
    for collection in collections {
        for definition in collection {
            if definitions.iter().any(|other| definition_id(other) == definition_id(definition)) {
                return Err(format!("Two selected components own {}", definition_id(definition)));
            }
            parse_server_setting(definition, definition_default(definition))?;
            definitions.push(definition.clone());
        }
    }
    Ok(definitions)
}

/// `parseServerSetting`.
pub fn parse_server_setting(definition: &ServerSettingDefinition, input: &str) -> Result<String, String> {
    let label = definition_label(definition);
    match definition {
        ServerSettingDefinition::Toggle { .. } => match input {
            "1" | "true" => Ok("1".to_string()),
            "0" | "false" => Ok("0".to_string()),
            _ => Err(format!("{label} requires a boolean")),
        },
        ServerSettingDefinition::Slider { minimum, maximum, integer, .. } => {
            let value: f64 = input.trim().parse().map_err(|_| format!("{label} is outside its allowed range"))?;
            if input.trim().is_empty()
                || !value.is_finite()
                || (*integer && value.fract() != 0.0)
                || value < *minimum as f64
                || value > *maximum as f64
            {
                return Err(format!("{label} is outside its allowed range"));
            }
            Ok(value.to_string())
        }
        ServerSettingDefinition::Choice { choices, .. } => {
            if choices.iter().any(|choice| choice.id == input) {
                Ok(input.to_string())
            } else {
                Err(format!("Unknown {label} choice"))
            }
        }
        ServerSettingDefinition::TextEntry { maximum_length, .. } => {
            if input.len() > *maximum_length || input.contains(['\0', '\r', '\n']) {
                return Err(format!("{label} contains invalid text"));
            }
            Ok(input.to_string())
        }
    }
}

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn record(value: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    if !is_record(value) {
        return Err("Expected a server profile object".to_string());
    }
    Ok(value.as_object().unwrap())
}

/// `parseServerProfile`.
pub fn parse_server_profile(
    value: &Value,
    definitions: &[ServerSettingDefinition],
) -> Result<ServerProfile, String> {
    let input = record(value)?;
    if input.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Unsupported server profile".to_string());
    }
    let Some(overrides) = input.get("overrides").and_then(Value::as_array) else {
        return Err("Unsupported server profile".to_string());
    };
    let mut seen: Vec<String> = Vec::new();
    let mut parsed = Vec::new();
    for entry in overrides {
        let saved = record(entry)?;
        let Some(id) = saved.get("id").and_then(Value::as_str) else {
            return Err("Server profile setting has no selected owner".to_string());
        };
        let Some(definition) = definitions
            .iter()
            .find(|candidate| definition_id(candidate) == id)
        else {
            return Err("Server profile setting has no selected owner".to_string());
        };
        let Some(value) = saved.get("value").and_then(Value::as_str) else {
            return Err("Server profile setting has no selected owner".to_string());
        };
        if seen.iter().any(|other| other == definition_id(definition)) {
            return Err(format!("Duplicate server profile setting {}", definition_id(definition)));
        }
        seen.push(definition_id(definition).to_string());
        parsed.push(ServerProfileOverride {
            id: definition_id(definition).to_string(),
            value: parse_server_setting(definition, value)?,
        });
    }
    Ok(ServerProfile { overrides: parsed })
}

fn profile_value(profile: &ServerProfile) -> Value {
    json!({
        "version": 1,
        "overrides": profile
            .overrides
            .iter()
            .map(|item| json!({ "id": item.id, "value": item.value }))
            .collect::<Vec<_>>(),
    })
}

/// `captureServerProfile`: source-authored values outside the menu
/// choices are omitted instead of rejecting the whole profile.
pub fn capture_server_profile(
    registry: &CvarRegistry,
    definitions: &[ServerSettingDefinition],
) -> Result<ServerProfile, String> {
    let mut overrides = Vec::new();
    for definition in definitions {
        let desired = match definition {
            ServerSettingDefinition::Toggle { target, .. }
            | ServerSettingDefinition::TextEntry { target, .. }
            | ServerSettingDefinition::Choice { target, .. } => {
                server_setting_read(registry, target)?.desired
            }
            ServerSettingDefinition::Slider { name, .. } => {
                let Some(entry) = registry.get(name) else { continue };
                entry.value.clone()
            }
        };
        if parse_server_setting(definition, &desired).is_ok() {
            overrides.push(ServerProfileOverride {
                id: definition_id(definition).to_string(),
                value: desired,
            });
        }
    }
    Ok(ServerProfile { overrides })
}

/// `applyServerProfile`: the write list resolves before any mutation.
pub fn apply_server_profile(
    registry: &mut CvarRegistry,
    profile: &ServerProfile,
    definitions: &[ServerSettingDefinition],
) -> Result<(), String> {
    let validated = parse_server_profile(&profile_value(profile), definitions)?;
    let mut writes: Vec<(&ServerSettingDefinition, String, String)> = Vec::new();
    for item in &validated.overrides {
        let Some(definition) = definitions
            .iter()
            .find(|candidate| definition_id(candidate) == item.id)
        else {
            return Err(format!("No server owner for {}", item.id));
        };
        writes.push((definition, item.id.clone(), item.value.clone()));
    }
    for (definition, _id, value) in writes {
        let _ = definition_apply_at(definition);
        match definition {
            ServerSettingDefinition::Toggle { target, apply_at, .. }
            | ServerSettingDefinition::TextEntry { target, apply_at, .. }
            | ServerSettingDefinition::Choice { target, apply_at, .. } => {
                server_setting_write(registry, target, &value, apply_at, false)?;
            }
            ServerSettingDefinition::Slider { name, .. } => {
                registry.set(name, &value);
            }
        }
    }
    Ok(())
}

/// `saveServerProfile` text form (pretty JSON + trailing newline).
pub fn save_server_profile_text(
    profile: &ServerProfile,
    definitions: &[ServerSettingDefinition],
) -> Result<String, String> {
    let validated = parse_server_profile(&profile_value(profile), definitions)?;
    Ok(serde_json::to_string_pretty(&profile_value(&validated))
        .map_err(|cause| cause.to_string())?
        + "\n")
}

/// `loadServerProfile` text form: non-JSON behaves like absent.
pub fn load_server_profile_text(
    text: &str,
    definitions: &[ServerSettingDefinition],
) -> Result<Option<ServerProfile>, String> {
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    parse_server_profile(&value, definitions).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_common::{server_limit, ChoiceOption};

    fn definitions() -> Vec<ServerSettingDefinition> {
        vec![
            ServerSettingDefinition::Toggle {
                id: "server:teamplay".to_string(),
                target: crate::server_common::ServerSettingTarget::Value { name: "teamplay".to_string() },
                label: "Teamplay".to_string(),
                default_value: "0".to_string(),
                description: "d".to_string(),
                apply_at: "next-map".to_string(),
            },
            server_limit("server:timelimit", "timelimit", "Timelimit", 30.0, "d", Some("next-map"), true),
            ServerSettingDefinition::Choice {
                id: "server:skill".to_string(),
                target: crate::server_common::ServerSettingTarget::Value { name: "skill".to_string() },
                label: "Skill".to_string(),
                default_value: "easy".to_string(),
                description: "d".to_string(),
                apply_at: "restart".to_string(),
                choices: vec![
                    ChoiceOption { id: "easy".to_string(), label: "Easy".to_string() },
                    ChoiceOption { id: "hard".to_string(), label: "Hard".to_string() },
                ],
            },
            ServerSettingDefinition::TextEntry {
                id: "server:hostname".to_string(),
                target: crate::server_common::ServerSettingTarget::Value { name: "hostname".to_string() },
                label: "Hostname".to_string(),
                default_value: "quake".to_string(),
                description: "d".to_string(),
                apply_at: "live".to_string(),
                maximum_length: 16,
            },
        ]
    }

    #[test]
    fn parses_all_kinds() {
        let defs = definitions();
        assert_eq!(parse_server_setting(&defs[0], "true").unwrap(), "1");
        assert!(parse_server_setting(&defs[0], "yes").is_err());
        assert_eq!(parse_server_setting(&defs[1], "5").unwrap(), "5");
        assert!(parse_server_setting(&defs[1], "-1").is_err());
        assert!(parse_server_setting(&defs[2], "hard").is_ok());
        assert!(parse_server_setting(&defs[2], "medium").is_err());
        assert!(parse_server_setting(&defs[3], "bad\nname").is_err());
    }

    #[test]
    fn profile_round_trip_and_validation() {
        let defs = definitions();
        let text = r#"{"version":1,"overrides":[{"id":"server:teamplay","value":"1"},{"id":"server:skill","value":"hard"}]}"#;
        let value: Value = serde_json::from_str(text).unwrap();
        let profile = parse_server_profile(&value, &defs).unwrap();
        assert_eq!(profile.overrides.len(), 2);
        let saved = save_server_profile_text(&profile, &defs).unwrap();
        assert!(saved.ends_with('\n'));
        let reloaded = load_server_profile_text(&saved, &defs).unwrap().unwrap();
        assert_eq!(reloaded, profile);
        assert_eq!(load_server_profile_text("not json", &defs).unwrap(), None);
        let dup = serde_json::from_str::<Value>(
            r#"{"version":1,"overrides":[{"id":"server:teamplay","value":"1"},{"id":"server:teamplay","value":"0"}]}"#,
        )
        .unwrap();
        assert!(parse_server_profile(&dup, &defs).is_err());
    }
}