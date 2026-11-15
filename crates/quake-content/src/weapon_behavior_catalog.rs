// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior catalog.
//! Port of the `WeaponBehaviorCatalog` store of
//! `src/content/catalog/weapon-behaviors.ts`: duplicate-checked
//! definitions indexed by id and role. The QuakeC resolution
//! (`resolveQcWeaponBehavior`) and trajectory inspection need
//! the QcProgram bytecode surface and are staged out.

use std::collections::HashMap;

/// Projectile role a behavior fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileRole {
    Trajectory,
    Follow,
    Bounce,
}

/// One behavior entrypoint binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorEntrypoint {
    pub name: String,
}

/// Weapon behavior definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorDefinition {
    pub id: String,
    pub title: String,
    pub role: ProjectileRole,
    pub fire: BehaviorEntrypoint,
}

/// Duplicate-checked catalog.
#[derive(Default)]
pub struct WeaponBehaviorCatalog {
    entries: HashMap<String, WeaponBehaviorDefinition>,
}

impl WeaponBehaviorCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, definition: WeaponBehaviorDefinition) -> Result<(), String> {
        if self.entries.contains_key(&definition.id) {
            return Err(format!("Duplicate weapon behavior {}", definition.id));
        }
        self.entries.insert(definition.id.clone(), definition);
        Ok(())
    }

    pub fn for_role(&self, role: ProjectileRole) -> Vec<WeaponBehaviorDefinition> {
        self.entries
            .values()
            .filter(|entry| entry.role == role)
            .cloned()
            .collect()
    }

    pub fn require(&self, id: &str) -> Result<WeaponBehaviorDefinition, String> {
        self.entries
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Unknown weapon behavior {id}"))
    }
}

/// Weapon behavior declaration document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorDocument {
    pub artifact_path: Option<String>,
    pub behaviors: Vec<serde_json::Value>,
}

/// Read a weapon behavior declaration document.
pub fn read_weapon_behavior_document(bytes: &[u8]) -> Result<WeaponBehaviorDocument, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| "Invalid weapon behavior declaration".to_string())?;
    let record = value
        .as_object()
        .ok_or_else(|| "Invalid weapon behavior declaration".to_string())?;
    if record.get("version").and_then(|version| version.as_i64()) != Some(1) {
        return Err("Invalid weapon behavior declaration".to_string());
    }
    let behaviors = record
        .get("behaviors")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "Invalid weapon behavior declaration".to_string())?
        .clone();
    let artifact_path = match record.get("artifactPath") {
        None => None,
        Some(value) => Some(crate::paths::normalize_resource_path(
            value
                .as_str()
                .ok_or_else(|| "Invalid weapon behavior artifact path".to_string())?,
        )? ),
    };
    Ok(WeaponBehaviorDocument {
        artifact_path,
        behaviors,
    })
}

/// Read a behavior entry id.
pub fn weapon_behavior_entry_id(entry: &serde_json::Value) -> Result<String, String> {
    entry
        .get("id")
        .and_then(|id| id.as_str())
        .map(str::to_string)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())
}

#[cfg(test)]
mod document_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_documents() {
        let bytes = br#"{"version": 1, "artifactPath": "progs/behaviors.json", "behaviors": []}"#;
        let document = read_weapon_behavior_document(bytes).unwrap();
        assert_eq!(
            document.artifact_path,
            Some("progs/behaviors.json".to_string())
        );
        assert!(document.behaviors.is_empty());
    }

    #[test]
    fn rejects_bad_documents() {
        assert!(read_weapon_behavior_document(br#"{"version": 2, "behaviors": []}"#).is_err());
        assert!(read_weapon_behavior_document(br#"{"version": 1}"#).is_err());
        assert!(read_weapon_behavior_document(b"not json").is_err());
        assert!(read_weapon_behavior_document(
            br#"{"version": 1, "behaviors": [], "artifactPath": 3}"#
        )
        .is_err());
    }

    #[test]
    fn reads_entry_ids() {
        assert_eq!(
            weapon_behavior_entry_id(&json!({"id": "q1:behaviors"})),
            Ok("q1:behaviors".to_string())
        );
        assert!(weapon_behavior_entry_id(&json!({"name": "x"})).is_err());
        assert!(weapon_behavior_entry_id(&json!("x")).is_err());
    }
}

#[cfg(test)]
    fn definition(id: &str, role: ProjectileRole) -> WeaponBehaviorDefinition {
        WeaponBehaviorDefinition {
            id: id.to_string(),
            title: id.to_string(),
            role,
            fire: BehaviorEntrypoint {
                name: "fire".to_string(),
            },
        }
    }

    #[test]
    fn indexes_by_id_and_role() {
        let mut catalog = WeaponBehaviorCatalog::new();
        catalog
            .add(definition("q1:trajectory", ProjectileRole::Trajectory))
            .unwrap();
        catalog
            .add(definition("q1:bounce", ProjectileRole::Bounce))
            .unwrap();
        assert_eq!(catalog.for_role(ProjectileRole::Bounce).len(), 1);
        assert!(catalog.require("q1:trajectory").is_ok());
        assert!(catalog.require("missing").is_err());
    }

mod tests {
    use super::*;

    #[test]
    fn rejects_duplicates() {
        let mut catalog = WeaponBehaviorCatalog::new();
        catalog
            .add(definition("q1:trajectory", ProjectileRole::Trajectory))
            .unwrap();
        assert!(catalog
            .add(definition("q1:trajectory", ProjectileRole::Trajectory))
            .is_err());
    }
}
