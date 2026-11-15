// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2Eaks built-in weapon profile and saved-declaration admission.
//! Port of `q2EaksWeaponDeclaration` (`q2eaks-weapon-profile.ts`),
//! `builtInRereleaseWeaponDeclaration`/`rereleaseWeaponDefinition`
//! (`weapon-behavior-profile.ts`), and
//! `readSavedNativeWeaponDeclaration` (`native-weapon.ts`).

use quake_contracts::mods::ModuleIdentity;
use quake_contracts::native_weapon::{
    NativeWeaponAllocate, NativeWeaponBehaviorDeclaration, NativeWeaponCallGroup,
    NativeWeaponClientFields, NativeWeaponCommand, NativeWeaponCvar, NativeWeaponEntry,
    NativeWeaponEntityFields, NativeWeaponEquippedWeapon, NativeWeaponFree,
    NativeWeaponRegistrationLayout, NativeWeaponThink, NativeWeaponTime,
};
use quake_contracts::weapon_behaviors::{same_weapon_behavior, WeaponBehaviorCallback, WeaponBehaviorDefinition};

use crate::native_weapon_declaration::read_native_weapon_declaration;
use crate::save_value::{SaveFormatError, SaveReader};

/// `q2EaksWeaponDigest`: exact v0.21 artifact identity.
pub const Q2_EAKS_WEAPON_DIGEST: &str =
    "sha256:b60b79f7fb6f115218681a9cbab8765267e34f72466975526df05ad288925dde";

fn layout() -> NativeWeaponRegistrationLayout {
    NativeWeaponRegistrationLayout {
        byte_length: 24,
        name: 0,
        tag: 8,
        callback: 16,
    }
}

fn plain_entry(rva: i64) -> NativeWeaponEntry {
    NativeWeaponEntry {
        rva,
        registration: None,
    }
}

/// `q2EaksWeaponDeclaration`: built-in evidence in the shared contract shape.
pub fn q2eaks_weapon_declaration(artifact_path: &str) -> NativeWeaponBehaviorDeclaration {
    let group = |calls: &[i64]| NativeWeaponCallGroup {
        signature: "entity-void".to_string(),
        calls: calls.iter().map(|rva| plain_entry(*rva)).collect(),
    };
    NativeWeaponBehaviorDeclaration {
        version: 1,
        kind: "q2-api2023-trajectory".to_string(),
        abi: "windows-x86-64".to_string(),
        artifact_path: artifact_path.to_string(),
        artifact_digest: Q2_EAKS_WEAPON_DIGEST.to_string(),
        id: "native:rocket-trajectory".to_string(),
        title: "Faster rockets".to_string(),
        role: "rocket".to_string(),
        aspect: "trajectory".to_string(),
        entity: NativeWeaponEntityFields {
            byte_length: 0x7a8,
            origin: 4,
            angles: 16,
            velocity: 0x694,
            client: 0x78,
            owner: 0x5b8,
            view_height: 0x7a0,
            generation: 0x5c0,
            next_think: 0x6d8,
            think_callback: 0x700,
            think_registration: 0x708,
            touch_callback: 0x710,
        },
        client: NativeWeaponClientFields {
            byte_length: 0x19b0,
            weapon: 0xbe8,
            view_angles: 0x1998,
            forward: 0x19a4,
        },
        equipped_weapon: NativeWeaponEquippedWeapon {
            byte_length: 0x30,
            callback: 0x28,
            expected: plain_entry(0xefaf0),
        },
        time: NativeWeaponTime {
            storage: "int64-milliseconds".to_string(),
            rva: 0x2999c8,
        },
        think: NativeWeaponThink {
            signature: "entity-void".to_string(),
            tag: 20,
            registration: layout(),
        },
        allocate: NativeWeaponAllocate {
            signature: "void-pointer".to_string(),
            entry: plain_entry(0x95010),
        },
        free: NativeWeaponFree {
            signature: "entity-void".to_string(),
            entry: NativeWeaponEntry {
                rva: 0x95140,
                registration: Some(quake_contracts::native_weapon::NativeWeaponRegistration {
                    rva: 0x21e0c8,
                    name: "G_FreeEdict".to_string(),
                    tag: 20,
                    layout: layout(),
                }),
            },
        },
        projectile_touch: NativeWeaponEntry {
            rva: 0x98060,
            registration: Some(quake_contracts::native_weapon::NativeWeaponRegistration {
                rva: 0x21e1e8,
                name: "rocket_touch".to_string(),
                tag: 21,
                layout: layout(),
            }),
        },
        equip: group(&[0xed4d0]),
        launch: group(&[0xed420, 0xef900]),
        activate_rva: Some(0xed4d0),
        fire_rva: 0xef900,
        initialization_classes: [
            "worldspawn",
            "info_player_start",
            "info_player_deathmatch",
            "info_player_coop",
            "info_player_team1",
            "info_player_team2",
            "info_player_intermission",
        ]
        .iter()
        .map(|name| name.to_string())
        .collect(),
        equipment: [
            NativeWeaponCommand {
                arguments: vec!["give".to_string(), "Rocket Launcher".to_string()],
                tail: "Rocket Launcher".to_string(),
            },
            NativeWeaponCommand {
                arguments: vec!["give".to_string(), "Rockets".to_string()],
                tail: "Rockets".to_string(),
            },
            NativeWeaponCommand {
                arguments: vec!["use".to_string(), "Rocket Launcher".to_string()],
                tail: "Rocket Launcher".to_string(),
            },
        ]
        .to_vec(),
        ammunition: NativeWeaponCommand {
            arguments: vec!["give".to_string(), "Rockets".to_string()],
            tail: "Rockets".to_string(),
        },
        initial_cvars: vec![NativeWeaponCvar {
            name: "g_faster_rockets".to_string(),
            value: "1".to_string(),
        }],
        provisioning_cvars: vec![NativeWeaponCvar {
            name: "cheats".to_string(),
            value: "1".to_string(),
        }],
    }
}

/// `builtInRereleaseWeaponDeclaration`.
pub fn built_in_rerelease_weapon_declaration(
    module: &ModuleIdentity,
) -> Result<Option<NativeWeaponBehaviorDeclaration>, SaveFormatError> {
    if module.digest != Q2_EAKS_WEAPON_DIGEST {
        return Ok(None);
    }
    let declaration = q2eaks_weapon_declaration(&module.artifact_path);
    let value = crate::native_weapon_declaration::capture_native_weapon_declaration(&declaration);
    read_native_weapon_declaration(&value, Some(module)).map(Some)
}

/// `rereleaseWeaponDefinition` (without the guest-module profile runtime).
pub fn rerelease_weapon_definition(
    module: &ModuleIdentity,
    declaration: Option<&NativeWeaponBehaviorDeclaration>,
) -> Result<Option<WeaponBehaviorDefinition>, SaveFormatError> {
    let profile = match declaration {
        None => built_in_rerelease_weapon_declaration(module)?,
        Some(declaration) => {
            let value = crate::native_weapon_declaration::capture_native_weapon_declaration(declaration);
            Some(read_native_weapon_declaration(&value, Some(module))?)
        }
    };
    let Some(profile) = profile else {
        return Ok(None);
    };
    Ok(Some(WeaponBehaviorDefinition {
        id: profile.id.clone(),
        role: profile.role.clone(),
        aspect: profile.aspect.clone(),
        module: module.clone(),
        activate: profile
            .activate_rva
            .map(|rva| native_callback(module, rva)),
        fire: native_callback(module, profile.fire_rva),
    }))
}

fn native_callback(module: &ModuleIdentity, rva: i64) -> WeaponBehaviorCallback {
    // `rereleaseAbi` in `compat/q2/rerelease/api.ts`.
    WeaponBehaviorCallback::NativeArtifact {
        module: module.clone(),
        image_offset: rva,
        abi_kind: "windows-x86-64".to_string(),
        abi_call: "microsoft-x64".to_string(),
        abi_image: "pe32+".to_string(),
        abi_pointer_bytes: 8,
    }
}

/// `readSavedNativeWeaponDeclaration`: old saves without a declaration
/// fall back to the built-in profile; a present declaration must
/// re-derive the same behavior identity as the definition.
pub fn read_saved_native_weapon_declaration(
    reader: &SaveReader<'_>,
    definition: &WeaponBehaviorDefinition,
) -> Result<NativeWeaponBehaviorDeclaration, SaveFormatError> {
    let declaration = match reader.raw() {
        None => built_in_rerelease_weapon_declaration(&definition.module)?,
        Some(_) => Some(read_native_weapon_declaration(reader.raw().unwrap(), Some(&definition.module))?),
    };
    let Some(declaration) = declaration else {
        return reader.fail("native weapon save has no retained declaration or matching legacy profile");
    };
    let expected = rerelease_weapon_definition(&definition.module, Some(&declaration))?;
    match expected {
        Some(expected) if same_weapon_behavior(definition, &expected) => Ok(declaration),
        _ => reader.fail("native weapon declaration differs from saved behavior identity"),
    }
}

#[cfg(test)]
mod native_weapon_tests {
    use super::*;
    use crate::native_weapon_declaration::{capture_native_weapon_declaration, read_native_weapon_declaration, same_native_weapon_declaration};
    use serde_json::{json, Value};

    fn module() -> ModuleIdentity {
        ModuleIdentity {
            id: "q2eaks".to_string(),
            artifact_path: "game.dll".to_string(),
            digest: Q2_EAKS_WEAPON_DIGEST.to_string(),
            revision: "1".to_string(),
        }
    }

    #[test]
    fn declaration_round_trips() {
        let declaration = q2eaks_weapon_declaration("game.dll");
        let value = capture_native_weapon_declaration(&declaration);
        let read = read_native_weapon_declaration(&value, Some(&module())).unwrap();
        assert!(same_native_weapon_declaration(&read, &declaration));
        assert_eq!(read.fire_rva, 0xef900);
        assert_eq!(read.initial_cvars.len(), 1);
    }

    #[test]
    fn saved_admission() {
        let definition = rerelease_weapon_definition(&module(), None).unwrap().unwrap();
        let root = json!({});
        let absent = SaveReader::with_path(&root, "save").field("declaration").unwrap();
        let declaration = read_saved_native_weapon_declaration(&absent, &definition).unwrap();
        assert_eq!(declaration.id, "native:rocket-trajectory");
        let wrong = rerelease_weapon_definition(
            &ModuleIdentity {
                id: "other".to_string(),
                artifact_path: "x.dll".to_string(),
                digest: "sha256:00".to_string(),
                revision: "1".to_string(),
            },
            None,
        )
        .unwrap();
        assert!(wrong.is_none());
        let _ = Value::Null;
    }
}
