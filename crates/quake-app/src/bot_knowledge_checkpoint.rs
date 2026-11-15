// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot knowledge checkpoint persistence.
//! Port of `src/app/bootstrap/simulation/bot-knowledge-checkpoint.ts`:
//! actor-handle checkpoints and restored weapon-handle remapping.

use quake_contracts::identity::ActorId;
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{SaveFormatError, SaveReader};
use serde_json::{json, Value};

/// Bot knowledge source family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotKnowledgeSource {
    Q1,
    Q2,
    Q3,
}

impl BotKnowledgeSource {
    pub fn name(self) -> &'static str {
        match self {
            BotKnowledgeSource::Q1 => "q1",
            BotKnowledgeSource::Q2 => "q2",
            BotKnowledgeSource::Q3 => "q3",
        }
    }
}

/// One saved actor handle mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct BotKnowledgeHandle {
    pub handle: i64,
    pub actor: SavedActorId,
}

/// `BotKnowledgeCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotKnowledgeCheckpoint {
    pub version: i64,
    pub source: BotKnowledgeSource,
    pub actors: Vec<BotKnowledgeHandle>,
}

/// `botKnowledgePersistence`: map operations remain with the caller.
pub struct BotKnowledgePersistence {
    source: BotKnowledgeSource,
    actors: Vec<(i64, ActorId)>,
}

impl BotKnowledgePersistence {
    pub fn new(source: BotKnowledgeSource, actors: Vec<(i64, ActorId)>) -> Self {
        BotKnowledgePersistence { source, actors }
    }

    pub fn checkpoint(&self) -> BotKnowledgeCheckpoint {
        BotKnowledgeCheckpoint {
            version: 1,
            source: self.source,
            actors: self
                .actors
                .iter()
                .map(|(handle, actor)| BotKnowledgeHandle {
                    handle: *handle,
                    actor: quake_persistence::save_image::saved_actor_id(
                        actor.slot() as i64,
                        actor.generation() as i64,
                    ),
                })
                .collect(),
        }
    }

    pub fn checkpoint_value(&self) -> Value {
        let checkpoint = self.checkpoint();
        json!({
            "version": checkpoint.version,
            "source": checkpoint.source.name(),
            "actors": checkpoint.actors.iter().map(|entry| json!({
                "handle": entry.handle,
                "actor": {"slot": entry.actor.slot, "generation": entry.actor.generation},
            })).collect::<Vec<_>>(),
        })
    }

    pub fn restore_checkpoint(
        &mut self,
        value: &Value,
        actor: &dyn Fn(&SavedActorId) -> ActorId,
        weapon_handle: &dyn Fn(i64) -> i64,
    ) -> Result<(), SaveFormatError> {
        let reader = SaveReader::with_path(value, "botKnowledge");
        reader.field("version")?.literal_i64(1)?;
        reader.field("source")?.literal_string(self.source.name())?;
        let entries = reader.field("actors")?.list(|entry| {
            Ok(BotKnowledgeHandle {
                handle: entry.field("handle")?.integer(0)?,
                actor: quake_persistence::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            })
        })?;
        let mut seen = Vec::new();
        let mut restored = Vec::new();
        for entry in entries {
            let handle = weapon_handle(entry.handle);
            if seen.contains(&entry.handle)
                || !(handle.abs() <= 9_007_199_254_740_991)
                || handle < 0
                || restored.iter().any(|(existing, _)| *existing == handle)
            {
                return reader.field("actors")?.fail("invalid or duplicate weapon handle mapping");
            }
            seen.push(entry.handle);
            restored.push((handle, actor(&entry.actor)));
        }
        self.actors = restored;
        Ok(())
    }
}

/// `botKnowledgePersistence` factory.
pub fn bot_knowledge_persistence(
    source: BotKnowledgeSource,
    actors: Vec<(i64, ActorId)>,
) -> BotKnowledgePersistence {
    BotKnowledgePersistence::new(source, actors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn checkpoint_orders_and_restores_handles() {
        let owner = create_identity_owner("bot-knowledge");
        let five = owner.actor(5, 1);
        let two = owner.actor(2, 0);
        let mut persistence = bot_knowledge_persistence(
            BotKnowledgeSource::Q3,
            vec![(5, five.clone()), (2, two.clone())],
        );
        let checkpoint = persistence.checkpoint_value();
        assert_eq!(checkpoint["version"], json!(1));
        assert_eq!(checkpoint["source"], json!("q3"));
        assert_eq!(
            checkpoint["actors"],
            json!([
                {"handle": 5, "actor": {"slot": 5, "generation": 1}},
                {"handle": 2, "actor": {"slot": 2, "generation": 0}},
            ])
        );

        let saved = json!({
            "version": 1,
            "source": "q3",
            "actors": [
                {"handle": 10, "actor": {"slot": 5, "generation": 1}},
                {"handle": 20, "actor": {"slot": 2, "generation": 0}},
            ],
        });
        persistence
            .restore_checkpoint(
                &saved,
                &|saved| if saved.slot == 5 { five.clone() } else { two.clone() },
                &|handle| handle / 10,
            )
            .unwrap();
        assert_eq!(persistence.checkpoint().actors.len(), 2);
        assert_eq!(persistence.checkpoint().actors[0].actor, SavedActorId { slot: 5, generation: 1 });
        assert_eq!(persistence.checkpoint().actors[1].actor, SavedActorId { slot: 2, generation: 0 });
    }

    #[test]
    fn restore_rejects_duplicate_saved_handle() {
        let owner = create_identity_owner("bot-knowledge-duplicate");
        let actor = owner.actor(1, 0);
        let mut persistence = bot_knowledge_persistence(BotKnowledgeSource::Q1, Vec::new());
        let value = json!({
            "version": 1,
            "source": "q1",
            "actors": [
                {"handle": 1, "actor": {"slot": 1, "generation": 0}},
                {"handle": 1, "actor": {"slot": 1, "generation": 0}},
            ],
        });
        let error = persistence
            .restore_checkpoint(&value, &|_| actor.clone(), &|handle| handle)
            .unwrap_err();
        assert!(error.message.contains("invalid or duplicate weapon handle mapping"));
    }
}
