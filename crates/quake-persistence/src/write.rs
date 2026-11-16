// SPDX-License-Identifier: GPL-2.0-or-later
//! QTSAVE5 write path.
//! Port of the `saveImage` writer in `src/persistence/save-image.ts`
//! (`encodeSaveImage`). The envelope is rebuilt from `SaveImage`;
//! provider bodies ride in `raw`.

use serde_json::{json, Value};

use crate::save_image::{
    ActorLifetime, ActorSlotCheckpoint, ProviderCheckpoint, SaveImage, SavedActorId,
};
use crate::save_value::encode_checkpoint_value;

pub fn write_save_image(image: &SaveImage) -> Vec<u8> {
    let envelope = json!({
        "schemaVersion": 4,
        "recipe": {
            "content": image.raw.get("recipe").and_then(|v| v.get("content")).cloned().unwrap_or(Value::Null),
            "recipe": image.raw.get("recipe").and_then(|v| v.get("recipe")).cloned().unwrap_or(Value::Null),
        },
        "frame": image.raw.get("frame").cloned().unwrap_or(json!({"index": 0})),
        "nextEventSequence": image.next_event_sequence,
        "actors": image.actors.iter().map(|slot| {
            let lifetime = match &slot.lifetime {
                ActorLifetime::Active { owner, definition } => json!({
                    "kind": "active",
                    "owner": owner,
                    "definition": definition,
                }),
                ActorLifetime::Free { freed_at } => json!({
                    "kind": "free",
                    "freedAt": freed_at,
                }),
            };
            json!({"actor": {"slot": slot.actor.slot, "generation": slot.actor.generation}, "lifetime": lifetime})
        }).collect::<Vec<_>>(),
        "bodies": image.raw.get("bodies").cloned().unwrap_or(json!([])),
        "combat": image.raw.get("combat").cloned().unwrap_or(json!([])),
        "inventories": image.raw.get("inventories").cloned().unwrap_or(json!([])),
        "thinks": image.raw.get("thinks").cloned().unwrap_or(json!([])),
        "providers": image.providers.iter().map(|p| json!({
            "provider": p.provider,
            "schema": p.schema,
            "version": p.version,
            "bytes": format!("bytes:{}", base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &p.bytes,
            )),
        })).collect::<Vec<_>>(),
        "consumption": image.raw.get("consumption").cloned().unwrap_or(json!([])),
        "legacyArmorLayout": if image.legacy_armor_layout { Some(true) } else { None },
    });
    let bytes = encode_checkpoint_value(&envelope).expect("envelope is JSON-encodable");
    let mut out = Vec::new();
    out.extend_from_slice(b"QTSAVE5\n");
    // Header carries map + content id; the envelope follows.
    let header = serde_json::to_vec(&json!({
        "map": image.raw.get("recipe").and_then(|v| v.get("map")).and_then(|v| v.as_str()).unwrap_or(""),
        "content": image.raw.get("recipe").and_then(|v| v.get("content")).and_then(|v| v.as_str()).unwrap_or(""),
    }))
    .unwrap();
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&bytes);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_image::parse_save_image;
    use serde_json::json;

    #[test]
    fn writes_and_parses_back() {
        let source = json!({
            "schemaVersion": 4,
            "nextEventSequence": 3,
            "actors": [],
            "providers": [],
        });
        let image = parse_save_image(&source).unwrap();
        let bytes = write_save_image(&image);
        assert!(bytes.starts_with(b"QTSAVE5\n"));
        let decoded = crate::container::decode(&bytes).unwrap();
        assert!(!decoded.payload.is_empty());
    }
}
