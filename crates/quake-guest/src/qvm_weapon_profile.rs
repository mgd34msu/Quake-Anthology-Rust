// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM weapon behavior profile admission.
//! Port of `src/compat/qvm/weapon-behavior-profile.ts`
//! (`readQvmWeaponProfile`, `qvmWeaponProfileDeclaration`,
//! `validateQvmWeaponProfile`): private offsets and callback entries
//! declared for exact source bytes.

use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;
use quake_contracts::mods::ModuleIdentity;
use quake_contracts::weapon_behaviors::{
    same_weapon_behavior, QvmWeaponBehaviorLayout, WeaponBehaviorCallback,
    WeaponBehaviorDefinition,
};
use serde_json::Value;
use std::collections::HashSet;

/// Artifact context (module identity + parsed image).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponArtifact {
    pub module: ModuleIdentity,
    pub abi_profile: QvmAbiProfile,
    pub role: String,
    pub image: QvmImage,
}

/// QVM weapon profile: definition plus private layout.
/// (`title` travels here because the shared `WeaponBehaviorDefinition`
/// contract port omits it; the TS definition carries it.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmWeaponProfile {
    pub definition: WeaponBehaviorDefinition,
    pub layout: QvmWeaponBehaviorLayout,
    pub title: String,
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value.get(name).ok_or_else(|| format!("missing field {name}"))
}

fn integer(value: &Value, minimum: i64) -> Result<i64, String> {
    let number = match value {
        Value::Number(number) => number.as_i64().ok_or_else(|| "integer out of range".to_string())?,
        _ => return Err("expected integer".to_string()),
    };
    if number < minimum {
        return Err(format!("integer {number} below minimum {minimum}"));
    }
    Ok(number)
}

fn literal_int(value: &Value, expected: i64) -> Result<(), String> {
    let number = match value {
        Value::Number(number) => number.as_i64().ok_or_else(|| "integer out of range".to_string())?,
        _ => return Err("expected integer".to_string()),
    };
    if number != expected {
        return Err(format!("literal mismatch: expected {expected}, got {number}"));
    }
    Ok(())
}

fn literal_string(value: &Value, expected: &str) -> Result<(), String> {
    match value {
        Value::String(text) if text == expected => Ok(()),
        _ => Err(format!("literal mismatch: expected {expected}")),
    }
}

fn string(value: &Value) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        _ => Err("expected string".to_string()),
    }
}

fn abi_profile_name(profile: QvmAbiProfile) -> &'static str {
    match profile {
        QvmAbiProfile::Modern => "q3-modern",
        QvmAbiProfile::LegacyBase => "q3-1.16n-base",
    }
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `qvmWeaponProfileDeclaration`.
pub fn qvm_weapon_profile_declaration(
    profile: &QvmWeaponProfile,
    abi_profile: QvmAbiProfile,
) -> Result<Value, String> {
    let definition = &profile.definition;
    if !matches!(definition.fire, WeaponBehaviorCallback::Qvm { .. })
        || !matches!(
            &definition.activate,
            None | Some(WeaponBehaviorCallback::Qvm { .. })
        )
        || !definition.id.starts_with("qvm:")
    {
        return Err("Invalid QVM weapon callback identity".to_string());
    }
    let fire_index = match &definition.fire {
        WeaponBehaviorCallback::Qvm { instruction_index, .. } => *instruction_index,
        _ => unreachable!(),
    };
    let activate_index = match &definition.activate {
        None => Value::Null,
        Some(WeaponBehaviorCallback::Qvm { instruction_index, .. }) => {
            Value::Number((*instruction_index).into())
        }
        _ => unreachable!(),
    };
    let layout = &profile.layout;
    Ok(serde_json::json!({
        "version": 1,
        "artifactDigest": definition.module.digest,
        "artifactPath": definition.module.artifact_path,
        "abiProfile": abi_profile_name(abi_profile),
        "id": definition.id.strip_prefix("qvm:").unwrap_or(&definition.id),
        "title": profile.title,
        "role": definition.role,
        "aspect": definition.aspect,
        "fireFunction": fire_index,
        "activationFunction": activate_index,
        "entityStride": layout.entity_stride,
        "levelTime": layout.level_time,
        "allocateFunction": layout.allocate,
        "freeFunction": layout.free,
        "fields": {
            "inuse": layout.fields_inuse,
            "nextthink": layout.fields_nextthink,
            "think": layout.fields_think,
            "health": layout.fields_health,
        },
        "fireAbi": layout.fire_abi,
    }))
}

/// `readQvmWeaponProfile`.
pub fn read_qvm_weapon_profile(config: &Value, artifact: &WeaponArtifact) -> Result<QvmWeaponProfile, String> {
    literal_int(field(config, "version")?, 1)?;
    literal_string(field(config, "artifactDigest")?, &artifact.module.digest)?;
    literal_string(field(config, "artifactPath")?, &artifact.module.artifact_path)?;
    literal_string(field(config, "abiProfile")?, abi_profile_name(artifact.abi_profile))?;
    if artifact.role != "qagame" {
        return Err("weapon behavior requires a qagame artifact".to_string());
    }
    let image = &artifact.image;
    let entry = |value: &Value| -> Result<i64, String> {
        let index = integer(value, 1)? as usize;
        let is_enter = image
            .instructions
            .get(index)
            .map(|instruction| instruction.opcode == QvmOpcode::Enter as u8)
            .unwrap_or(false);
        if !is_enter {
            return Err("callback is not a QVM function entry".to_string());
        }
        Ok(index as i64)
    };
    let id = string(field(config, "id")?)?;
    if !valid_id(&id) {
        return Err("expected a stable behavior identifier".to_string());
    }
    let module = artifact.module.clone();
    let activation = field(config, "activationFunction")?;
    let fire = WeaponBehaviorCallback::Qvm {
        module: module.clone(),
        instruction_index: entry(field(config, "fireFunction")?)?,
    };
    let activate = match activation {
        Value::Null => None,
        _ => Some(WeaponBehaviorCallback::Qvm {
            module: module.clone(),
            instruction_index: entry(activation)?,
        }),
    };
    let role = string(field(config, "role")?)?;
    if !matches!(
        role.as_str(),
        "rocket" | "grenade" | "nail" | "bolt" | "plasma" | "energy" | "grapple"
    ) {
        return Err("unknown weapon role".to_string());
    }
    let definition = WeaponBehaviorDefinition {
        id: format!("qvm:{id}"),
        module,
        role,
        aspect: "trajectory".to_string(),
        activate,
        fire,
    };
    let minimum = qvm_shared_entity_bytes(artifact.abi_profile) as i64;
    let entity_stride = integer(field(config, "entityStride")?, minimum)?;
    if entity_stride % 4 != 0 || entity_stride > artifact.image.allocated_data_length {
        return Err("invalid entity stride".to_string());
    }
    let fields_object = field(config, "fields")?;
    let mut occupied = HashSet::new();
    let mut private_field = |name: &str| -> Result<i64, String> {
        let offset = integer(field(fields_object, name)?, minimum)?;
        if offset % 4 != 0 || offset > entity_stride - 4 || !occupied.insert(offset) {
            return Err("private field is overlapping, unaligned or outside the entity".to_string());
        }
        Ok(offset)
    };
    let level_time = integer(field(config, "levelTime")?, 4)?;
    let data_end = artifact.image.data_length as i64
        + artifact.image.literal_length as i64
        + artifact.image.bss_length as i64;
    if level_time % 4 != 0 || level_time > data_end - 4 {
        return Err("level clock is outside declared guest data".to_string());
    }
    let fields_inuse = private_field("inuse")?;
    let fields_nextthink = private_field("nextthink")?;
    let fields_think = private_field("think")?;
    let fields_health = private_field("health")?;
    literal_string(field(config, "fireAbi")?, "entity-pointer-start-direction")?;
    Ok(QvmWeaponProfile {
        title: definition_title(config)?,
        definition,
        layout: QvmWeaponBehaviorLayout {
            entity_stride,
            level_time,
            allocate: entry(field(config, "allocateFunction")?)?,
            free: entry(field(config, "freeFunction")?)?,
            fields_inuse,
            fields_nextthink,
            fields_think,
            fields_health,
            fire_abi: "entity-pointer-start-direction".to_string(),
        },
    })
}

fn definition_title(config: &Value) -> Result<String, String> {
    string(field(config, "title")?)
}

/// `validateQvmWeaponProfile`.
pub fn validate_qvm_weapon_profile(
    profile: &QvmWeaponProfile,
    artifact: &WeaponArtifact,
) -> Result<QvmWeaponProfile, String> {
    let declared = qvm_weapon_profile_declaration(profile, artifact.abi_profile)?;
    let validated = read_qvm_weapon_profile(&declared, artifact)?;
    if !same_weapon_behavior(&profile.definition, &validated.definition) {
        return Err("QVM weapon callback identity differs from the loaded artifact".to_string());
    }
    Ok(validated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::QvmInstruction;
    use serde_json::json;

    fn artifact() -> WeaponArtifact {
        let instructions: Vec<QvmInstruction> = (0..8)
            .map(|index| QvmInstruction {
                byte_offset: index * 5,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 4,
                operand: 0,
            })
            .collect();
        WeaponArtifact {
            module: ModuleIdentity {
                id: "qagame".to_string(),
                digest: "digest0001".to_string(),
                artifact_path: "qagame.qvm".to_string(),
                revision: "Rocket Fire".to_string(),
            },
            abi_profile: QvmAbiProfile::Modern,
            role: "qagame".to_string(),
            image: QvmImage {
                instructions,
                code_offset: 0,
                code_length: 0,
                initialized_data: vec![0u8; 1024],
                data_length: 1024,
                literal_length: 0,
                bss_length: 0,
                allocated_data_length: 2048,
                data_mask: 2047,
            },
        }
    }

    fn config() -> Value {
        json!({
            "version": 1,
            "artifactDigest": "digest0001",
            "artifactPath": "qagame.qvm",
            "abiProfile": "q3-modern",
            "id": "rocket",
            "title": "Rocket Fire",
            "role": "rocket",
            "aspect": "trajectory",
            "fireFunction": 1,
            "activationFunction": null,
            "entityStride": 1024,
            "levelTime": 4,
            "allocateFunction": 2,
            "freeFunction": 3,
            "fields": {"inuse": 516, "nextthink": 520, "think": 524, "health": 528},
            "fireAbi": "entity-pointer-start-direction",
        })
    }

    #[test]
    fn roundtrip_declaration_validates() {
        let profile = read_qvm_weapon_profile(&config(), &artifact()).unwrap();
        assert_eq!(profile.definition.id, "qvm:rocket");
        assert_eq!(profile.layout.entity_stride, 1024);
        let validated = validate_qvm_weapon_profile(&profile, &artifact()).unwrap();
        assert_eq!(validated.definition.id, "qvm:rocket");
    }

    #[test]
    fn rejects_bad_ids_and_offsets() {
        let mut bad = config();
        bad["id"] = json!("Bad Id");
        assert!(read_qvm_weapon_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["fields"]["think"] = json!(520); // duplicates nextthink
        assert!(read_qvm_weapon_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["fields"]["health"] = json!(517); // unaligned
        assert!(read_qvm_weapon_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["levelTime"] = json!(1024); // outside data
        assert!(read_qvm_weapon_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["fireFunction"] = json!(42); // no such entry
        assert!(read_qvm_weapon_profile(&bad, &artifact()).is_err());
    }
}
