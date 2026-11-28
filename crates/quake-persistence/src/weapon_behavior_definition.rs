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

fn check_module(reader: &SaveReader<'_>, wanted: &ModuleIdentity) -> Result<(), SaveFormatError> {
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
        WeaponBehaviorCallback::Quakec {
            module,
            function_index,
        } => {
            reader.field("kind")?.literal_string("quakec")?;
            check_module(&reader.field("module")?, module)?;
            reader
                .field("functionIndex")?
                .literal_i64(*function_index)?;
        }
        WeaponBehaviorCallback::Qvm {
            module,
            instruction_index,
        } => {
            reader.field("kind")?.literal_string("qvm")?;
            check_module(&reader.field("module")?, module)?;
            reader
                .field("instructionIndex")?
                .literal_i64(*instruction_index)?;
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
