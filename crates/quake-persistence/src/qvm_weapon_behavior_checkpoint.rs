// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM weapon behavior checkpoints.
//! Port of `readQvmWeaponBehaviorCheckpoint` from
//! `src/app/bootstrap/simulation/qvm-weapon-behavior.ts`.

use quake_contracts::weapon_behaviors::WeaponBehaviorDefinition;

use crate::execution::{read_guest, GuestCheckpoint};
use crate::save_image::SavedActorId;
use crate::save_value::{SaveFormatError, SaveReader};
use crate::weapon_behavior_definition::read_weapon_behavior_definition;

/// QVM weapon behavior binding.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponBinding {
    pub actor: SavedActorId,
    pub pointer: i64,
    pub kind: String,
}

/// Retired QVM weapon trajectory.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmRetiredTrajectory {
    pub actor: SavedActorId,
    pub origin: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
    pub angles: (f64, f64, f64),
}

/// QVM weapon behavior checkpoint.
#[derive(Clone, Debug)]
pub struct QvmWeaponBehaviorCheckpoint {
    pub version: i64,
    pub definition: WeaponBehaviorDefinition,
    pub module: GuestCheckpoint,
    pub profile_digest: String,
    pub activated: Vec<SavedActorId>,
    pub bindings: Vec<QvmWeaponBinding>,
    pub retired: Vec<QvmRetiredTrajectory>,
}

/// `readQvmWeaponBehaviorCheckpoint`.
pub fn read_qvm_weapon_behavior_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<QvmWeaponBehaviorCheckpoint, SaveFormatError> {
    let module_reader = reader.field("module")?;
    let module = read_guest(&module_reader)?;
    if !matches!(module, GuestCheckpoint::Qvm { .. }) {
        return module_reader.fail("expected QVM checkpoint");
    }
    let profile = reader.field("profileDigest")?;
    let profile_digest = profile.string()?;
    let valid = profile_digest.len() == 64
        && profile_digest
            .chars()
            .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit));
    if !valid {
        return profile.fail("invalid profile digest");
    }
    Ok(QvmWeaponBehaviorCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        definition: read_weapon_behavior_definition(&reader.field("definition")?, expected)?,
        module,
        profile_digest,
        activated: reader
            .field("activated")?
            .list(|actor| crate::q1_foundation::read_saved_actor(&actor))?,
        bindings: reader.field("bindings")?.list(|row| {
            Ok(QvmWeaponBinding {
                actor: crate::q1_foundation::read_saved_actor(&row.field("actor")?)?,
                pointer: row.field("pointer")?.integer(1)?,
                kind: row
                    .field("kind")?
                    .choice(&["target", "client", "projectile"])?,
            })
        })?,
        retired: reader.field("retired")?.list(|row| {
            let trajectory = row.field("trajectory")?;
            Ok(QvmRetiredTrajectory {
                actor: crate::q1_foundation::read_saved_actor(&row.field("actor")?)?,
                origin: crate::save_profiles::read_vector(&trajectory.field("origin")?)?,
                velocity: crate::save_profiles::read_vector(&trajectory.field("velocity")?)?,
                angles: crate::save_profiles::read_vector(&trajectory.field("angles")?)?,
            })
        })?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_non_qvm_module_and_bad_digest() {
        let value = json!({
            "version": 1,
            "definition": {},
            "module": {"kind": "typescript", "module": null, "random": [], "callbacks": [], "api": null, "state": null},
            "profileDigest": "not-a-digest",
            "activated": [],
            "bindings": [],
            "retired": [],
        });
        let expected = quake_contracts::weapon_behaviors::WeaponBehaviorDefinition {
            id: "id:test".to_string(),
            role: "rocket".to_string(),
            aspect: "trajectory".to_string(),
            module: quake_contracts::mods::ModuleIdentity {
                id: "q3:game".to_string(),
                artifact_path: "game.qvm".to_string(),
                digest: format!("sha256:{}", "ab".repeat(32)),
                revision: "1".to_string(),
            },
            fire: quake_contracts::weapon_behaviors::WeaponBehaviorCallback::Qvm {
                module: quake_contracts::mods::ModuleIdentity {
                    id: "q3:game".to_string(),
                    artifact_path: "game.qvm".to_string(),
                    digest: format!("sha256:{}", "ab".repeat(32)),
                    revision: "1".to_string(),
                },
                instruction_index: 1,
            },
            activate: None,
        };
        assert!(read_qvm_weapon_behavior_checkpoint(&SaveReader::new(&value), &expected).is_err());
    }
}
