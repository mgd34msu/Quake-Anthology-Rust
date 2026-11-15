// SPDX-License-Identifier: GPL-2.0-or-later
//! Equipment catalog timing and resources.
//! Port of `src/content/catalog/equipment.ts` (`disabledEquipment`,
//! `equipmentProviders`, `equipmentTiming`, `equipmentResources`).
//!
//! Equipment never changes map mechanisms, campaign gamecode, or the
//! primary arsenal.

use crate::catalog_timing::{ClockProfile, GameFamily};

/// One equipment timing profile.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentTiming {
    pub provider: String,
    pub numeric: quake_contracts::numeric::NumericProfile,
    pub clock: ClockProfile,
}

/// A provider reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderReference {
    pub provider: String,
    pub content: String,
}

/// A grapple selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrappleSelection {
    Disabled,
    Enabled {
        source: ProviderReference,
        binding: String,
        mechanic: String,
        edition: String,
        /// Q3 grapple module artifact path (q3-qvm only).
        module_artifact_path: Option<String>,
        /// Q3 presentation paths (q3-qvm only).
        presentation: Vec<String>,
        /// Q3 cable models (q3-qvm only).
        cable_models: Vec<String>,
        /// Q3 sounds (q3-qvm only).
        sounds: Vec<Option<String>>,
    },
}

/// A hand-grenade selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandGrenadeSelection {
    Disabled,
    Enabled {
        source: ProviderReference,
        edition: String,
        binding: String,
        initial_ammo: i64,
        capacity: i64,
    },
}

/// An equipment selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentSelection {
    pub grapple: GrappleSelection,
    pub hand_grenades: HandGrenadeSelection,
}

/// `disabledEquipment`.
pub fn disabled_equipment() -> EquipmentSelection {
    EquipmentSelection {
        grapple: GrappleSelection::Disabled,
        hand_grenades: HandGrenadeSelection::Disabled,
    }
}

/// `equipmentProviders`.
pub fn equipment_providers(equipment: &EquipmentSelection) -> Vec<ProviderReference> {
    let mut providers = Vec::new();
    if let GrappleSelection::Enabled { source, .. } = &equipment.grapple {
        providers.push(source.clone());
    }
    if let HandGrenadeSelection::Enabled { source, .. } = &equipment.hand_grenades {
        providers.push(source.clone());
    }
    providers
}

/// `equipmentTiming`.
pub fn equipment_timing(equipment: &EquipmentSelection) -> Vec<EquipmentTiming> {
    let mut result: Vec<EquipmentTiming> = Vec::new();
    if let GrappleSelection::Enabled {
        source,
        mechanic,
        edition,
        ..
    } = &equipment.grapple
    {
        if mechanic == "q3-qvm" {
            result.push(EquipmentTiming {
                provider: source.provider.clone(),
                numeric: catalog_numeric(GameFamily::Q3),
                clock: ClockProfile::Q3 {
                    server_frame_milliseconds: 50.0,
                    fixed_movement_milliseconds: None,
                    maximum_command_milliseconds: 200.0,
                },
            });
        } else {
            result.push(native_timing(source, edition, mechanic == "q1-threewave"));
        }
    }
    if let HandGrenadeSelection::Enabled {
        source, edition, ..
    } = &equipment.hand_grenades
    {
        result.push(native_timing(source, edition, false));
    }
    result
}

fn catalog_numeric(family: GameFamily) -> quake_contracts::numeric::NumericProfile {
    match family {
        GameFamily::Q1 => quake_contracts::numeric::NumericProfile::q1_donor(),
        GameFamily::Q2 => quake_contracts::numeric::NumericProfile::q2_donor(),
        GameFamily::Q3 => quake_contracts::numeric::NumericProfile::q3_binary32(),
    }
}

fn native_timing(source: &ProviderReference, edition: &str, q1: bool) -> EquipmentTiming {
    let (numeric, clock) = if q1 {
        (
            catalog_numeric(GameFamily::Q1),
            ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
        )
    } else if edition == "classic" {
        (
            catalog_numeric(GameFamily::Q2),
            ClockProfile::Q2Classic { frame_milliseconds: 100.0 },
        )
    } else {
        (
            catalog_numeric(GameFamily::Q2),
            ClockProfile::Q2Rerelease {
                frame_milliseconds: 25.0,
                preparation: "before-frame",
            },
        )
    };
    EquipmentTiming {
        provider: source.provider.clone(),
        numeric,
        clock,
    }
}

/// One resource request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRequest {
    pub content: String,
    pub path: String,
}

/// `equipmentResources`.
pub fn equipment_resources(equipment: &EquipmentSelection) -> Vec<ResourceRequest> {
    let mut result: Vec<ResourceRequest> = Vec::new();
    let add = |result: &mut Vec<ResourceRequest>, source: &ProviderReference, paths: &[&str]| {
        for path in paths {
            result.push(ResourceRequest {
                content: source.content.clone(),
                path: path.to_string(),
            });
        }
    };
    if let GrappleSelection::Enabled {
        source,
        binding,
        mechanic,
        edition,
        module_artifact_path,
        presentation,
        cable_models,
        sounds,
        ..
    } = &equipment.grapple
    {
        match mechanic.as_str() {
            "q1-threewave" => {
                add(&mut result, source, &["progs/star.mdl", "sound/weapons/chain1.wav", "sound/blob/land1.wav", "sound/player/axhit2.wav"]);
                if edition == "classic" {
                    add(&mut result, source, &["progs/bit.mdl", "sound/weapons/chain2.wav", "sound/weapons/chain3.wav", "sound/weapons/bounce2.wav"]);
                } else {
                    add(&mut result, source, &["progs/beam.mdl"]);
                }
                if binding == "slot" {
                    add(&mut result, source, &["progs/v_star.mdl"]);
                }
            }
            "q2-ctf" => {
                let mut paths = vec![
                    "models/weapons/grapple/hook/tris.md2".to_string(),
                    "models/weapons/grapple/hook/skin.pcx".to_string(),
                ];
                for name in ["grfire", "grpull", "grhit", "grhang", "grreset"] {
                    paths.push(format!("sound/weapons/grapple/{name}.wav"));
                }
                for path in &paths {
                    result.push(ResourceRequest {
                        content: source.content.clone(),
                        path: path.clone(),
                    });
                }
                if edition == "rerelease" {
                    add(&mut result, source, &["sound/weapons/grapple/grfly.wav"]);
                }
                if binding == "slot" {
                    add(&mut result, source, &["models/weapons/grapple/tris.md2", "models/weapons/grapple/skin.pcx"]);
                }
            }
            "q2-lmctf" => {
                let mut paths = vec![
                    "models/objects/ghook/tris.md2".to_string(),
                    "models/objects/ghook/skin.pcx".to_string(),
                ];
                for name in ["grfire", "gflyair", "gpulling", "gkilling", "ghit", "ghitwall"] {
                    paths.push(format!("sound/weapons/grapple/{name}.wav"));
                }
                for path in &paths {
                    result.push(ResourceRequest {
                        content: source.content.clone(),
                        path: path.clone(),
                    });
                }
                if binding == "slot" {
                    add(&mut result, source, &["models/weapons/v_hook/tris.md2", "models/weapons/v_hook/skin.pcx"]);
                }
            }
            "q3-qvm" => {
                let mut paths: Vec<String> = Vec::new();
                if let Some(artifact) = module_artifact_path {
                    paths.push(artifact.clone());
                }
                paths.extend(presentation.iter().cloned());
                paths.extend(cable_models.iter().cloned());
                paths.extend(sounds.iter().flatten().cloned());
                for path in &paths {
                    result.push(ResourceRequest {
                        content: source.content.clone(),
                        path: path.clone(),
                    });
                }
            }
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> ProviderReference {
        ProviderReference {
            provider: "p".to_string(),
            content: "c".to_string(),
        }
    }

    #[test]
    fn disabled_has_no_providers() {
        let equipment = disabled_equipment();
        assert!(equipment_providers(&equipment).is_empty());
        assert!(equipment_timing(&equipment).is_empty());
        assert!(equipment_resources(&equipment).is_empty());
    }

    #[test]
    fn providers_include_enabled_parts() {
        let equipment = EquipmentSelection {
            grapple: GrappleSelection::Enabled {
                source: source(),
                binding: "slot".to_string(),
                mechanic: "q1-threewave".to_string(),
                edition: "classic".to_string(),
                module_artifact_path: None,
                presentation: vec![],
                cable_models: vec![],
                sounds: vec![],
            },
            hand_grenades: HandGrenadeSelection::Disabled,
        };
        assert_eq!(equipment_providers(&equipment).len(), 1);
        let timing = equipment_timing(&equipment);
        assert_eq!(timing.len(), 1);
        assert_eq!(timing[0].numeric.id, "q1:donor-binary64");
        let resources = equipment_resources(&equipment);
        assert_eq!(resources.len(), 9);
        assert_eq!(resources[0].path, "progs/star.mdl");
        assert_eq!(resources[8].path, "progs/v_star.mdl");
    }

    #[test]
    fn rerelease_threewave_uses_beam() {
        let equipment = EquipmentSelection {
            grapple: GrappleSelection::Enabled {
                source: source(),
                binding: "offhand".to_string(),
                mechanic: "q1-threewave".to_string(),
                edition: "rerelease".to_string(),
                module_artifact_path: None,
                presentation: vec![],
                cable_models: vec![],
                sounds: vec![],
            },
            hand_grenades: HandGrenadeSelection::Disabled,
        };
        let resources = equipment_resources(&equipment);
        assert!(resources.iter().any(|r| r.path == "progs/beam.mdl"));
        assert!(!resources.iter().any(|r| r.path == "progs/v_star.mdl"));
    }
}
