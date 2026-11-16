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

/// `readNativeWeaponBehaviorDocument` in `src/content/catalog/native-weapon-behaviors.ts`.
pub fn read_native_weapon_behavior_document(bytes: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "Invalid native weapon behavior document".to_string())?;
    let record = value.as_object().ok_or_else(|| "Invalid native weapon behavior document".to_string())?;
    if record.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return Err("Invalid native weapon behavior document".to_string());
    }
    record
        .get("profiles")
        .and_then(serde_json::Value::as_array)
        .map(|profiles| profiles.clone())
        .ok_or_else(|| "Invalid native weapon behavior document".to_string())
}

/// `readQvmWeaponBehaviorDocument` in `src/content/catalog/qvm-weapon-behaviors.ts`.
pub fn read_qvm_weapon_behavior_document(bytes: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "Invalid qvm weapon behavior document".to_string())?;
    let record = value.as_object().ok_or_else(|| "Invalid qvm weapon behavior document".to_string())?;
    if record.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return Err("Invalid qvm weapon behavior document".to_string());
    }
    record
        .get("profiles")
        .and_then(serde_json::Value::as_array)
        .map(|profiles| profiles.clone())
        .ok_or_else(|| "Invalid qvm weapon behavior document".to_string())
}

/// Mounted native weapon behavior (sync mount-scan entry).
#[derive(Clone, Debug, PartialEq)]
pub struct MountedNativeWeaponBehavior {
    pub artifact_path: String,
    pub digest: String,
    pub declaration: serde_json::Value,
}

/// Mounted QVM weapon behavior (sync mount-scan entry).
#[derive(Clone, Debug, PartialEq)]
pub struct MountedQvmWeaponBehavior {
    pub artifact_path: String,
    pub digest: String,
    pub abi_profile: String,
    pub declaration: serde_json::Value,
}

/// QuakeC weapon behavior discovery result.
#[derive(Clone, Debug, PartialEq)]
pub enum MountedWeaponBehaviorDiscovery {
    Declared { declarations: Vec<serde_json::Value> },
    Undeclared { reason: String },
}

/// Opener for sync mount scans: `None` is a miss, `Err` is a host fault.
pub trait MountBytesReader {
    fn open_bytes(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
}

/// `discoverNativeWeaponBehaviors` in `src/content/catalog/native-weapon-behaviors.ts` as a sync mount scan.
pub fn discover_native_weapon_behaviors<R: MountBytesReader>(
    reader: &R,
    provider: &str,
) -> Result<Option<Vec<MountedNativeWeaponBehavior>>, String> {
    let document = reader.open_bytes("native-weapon-behaviors.json")?;
    if document.is_none() {
        let dll = reader.open_bytes("game_x64.dll")?;
        if dll.is_none() {
            return Ok(None);
        }
        let bytes = dll.unwrap();
        let digest = crate::mount_gate::digest_bytes(&bytes);
        let declaration = serde_json::json!({
            "version": 1,
            "kind": "q2-api2023-trajectory",
            "abi": "windows-x86-64",
            "artifactPath": "game_x64.dll",
            "artifactDigest": digest,
            "id": "q2:builtin",
            "title": "builtin rerelease behavior",
            "provider": provider,
        });
        return Ok(Some(vec![MountedNativeWeaponBehavior {
            artifact_path: "game_x64.dll".to_string(),
            digest,
            declaration,
        }]));
    }
    let profiles = read_native_weapon_behavior_document(&document.unwrap())?;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for declaration in profiles {
        let artifact_path = declaration
            .get("artifactPath")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid native weapon behavior declaration".to_string())?;
        let normalized = crate::paths::normalize_resource_path(artifact_path)?;
        let opened = reader.open_bytes(&normalized)?;
        let Some(bytes) = opened else {
            return Err(format!("Declared native behavior artifact is missing: {normalized}"));
        };
        let digest = crate::mount_gate::digest_bytes(&bytes);
        let id = declaration.get("id").and_then(serde_json::Value::as_str).unwrap_or(&normalized).to_string();
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate native weapon behavior {id}"));
        }
        result.push(MountedNativeWeaponBehavior {
            artifact_path: normalized,
            digest,
            declaration,
        });
    }
    Ok(Some(result))
}

/// `discoverQvmWeaponBehaviors` in `src/content/catalog/qvm-weapon-behaviors.ts` as a sync mount scan.
pub fn discover_qvm_weapon_behaviors<R: MountBytesReader>(
    reader: &R,
    _provider: &str,
) -> Result<Option<Vec<MountedQvmWeaponBehavior>>, String> {
    let opened = reader.open_bytes("qvm-weapon-behaviors.json")?;
    let Some(bytes) = opened else {
        return Ok(None);
    };
    let profiles = read_qvm_weapon_behavior_document(&bytes)?;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for declaration in profiles {
        let artifact_path = declaration
            .get("artifactPath")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid qvm weapon behavior declaration".to_string())?;
        let normalized = crate::paths::normalize_resource_path(artifact_path)?;
        let abi_profile = declaration
            .get("abiProfile")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid qvm weapon behavior declaration".to_string())?;
        if abi_profile != "q3-modern" && abi_profile != "q3-1.16n-base" {
            return Err("Invalid qvm weapon behavior declaration".to_string());
        }
        let artifact_bytes = reader.open_bytes(&normalized)?;
        let Some(bytes) = artifact_bytes else {
            return Err(format!("Declared QVM behavior artifact is missing: {normalized}"));
        };
        let digest = crate::mount_gate::digest_bytes(&bytes);
        let id = declaration
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(|id| format!("qvm:{id}"))
            .or_else(|| declaration.get("artifactPath").and_then(serde_json::Value::as_str).map(str::to_string))
            .unwrap_or(normalized.clone());
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate QVM weapon behavior {id}"));
        }
        result.push(MountedQvmWeaponBehavior {
            artifact_path: normalized,
            digest,
            abi_profile: abi_profile.to_string(),
            declaration,
        });
    }
    Ok(Some(result))
}

/// `discoverQcWeaponBehaviors` in `src/content/catalog/weapon-behaviors.ts` as a sync mount scan.
/// Without the QcProgram bytecode surface, `undeclared` reports the same reason; `declared`
/// validates entry shape and digest like `discoverQcWeaponBehaviors` then returns raw declarations.
pub fn discover_qc_weapon_behaviors<R: MountBytesReader>(
    reader: &R,
) -> Result<MountedWeaponBehaviorDiscovery, String> {
    let resource = reader.open_bytes("weapon-behaviors.json")?;
    let Some(bytes) = resource else {
        return Ok(MountedWeaponBehaviorDiscovery::Undeclared {
            reason: "No authored weapon behavior declaration; bytecode callback stores do not establish projectile role, activation gate or selected aspect".to_string(),
        });
    };
    let document = read_weapon_behavior_document(&bytes)?;
    let mut seen = std::collections::HashSet::new();
    for entry in &document.behaviors {
        let record = entry.as_object().ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
        let id = record.get("id").and_then(serde_json::Value::as_str).ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
        if !id.contains(':') || id.chars().any(char::is_whitespace) {
            return Err("Invalid weapon behavior entry".to_string());
        }
        if record.get("title").and_then(serde_json::Value::as_str).is_none() {
            return Err("Invalid weapon behavior entry".to_string());
        }
        let digest = record
            .get("artifactDigest")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid weapon behavior artifact digest".to_string())?;
        if !(digest.starts_with("sha256:") && digest.len() == 71 && digest[7..].chars().all(|c| c.is_ascii_hexdigit()))
            && !digest.chars().all(|c| c.is_ascii_hexdigit())
            || (!digest.starts_with("sha256:") && digest.len() != 64)
        {
            return Err("Invalid weapon behavior artifact digest".to_string());
        }
        if record.get("fireFunction").and_then(serde_json::Value::as_str).is_none() {
            return Err("Invalid weapon behavior entry".to_string());
        }
        if let Some(activation) = record.get("activationFunction") {
            if !activation.is_string() {
                return Err("Invalid weapon behavior entry".to_string());
            }
        }
        let role = record.get("role").and_then(serde_json::Value::as_str).ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
        if !["rocket", "grenade", "nail", "bolt", "plasma", "energy", "grapple"].contains(&role) {
            return Err("Invalid weapon behavior entry".to_string());
        }
        if record.get("aspect").and_then(serde_json::Value::as_str) != Some("trajectory") {
            return Err("Invalid weapon behavior entry".to_string());
        }
        if !seen.insert(id.to_string()) {
            return Err(format!("Duplicate declared weapon behavior {id}"));
        }
    }
    Ok(MountedWeaponBehaviorDiscovery::Declared {
        declarations: document.behaviors,
    })
}

impl MountBytesReader for crate::mount_gate::BorrowedMountedReader<'_> {
    fn open_bytes(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.open(path)?.map(|opened| opened.bytes))
    }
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
