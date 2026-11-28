// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified frame presentation readers and frame envelope.
//! Ports of the pure readers in
//! `src/app/bootstrap/network/unified-frame-codec.ts` (`readPose`,
//! `readLight`, `readParticle`, `readStyle`, `readKey`,
//! `UnifiedResourceKey`, `UnifiedFrameDecoder`, `encodeUnifiedFrame`,
//! `readUnifiedFrame`, `decodeUnifiedFrame`); the async
//! resource/model resolution and session assembly stay host-side
//! (the identity legs live with `quake-world`'s `IdentityOwner`).

use std::io::{Read as _, Write as _};

use serde_json::Value;

use crate::armor::read_inventory_entry;
use crate::player_checkpoint::{read_character_view, read_world_text};
use crate::q1_foundation::read_saved_actor;
use crate::recipe::{read_character, read_content_id, read_provider, ResolvedResourceReference};
use crate::save_profiles::{read_digest, read_frame, read_time};
use crate::save_value::{
    axis, decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader,
};
use crate::unified_components::{read_mod_identity, read_native_camera_view};
use crate::unified_frame_values::{
    read_component_frames, read_component_owner, read_model, read_player_ui, read_player_view,
};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use quake_contracts::scene::{
    Color, DecodedModel, ModelPose, ModelPoseJoint, SceneLight, SceneLightCone, SceneLightProfile,
    SceneLightShadow, SceneLightStyle, SceneParticle, SceneSnapshotWorld, Vector,
};

/// `vector`.
fn vector(reader: &SaveReader<'_>) -> Result<Vector, SaveFormatError> {
    Ok(Vector {
        x: reader.field("x")?.finite()?,
        y: reader.field("y")?.finite()?,
        z: reader.field("z")?.finite()?,
    })
}

/// `color`.
fn color(reader: &SaveReader<'_>) -> Result<Color, SaveFormatError> {
    let value = vector(reader)?;
    Ok(Color {
        x: value.x,
        y: value.y,
        z: value.z,
        w: reader.field("w")?.finite()?,
    })
}

/// `readPose`.
pub fn read_pose(reader: &SaveReader<'_>) -> Result<ModelPose, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["frame", "skeleton"])?;
    if kind == "frame" {
        Ok(ModelPose::Frame {
            frame: reader.field("frame")?.integer(i64::MIN)? as i32,
            previous_frame: reader.field("previousFrame")?.integer(i64::MIN)? as i32,
            back_lerp: reader.field("backLerp")?.finite()?,
        })
    } else {
        Ok(ModelPose::Skeleton {
            joints: reader.field("joints")?.list(|entry| {
                Ok(ModelPoseJoint {
                    position: vector(&entry.field("position")?)?,
                    orientation: color(&entry.field("orientation")?)?,
                    scale: entry.field("scale")?.finite()?,
                })
            })?,
        })
    }
}

/// `readLight`.
pub fn read_light(reader: &SaveReader<'_>) -> Result<SceneLight, SaveFormatError> {
    let profile = reader.field("profile")?;
    let kind = profile.field("kind")?.choice(&["q1", "q2", "q3"])?;
    let base = || -> Result<(Vector, Vector, f64, bool), SaveFormatError> {
        Ok((
            vector(&reader.field("origin")?)?,
            vector(&reader.field("color")?)?,
            reader.field("radius")?.finite()?,
            reader.field("additive")?.boolean()?,
        ))
    };
    let (origin, color, radius, additive) = base()?;
    let profile = if kind != "q2" {
        if kind == "q1" {
            SceneLightProfile::Q1
        } else {
            SceneLightProfile::Q3
        }
    } else {
        let shadow = profile.field("shadow")?;
        let kind = shadow.field("kind")?.choice(&["none", "cast"])?;
        SceneLightProfile::Q2 {
            scale: profile.field("scale")?.finite()?,
            cone: profile.field("cone")?.nullable(|entry| {
                Ok(SceneLightCone {
                    direction: vector(&entry.field("direction")?)?,
                    cos_half_angle: entry.field("cosHalfAngle")?.finite()?,
                })
            })?,
            shadow: if kind == "none" {
                SceneLightShadow::Empty
            } else {
                SceneLightShadow::Cast {
                    resolution: shadow.field("resolution")?.integer(1)? as i32,
                }
            },
        }
    };
    Ok(SceneLight {
        origin,
        color,
        radius,
        additive,
        profile,
    })
}

/// `readParticle`.
pub fn read_particle(reader: &SaveReader<'_>) -> Result<SceneParticle, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["indexed", "rgba"])?;
    let origin = vector(&reader.field("origin")?)?;
    let size = reader.field("size")?.finite()?;
    if kind == "indexed" {
        Ok(SceneParticle::Indexed {
            origin,
            size,
            palette_index: reader.field("paletteIndex")?.integer(0)? as i32,
            alpha: reader.field("alpha")?.finite()?,
        })
    } else {
        Ok(SceneParticle::Rgba {
            origin,
            size,
            color: color(&reader.field("color")?)?,
            rotation: reader.field("rotation")?.finite()?,
        })
    }
}

/// `readStyle`.
pub fn read_style(reader: &SaveReader<'_>) -> Result<SceneLightStyle, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["q1", "q2"])?;
    let style = reader.field("style")?.integer(0)? as i32;
    if kind == "q1" {
        Ok(SceneLightStyle::Q1 {
            style,
            value: reader.field("value")?.finite()?,
        })
    } else {
        Ok(SceneLightStyle::Q2 {
            style,
            rgb: vector(&reader.field("rgb")?)?,
            white: reader.field("white")?.finite()?,
        })
    }
}

/// `readKey`: validate a unified resource key path.
pub fn read_key_path(path: &str) -> Result<String, SaveFormatError> {
    let bad = path.is_empty()
        || path.contains('\\')
        || path.starts_with('/')
        || path.contains('\0')
        || path
            .split('/')
            .any(|part| part == ".." || part == "." || part.is_empty())
        || path.len() >= 2
            && path.as_bytes()[1] == b':'
            && path.as_bytes()[0].is_ascii_alphabetic();
    if bad {
        return Err(SaveFormatError {
            path: "path".to_string(),
            message: "invalid relative resource path".to_string(),
        });
    }
    Ok(path.to_string())
}

/// Wire schema for the unified frame (`qts-unified-frame` in
/// `unified-frame-codec.ts`).
pub const UNIFIED_FRAME_SCHEMA: &str = "qts-unified-frame";
/// Wire version written by `encodeUnifiedFrame`.
pub const UNIFIED_FRAME_VERSION: i64 = 10;
/// Accepted decode versions in `readUnifiedFrame`.
pub const UNIFIED_FRAME_VERSIONS: [i64; 9] = [2, 3, 4, 5, 6, 7, 8, 9, 10];
/// Checkpoint byte limit (`32 MiB` in `encodeUnifiedFrame`).
pub const UNIFIED_FRAME_MAX_VALUE: usize = 32 * 1024 * 1024;
/// Channel byte limit (`4 MiB` in `readUnifiedFrame`).
pub const UNIFIED_FRAME_MAX_CHANNEL: usize = 4 * 1024 * 1024;
/// Scene attachment recursion limit (`readEntity` depth > 32).
pub const UNIFIED_FRAME_MAX_DEPTH: usize = 32;

/// `UnifiedResourceKey` in `unified-frame-codec.ts`: the content
/// identity a resolved resource carries on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedResourceKey {
    pub content: String,
    pub path: String,
    pub digest: String,
    pub byte_length: i64,
}

/// `resourceKey` in `unified-frame-codec.ts`: build the wire key for a
/// locally resolved resource.
pub fn resource_key(resource: &ResolvedResourceReference) -> UnifiedResourceKey {
    let content = match &resource.provenance {
        quake_contracts::content::ResourceProvenance::Archive { mount, .. } => &mount.content,
        quake_contracts::content::ResourceProvenance::Loose { mount, .. } => &mount.content,
    };
    UnifiedResourceKey {
        content: content.clone(),
        path: resource.requested_path.clone(),
        digest: resource.digest.clone(),
        byte_length: resource.byte_length,
    }
}

/// `readKey` in `unified-frame-codec.ts`: read a unified resource key,
/// gating the path and validating the content id and digest.
pub fn read_resource_key(reader: &SaveReader<'_>) -> Result<UnifiedResourceKey, SaveFormatError> {
    let path = read_key_path(&reader.field("path")?.string()?)?;
    let content = read_content_id(&reader.field("content")?)?;
    let digest = read_digest(
        reader
            .field("digest")?
            .raw()
            .ok_or_else(|| SaveFormatError {
                path: "digest".to_string(),
                message: "expected a SHA-256 content digest".to_string(),
            })?,
    )?;
    Ok(UnifiedResourceKey {
        content,
        path,
        digest,
        byte_length: reader.field("byteLength")?.integer(0)?,
    })
}

/// Wire form of `UnifiedResourceKey` (the object `encodeUnifiedFrame`
/// writes for `scene.world` and every entity resource).
pub fn write_resource_key(key: &UnifiedResourceKey) -> Value {
    serde_json::json!({
        "content": key.content,
        "path": key.path,
        "digest": key.digest,
        "byteLength": key.byte_length,
    })
}

/// `matchResource` in `unified-frame-codec.ts`: the wire key must match
/// the locally resolved resource exactly.
pub fn match_resource(
    key: &UnifiedResourceKey,
    resource: &ResolvedResourceReference,
) -> Result<(), SaveFormatError> {
    if *key == resource_key(resource) {
        Ok(())
    } else {
        Err(SaveFormatError {
            path: "resource".to_string(),
            message: "Unified resource differs from locally resolved content".to_string(),
        })
    }
}

/// `UnifiedFrameDecoder` in `unified-frame-codec.ts`: the host-side
/// resolution context. Resource and model resolution stay host-bound;
/// persistence consumes only the resolved values through this trait.
pub trait UnifiedFrameDecoder {
    /// Negotiated world, if loaded (`context.world`).
    fn world(&self) -> Option<&SceneSnapshotWorld>;
    /// Resolve `key` to its local resource (`context.resource`).
    fn resource(
        &self,
        key: &UnifiedResourceKey,
    ) -> Result<ResolvedResourceReference, SaveFormatError>;
    /// Resolve `key` (and brush model index) to its decoded model
    /// (`context.model`).
    fn model(
        &self,
        key: &UnifiedResourceKey,
        brush_model: Option<i64>,
    ) -> Result<DecodedModel, SaveFormatError>;
}

/// Brush-model gate from `readEntity` in `unified-frame-codec.ts`: a
/// non-null brush model must resolve to a brush model with the same
/// index and the negotiated world geometry; anything else is rejected.
pub fn check_brush_model(
    brush_model: Option<i64>,
    model: &DecodedModel,
    world: Option<&SceneSnapshotWorld>,
) -> Result<(), SaveFormatError> {
    match brush_model {
        Some(expected) => match model {
            DecodedModel::BrushModel {
                world: geometry,
                model: index,
            } => {
                let negotiated = world.map(|w| &w.geometry);
                if *index as i64 != expected || Some(geometry) != negotiated {
                    Err(SaveFormatError {
                        path: "brushModel".to_string(),
                        message: "brush model differs from local world".to_string(),
                    })
                } else {
                    Ok(())
                }
            }
            _ => Err(SaveFormatError {
                path: "brushModel".to_string(),
                message: "brush model differs from local world".to_string(),
            }),
        },
        None => match model {
            DecodedModel::BrushModel { .. } => Err(SaveFormatError {
                path: "brushModel".to_string(),
                message: "unexpected brush model".to_string(),
            }),
            _ => Ok(()),
        },
    }
}

/// A parsed unified frame ready for host-side decoding
/// (`readUnifiedFrame` in `unified-frame-codec.ts` returns the epoch
/// before any resource resolution).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedPreparedFrame {
    pub epoch: i64,
    pub value: Value,
}

fn inflate_frame(bytes: &[u8], max_output: usize) -> Result<Vec<u8>, SaveFormatError> {
    let mut decoder = DeflateDecoder::new(bytes);
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let read = decoder.read(&mut buffer).map_err(|error| SaveFormatError {
            path: "unified-frame".to_string(),
            message: error.to_string(),
        })?;
        if read == 0 {
            break;
        }
        output.extend_from_slice(&buffer[..read]);
        if output.len() > max_output {
            return Err(SaveFormatError {
                path: "unified-frame".to_string(),
                message: "Unified frame exceeds byte limit".to_string(),
            });
        }
    }
    Ok(output)
}

/// `encodeUnifiedFrame` in `unified-frame-codec.ts`: checkpoint-encode
/// the presentation value and DEFLATE it raw. The caller supplies the
/// frame legs (components, prediction, snapshot, events, models,
/// characters, world text, player); the schema/version envelope is
/// written by the host encoder. Server model bytes and filesystem
/// provenance never enter the wire.
pub fn encode_unified_frame(value: &Value) -> Result<Vec<u8>, SaveFormatError> {
    let checkpoint = encode_checkpoint_value(value)?;
    if checkpoint.len() > UNIFIED_FRAME_MAX_VALUE {
        return Err(SaveFormatError {
            path: "unified-frame".to_string(),
            message: "Unified frame exceeds byte limit".to_string(),
        });
    }
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(1));
    encoder
        .write_all(&checkpoint)
        .map_err(|error| SaveFormatError {
            path: "unified-frame".to_string(),
            message: error.to_string(),
        })?;
    encoder.finish().map_err(|error| SaveFormatError {
        path: "unified-frame".to_string(),
        message: error.to_string(),
    })
}

/// `readUnifiedFrame` in `unified-frame-codec.ts`: parse once so an old
/// epoch can be discarded before resolving any resources.
pub fn read_unified_frame(bytes: &[u8]) -> Result<UnifiedPreparedFrame, SaveFormatError> {
    if bytes.len() > UNIFIED_FRAME_MAX_CHANNEL {
        return Err(SaveFormatError {
            path: "unified-frame".to_string(),
            message: "Unified frame exceeds channel byte limit".to_string(),
        });
    }
    let inflated = inflate_frame(bytes, UNIFIED_FRAME_MAX_VALUE)?;
    let value = decode_checkpoint_value(&inflated)?;
    let reader = SaveReader::with_path(&value, "unified-frame");
    reader
        .field("schema")?
        .literal_string(UNIFIED_FRAME_SCHEMA)?;
    reader
        .field("version")?
        .choice_i64(&UNIFIED_FRAME_VERSIONS)?;
    let epoch = reader.field("epoch")?.integer(1)?;
    Ok(UnifiedPreparedFrame { epoch, value })
}

/// `decodeUnifiedFrame` in `unified-frame-codec.ts`: channel/inflate
/// limits, schema/version/epoch validation, the negotiated-world gate
/// and the pure validation of every leg through the given decoder
/// context (entity fields, snapshot frame/actors/bodies/inventories/
/// configurations, scene time/area, lights/particles/styles, models,
/// characters, world text, player, native camera, components,
/// acknowledged input and the prediction byte extent). Resource/model
/// resolution, session identity assembly, event and prediction bodies
/// stay host-side (the identity legs live with `quake-world`'s
/// `IdentityOwner`).
pub fn decode_unified_frame(
    bytes: &[u8],
    decoder: &impl UnifiedFrameDecoder,
) -> Result<UnifiedPreparedFrame, SaveFormatError> {
    let prepared = read_unified_frame(bytes)?;
    let reader = SaveReader::with_path(&prepared.value, "unified-frame");
    let output = reader.field("output")?;
    let snapshot = output.field("snapshot")?;
    let scene = snapshot.field("scene")?;
    // World gate: resolve the negotiated world before any entity.
    let wire_world = scene.field("world")?;
    match wire_world.raw() {
        None | Some(Value::Null) => {
            if decoder.world().is_some() {
                return wire_world.fail("missing negotiated world");
            }
        }
        _ => {
            let Some(world) = decoder.world() else {
                return wire_world.fail("world is not locally loaded");
            };
            let key = read_resource_key(&wire_world)?;
            let stripped = &world.resource;
            if key.path != stripped.requested_path
                || key.digest != stripped.digest
                || key.byte_length != stripped.byte_length
            {
                return wire_world.fail("Unified resource differs from locally resolved content");
            }
        }
    }
    // Entity pure legs (`readEntity` minus resource/model
    // resolution, which stays with the decoder).
    validate_entity(&scene.field("entities")?, 0)?;
    // Snapshot value legs: actor wire shapes are validated here;
    // the `session` fields are assembled from the host context.
    let _ = read_frame(&snapshot.field("frame")?)?;
    let _ = snapshot.field("actors")?.list(|actor| {
        let _ = read_saved_actor(&actor.field("id")?)?;
        let _ = namespaced(&actor.field("owner")?)?;
        let _ = namespaced(&actor.field("definition")?)?;
        Ok(())
    })?;
    let _ = snapshot.field("bodies")?.list(|body| {
        let _ = read_saved_actor(&body.field("actor")?)?;
        let state = body.field("body")?;
        let _ = vector(&state.field("origin")?)?;
        let _ = vector(&state.field("angles")?)?;
        let _ = vector(&state.field("velocity")?)?;
        let bounds = state.field("bounds")?;
        let _ = vector(&bounds.field("min")?)?;
        let _ = vector(&bounds.field("max")?)?;
        let _ = state
            .field("ground")?
            .nullable(|ground| read_saved_actor(&ground))?;
        Ok(())
    })?;
    let _ = snapshot.field("inventories")?.list(|inventory| {
        let _ = read_saved_actor(&inventory.field("actor")?)?;
        let _ = inventory
            .field("entries")?
            .list(|entry| read_inventory_entry(&entry))?;
        Ok(())
    })?;
    let _ = snapshot.field("configurations")?.list(|configuration| {
        let _ = read_saved_actor(&configuration.field("actor")?)?;
        let _ = read_provider(&configuration.field("movement")?)?;
        let _ = read_character(&configuration.field("character")?)?;
        let _ = configuration
            .field("weapons")?
            .list(|weapon| read_provider(&weapon))?;
        let _ = read_provider(&configuration.field("inventory")?)?;
        Ok(())
    })?;
    let _ = read_time(&scene.field("time")?)?;
    let _ = scene.field("areaBits")?.nullable(|value| value.bytes())?;
    // Pure scene legs owned by persistence.
    let _ = scene.field("lights")?.list(|entry| read_light(&entry))?;
    let _ = scene
        .field("particles")?
        .list(|entry| read_particle(&entry))?;
    let _ = scene
        .field("lightStyles")?
        .list(|entry| read_style(&entry))?;
    // Presentation legs reusing the sibling value readers.
    let _ = reader.field("models")?.list(|model| read_model(&model))?;
    let _ = reader
        .field("characters")?
        .list(|character| read_character_view(&character))?;
    let _ = reader
        .field("worldText")?
        .list(|text| read_world_text(&text))?;
    let player = reader.field("player")?;
    let _ = read_saved_actor(&player.field("actor")?)?;
    let _ = read_player_view(&player.field("view")?)?;
    let _ = read_player_ui(&player.field("ui")?)?;
    // Optional native camera (`owner`/`identity`/`generation`/`view`).
    let camera = reader.field("nativeCamera")?;
    if camera.raw().is_some() {
        let _ = read_component_owner(&camera.field("owner")?)?;
        let _ = read_mod_identity(&camera.field("identity")?)?;
        let _ = camera.field("generation")?.integer(0)?;
        let _ = read_native_camera_view(&camera.field("view")?)?;
    }
    // Optional component frames.
    let components = reader.field("components")?;
    if components.raw().is_some() {
        let _ = read_component_frames(&components)?;
    }
    // Top-level envelope scalars; the prediction body decodes
    // host-side through `decode_unified_prediction`.
    let _ = reader.field("acknowledgedInput")?.integer(-1)?;
    let _ = reader.field("prediction")?.bytes()?;
    Ok(prepared)
}

fn validate_entity(reader: &SaveReader<'_>, depth: usize) -> Result<(), SaveFormatError> {
    if depth > UNIFIED_FRAME_MAX_DEPTH {
        return reader.fail("scene attachment nesting exceeds limit");
    }
    reader.list(|entity| {
        let _ = read_resource_key(&entity.field("resource")?)?;
        // Read-only legs of `readEntity`: the brush model index and
        // actor are validated as wire shapes; resource and model
        // resolution (and the brush-model gate) stay host-side.
        let _ = entity
            .field("brushModel")?
            .nullable(|value| value.integer(0))?;
        let _ = entity
            .field("actor")?
            .nullable(|value| read_saved_actor(&value))?;
        let transform = entity.field("transform")?;
        let _ = vector(&transform.field("origin")?)?;
        let _ = axis(&transform.field("axis")?)?;
        let _ = vector(&transform.field("scale")?)?;
        let _ = vector(&entity.field("previousOrigin")?)?;
        let _ = read_pose(&entity.field("pose")?)?;
        let _ = entity.field("skin")?.integer(i64::MIN)?;
        let _ = color(&entity.field("color")?)?;
        let _ = read_time(&entity.field("shaderTime")?)?;
        let flags = entity.field("flags")?;
        let _ = flags.field("kind")?.choice(&["q1", "q2", "q3"])?;
        let _ = flags.field("bits")?.integer(i64::MIN)?;
        let _ = vector(&entity.field("lightingOrigin")?)?;
        let _ = entity.field("shadowPlane")?.finite()?;
        let opacity = entity.field("opacity")?;
        if opacity.raw().is_some() {
            let _ = opacity.finite()?;
        }
        validate_entity(&entity.field("attachments")?, depth + 1)
    })?;
    Ok(())
}
