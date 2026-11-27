// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified component update readers.
//! Port of `readComponentUpdate` / `readNativeStates` /
//! `readNativeFrames` / `readNativeCameraView` / `projectNativeComponents` /
//! `writeNativeStates` / `writeNativeFrames` from
//! `src/app/bootstrap/network/unified-components.ts` /
//! `unified-native-components.ts` / `unified-frame-values.ts`.
//! QVM frame byte decoding stays host-bound.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use quake_contracts::mods::{mod_selection_key, same_mod_identity, ModIdentity, ModSelection};

use crate::execution::read_module;
use crate::presentation_game_state::SourceGameStateRecord;
use crate::recipe::read_provider;
use crate::save_image::SavedActorId;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};
use crate::unified_frame_values::{
    read_component_owner, read_player_view, wire_actor, PresentationOwner,
};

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
    pub position_prediction: bool,
    pub angular_prediction: bool,
    pub weapon_visible: bool,
}

/// `UnifiedNativePublication` in `src/app/bootstrap/network/unified-native-components.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedNativePublication {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub generation: i64,
    pub viewer: SavedActorId,
    pub hud: Option<NativePublicationHud>,
    pub view: Option<NativeCameraView>,
}

/// Native publication HUD (`frame.hud`): full `NativeQ2HudFrame` carried by a publication.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePublicationHud {
    pub mode: String,
    pub protocol: String,
    pub configstrings: Vec<(i64, String)>,
    pub layout: String,
    pub inventory: Vec<i64>,
    pub player_number: i64,
    pub stats: Vec<i64>,
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: Option<f64>,
}

/// `projectNativeComponents` output.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeProjection {
    pub changed: bool,
    pub states: Vec<UnifiedNativeState>,
    pub frames: Vec<UnifiedNativeFrame>,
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
    let modules = reader.field("modules")?.list(|entry| {
        read_module(&entry).map(|module| quake_contracts::mods::ModuleIdentity {
            id: module.id,
            artifact_path: module.artifact_path,
            digest: module.digest,
            revision: module.revision,
        })
    })?;
    let providers = reader.field("providers")?.list(|entry| {
        Ok((
            namespaced(&entry.field("provider")?)?,
            namespaced(&entry.field("schema")?)?,
            entry.field("version")?.integer(0)?,
        ))
    })?;
    Ok(ModIdentity {
        selection: selected,
        source_provider: source.provider,
        source_content: source.content,
        declaration_digest,
        modules,
        providers: providers
            .into_iter()
            .map(
                |(provider, schema, version)| quake_contracts::mods::ProviderCheckpointRow {
                    provider,
                    schema,
                    version,
                },
            )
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

/// `readState` in `src/app/bootstrap/network/unified-components.ts`:
/// strict `gameState_t` validation — 1024 offsets, `stringData[0] == 0`,
/// and every non-zero offset NUL-terminated within `dataCount`.
fn read_component_state(reader: &SaveReader<'_>) -> Result<SourceGameStateRecord, SaveFormatError> {
    let count = integer(&reader.field("dataCount")?, 0, 16_000)?;
    let data = bytes(&reader.field("stringData")?, 16_000)?;
    let max_offset = (count - 1).max(0);
    let offsets = reader
        .field("stringOffsets")?
        .list(|item| integer(&item, 0, max_offset))?;
    if offsets.len() != 1024 || data[0] != 0 {
        return reader.fail("invalid original gameState_t");
    }
    // One backward pass finds each position's next NUL.
    let mut next_nul = vec![-1i64; data.len() + 1];
    for index in (0..data.len()).rev() {
        next_nul[index] = if data[index] == 0 {
            index as i64
        } else {
            next_nul[index + 1]
        };
    }
    for offset in &offsets {
        if *offset == 0 {
            continue;
        }
        let next = next_nul[*offset as usize];
        if next < 0 || (next as usize) >= count as usize {
            return reader.fail("unterminated original configstring");
        }
    }
    let mut string_offsets = [0i32; 1024];
    for (index, offset) in offsets.into_iter().enumerate() {
        string_offsets[index] = offset as i32;
    }
    Ok(SourceGameStateRecord {
        string_offsets,
        string_data: data,
        data_count: count,
    })
}

fn check_owners(
    reader: &SaveReader<'_>,
    owners: &[&PresentationOwner],
) -> Result<(), SaveFormatError> {
    let mut seen = HashSet::new();
    if owners.len() > 256 || owners.iter().any(|owner| !seen.insert(&owner.provider)) {
        return reader.fail("invalid component owner set");
    }
    Ok(())
}

/// `readComponentUpdate` in `src/app/bootstrap/network/unified-components.ts`.
pub fn read_component_update(
    reader: &SaveReader<'_>,
) -> Result<UnifiedComponentUpdate, SaveFormatError> {
    let sources = reader.field("sources")?.list(|source| {
        Ok(UnifiedComponentSource {
            owner: read_component_owner(&source.field("owner")?)?,
            identity: read_mod_identity(&source.field("identity")?)?,
            generation: integer(&source.field("generation")?, 0, i64::MAX)?,
            abi: source
                .field("abi")?
                .choice(&["q3-modern", "q3-1.16n-base"])?,
            runtime: source
                .field("runtime")?
                .choice(&["qvm-scene", "qvm-player-events"])?,
            game_state_revision: integer(&source.field("gameStateRevision")?, 0, i64::MAX)?,
            game_state: source
                .field("gameState")?
                .nullable(|state| read_component_state(&state))?,
            command_base: integer(&source.field("commandBase")?, 0, 2_147_483_647)?,
            commands: read_commands(&source.field("commands")?)?,
        })
    })?;
    let native = read_native_states(&reader.field("native")?)?;
    let mut owners: Vec<(&PresentationOwner,)> =
        sources.iter().map(|source| (&source.owner,)).collect();
    owners.extend(native.iter().map(|source| (&source.owner,)));
    let owner_refs: Vec<&PresentationOwner> = owners.into_iter().map(|owner| owner.0).collect();
    check_owners(reader, &owner_refs)?;
    Ok(UnifiedComponentUpdate {
        revision: integer(&reader.field("revision")?, 1, i64::MAX)?,
        sources,
        native,
    })
}

fn max_config_strings(protocol: &str) -> i64 {
    // q2ApplicationLayout (q2-layout.ts): 12448 only for rerelease/kex,
    // 2080 otherwise (classic, r1q2, q2pro, private-classic).
    if matches!(protocol, "q2-rerelease" | "q2-kex" | "q2-kex-demo") {
        12448
    } else {
        2080
    }
}

fn native_protocol(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    // TS protocol() reads {kind, version} with fixed versions; legacy wire
    // used a bare string kind. Accept both, validating the version literal.
    match reader.raw() {
        Some(Value::String(_)) => reader.choice(&[
            "q2-classic",
            "classic",
            "q2-rerelease",
            "q2-kex",
            "q2-kex-demo",
            "q2-q2pro",
            "q2-r1q2",
            "q2-private-classic",
        ]),
        Some(Value::Object(_)) => {
            let kind = reader
                .field("kind")?
                .choice(&["q2-classic", "q2-rerelease"])?;
            if kind == "q2-classic" {
                reader.field("version")?.literal_i64(34)?;
            } else {
                reader.field("version")?.literal_i64(1038)?;
            }
            Ok(kind)
        }
        _ => reader.fail("expected a Q2 protocol identity"),
    }
}

fn protocol_version(kind: &str) -> i64 {
    // Only the two canonical kinds are written as {kind, version} objects;
    // legacy bare-string kinds stay bare so the writer never emits a form
    // the reader rejects.
    match kind {
        "q2-classic" => 34,
        "q2-rerelease" => 1038,
        _ => 0,
    }
}

/// `readNativeStates` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn read_native_states(
    reader: &SaveReader<'_>,
) -> Result<Vec<UnifiedNativeState>, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(Vec::new());
    }
    reader.list(|source| {
        let identity = read_mod_identity(&source.field("identity")?)?;
        let hud = source.field("hud")?.nullable(|hud| {
            let frame = hud.field("frame")?;
            let protocol = native_protocol(&frame.field("protocol")?)?;
            let layout_max = max_config_strings(&protocol);
            let configstrings = frame.field("configstrings")?.nullable(|configs| {
                let values = configs.list(|entry| {
                    Ok((
                        integer(&entry.field("index")?, 0, layout_max - 1)?,
                        text(&entry.field("value")?, 65535)?,
                    ))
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
                mode: hud
                    .field("mode")?
                    .choice(&["layout-overlay", "replace-status"])?,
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
        return reader.fail("invalid native component string");
    }
    Ok(value)
}

/// `readNativeFrames` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn read_native_frames(
    reader: &SaveReader<'_>,
) -> Result<Vec<UnifiedNativeFrame>, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(Vec::new());
    }
    reader.list(|source| {
        let hud = source.field("hud")?.nullable(|hud| {
            let stats = hud
                .field("stats")?
                .list(|entry| integer(&entry, -32768, 32767))?;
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
            view: source
                .field("view")?
                .nullable(|view| read_native_camera_view(&view))?,
            hud,
        })
    })
}

/// `readNativeCameraView` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_native_camera_view(
    reader: &SaveReader<'_>,
) -> Result<NativeCameraView, SaveFormatError> {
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
        position_prediction: native.field("positionPrediction")?.boolean()?,
        angular_prediction: native.field("angularPrediction")?.boolean()?,
        weapon_visible: native.field("weaponVisible")?.boolean()?,
    })
}

fn same_numbers(left: &[i64], right: &[i64]) -> bool {
    left == right
}

fn same_configs(left: &[(i64, String)], right: &[(i64, String)]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter().all(|(key, value)| {
        right
            .iter()
            .any(|(other, existing)| other == key && existing == value)
    })
}

fn same_owner(left: &PresentationOwner, right: &PresentationOwner) -> bool {
    left.provider == right.provider && left.generation == right.generation
}

/// `projectNativeComponents` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn project_native_components(
    previous: &[UnifiedNativePublication],
    sources: &[UnifiedNativePublication],
) -> Result<NativeProjection, String> {
    let mut changed = sources.len() != previous.len();
    let old_by_provider: HashMap<&str, &UnifiedNativePublication> = previous
        .iter()
        .map(|source| (source.owner.provider.as_str(), source))
        .collect();
    let mut states = Vec::with_capacity(sources.len());
    let mut frames = Vec::with_capacity(sources.len());
    for (index, source) in sources.iter().enumerate() {
        let candidate = old_by_provider.get(source.owner.provider.as_str()).copied();
        let same = candidate.is_some_and(|old| {
            same_owner(&source.owner, &old.owner) && source.generation == old.generation
        });
        let old = candidate.filter(|_| same);
        if let Some(old) = old {
            if !same_mod_identity(&source.identity, &old.identity) || source.viewer != old.viewer {
                return Err("Native component activation changed identity or recipient".to_string());
            }
        }
        let hud = &source.hud;
        let old_hud = old.and_then(|old| old.hud.as_ref());
        let same_config = hud.as_ref().is_some_and(|hud| {
            old_hud.is_some_and(|old_hud| same_configs(&hud.configstrings, &old_hud.configstrings))
        });
        let same_hud = match (hud, old_hud) {
            (None, None) => true,
            (Some(hud), Some(old_hud)) => {
                same_config
                    && hud.mode == old_hud.mode
                    && hud.protocol == old_hud.protocol
                    && hud.layout == old_hud.layout
                    && hud.player_number == old_hud.player_number
                    && same_numbers(&hud.inventory, &old_hud.inventory)
            }
            _ => false,
        };
        let owner_changed = previous
            .get(index)
            .map(|slot| !same_owner(&slot.owner, &source.owner))
            .unwrap_or(true);
        changed |= !same || !same_hud || owner_changed;
        states.push(UnifiedNativeState {
            owner: source.owner.clone(),
            identity: source.identity.clone(),
            generation: source.generation,
            hud: hud.as_ref().map(|hud| NativeHud {
                mode: hud.mode.clone(),
                protocol: hud.protocol.clone(),
                configstrings: if same_config {
                    None
                } else {
                    Some(hud.configstrings.clone())
                },
                layout: hud.layout.clone(),
                inventory: hud.inventory.clone(),
                player_number: hud.player_number,
            }),
        });
        frames.push(UnifiedNativeFrame {
            owner: source.owner.clone(),
            generation: source.generation,
            viewer: source.viewer.clone(),
            view: source.view.clone(),
            hud: hud.as_ref().map(|hud| NativeFrameHud {
                stats: hud.stats.clone(),
                server_frame: hud.server_frame,
                time_milliseconds: hud.time_milliseconds,
                frame_time_milliseconds: hud.frame_time_milliseconds,
            }),
        });
    }
    Ok(NativeProjection {
        changed,
        states,
        frames,
    })
}

/// `writeNativeStates` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn write_native_states(sources: &[UnifiedNativeState]) -> Value {
    let rows: Vec<Value> = sources
        .iter()
        .map(|source| {
            let hud = match &source.hud {
                None => Value::Null,
                Some(hud) => {
                    let configstrings = match &hud.configstrings {
                        None => Value::Null,
                        Some(entries) => Value::Array(
                            entries
                                .iter()
                                .map(|(index, value)| serde_json::json!({ "index": index, "value": value }))
                                .collect(),
                        ),
                    };
                    let version = protocol_version(&hud.protocol);
                    let protocol = if version == 0 {
                        serde_json::json!(hud.protocol)
                    } else {
                        serde_json::json!({ "kind": hud.protocol, "version": version })
                    };
                    serde_json::json!({
                        "mode": hud.mode,
                        "frame": {
                            "protocol": protocol,
                            "configstrings": configstrings,
                            "layout": hud.layout,
                            "inventory": hud.inventory,
                            "playerNumber": hud.player_number,
                        },
                    })
                }
            };
            serde_json::json!({
                "owner": { "provider": source.owner.provider, "generation": source.owner.generation },
                "identity": serde_json::json!({
                    "selection": { "product": source.identity.selection.product, "id": source.identity.selection.id },
                    "source": { "provider": source.identity.source_provider, "content": source.identity.source_content },
                    "declarationDigest": source.identity.declaration_digest,
                    "modules": source.identity.modules.iter().map(|module| serde_json::json!({
                        "id": module.id,
                        "artifactPath": module.artifact_path,
                        "digest": module.digest,
                        "revision": module.revision,
                    })).collect::<Vec<_>>(),
                    "providers": source.identity.providers.iter().map(|row| serde_json::json!({
                        "provider": row.provider,
                        "schema": row.schema,
                        "version": row.version,
                    })).collect::<Vec<_>>(),
                }),
                "generation": source.generation,
                "hud": hud,
            })
        })
        .collect();
    Value::Array(rows)
}

/// `writeNativeFrames` in `src/app/bootstrap/network/unified-native-components.ts`.
pub fn write_native_frames(sources: &[UnifiedNativeFrame]) -> Value {
    let rows: Vec<Value> = sources
        .iter()
        .map(|frame| {
            let hud = match &frame.hud {
                None => Value::Null,
                Some(hud) => {
                    let mut hud_json = serde_json::json!({
                        "stats": hud.stats,
                        "serverFrame": hud.server_frame,
                        "timeMilliseconds": hud.time_milliseconds,
                    });
                    if let Some(frame_time) = hud.frame_time_milliseconds {
                        hud_json["frameTimeMilliseconds"] = serde_json::json!(frame_time);
                    }
                    hud_json
                }
            };
            let view = match &frame.view {
                None => Value::Null,
                Some(view) => {
                    let mut view_json = serde_json::json!({
                        "native": {
                            "edition": view.edition,
                            "movementOrigin": { "x": view.movement_origin.0, "y": view.movement_origin.1, "z": view.movement_origin.2 },
                            "renderFlags": view.render_flags,
                            "positionPrediction": view.position_prediction,
                            "angularPrediction": view.angular_prediction,
                            "weaponVisible": view.weapon_visible,
                        },
                        "origin": { "x": view.view.origin.0, "y": view.view.origin.1, "z": view.view.origin.2 },
                        "angles": { "x": view.view.angles.0, "y": view.view.angles.1, "z": view.view.angles.2 },
                        "viewHeight": view.view.view_height,
                    });
                    if let Some(blend) = &view.view.blend {
                        view_json["blend"] = serde_json::json!({ "x": blend.0, "y": blend.1, "z": blend.2, "w": blend.3 });
                    }
                    if let Some(damage_blend) = &view.view.damage_blend {
                        view_json["damageBlend"] = serde_json::json!({ "x": damage_blend.0, "y": damage_blend.1, "z": damage_blend.2, "w": damage_blend.3 });
                    }
                    if let Some(kick) = &view.view.kick_angles {
                        view_json["kickAngles"] = serde_json::json!({ "x": kick.0, "y": kick.1, "z": kick.2 });
                    }
                    if let Some(fov) = &view.view.field_of_view {
                        view_json["fieldOfView"] = serde_json::json!(fov);
                    }
                    if let Some(delta) = &view.view.client_view_offset_delta {
                        view_json["clientViewOffsetDelta"] = serde_json::json!({ "x": delta.0, "y": delta.1, "z": delta.2 });
                    }
                    if view.view.foreign_character_death {
                        view_json["foreignCharacterDeath"] = serde_json::json!(true);
                    }
                    if let Some(drift) = &view.view.pitch_drift {
                        view_json["pitchDrift"] = serde_json::json!({
                            "grounded": drift.grounded,
                            "idealPitch": drift.ideal_pitch,
                            "disabled": drift.disabled,
                        });
                    }
                    view_json
                }
            };
            serde_json::json!({
                "owner": { "provider": frame.owner.provider, "generation": frame.owner.generation },
                "generation": frame.generation,
                "viewer": wire_actor(&frame.viewer),
                "view": view,
                "hud": hud,
            })
        })
        .collect();
    Value::Array(rows)
}

#[allow(dead_code)]
fn unused_bytes(reader: &SaveReader<'_>) -> Result<Vec<u8>, SaveFormatError> {
    bytes(reader, 0)
}
