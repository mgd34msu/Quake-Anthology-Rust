// SPDX-License-Identifier: GPL-2.0-or-later
//! Server setting + profile kernels.
//! Port of `settings/server/profile.ts` (`parseServerSetting`,
//! `collectServerSettings`, `parseServerProfile`,
//! `captureServerProfile`, `applyServerProfile`), the bound layer
//! (`readServerSetting`/`writeServerSetting` over
//! `ServerSettingsOwner`), and the `q2-owner.ts` cvar save/restore
//! (`savedQ2ServerCvarsHave`, `restoreQ2ServerCvars`).

use quake_core::cvars::{CvarRegistry, CvarSaveState, CvarState};
use std::collections::HashSet;
use serde_json::Value;

/// One server setting definition (staged; `CvarSettingSpec` fields).
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSettingDefinition {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub default_value: String,
    // slider
    pub integer: bool,
    pub minimum: f64,
    pub maximum: f64,
    // choice
    pub choices: Vec<String>,
    // text-entry
    pub maximum_length: usize,
    // target identity for the owner layer (host-bound)
    pub target_name: String,
}

/// One profile override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerOverride {
    pub id: String,
    pub value: String,
}

/// `parseServerSetting` in `settings/server/profile.ts`.
pub fn parse_server_setting(definition: &ServerSettingDefinition, input: &str) -> Result<String, String> {
    match definition.kind.as_str() {
        "toggle" => {
            if input == "1" || input == "true" {
                Ok("1".to_owned())
            } else if input == "0" || input == "false" {
                Ok("0".to_owned())
            } else {
                Err(format!("{} requires a boolean", definition.label))
            }
        }
        "slider" => {
            let value: f64 = input.trim().parse().map_err(|_| {
                format!("{} is outside its allowed range", definition.label)
            })?;
            if input.trim().is_empty()
                || !value.is_finite()
                || (definition.integer && value.fract() != 0.0)
                || value < definition.minimum
                || value > definition.maximum
            {
                Err(format!("{} is outside its allowed range", definition.label))
            } else {
                Ok(value.to_string())
            }
        }
        "choice" => {
            if definition.choices.iter().any(|choice| choice == input) {
                Ok(input.to_owned())
            } else {
                Err(format!("Unknown {} choice", definition.label))
            }
        }
        "text-entry" => {
            if input.len() > definition.maximum_length
                || input.contains(['\0', '\r', '\n'])
            {
                Err(format!("{} contains invalid text", definition.label))
            } else {
                Ok(input.to_owned())
            }
        }
        _ => Err(format!("unknown setting kind {}", definition.kind)),
    }
}

/// `collectServerSettings` in `settings/server/profile.ts`.
pub fn collect_server_settings(
    collections: &[Vec<ServerSettingDefinition>],
) -> Result<Vec<ServerSettingDefinition>, String> {
    let mut definitions = HashSet::new();
    let mut out = Vec::new();
    for collection in collections {
        for definition in collection {
            if !definitions.insert(definition.id.clone()) {
                return Err(format!("Two selected components own {}", definition.id));
            }
            parse_server_setting(definition, &definition.default_value)?;
            out.push(definition.clone());
        }
    }
    Ok(out)
}

/// `parseServerProfile` in `settings/server/profile.ts`.
pub fn parse_server_profile(
    value: &Value,
    definitions: &[ServerSettingDefinition],
) -> Result<Vec<ServerOverride>, String> {
    let Some(input) = value.as_object() else {
        return Err("Expected a server profile object".to_owned());
    };
    if input.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Unsupported server profile".to_owned());
    }
    let Some(overrides) = input.get("overrides").and_then(Value::as_array) else {
        return Err("Unsupported server profile".to_owned());
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in overrides {
        let Some(saved) = entry.as_object() else {
            return Err("Expected a server profile object".to_owned());
        };
        let id = saved.get("id").and_then(Value::as_str).unwrap_or("");
        let Some(value) = saved.get("value").and_then(Value::as_str) else {
            return Err("Server profile setting has no selected owner".to_owned());
        };
        let Some(definition) = definitions.iter().find(|candidate| candidate.id == id) else {
            return Err("Server profile setting has no selected owner".to_owned());
        };
        if !seen.insert(id.to_owned()) {
            return Err(format!("Duplicate server profile setting {id}"));
        }
        out.push(ServerOverride {
            id: definition.id.clone(),
            value: parse_server_setting(definition, value)?,
        });
    }
    Ok(out)
}

/// `captureServerProfile` in `settings/server/profile.ts`: values
/// outside the menu choices are omitted, not rejected.
pub fn capture_server_profile(
    bindings: &[(ServerSettingDefinition, String)],
) -> Vec<ServerOverride> {
    let mut overrides = Vec::new();
    for (definition, desired) in bindings {
        if let Ok(value) = parse_server_setting(definition, desired) {
            overrides.push(ServerOverride {
                id: definition.id.clone(),
                value,
            });
        }
    }
    overrides
}

/// `applyServerProfile` in `settings/server/profile.ts`: resolve
/// the write list before any source mutation (write plan only).
pub fn apply_server_profile(
    profile: &[ServerOverride],
    definitions: &[ServerSettingDefinition],
) -> Result<Vec<ServerOverride>, String> {
    let validated = parse_server_profile(
        &serde_json::json!({
            "version": 1,
            "overrides": profile.iter().map(|entry| serde_json::json!({
                "id": entry.id, "value": entry.value
            })).collect::<Vec<_>>(),
        }),
        definitions,
    )?;
    for entry in &validated {
        if !definitions.iter().any(|candidate| candidate.id == entry.id) {
            return Err(format!("No server owner for {}", entry.id));
        }
    }
    Ok(validated)
}

/// `ServerSettingTarget` in `settings/server/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerSettingTarget {
    Value { name: String },
    Bit { name: String, mask: i64, inverted: bool },
}

/// `ServerSettingValues` in `settings/server/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSettingValues {
    pub desired: String,
    pub effective: String,
}

/// `ServerSettingStatus` in `settings/server/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSettingStatus {
    pub desired: String,
    pub effective: String,
    pub pending: bool,
    pub apply_at: String,
}

/// `ServerSettingsOwner` in `settings/server/types.ts`: the
/// configuration owner a [`BoundServerSetting`] writes through.
pub trait ServerSettingsOwner {
    /// `read` in `settings/server/types.ts`.
    fn read(&mut self, target: &ServerSettingTarget) -> Result<ServerSettingValues, String>;
    /// `write` in `settings/server/types.ts`.
    fn write(&mut self, target: &ServerSettingTarget, value: &str, apply_at: &str) -> Result<(), String>;
}

/// `BoundServerSetting` in `settings/server/types.ts`. The definition's
/// target and `applyAt` ride alongside it because the staged
/// [`ServerSettingDefinition`] carries only `target_name`.
pub struct BoundServerSetting<O> {
    pub definition: ServerSettingDefinition,
    pub target: ServerSettingTarget,
    pub apply_at: String,
    pub owner: O,
}

/// `readServerSetting` in `settings/server/profile.ts`.
pub fn read_server_setting<O: ServerSettingsOwner>(binding: &mut BoundServerSetting<O>) -> Result<ServerSettingStatus, String> {
    let values = binding.owner.read(&binding.target)?;
    let pending = values.desired != values.effective;
    Ok(ServerSettingStatus {
        desired: values.desired,
        effective: values.effective,
        pending,
        apply_at: binding.apply_at.clone(),
    })
}

/// `writeServerSetting` in `settings/server/profile.ts`.
pub fn write_server_setting<O: ServerSettingsOwner>(binding: &mut BoundServerSetting<O>, value: &str) -> Result<ServerSettingStatus, String> {
    let parsed = parse_server_setting(&binding.definition, value)?;
    let target = binding.target.clone();
    let apply_at = binding.apply_at.clone();
    binding.owner.write(&target, &parsed, &apply_at)?;
    read_server_setting(binding)
}

/// `savedQ2ServerCvarsHave` in `settings/server/q2-owner.ts`.
pub fn saved_q2_server_cvars_have(registry: &CvarRegistry, state: &CvarSaveState, name: &str) -> Result<bool, String> {
    let mut validated = CvarRegistry::new(registry.dialect, registry.context.clone());
    validated.restore_save_state(state)?;
    Ok(validated.find(name).is_some())
}

/// `restoreQ2ServerCvars` in `settings/server/q2-owner.ts`: validates
/// the saved state through a throwaway registry, then restores it
/// merged with the live registry's registered defaults.
pub fn restore_q2_server_cvars(registry: &mut CvarRegistry, state: &CvarSaveState) -> Result<(), String> {
    let mut validated = CvarRegistry::new(registry.dialect, registry.context.clone());
    validated.restore_save_state(state)?;
    let saved = validated.capture_save_state()?;
    let saved_names: HashSet<&str> = saved.order.iter().map(String::as_str).collect();
    let missing: Vec<_> = registry
        .snapshots(0)
        .into_iter()
        .filter(|variable| !saved_names.contains(variable.name.as_str()))
        .collect();
    let mut variables = saved.variables.clone();
    let mut order = Vec::with_capacity(missing.len() + saved.order.len());
    for variable in &missing {
        variables.push(CvarState {
            index: variables.len(),
            name: variable.name.clone(),
            value: variable.value.clone(),
            reset_value: variable.reset_value.clone(),
            latched_value: variable.latched_value.clone(),
            flags: variable.flags,
            modified: variable.modified,
            modification_count: variable.modification_count,
            numeric_value: variable.numeric_value,
            integer_value: variable.integer_value,
        });
        order.push(variable.name.clone());
    }
    order.extend(saved.order.iter().cloned());
    registry.restore_save_state(&CvarSaveState {
        dialect: saved.dialect,
        variables,
        order,
        changed_flags: saved.changed_flags,
        cheats_enabled: saved.cheats_enabled,
        server_active: saved.server_active,
        client_connected: saved.client_connected,
        high_characters: saved.high_characters,
        client_info: saved.client_info,
        server_info: saved.server_info,
        userinfo_dirty: saved.userinfo_dirty,
        console_variables: saved.console_variables,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(kind: &str) -> ServerSettingDefinition {
        ServerSettingDefinition {
            id: "server:test".to_owned(),
            label: "test".to_owned(),
            kind: kind.to_owned(),
            default_value: "1".to_owned(),
            integer: false,
            minimum: 0.0,
            maximum: 10.0,
            choices: vec!["a".to_owned(), "b".to_owned()],
            maximum_length: 8,
            target_name: "test".to_owned(),
        }
    }

    #[test]
    fn parsing() {
        assert_eq!(parse_server_setting(&definition("toggle"), "true").unwrap(), "1");
        assert_eq!(parse_server_setting(&definition("slider"), "2.5").unwrap(), "2.5");
        assert!(parse_server_setting(&definition("slider"), "99").is_err());
        assert!(parse_server_setting(&definition("choice"), "c").is_err());
        assert!(parse_server_setting(&definition("text-entry"), "a\nb").is_err());
    }

    #[test]
    fn capture_omits_malformed() {
        let bindings = vec![
            (definition("choice"), "a".to_owned()),
            (definition("toggle"), "weird".to_owned()),
        ];
        let captured = capture_server_profile(&bindings);
        assert_eq!(captured.len(), 1);
    }

    #[test]
    fn profile_roundtrip() {
        let definitions = vec![definition("toggle")];
        let value = serde_json::json!({
            "version": 1,
            "overrides": [{"id": "server:test", "value": "0"}],
        });
        let parsed = parse_server_profile(&value, &definitions).unwrap();
        assert_eq!(parsed[0].value, "0");
        let planned = apply_server_profile(&parsed, &definitions).unwrap();
        assert_eq!(planned, parsed);
    }
}
