// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease weapon behavior checkpoints.
//! Port of `src/app/bootstrap/simulation/rerelease-weapon-checkpoint.ts`.

use quake_contracts::weapon_behaviors::WeaponBehaviorDefinition;
use quake_persistence::native_weapon::read_saved_native_weapon_declaration;
use quake_contracts::native_weapon::NativeWeaponBehaviorDeclaration;
use quake_persistence::native_weapon_declaration::same_native_weapon_declaration;
use quake_persistence::q1_foundation::read_saved_actor;
use quake_persistence::q2_rerelease_native_save::RereleaseSourceSave;
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_profiles::read_vector;
use quake_persistence::save_value::{SaveFormatError, SaveReader};
use quake_persistence::weapon_behavior_definition::read_weapon_behavior_definition;

/// Classic guest map.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicGuestMap {
    pub map: String,
    pub entities: String,
    pub spawn_point: String,
}

/// Weapon trajectory position and movement.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTrajectoryUpdate {
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
}

/// Retired projectile trajectory.
#[derive(Clone, Debug, PartialEq)]
pub struct RetiredTrajectory {
    pub actor: SavedActorId,
    pub trajectory: WeaponTrajectoryUpdate,
}

/// Global projectile slot binding.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorBinding {
    pub slot: i64,
    pub actor: SavedActorId,
    pub kind: String,
    pub generation: i64,
}

/// `RereleaseWeaponBehaviorCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseWeaponBehaviorCheckpoint {
    pub version: i64,
    pub declaration: NativeWeaponBehaviorDeclaration,
    pub definition: WeaponBehaviorDefinition,
    pub map: ClassicGuestMap,
    pub time: f64,
    pub cvars: Vec<u8>,
    pub game: RereleaseSourceSave,
    pub level: RereleaseSourceSave,
    pub configstrings: Vec<(i64, String)>,
    pub retired: Vec<RetiredTrajectory>,
    pub bindings: Vec<WeaponBehaviorBinding>,
}

/// `readRereleaseWeaponBehaviorCheckpoint`.
pub fn read_rerelease_weapon_behavior_checkpoint(
    reader: &SaveReader<'_>,
    definition: &WeaponBehaviorDefinition,
    expected_declaration: &NativeWeaponBehaviorDeclaration,
) -> Result<RereleaseWeaponBehaviorCheckpoint, SaveFormatError> {
    fn trajectory(value: &SaveReader<'_>) -> Result<WeaponTrajectoryUpdate, SaveFormatError> {
        Ok(WeaponTrajectoryUpdate {
            origin: read_vector(&value.field("origin")?)?,
            angles: read_vector(&value.field("angles")?)?,
            velocity: read_vector(&value.field("velocity")?)?,
        })
    }
    let saved_definition = read_weapon_behavior_definition(&reader.field("definition")?, definition)?;
    let declaration = read_saved_native_weapon_declaration(&reader.field("declaration")?, &saved_definition)?;
    if !same_native_weapon_declaration(&declaration, expected_declaration) {
        return reader.fail("native trajectory checkpoint declaration changed");
    }
    let map_reader = reader.field("map")?;
    Ok(RereleaseWeaponBehaviorCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        declaration,
        definition: saved_definition,
        map: ClassicGuestMap {
            map: map_reader.field("map")?.string()?,
            entities: map_reader.field("entities")?.string()?,
            spawn_point: map_reader.field("spawnPoint")?.string()?,
        },
        time: reader.field("time")?.finite()?,
        cvars: reader.field("cvars")?.bytes()?,
        game: quake_persistence::q2_rerelease_native_save::read_rerelease_source_save(&reader.field("game")?)?,
        level: quake_persistence::q2_rerelease_native_save::read_rerelease_source_save(&reader.field("level")?)?,
        configstrings: reader.field("configstrings")?.list(|value| {
            Ok((
                value.field("index")?.integer(0)?,
                value.field("value")?.string()?,
            ))
        })?,
        retired: reader.field("retired")?.list(|entry| {
            Ok(RetiredTrajectory {
                actor: read_saved_actor(&entry.field("actor")?)?,
                trajectory: trajectory(&entry.field("trajectory")?)?,
            })
        })?,
        bindings: reader.field("bindings")?.list(|entry| {
            Ok(WeaponBehaviorBinding {
                slot: entry.field("slot")?.integer(1)?,
                actor: read_saved_actor(&entry.field("actor")?)?,
                kind: entry.field("kind")?.choice(&["client", "target", "projectile"])?,
                generation: entry.field("generation")?.integer(0)?,
            })
        })?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use quake_contracts::mods::ModuleIdentity;
    use quake_contracts::weapon_behaviors::{WeaponBehaviorCallback, WeaponBehaviorDefinition};
    use quake_persistence::native_weapon::{q2eaks_weapon_declaration, rerelease_weapon_definition};

    fn module() -> ModuleIdentity {
        ModuleIdentity {
            id: "q2:game".to_string(),
            artifact_path: "game.dll".to_string(),
            digest: quake_persistence::native_weapon::Q2_EAKS_WEAPON_DIGEST.to_string(),
            revision: "1".to_string(),
        }
    }

    #[test]
    fn valid_built_in_checkpoint() {
        let definition = rerelease_weapon_definition(&module(), None)
            .unwrap()
            .unwrap();
        let module = &definition.module;
        let declaration = quake_persistence::native_weapon::q2eaks_weapon_declaration("game.dll");
        let callback = |offset: i64| json!({
            "kind": "native-artifact",
            "module": {"id": module.id, "artifactPath": module.artifact_path, "digest": module.digest, "revision": module.revision},
            "imageOffset": format!("bigint:{}", offset as i128),
            "abi": {"kind": "windows-x86-64", "call": "microsoft-x64", "image": "pe32+", "pointerBytes": 8},
        });
        let fire = callback(0xef900);
        let activate = callback(0xed4d0);
        let source = json!({
            "foreign": {"x": 1.0, "y": 2.0, "z": 3.0},
        });
        let native_source = json!({
            "native": quake_persistence::save_value::bytes_json(b"{}"),
            "deferredDamage": [],
            "projections": [],
        });
        let checkpoint = json!({
            "version": 1,
            "declaration": quake_persistence::native_weapon_declaration::capture_native_weapon_declaration(&declaration),
            "definition": {
                "id": definition.id,
                "title": "Faster rockets",
                "role": definition.role,
                "aspect": definition.aspect,
                "module": {"id": module.id, "artifactPath": module.artifact_path, "digest": module.digest, "revision": module.revision},
                "fire": fire,
                "activate": activate,
            },
            "map": {"map": "maps/base1.bsp", "entities": "{}", "spawnPoint": "0 0 0"},
            "time": 1.25,
            "cvars": quake_persistence::save_value::bytes_json(b"{}"),
            "game": native_source.clone(),
            "level": native_source,
            "configstrings": [{"index": 1, "value": "saved"}],
            "retired": [{"actor": {"slot": 1, "generation": 2}, "trajectory": {"origin": {"x": 0.0, "y": 0.0, "z": 0.0}, "angles": {"x": 0.0, "y": 0.0, "z": 0.0}, "velocity": {"x": 0.0, "y": 0.0, "z": 0.0}}}],
            "bindings": [{"slot": 1, "actor": {"slot": 1, "generation": 2}, "kind": "projectile", "generation": 2}],
        });
        let _ = source;
        let reader = SaveReader::new(&checkpoint);
        let decoded = read_rerelease_weapon_behavior_checkpoint(&reader, &definition, &declaration).unwrap();
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.definition.id, "native:rocket-trajectory");
        assert_eq!(decoded.configstrings[0], (1, "saved".to_string()));
        assert_eq!(decoded.bindings[0].slot, 1);
        assert_eq!(decoded.bindings[0].kind, "projectile");
        let _ = WeaponBehaviorCallback::NativeArtifact {
            module: module.clone(),
            image_offset: 0,
            abi_kind: "windows-x86-64".to_string(),
            abi_call: "microsoft-x64".to_string(),
            abi_image: "pe32+".to_string(),
            abi_pointer_bytes: 8,
        };
    }
}
