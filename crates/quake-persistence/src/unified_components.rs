// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified component update readers.
//! Port of `readComponentUpdate` / `readNativeStates` /
//! `readNativeFrames` / `readNativeCameraView` from
//! `src/app/bootstrap/network/unified-components.ts` /
//! `unified-native-components.ts` / `unified-frame-values.ts`.
//! QVM frame byte decoding stays host-bound.

use std::collections::HashSet;

use quake_contracts::mods::{mod_selection_key, ModIdentity, ModSelection};

use crate::execution::read_module;
use crate::presentation_game_state::{read_presentation_game_state, SourceGameStateRecord};
use crate::recipe::read_provider;
use crate::save_image::SavedActorId;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};
use crate::unified_frame_values::{read_cinematic_frame, read_component_owner, read_player_view, PresentationOwner};

/// `UnifiedComponentSource` (update form).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentSource {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub generation: i64,
    pub abi: String,
    pub runtime: String,
    pub game_state_revision: i64,
    pub game_state: Option<SourceGameStateRecord>,
    pub command_base: i64,
    pub commands: Vec<ComponentCommand>,
}

/// `UnifiedComponentUpdate`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentUpdate {
    pub revision: i64,
    pub sources: Vec<UnifiedComponentSource>,
    pub native: Vec<UnifiedNativeState>,
}

/// Reliable command entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentCommand {
    pub sequence: i64,
    pub arguments: Vec<String>,
}

/// `UnifiedNativeState`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedNativeState {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub generation: i64,
    pub hud: Option<NativeHud>,
}

/// Native HUD (`hud`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeHud {
    pub mode: String,
    pub protocol: String,
    pub configstrings: Option<Vec<(i64, String)>>,
    pub layout: String,
    pub inventory: Vec<i64>,
    pub player_number: i64,
}

/// `UnifiedNativeFrame`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedNativeFrame {
    pub owner: PresentationOwner,
    pub generation: i64,
    pub viewer: SavedActorId,
    pub view: Option<NativeCameraView>,
    pub hud: Option<NativeFrameHud>,
}

/// Native frame HUD.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeFrameHud {
    pub stats: Vec<i64>,
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: Option<f64>,
}

/// `NativeModCameraView`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeCameraView {
    pub view: crate::unified_frame_values::PlayerView,
    pub edition: String,
    pub movement_origin: (f64, f64, f64),
    pub render_flags: i64,
}

fn integer(reader: &SaveReader<'_>, minimum: i64, maximum: i64) -> Result<i64, SaveFormatError> {
    let value = reader.integer(minimum)?;
    if value > maximum {
        return reader.fail("component integer exceeds its range");
    }
    Ok(value)
}

fn bytes(reader: &SaveReader<'_>, length: usize) -> Result<Vec<u8>, SaveFormatError> {
    let result = reader.bytes()?;
    if result.len() != length {
        return reader.fail("invalid original source record extent");
    }
    Ok(result)
}

/// `readModIdentity` in `src/persistence/mods.ts`.
pub fn read_mod_identity(reader: &SaveReader<'_>) -> Result<ModIdentity, SaveFormatError> {
    let selection_reader = reader.field("selection")?;
    let selected = ModSelection {
        product: selection_reader.field("product")?.string()?,
        id: selection_reader.field("id")?.string()?,
    };
    if mod_selection_key(&selected).is_err() {
        return selection_reader.fail("invalid mod selection");
    }
    let source = read_provider(&reader.field("source")?)?;
    let declaration_digest = reader.field("declarationDigest")?.string()?;
    let modules = reader
        .field("modules")?
        .list(|entry| read_module(&entry).map(|module| quake_contracts::mods::ModuleIdentity {
            id: module.id,
            artifact_path: module.artifact_path,
            digest: module.digest,
            revision: module.revision,
        }))?;
    let providers = reader.field("providers")?.list(|entry| {
        Ok((namespaced(&entry.field("provider")?)?, namespaced(&entry.field("schema")?)?, entry.field("version")?.integer(0)?))
    })?;
    Ok(ModIdentity {
        selection: selected,
        source_provider: source.provider,
        source_content: source.content,
        declaration_digest,
        modules,
        providers: providers
            .into_iter()
            .map(|(provider, schema, version)| quake_contracts::mods::ProviderCheckpointRow { provider, schema, version })
            .collect(),
    })
}

fn read_commands(reader: &SaveReader<'_>) -> Result<Vec<ComponentCommand>, SaveFormatError> {
    let commands = reader.list(|entry| {
        Ok(ComponentCommand {
            sequence: integer(&entry.field("sequence")?, 1, 2_147_483_647)?,
            arguments: entry.field("arguments")?.list(|argument| {
                let text = argument.string()?;
                if text.len() > 8192 || text.contains('\0') {
                    return argument.fail("invalid component command argument");
                }
                Ok(text)
            })?,
        })
    })?;
    if commands.len() > 64
        || commands.iter().enumerate().any(|(index, command)| {
            command.arguments.len() > 128
                || (index > 0 && command.sequence != commands[index - 1].sequence + 1)
        })
    {
        return reader.fail("invalid original reliable command window");
    }
    Ok(commands)
}

fn check_owners(reader: &SaveReader<'_>, owners: &[&PresentationOwner]) -> Result<(), SaveFormatError> {
    let mut seen = HashSet::new();
    if owners.len() > 256 || owners.iter().any(|owner| !seen.insert(&owner.provider)) {
        return reader.fail("invalid component owner set");
    }
    Ok(())
}

/// `readComponentUpdate` in `src/app/bootstrap/network/unified-components.ts`.
pub fn read_component_update(reader: &SaveReader<'_>) -> Result<UnifiedComponentUpdate, SaveFormatError> {
    let sources = reader.field("sources")?.list(|source| {
        Ok(UnifiedComponentSource {
            owner: read_component_owner(&source.field("owner")?)?,
            identity: read_mod_identity(&source.field("identity")?)?,
            generation: integer(&source.field("generation")?, 0, i64::MAX)?,
            abi: source.field("abi")?.choice(&["q3-modern", "q3-1.16n-base"])?,
            runtime: source.field("runtime")?.choice(&["qvm-scene", "qvm-player-events"])?,
            game_state_revision: integer(&source.field("gameStateRevision")?, 0, i64::MAX)?,
            game_state: source.field("gameState")?.nullable(|state| read_presentation_game_state(&state))?,
            command_base: integer(&source.field("commandBase")?, 0, 2_147_483_647)?,
            commands: read_commands(&source.field("commands")?)?,
        })
    })?;
    let native = read_native_states(&reader.field("native")?)?;
    let mut owners: Vec<(&PresentationOwner,)> = sources.iter().map(|source| (&source.owner,)).collect();
    owners.extend(native.iter().map(|source| (&source.owner,)));
    let owner_refs: Vec<&PresentationOwner> = owners.into_iter().map(|owner| owner.0).collect();
    check_owners(reader, &owner_refs)?;
    Ok(UnifiedComponentUpdate { revision: integer(&reader.field("revision")?, 1, i64::MAX)?, sources, native })
}

/// Max config strings for rerelease/kex (12448; classic 716 sets below).
fn max_config_strings(protocol: &str) -> i64 {
    // classic: 716; classic ships 2048 slots... see Q2ProtocolIdentity layout
    // table; rerelease/kex use 12448.
    if protocol == "q2-classic" || protocol == "classic" {
        716
    } else {
        1248
    }
}

fn native_protocol(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    reader.choice(&["q2-classic", "classic", "q2-rerelease", "q2-kex", "q2-kex-demo", "q2-q2pro", "q2-r1q2"])
}

/// `readNativeStates` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn read_native_states(reader: &SaveReader<'_>) -> Result<Vec<UnifiedNativeState>, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(Vec::new());
    }
    reader.list(|source| {
        let identity = read_mod_identity(&source.field("identity")?)?;
        let hud = source.field("hud")?.nullable(|hud| {
            let frame = hud.field("frame")?;
            let protocol = native_protocol(&frame.field("protocol")?)?;
            let layout_max = if protocol == "q2-classic" || protocol == "classic" {
                716_i64
            } else {
                1248_i64
            };
            let configstrings = frame.field("configstrings")?.nullable(|configs| {
                let values = configs.list(|entry| {
                    Ok((integer(&entry.field("index")?, 0, layout_max - 1)?, text(&entry.field("value")?, 65535)?))
                })?;
                let mut seen = HashSet::new();
                for (index, _) in &values {
                    if !seen.insert(*index) {
                        return configs.fail("duplicate native configstrings");
                    }
                }
                Ok(values)
            })?;
            let inventory = frame
                .field("inventory")?
                .list(|entry| integer(&entry, -32768, 32767))?;
            if inventory.len() > 256 {
                return frame.fail("native inventory exceeds source slots");
            }
            Ok(NativeHud {
                mode: hud.field("mode")?.choice(&["layout-overlay", "replace-status"])?,
                protocol: protocol.clone(),
                configstrings,
                layout: text(&frame.field("layout")?, 65535)?,
                inventory,
                player_number: integer(&frame.field("playerNumber")?, 0, 255)?,
            })
        })?;
        Ok(UnifiedNativeState {
            owner: read_component_owner(&source.field("owner")?)?,
            identity,
            generation: integer(&source.field("generation")?, 0, i64::MAX)?,
            hud,
        })
    })
}

fn text(reader: &SaveReader<'_>, maximum: usize) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    if value.len() > maximum || value.contains('\0') {
        return reader.fail("invalid native text");
    }
    Ok(value)
}

/// `readNativeFrames` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn read_native_frames(reader: &SaveReader<'_>) -> Result<Vec<UnifiedNativeFrame>, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(Vec::new());
    }
    reader.list(|source| {
        let hud = source.field("hud")?.nullable(|hud| {
            let stats = hud.field("stats")?.list(|entry| integer(&entry, -32768, 32767))?;
            if stats.len() != 32 && stats.len() != 64 {
                return hud.fail("invalid source native stat count");
            }
            let frame_time = hud.field("frameTimeMilliseconds")?;
            let frame_time = match frame_time.raw() {
                None => None,
                Some(_) => Some(frame_time.finite()?),
            };
            if let Some(frame_time) = frame_time {
                if frame_time <= 0.0 {
                    return hud.fail("native source frame interval must be positive");
                }
            }
            Ok(NativeFrameHud {
                stats,
                server_frame: integer(&hud.field("serverFrame")?, 0, 2_147_483_647)?,
                time_milliseconds: hud.field("timeMilliseconds")?.finite()?,
                frame_time_milliseconds: frame_time,
            })
        })?;
        Ok(UnifiedNativeFrame {
            owner: read_component_owner(&source.field("owner")?)?,
            generation: integer(&source.field("generation")?, 0, i64::MAX)?,
            viewer: crate::unified_frame_values::read_actor(&source.field("viewer")?)?,
            view: source.field("view")?.nullable(|view| read_native_camera_view(&view))?,
            hud,
        })
    })
}

/// `readNativeCameraView` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_native_camera_view(reader: &SaveReader<'_>) -> Result<NativeCameraView, SaveFormatError> {
    let native = reader.field("native")?;
    let edition = native.field("edition")?.choice(&["classic", "rerelease"])?;
    let view = read_player_view(reader)?;
    if edition == "classic" && view.damage_blend.is_some() {
        return reader.fail("Classic camera cannot publish rerelease damage blend");
    }
    Ok(NativeCameraView {
        view,
        edition,
        movement_origin: crate::save_value::vector(&native.field("movementOrigin")?)?,
        render_flags: native.field("renderFlags")?.integer(0)?,
    })
}

#[allow(dead_code)]
fn unused_bytes(reader: &SaveReader<'_>) -> Result<Vec<u8>, SaveFormatError> {
    bytes(reader, 0)
}

#[cfg(test)]
mod unified_components_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn component_update_decodes() {
        let value = json!({
            "revision": 1,
            "sources": [{
                "owner": {"provider": "q3:game", "generation": 1},
                "identity": {
                    "selection": {"product": "baseq3", "id": "mod1"},
                    "source": {"provider": "q3:game", "content": "q3:baseq3:1:baseq3"},
                    "declarationDigest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "modules": [],
                    "providers": []
                },
                "generation": 0,
                "abi": "q3-modern",
                "runtime": "qvm-scene",
                "gameStateRevision": 0,
                "gameState": null,
                "commandBase": 0,
                "commands": []
            }],
            "native": []
        });
        let update = read_component_update(&SaveReader::new(&value)).unwrap();
        assert_eq!(update.revision, 1);
        assert_eq!(update.sources.len(), 1);
        assert_eq!(update.sources[0].owner.provider, "q3:game");
    }

    #[test]
    fn rejects_duplicate_owners() {
        let value = json!({
            "revision": 1,
            "sources": [
                {
                    "owner": {"provider": "q3:game", "generation": 1},
                    "identity": {
                        "selection": {"product": "baseq3", "id": "mod1"},
                        "source": {"provider": "q3:game", "content": "q3:baseq3:1:baseq3"},
                        "declarationDigest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "modules": [],
                        "providers": []
                    },
                    "generation": 0,
                    "abi": "q3-modern",
                    "runtime": "qvm-scene",
                    "gameStateRevision": 0,
                    "gameState": null,
                    "commandBase": 0,
                    "commands": []
                },
                {
                    "owner": {"provider": "q3:game", "generation": 2},
                    "identity": {
                        "selection": {"product": "baseq3", "id": "mod2"},
                        "source": {"provider": "q3:game", "content": "q3:baseq3:1:baseq3"},
                        "declarationDigest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "modules": [],
                        "providers": []
                    },
                    "generation": 0,
                    "abi": "q3-modern",
                    "runtime": "qvm-scene",
                    "gameStateRevision": 0,
                    "gameState": null,
                    "commandBase": 0,
                    "commands": []
                }
            ],
            "native": []
        });
        assert!(read_component_update(&SaveReader::new(&value)).is_err());
    }
}
