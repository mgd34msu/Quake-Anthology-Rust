// SPDX-License-Identifier: GPL-2.0-or-later
//! Save round-trip suites.
//! Port of `src/persistence/` round-trip checkpoints (subset).
//!
//! These helpers encode one envelope and decode it back through the
//! container + checkpoint value paths, proving byte stability.

use crate::container::{decode as decode_container, encode as encode_container, SaveHeader};
use crate::save_image::SaveImage;
use crate::save_image::{parse_save_image, save_image_to_json};
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value};

/// Encodes a SaveImage through the full write path and parses it back.
pub fn round_trip_image(
    image: &SaveImage,
) -> Result<SaveImage, crate::save_value::SaveFormatError> {
    let envelope = save_image_to_json(image);
    let bytes = encode_checkpoint_value(&envelope)?;
    let decoded_value = decode_checkpoint_value(&bytes)?;
    parse_save_image(&decoded_value)
}

/// Saves a header + payload through QTSAVE5 and restores it.
pub fn round_trip_container(header: &SaveHeader, payload: &[u8]) -> Result<Vec<u8>, String> {
    let encoded = encode_container(header, payload);
    let decoded = decode_container(&encoded)?;
    Ok(decoded.payload)
}

/// Actors + thinks through the full envelope path (parse → json → parse).
pub fn round_trip_actors_thinks(
    actors: &[serde_json::Value],
    thinks: &[serde_json::Value],
) -> Result<crate::save_image::SaveImage, crate::save_value::SaveFormatError> {
    let source = serde_json::json!({
        "schemaVersion": 4,
        "nextEventSequence": 7,
        "actors": actors,
        "providers": [],
        "thinks": thinks,
    });
    let image = parse_save_image(&source)?;
    let envelope = save_image_to_json(&image);
    let bytes = encode_checkpoint_value(&envelope)?;
    let decoded = decode_checkpoint_value(&bytes)?;
    parse_save_image(&decoded)
}

/// Providers through the full envelope path (parse → json → parse).
pub fn round_trip_providers(
    providers: &[serde_json::Value],
) -> Result<crate::save_image::SaveImage, crate::save_value::SaveFormatError> {
    let source = serde_json::json!({
        "schemaVersion": 4,
        "nextEventSequence": 1,
        "actors": [],
        "providers": providers,
    });
    let image = parse_save_image(&source)?;
    let envelope = save_image_to_json(&image);
    let bytes = encode_checkpoint_value(&envelope)?;
    let decoded = decode_checkpoint_value(&bytes)?;
    parse_save_image(&decoded)
}

/// Body checkpoint: encode → checkpoint bytes → decode.
pub fn round_trip_body(
    checkpoint: &crate::save_image::BodyCheckpoint,
) -> Result<crate::save_image::BodyCheckpoint, crate::save_value::SaveFormatError> {
    let value = crate::codec::encode_body(checkpoint);
    let bytes = encode_checkpoint_value(&value)?;
    let decoded_value = decode_checkpoint_value(&bytes)?;
    crate::codec::decode_body(&decoded_value)
}

/// Combat checkpoint: encode → checkpoint bytes → decode.
pub fn round_trip_combat(
    checkpoint: &crate::save_image::CombatCheckpoint,
    health: f32,
    mass: f32,
) -> Result<crate::save_image::CombatCheckpoint, crate::save_value::SaveFormatError> {
    let value = crate::codec::encode_combat(checkpoint, health, mass);
    let bytes = encode_checkpoint_value(&value)?;
    let decoded_value = decode_checkpoint_value(&bytes)?;
    crate::codec::decode_combat(&decoded_value)
}

/// Inventory checkpoint: encode → checkpoint bytes → decode.
pub fn round_trip_inventory(
    checkpoint: &crate::save_image::InventoryCheckpoint,
    entries: &[(String, f64, f64)],
) -> Result<
    (
        crate::save_image::InventoryCheckpoint,
        Vec<(String, f64, f64)>,
    ),
    crate::save_value::SaveFormatError,
> {
    let value = crate::codec::encode_inventory(checkpoint, entries);
    let bytes = encode_checkpoint_value(&value)?;
    let decoded_value = decode_checkpoint_value(&bytes)?;
    crate::codec::decode_inventory(&decoded_value)
}
