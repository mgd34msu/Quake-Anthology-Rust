// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior definition validation.
//! Port of `readWeaponBehaviorDefinition` in
//! `src/world/gameplay/weapon-behaviors.ts`.
//!
//! The saved definition is re-validated against the loaded artifact
//! definition; saved data can never introduce an executable entrypoint.

use quake_contracts::mods::ModuleIdentity;
use quake_contracts::weapon_behaviors::{WeaponBehaviorCallback, WeaponBehaviorDefinition};
use serde_json::Value;

use crate::execution::{read_module, read_native_call_abi};
use crate::save_value::{SaveFormatError, SaveReader};

fn check_module(
    reader: &SaveReader<'_>,
    wanted: &ModuleIdentity,
) -> Result<(), SaveFormatError> {
    let found = read_module(reader)?;
    if found.id != wanted.id
        || found.artifact_path != wanted.artifact_path
        || found.digest != wanted.digest
        || found.revision != wanted.revision
    {
        return reader.fail("weapon behavior module differs from the loaded artifact");
    }
    Ok(())
}

fn check_callback(
    reader: &SaveReader<'_>,
    wanted: &Option<WeaponBehaviorCallback>,
) -> Result<(), SaveFormatError> {
    let Some(wanted) = wanted else {
        if reader.raw() != Some(&Value::Null) {
            return reader.fail("unexpected activation callback");
        }
        return Ok(());
    };
    match wanted {
        WeaponBehaviorCallback::Quakec { module, function_index } => {
            reader.field("kind")?.literal_string("quakec")?;
            check_module(&reader.field("module")?, module)?;
            reader.field("functionIndex")?.literal_i64(*function_index)?;
        }
        WeaponBehaviorCallback::Qvm { module, instruction_index } => {
            reader.field("kind")?.literal_string("qvm")?;
            check_module(&reader.field("module")?, module)?;
            reader.field("instructionIndex")?.literal_i64(*instruction_index)?;
        }
        WeaponBehaviorCallback::NativeArtifact {
            module,
            image_offset,
            abi_kind,
            abi_call,
            abi_image,
            abi_pointer_bytes,
        } => {
            reader.field("kind")?.literal_string("native-artifact")?;
            check_module(&reader.field("module")?, module)?;
            if reader.field("imageOffset")?.bigint()? != *image_offset as i128 {
                return reader.fail("native weapon entry differs from the loaded artifact");
            }
            let abi = read_native_call_abi(&reader.field("abi")?)?;
            if abi.kind != *abi_kind
                || abi.call != *abi_call
                || abi.image != *abi_image
                || abi.pointer_bytes != *abi_pointer_bytes
            {
                return reader.fail("native weapon callback ABI differs from the loaded artifact");
            }
        }
    }
    Ok(())
}

/// `readWeaponBehaviorDefinition`: validate a saved definition against
/// the loaded artifact definition and return it unchanged.
pub fn read_weapon_behavior_definition(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<WeaponBehaviorDefinition, SaveFormatError> {
    reader.field("id")?.literal_string(&expected.id)?;
    reader.field("title")?.string()?;
    reader.field("role")?.literal_string(&expected.role)?;
    reader.field("aspect")?.literal_string(&expected.aspect)?;
    check_module(&reader.field("module")?, &expected.module)?;
    check_callback(&reader.field("fire")?, &Some(expected.fire.clone()))?;
    check_callback(&reader.field("activate")?, &expected.activate)?;
    Ok(expected.clone())
}

/// One saved attachment row.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorAttachment {
    pub projectile: crate::save_image::SavedActorId,
    pub owner: String,
    pub definition: WeaponBehaviorDefinition,
}

/// `WeaponBehaviorAttachmentCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorAttachmentCheckpoint {
    pub version: i64,
    pub attachments: Vec<WeaponBehaviorAttachment>,
}

/// `readWeaponBehaviorAttachmentCheckpoint`.
pub fn read_weapon_behavior_attachment_checkpoint(
    reader: &SaveReader<'_>,
    definitions: &std::collections::HashMap<String, WeaponBehaviorDefinition>,
) -> Result<WeaponBehaviorAttachmentCheckpoint, SaveFormatError> {
    Ok(WeaponBehaviorAttachmentCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        attachments: reader.field("attachments")?.list(|entry| {
            let definition_reader = entry.field("definition")?;
            let expected = match definitions.get(&definition_reader.field("id")?.string()?) {
                Some(expected) => expected.clone(),
                None => return definition_reader.fail("saved weapon behavior is not selected"),
            };
            Ok(WeaponBehaviorAttachment {
                projectile: crate::q1_foundation::read_saved_actor(&entry.field("projectile")?)?,
                owner: crate::save_value::namespaced(&entry.field("owner")?)?,
                definition: read_weapon_behavior_definition(&definition_reader, &expected)?,
            })
        })?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn module(id: &str) -> ModuleIdentity {
        ModuleIdentity {
            id: id.to_string(),
            artifact_path: "game.qvm".to_string(),
            // is_content_digest gate in read_module:
            digest: format!("sha256:{}", "ab".repeat(32)),
            revision: "1".to_string(),
        }
    }

    fn expected() -> WeaponBehaviorDefinition {
        WeaponBehaviorDefinition {
            id: "id:rocket".to_string(),
            role: "rocket".to_string(),
            aspect: "trajectory".to_string(),
            module: module("q2:game"),
            activate: None,
            fire: WeaponBehaviorCallback::Qvm {
                module: module("q2:game"),
                instruction_index: 42,
            },
        }
    }

    fn document(module: &ModuleIdentity, fire: Value, activate: Value) -> Value {
        json!({
            "id": "id:rocket",
            "title": "Rocket",
            "role": "rocket",
            "aspect": "trajectory",
            "module": {
                "id": module.id,
                "artifactPath": module.artifact_path,
                "digest": module.digest,
                "revision": module.revision,
            },
            "fire": fire,
            "activate": activate,
        })
    }

    fn fire_document() -> Value {
        let entry = module("q2:game");
        json!({
            "kind": "qvm",
            "module": {
                "id": entry.id,
                "artifactPath": entry.artifact_path,
                "digest": entry.digest,
                "revision": entry.revision,
            },
            "instructionIndex": 42,
        })
    }

    #[test]
    fn matching_definition_passes() {
        let value = document(&module("q2:game"), fire_document(), Value::Null);
        let reader = SaveReader::new(&value);
        let definition = expected();
        assert_eq!(read_weapon_behavior_definition(&reader, &definition).unwrap(), definition);
    }

    #[test]
    fn mismatched_module_rejected() {
        let value = document(&module("q2:other"), fire_document(), Value::Null);
        let reader = SaveReader::new(&value);
        let error = read_weapon_behavior_definition(&reader, &expected()).unwrap_err();
        assert!(error.message.contains("module differs"), "{}", error.message);
    }

    #[test]
    fn unexpected_activation_rejected() {
        let value = document(&module("q2:game"), fire_document(), fire_document());
        let reader = SaveReader::new(&value);
        let error = read_weapon_behavior_definition(&reader, &expected()).unwrap_err();
        assert!(error.message.contains("unexpected activation"), "{}", error.message);
    }

    #[test]
    fn attachment_checkpoint_round_trip() {
        let definition = expected();
        let checkpoint = json!({
            "version": 1,
            "attachments": [{
                "projectile": { "slot": 2, "generation": 1 },
                "owner": "q2:game",
                "definition": document(&module("q2:game"), fire_document(), Value::Null),
            }],
        });
        let reader = SaveReader::new(&checkpoint);
        let mut definitions = std::collections::HashMap::new();
        definitions.insert(definition.id.clone(), definition.clone());
        let decoded = read_weapon_behavior_attachment_checkpoint(&reader, &definitions).unwrap();
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.attachments.len(), 1);
        assert_eq!(decoded.attachments[0].projectile.slot, 2);
        assert_eq!(decoded.attachments[0].owner, "q2:game");
        assert_eq!(decoded.attachments[0].definition, definition);
        // Unknown behavior id is rejected.
        let mut missing = std::collections::HashMap::new();
        missing.insert("other:rocket".to_string(), definition);
        let error = read_weapon_behavior_attachment_checkpoint(&reader, &missing).unwrap_err();
        assert!(error.message.contains("not selected"), "{}", error.message);
    }
}
