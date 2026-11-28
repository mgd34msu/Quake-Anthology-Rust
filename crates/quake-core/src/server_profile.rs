// SPDX-License-Identifier: GPL-2.0-or-later
//! Server profile parsing.
//! Pure core of `src/settings/server/profile.ts`
//! (`parseServerProfile`, `collectServerSettings` dedup, and the
//! capture-skip rule). Store IO stays host-side.

use crate::server_setting::{parse_server_setting, ServerSettingKind};
use std::collections::HashSet;

/// One saved profile override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileOverride {
    pub id: String,
    pub value: String,
}

/// Parsed server profile (version 1).
#[derive(Clone, Debug, PartialEq)]
pub struct ServerProfile {
    pub overrides: Vec<ProfileOverride>,
}

/// A setting definition used to validate overrides.
#[derive(Clone, Debug)]
pub struct ProfileDefinition {
    pub id: String,
    pub kind: ServerSettingKind,
    pub label: String,
}

/// `parseServerProfile` in `src/settings/server/profile.ts`: the
/// saved document (version + overrides) validated against definitions.
pub fn parse_server_profile(
    value: &serde_json::Value,
    definitions: &[ProfileDefinition],
) -> Result<ServerProfile, String> {
    let input = value
        .as_object()
        .ok_or_else(|| "Expected a server profile object".to_string())?;
    if input.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return Err("Unsupported server profile".to_string());
    }
    let Some(overrides) = input.get("overrides").and_then(serde_json::Value::as_array) else {
        return Err("Unsupported server profile".to_string());
    };
    let mut entries = Vec::with_capacity(overrides.len());
    for entry in overrides {
        let saved = entry
            .as_object()
            .ok_or_else(|| "Expected a server profile object".to_string())?;
        let id = saved
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Server profile setting has no selected owner".to_string())?
            .to_string();
        let value = saved
            .get("value")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Server profile setting has no selected owner".to_string())?
            .to_string();
        entries.push((id, value));
    }
    parse_profile(&entries, definitions)
}

/// Validate overrides against definitions: unknown ids, duplicate ids,
/// and invalid values fail. Returns the canonicalized overrides.
pub fn parse_profile(
    overrides: &[(String, String)],
    definitions: &[ProfileDefinition],
) -> Result<ServerProfile, String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut parsed = Vec::new();
    for (id, value) in overrides {
        let definition = definitions
            .iter()
            .find(|d| &d.id == id)
            .ok_or_else(|| "Server profile setting has no selected owner".to_string())?;
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate server profile setting {id}"));
        }
        let value = parse_server_setting(&definition.kind, &definition.label, value)?;
        parsed.push(ProfileOverride {
            id: id.clone(),
            value,
        });
    }
    Ok(ServerProfile { overrides: parsed })
}

/// `collectServerSettings`: duplicate definition ids fail.
pub fn collect_definitions(
    collections: &[Vec<ProfileDefinition>],
) -> Result<Vec<ProfileDefinition>, String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for collection in collections {
        for definition in collection {
            if !seen.insert(definition.id.clone()) {
                return Err(format!("Two selected components own {}", definition.id));
            }
            out.push(definition.clone());
        }
    }
    Ok(out)
}

/// Capture rule: live values outside the menu choices are omitted
/// (re-derived by the source at world start) instead of failing.
pub fn capture_value(kind: &ServerSettingKind, label: &str, desired: &str) -> Option<String> {
    parse_server_setting(kind, label, desired).ok()
}

/// Capture a full profile, skipping invalid live values.
pub fn capture_profile(bindings: &[(String, ServerSettingKind, String, String)]) -> ServerProfile {
    // (id, kind, label, desired)
    ServerProfile {
        overrides: bindings
            .iter()
            .filter_map(|(id, kind, label, desired)| {
                capture_value(kind, label, desired).map(|value| ProfileOverride {
                    id: id.clone(),
                    value,
                })
            })
            .collect(),
    }
}
