// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM compatibility declarations.
//! Port of `src/compat/qvm/compatibility.ts`
//! (`readQvmCompatibilityDeclaration`, `readQvmCompatibility`,
//! `parseQvmCompatibilityDeclaration`,
//! `parseQvmCompatibility`): every interface in a declaration
//! belongs to these exact module bytes. The mount `open` is a
//! host seam over caller-supplied bytes.

use serde_json::Value;

use quake_contracts::content::is_content_digest;

use crate::qvm_user_command::QvmAbiProfile;

/// QVM service role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmRole {
    Game,
    Cgame,
    Ui,
}

impl QvmRole {
    fn name(&self) -> &'static str {
        match self {
            QvmRole::Game => "qagame",
            QvmRole::Cgame => "cgame",
            QvmRole::Ui => "ui",
        }
    }
}

/// Module identity the declaration selects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmModuleIdentity {
    pub artifact_path: String,
    pub digest: String,
}

/// One compatibility declaration selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCompatibilityDeclaration {
    pub profile: QvmAbiProfile,
    pub has_primary: bool,
    pub has_equipment_presentation: bool,
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("qvm-compatibility.json: missing field {name}"))
}

fn normalize_resource_path(path: &str) -> Result<String, String> {
    let normalized = path.replace('\\', "/");
    let invalid = normalized.is_empty()
        || normalized.contains('\0')
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return Err(format!("Invalid relative resource path: {path}"));
    }
    Ok(normalized)
}

/// Parses the declaration and selects the entry for `module`/`role`.
pub fn parse_qvm_compatibility_declaration(
    value: &Value,
    module: &QvmModuleIdentity,
    role: QvmRole,
) -> Result<QvmCompatibilityDeclaration, String> {
    if field(value, "version")?.as_i64() != Some(1) {
        return Err("qvm-compatibility.json: expected version 1".to_string());
    }
    let modules = field(value, "modules")?
        .as_array()
        .ok_or("qvm-compatibility.json: modules must be a list".to_string())?;
    let mut seen = std::collections::HashSet::new();
    let mut selected = QvmCompatibilityDeclaration {
        profile: QvmAbiProfile::Modern,
        has_primary: false,
        has_equipment_presentation: false,
    };
    for entry in modules {
        let selected_role = field(entry, "role")?
            .as_str()
            .ok_or("qvm-compatibility.json: role must be a string".to_string())?;
        if !["qagame", "cgame", "ui"].contains(&selected_role) {
            return Err("qvm-compatibility.json: unknown role".to_string());
        }
        let path = normalize_resource_path(
            field(entry, "artifactPath")?
                .as_str()
                .ok_or("qvm-compatibility.json: artifactPath must be a string".to_string())?,
        )?;
        let key = format!("{selected_role}/{}", path.to_lowercase());
        if !seen.insert(key) {
            return Err("duplicate module compatibility declaration".to_string());
        }
        let digest = field(entry, "artifactDigest")?
            .as_str()
            .ok_or("qvm-compatibility.json: artifactDigest must be a string".to_string())?;
        if !is_content_digest(digest) {
            return Err("expected exact sha256 artifact digest".to_string());
        }
        let profile = match field(entry, "profile")?
            .as_str()
            .ok_or("qvm-compatibility.json: profile must be a string".to_string())?
        {
            "q3-modern" => QvmAbiProfile::Modern,
            "q3-1.16n-base" => QvmAbiProfile::LegacyBase,
            _ => return Err("qvm-compatibility.json: unknown profile".to_string()),
        };
        let primary = field(entry, "primary").ok();
        let equipment = field(entry, "equipmentPresentation").ok();
        if primary.is_some() && selected_role != "qagame" {
            return Err("primary player interfaces belong to qagame".to_string());
        }
        if equipment.is_some() && selected_role != "cgame" {
            return Err("equipment presentation belongs to cgame".to_string());
        }
        if selected_role != role.name()
            || path.to_lowercase() != module.artifact_path.to_lowercase()
        {
            continue;
        }
        if digest != module.digest {
            return Err(
                "compatibility declaration belongs to different artifact bytes".to_string(),
            );
        }
        selected = QvmCompatibilityDeclaration {
            profile,
            has_primary: primary.is_some(),
            has_equipment_presentation: equipment.is_some(),
        };
    }
    Ok(selected)
}

/// Selects only the ABI profile for `module`/`role`.
pub fn parse_qvm_compatibility(
    value: &Value,
    module: &QvmModuleIdentity,
    role: QvmRole,
) -> Result<QvmAbiProfile, String> {
    Ok(parse_qvm_compatibility_declaration(value, module, role)?.profile)
}

/// Compatibility mount seam (`Pick<MountedContent, "open">` in
/// `compatibility.ts`). The host supplies the opened file bytes
/// and its resolved resource reference.
///
/// `open` returns `None` when `qvm-compatibility.json` is not
/// mounted, matching TS `open` returning `null`.
pub trait QvmCompatibilityMounts {
    fn open(&mut self, path: &str) -> Option<(Vec<u8>, String)>;
}

/// `readQvmCompatibilityDeclaration` in `compatibility.ts`:
/// the loaded declaration plus the mount's resource reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCompatibilityLoaded {
    pub declaration: QvmCompatibilityDeclaration,
    pub resource: Option<String>,
}

/// Mount loader: open `qvm-compatibility.json`, parse it, and
/// select the entry for `module`/`role`. A missing file selects
/// the default `q3-modern` profile with no resource.
pub fn read_qvm_compatibility_declaration(
    mounts: &mut impl QvmCompatibilityMounts,
    module: &QvmModuleIdentity,
    role: QvmRole,
) -> Result<QvmCompatibilityLoaded, String> {
    let Some((bytes, resource)) = mounts.open("qvm-compatibility.json") else {
        return Ok(QvmCompatibilityLoaded {
            declaration: QvmCompatibilityDeclaration {
                profile: QvmAbiProfile::Modern,
                has_primary: false,
                has_equipment_presentation: false,
            },
            resource: None,
        });
    };
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("qvm-compatibility.json: {error}"))?;
    Ok(QvmCompatibilityLoaded {
        declaration: parse_qvm_compatibility_declaration(&value, module, role)?,
        resource: Some(resource),
    })
}

/// Mount loader selecting only the ABI profile
/// (`readQvmCompatibility` in `compatibility.ts`).
pub fn read_qvm_compatibility(
    mounts: &mut impl QvmCompatibilityMounts,
    module: &QvmModuleIdentity,
    role: QvmRole,
) -> Result<QvmAbiProfile, String> {
    Ok(read_qvm_compatibility_declaration(mounts, module, role)?.declaration.profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn module() -> QvmModuleIdentity {
        QvmModuleIdentity {
            artifact_path: "vm/qagame.qvm".to_string(),
            digest: format!("sha256:{}", "a".repeat(64)),
        }
    }

    #[test]
    fn selects_matching_entry() {
        let value = json!({
            "version": 1,
            "modules": [{
                "role": "qagame",
                "artifactPath": "vm/qagame.qvm",
                "artifactDigest": format!("sha256:{}", "a".repeat(64)),
                "profile": "q3-1.16n-base"
            }]
        });
        let selected = parse_qvm_compatibility_declaration(&value, &module(), QvmRole::Game).unwrap();
        assert_eq!(selected.profile, QvmAbiProfile::LegacyBase);
    }

    #[test]
    fn defaults_without_entry() {
        let value = json!({"version": 1, "modules": []});
        let selected = parse_qvm_compatibility_declaration(&value, &module(), QvmRole::Ui).unwrap();
        assert_eq!(selected.profile, QvmAbiProfile::Modern);
    }

    #[test]
    fn rejects_digest_mismatch() {
        let value = json!({
            "version": 1,
            "modules": [{
                "role": "qagame",
                "artifactPath": "vm/qagame.qvm",
                "artifactDigest": format!("sha256:{}", "b".repeat(64)),
                "profile": "q3-modern"
            }]
        });
        assert!(parse_qvm_compatibility_declaration(&value, &module(), QvmRole::Game).is_err());
    }
}
