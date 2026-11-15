// SPDX-License-Identifier: GPL-2.0-or-later
//! Equipment runtime checkpoints.
//! Port of `readHandGrenadeRuntimeCheckpoint` from
//! `src/app/bootstrap/simulation/equipment-checkpoint.ts`.

use crate::q1_foundation::read_saved_actor;
use crate::q2_foundation::read_q2_foundation_checkpoint;
use crate::q2_hand_grenades::read_hand_grenades_checkpoint;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_random;
use crate::save_value::{SaveFormatError, SaveReader};

/// Hand grenade control entry.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeControl {
    pub actor: SavedActorId,
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
}

/// `HandGrenadeRuntimeCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeRuntimeCheckpoint {
    pub version: i64,
    pub controller: crate::q2_hand_grenades::HandGrenadesCheckpoint,
    pub controls: Vec<HandGrenadeControl>,
    pub entities: crate::q2_foundation::Q2FoundationCheckpoint,
    pub random: String,
}

/// `readHandGrenadeRuntimeCheckpoint`.
pub fn read_hand_grenade_runtime_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<HandGrenadeRuntimeCheckpoint, SaveFormatError> {
    let source = reader.field("source")?;
    let random_reader = source.field("random")?;
    let random_kind = random_reader.field("kind")?.string()?;
    let _random = read_random(&random_reader)?;
    if random_kind != "glibc-random" && random_kind != "q2-rerelease-mt19937" {
        return random_reader.field("kind")?.fail("expected glibc-random or q2-rerelease-mt19937");
    }
    Ok(HandGrenadeRuntimeCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        controller: read_hand_grenades_checkpoint(&reader.field("controller")?)?,
        controls: reader.field("controls")?.list(|entry| {
            Ok(HandGrenadeControl {
                actor: read_saved_actor(&entry.field("actor")?)?,
                held: entry.field("held")?.boolean()?,
                pressed: entry.field("pressed")?.boolean()?,
                released: entry.field("released")?.boolean()?,
            })
        })?,
        entities: read_q2_foundation_checkpoint(&source.field("entities")?)?,
        random: random_kind,
    })
}

#[cfg(test)]
mod equipment_checkpoint_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hand_grenade_runtime_rejects_other_random() {
        let value = json!({
            "version": 1,
            "controller": {"version": 1, "edition": "classic", "actors": []},
            "controls": [],
            "source": {
                "entities": {
                    "version": 1,
                    "nextSourceSlot": 0,
                    "sequence": 0,
                    "freedSlots": [],
                    "counters": {"totalSecrets": 0.0, "foundSecrets": 0.0, "totalGoals": 0.0, "foundGoals": 0.0, "totalMonsters": 0.0, "killedMonsters": 0.0, "serverFlags": 0.0},
                    "entities": []
                },
                "random": {"kind": "q3-lcg", "seed": 1, "draws": 0}
            }
        });
        assert!(read_hand_grenade_runtime_checkpoint(&SaveReader::new(&value)).is_err());
    }
}
