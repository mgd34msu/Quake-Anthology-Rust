// SPDX-License-Identifier: GPL-2.0-or-later
//! Source-actor checkpoints.
//! Port of `sourceActorsCheckpoint` / `readSourceActorsCheckpoint` from
//! `src/persistence/save-image.ts`.

use serde_json::Value;

use crate::save_image::{ProviderCheckpoint, SavedActorId};
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader};

/// `SourceActorCheckpoint` in `world/actors/registry.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceActorCheckpoint {
    pub provider: String,
    pub source_slot: i64,
    pub actor: SavedActorId,
}

/// `sourceActorsCheckpoint`.
pub fn source_actors_checkpoint(sources: &[SourceActorCheckpoint]) -> Result<ProviderCheckpoint, SaveFormatError> {
    let value: Value = sources
        .iter()
        .map(|source| {
            serde_json::json!({
                "provider": source.provider,
                "sourceSlot": source.source_slot,
                "actor": {"slot": source.actor.slot, "generation": source.actor.generation},
            })
        })
        .collect();
    Ok(ProviderCheckpoint {
        provider: "world:actors".to_string(),
        schema: "world:source-slots".to_string(),
        version: 1,
        bytes: encode_checkpoint_value(&value)?,
    })
}

/// `readSourceActorsCheckpoint`.
pub fn read_source_actors_checkpoint(
    checkpoint: &ProviderCheckpoint,
) -> Result<Vec<SourceActorCheckpoint>, SaveFormatError> {
    if checkpoint.provider != "world:actors"
        || checkpoint.schema != "world:source-slots"
        || checkpoint.version != 1
    {
        return Err(SaveFormatError {
            path: "source-slots".to_string(),
            message: "unsupported source actor checkpoint".to_string(),
        });
    }
    let value = decode_checkpoint_value(&checkpoint.bytes)?;
    let reader = SaveReader::with_path(&value, "source-slots");
    reader.list(|entry| {
        Ok(SourceActorCheckpoint {
            provider: namespaced(&entry.field("provider")?)?,
            source_slot: entry.field("sourceSlot")?.integer(0)?,
            actor: crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let sources = vec![SourceActorCheckpoint {
            provider: "world:actors".to_string(),
            source_slot: 3,
            actor: SavedActorId { slot: 1, generation: 2 },
        }];
        let checkpoint = source_actors_checkpoint(&sources).unwrap();
        assert_eq!(checkpoint.provider, "world:actors");
        assert_eq!(read_source_actors_checkpoint(&checkpoint).unwrap(), sources);
        let mut bad = checkpoint.clone();
        bad.version = 2;
        assert!(read_source_actors_checkpoint(&bad).is_err());
    }
}
