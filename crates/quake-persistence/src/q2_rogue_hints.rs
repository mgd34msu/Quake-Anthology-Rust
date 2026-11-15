// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 Rogue hints checkpoint reader.
//! Port of `decodeQ2RogueHintsCheckpoint` from
//! `src/content/q2/missionpacks/monsters/hints.ts`.

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_value::{SaveFormatError, SaveReader};

/// Max hint chains (`MAX_HINT_CHAINS`).
pub const MAX_HINT_CHAINS: usize = 100;

/// `Q2RogueHintsCheckpoint` in `src/content/q2/missionpacks/monsters/hints.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RogueHintsCheckpoint {
    pub version: i64,
    pub present: bool,
    pub starts: Vec<SavedActorId>,
    pub nodes: Vec<RogueHintNode>,
    pub monsters: Vec<RogueHintMonster>,
}

/// Checkpoint hint node.
#[derive(Clone, Debug, PartialEq)]
pub struct RogueHintNode {
    pub actor: SavedActorId,
    pub chain: i64,
    pub next: Option<SavedActorId>,
}

/// Checkpoint hint monster.
#[derive(Clone, Debug, PartialEq)]
pub struct RogueHintMonster {
    pub actor: SavedActorId,
    pub goal: Option<SavedActorId>,
    pub last_time: f64,
}

/// `decodeQ2RogueHintsCheckpoint` in `src/content/q2/missionpacks/monsters/hints.ts`.
pub fn decode_q2_rogue_hints_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2RogueHintsCheckpoint, SaveFormatError> {
    let checkpoint = Q2RogueHintsCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        present: reader.field("present")?.boolean()?,
        starts: reader.field("starts")?.list(|entry| read_saved_actor(&entry))?,
        nodes: reader.field("nodes")?.list(|node| {
            Ok(RogueHintNode {
                actor: read_saved_actor(&node.field("actor")?)?,
                chain: node.field("chain")?.integer(-1)?,
                next: node.field("next")?.nullable(|entry| read_saved_actor(&entry))?,
            })
        })?,
        monsters: reader.field("monsters")?.list(|monster| {
            Ok(RogueHintMonster {
                actor: read_saved_actor(&monster.field("actor")?)?,
                goal: monster.field("goal")?.nullable(|entry| read_saved_actor(&entry))?,
                last_time: monster.field("lastTime")?.finite()?,
            })
        })?,
    };
    if checkpoint.starts.len() > MAX_HINT_CHAINS
        || checkpoint.nodes.iter().any(|node| node.chain >= checkpoint.starts.len() as i64)
    {
        return reader.fail("invalid hint chain index");
    }
    Ok(checkpoint)
}

#[cfg(test)]
mod q2_rogue_hints_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_valid() {
        let value = json!({
            "version": 1,
            "present": true,
            "starts": [{"slot": 1, "generation": 0}],
            "nodes": [{
                "actor": {"slot": 1, "generation": 0},
                "chain": 0,
                "next": null
            }],
            "monsters": []
        });
        let checkpoint = decode_q2_rogue_hints_checkpoint(&SaveReader::new(&value)).unwrap();
        assert!(checkpoint.present);
        assert_eq!(checkpoint.nodes.len(), 1);
    }

    #[test]
    fn rejects_chain_beyond_starts() {
        let value = json!({
            "version": 1,
            "present": true,
            "starts": [],
            "nodes": [{
                "actor": {"slot": 1, "generation": 0},
                "chain": 0,
                "next": null
            }],
            "monsters": []
        });
        assert!(decode_q2_rogue_hints_checkpoint(&SaveReader::new(&value)).is_err());
    }
}
