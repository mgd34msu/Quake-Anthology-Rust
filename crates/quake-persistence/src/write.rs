// SPDX-License-Identifier: GPL-2.0-or-later
//! QTSAVE5 write path.
//! Port of the `saveImage` writer in `src/persistence/save-image.ts`
//! (`encodeSaveImage`). The envelope is rebuilt from `SaveImage`;
//! provider bodies ride in `raw`.

use serde_json::{json, Value};

use crate::save_image::{ActorLifetime, SaveImage};
use crate::save_value::encode_checkpoint_value;

pub fn write_save_image(image: &SaveImage) -> Vec<u8> {
    let fallback = crate::save_image::save_image_to_json(image);
    let recipe = image
        .raw
        .get("recipe")
        .cloned()
        .unwrap_or_else(|| json!({"content": Value::Null, "recipe": Value::Null}));
    let mut envelope = json!({
        "schemaVersion": 4,
        "recipe": recipe,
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
            json!({"slot": slot.actor.slot, "generation": slot.actor.generation, "lifetime": lifetime})
        }).collect::<Vec<_>>(),
        "bodies": image.raw.get("bodies").cloned().unwrap_or_else(|| fallback["bodies"].clone()),
        "combat": image.raw.get("combat").cloned().unwrap_or_else(|| fallback["combat"].clone()),
        "inventories": image.raw.get("inventories").cloned().unwrap_or_else(|| fallback["inventories"].clone()),
        "thinks": image.raw.get("thinks").cloned().unwrap_or_else(|| fallback["thinks"].clone()),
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
    if let Some(mods) = image.raw.get("mods") {
        envelope["mods"] = mods.clone();
    }
    let bytes = encode_checkpoint_value(&envelope).expect("envelope is JSON-encodable");
    let mut out = Vec::new();
    out.extend_from_slice(b"QTSAVE5\n");
    // Header carries map + content id; the envelope follows.
    let map = image
        .raw
        .pointer("/recipe/map/geometry/requestedPath")
        .and_then(|v| v.as_str())
        .or_else(|| {
            image
                .raw
                .get("recipe")
                .and_then(|v| v.get("map"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("");
    let content = image
        .raw
        .pointer("/recipe/map/entities/content")
        .and_then(|v| v.as_str())
        .or_else(|| {
            image
                .raw
                .get("recipe")
                .and_then(|v| v.get("content"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("");
    let header = serde_json::to_vec(&json!({
        "map": map,
        "content": content,
    }))
    .unwrap();
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&bytes);
    out
}
