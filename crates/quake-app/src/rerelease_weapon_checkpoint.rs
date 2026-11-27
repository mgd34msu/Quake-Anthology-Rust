// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease weapon behavior checkpoints.
//! Port of `src/app/bootstrap/simulation/rerelease-weapon-checkpoint.ts`.

use quake_contracts::native_weapon::NativeWeaponBehaviorDeclaration;
use quake_contracts::weapon_behaviors::WeaponBehaviorDefinition;
use quake_persistence::native_weapon::read_saved_native_weapon_declaration;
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
    let saved_definition =
        read_weapon_behavior_definition(&reader.field("definition")?, definition)?;
    let declaration =
        read_saved_native_weapon_declaration(&reader.field("declaration")?, &saved_definition)?;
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
        game: quake_persistence::q2_rerelease_native_save::read_rerelease_source_save(
            &reader.field("game")?,
        )?,
        level: quake_persistence::q2_rerelease_native_save::read_rerelease_source_save(
            &reader.field("level")?,
        )?,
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
                kind: entry
                    .field("kind")?
                    .choice(&["client", "target", "projectile"])?,
                generation: entry.field("generation")?.integer(0)?,
            })
        })?,
    })
}
