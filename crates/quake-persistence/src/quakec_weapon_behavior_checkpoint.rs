// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC weapon behavior checkpoints.
//! Port of `readQuakeCWeaponBehaviorCheckpoint` from
//! `src/app/bootstrap/simulation/quakec-weapon-behavior.ts`.

use quake_contracts::numeric::RandomState;
use quake_contracts::weapon_behaviors::WeaponBehaviorDefinition;

use crate::save_image::SavedActorId;
use crate::save_value::{SaveFormatError, SaveReader};
use crate::weapon_behavior_definition::read_weapon_behavior_definition;

/// QuakeC machine snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCMachineSnapshot {
    pub globals: Vec<u8>,
    pub entities: Vec<u8>,
    pub strings: Vec<u8>,
    pub entity_count: i64,
    pub statement: i64,
    pub function_index: i64,
    pub argument_count: i64,
    pub profiling: Vec<i64>,
    pub trace_enabled: bool,
}

/// QuakeC weapon behavior binding.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCWeaponBinding {
    pub slot: i64,
    pub actor: SavedActorId,
    pub kind: String,
}

/// QuakeC weapon behavior checkpoint.
#[derive(Clone, Debug)]
pub struct QuakeCWeaponBehaviorCheckpoint {
    pub version: i64,
    pub definition: WeaponBehaviorDefinition,
    pub mode: String,
    pub source_time: f64,
    pub random: RandomState,
    pub machine: QuakeCMachineSnapshot,
    pub free: Vec<i64>,
    pub retired: Vec<i64>,
    pub bindings: Vec<QuakeCWeaponBinding>,
}

/// `readQuakeCWeaponBehaviorCheckpoint`.
pub fn read_quake_c_weapon_behavior_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<QuakeCWeaponBehaviorCheckpoint, SaveFormatError> {
    let machine = reader.field("machine")?;
    Ok(QuakeCWeaponBehaviorCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        definition: read_weapon_behavior_definition(&reader.field("definition")?, expected)?,
        mode: reader
            .field("mode")?
            .choice(&["singleplayer", "coop", "deathmatch"])?,
        source_time: reader.field("sourceTime")?.finite()?,
        random: crate::save_profiles::read_random(&reader.field("random")?)?,
        machine: QuakeCMachineSnapshot {
            globals: machine.field("globals")?.bytes()?,
            entities: machine.field("entities")?.bytes()?,
            strings: machine.field("strings")?.bytes()?,
            entity_count: machine.field("entityCount")?.integer(1)?,
            statement: machine.field("statement")?.integer(i64::MIN)?,
            function_index: machine.field("functionIndex")?.literal_i64(0)?,
            argument_count: machine.field("argumentCount")?.integer(0)?,
            profiling: machine
                .field("profiling")?
                .list(|value| value.integer(0))?,
            trace_enabled: machine.field("traceEnabled")?.boolean()?,
        },
        free: reader.field("free")?.list(|value| value.integer(1))?,
        retired: reader.field("retired")?.list(|value| value.integer(1))?,
        bindings: reader.field("bindings")?.list(|entry| {
            Ok(QuakeCWeaponBinding {
                slot: entry.field("slot")?.integer(1)?,
                actor: crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
                kind: entry.field("kind")?.choice(&["target", "projectile"])?,
            })
        })?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_definition() -> WeaponBehaviorDefinition {
        use quake_contracts::mods::ModuleIdentity;
        use quake_contracts::weapon_behaviors::WeaponBehaviorCallback;
        WeaponBehaviorDefinition {
            id: "id:test".to_string(),
            role: "rocket".to_string(),
            aspect: "trajectory".to_string(),
            module: ModuleIdentity {
                id: "q1:progs".to_string(),
                artifact_path: "progs.dat".to_string(),
                digest: format!("sha256:{}", "ab".repeat(32)),
                revision: "1".to_string(),
            },
            fire: WeaponBehaviorCallback::Quakec {
                module: ModuleIdentity {
                    id: "q1:progs".to_string(),
                    artifact_path: "progs.dat".to_string(),
                    digest: format!("sha256:{}", "ab".repeat(32)),
                    revision: "1".to_string(),
                },
                function_index: 3,
            },
            activate: None,
        }
    }

    #[test]
    fn read_checkpoint() {
        let expected = test_definition();
        let value = json!({
            "version": 1,
            "definition": {
                "id": "id:test",
                "title": "Test",
                "role": "rocket",
                "aspect": "trajectory",
                "module": {"id": "q1:progs", "artifactPath": "progs.dat", "digest": format!("sha256:{}", "ab".repeat(32)), "revision": "1"},
                "fire": {"kind": "quakec", "module": {"id": "q1:progs", "artifactPath": "progs.dat", "digest": format!("sha256:{}", "ab".repeat(32)), "revision": "1"}, "functionIndex": 3},
                "activate": null,
            },
            "mode": "deathmatch",
            "sourceTime": 1.25,
            "random": {"kind": "glibc-random", "words": vec![0; 31], "front": 0, "rear": 0, "draws": 0},
            "machine": {
                "globals": "bytes:AA==",
                "entities": "bytes:AA==",
                "strings": "bytes:AA==",
                "entityCount": 1,
                "statement": 0,
                "functionIndex": 0,
                "argumentCount": 0,
                "profiling": [],
                "traceEnabled": false,
            },
            "free": [2],
            "retired": [3],
            "bindings": [{"slot": 4, "actor": {"slot": 1, "generation": 0}, "kind": "projectile"}],
        });
        let checkpoint = read_quake_c_weapon_behavior_checkpoint(
            &SaveReader::with_path(&value, "checkpoint"),
            &expected,
        )
        .unwrap();
        assert_eq!(checkpoint.mode, "deathmatch");
        assert_eq!(checkpoint.bindings[0].slot, 4);
        assert_eq!(checkpoint.machine.entity_count, 1);
    }
}
