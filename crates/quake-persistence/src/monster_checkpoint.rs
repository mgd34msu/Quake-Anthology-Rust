// SPDX-License-Identifier: GPL-2.0-or-later
//! Foreign world checkpoints.
//! Port of `readForeignQ2WorldCheckpoint` / `readForeignQ1WorldCheckpoint`
//! from `src/app/bootstrap/simulation/monster-checkpoint.ts`.

use crate::q1_foundation::read_saved_actor;
use crate::q1_foundation::read_q1_foundation_checkpoint;
use crate::q2_base_entities::read_q2_base_entities_checkpoint;
use crate::q2_foundation::read_q2_foundation_checkpoint;
use crate::q2_items::read_q2_items_checkpoint;
use crate::q2_missionpacks::read_q2_mission_pack_monsters_checkpoint;
use crate::q2_monsters::read_q2_monsters_checkpoint;
use crate::q2_movers::read_q2_movers_checkpoint;
use crate::recipe::{read_provider, ProviderReference};
use crate::save_image::SavedActorId;
use quake_contracts::numeric::RandomState;
use quake_contracts::time::FrameContext;

use crate::save_profiles::{read_frame, read_random, read_vector};
use crate::save_value::{SaveFormatError, SaveReader};

/// Foreign Q2 world checkpoint.
#[derive(Clone, Debug)]
pub struct ForeignQ2WorldCheckpoint {
    pub version: i64,
    pub reference: crate::recipe::ProviderReference,
    pub edition: String,
    pub program: String,
    pub frame: FrameContext,
    pub random_kind: String,
    pub entities: crate::q2_foundation::Q2FoundationCheckpoint,
    pub monsters: crate::q2_monsters::Q2MonstersCheckpoint,
    pub blaster_causes: Vec<(SavedActorId, i64)>,
    pub movers: crate::q2_movers::Q2MoversCheckpoint,
    pub items: crate::q2_items::Q2ItemsCheckpoint,
    pub base_entities: crate::q2_base_entities::Q2BaseEntitiesCheckpoint,
    pub packs: Vec<(String, crate::q2_missionpacks::Q2MissionPackMonsters, i64)>,
}

/// Foreign Q1 world checkpoint.
#[derive(Clone, Debug)]
pub struct ForeignQ1WorldCheckpoint {
    pub version: i64,
    pub reference: crate::recipe::ProviderReference,
    pub edition: String,
    pub program: String,
    pub frame: FrameContext,
    pub random_kind: String,
    pub entities: crate::q1_foundation::Q1FoundationCheckpoint,
    pub adjunct: Option<(i64, i64, Vec<(String, String)>)>,
}

fn read_random_kind(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let random_reader = reader.field("random")?;
    let kind = random_reader.field("kind")?.string()?;
    read_random(&random_reader)?;
    if kind != "glibc-random" && kind != "q2-rerelease-mt19937" {
        return random_reader.field("kind")?.fail("Unsupported foreign world random stream");
    }
    Ok(kind)
}

/// `readForeignQ2WorldCheckpoint`.
pub fn read_foreign_q2_world_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<ForeignQ2WorldCheckpoint, SaveFormatError> {
    let random_kind = read_random_kind(reader)?;
    Ok(ForeignQ2WorldCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        reference: read_provider(&reader.field("reference")?)?,
        edition: reader.field("edition")?.choice(&["classic", "rerelease"])?,
        program: reader.field("program")?.choice(&["baseq2", "xatrix", "rogue", "mg2"])?,
        frame: read_frame(&reader.field("frame")?)?,
        random_kind,
        entities: read_q2_foundation_checkpoint(&reader.field("entities")?)?,
        monsters: read_q2_monsters_checkpoint(&reader.field("monsters")?)?,
        blaster_causes: reader.field("ballistics")?.field("blasterCauses")?.list(|cause| {
            Ok((read_saved_actor(&cause.field("actor")?)?, cause.field("meansOfDeath")?.integer(i64::MIN)?))
        })?,
        movers: read_q2_movers_checkpoint(&reader.field("movers")?)?,
        items: read_q2_items_checkpoint(reader.field("items")?.raw().ok_or_else(|| SaveFormatError {
            path: "items".to_string(),
            message: "expected items checkpoint".to_string(),
        })?)?,
        base_entities: read_q2_base_entities_checkpoint(&reader.field("baseEntities")?)?,
        packs: reader.field("packs")?.list(|pack| {
            Ok((
                pack.field("pack")?.choice(&["xatrix", "rogue"])?,
                read_q2_mission_pack_monsters_checkpoint(&pack.field("monsters")?)?,
                pack.field("steamId")?.integer(i64::MIN)?,
            ))
        })?,
    })
}

/// `readForeignQ1WorldCheckpoint`.
pub fn read_foreign_q1_world_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<ForeignQ1WorldCheckpoint, SaveFormatError> {
    let random_kind = read_random_kind(reader)?;
    let adjunct = match reader.field("adjunct")?.raw() {
        None => None,
        Some(_) => {
            let adjunct = reader.field("adjunct")?;
            Some((
                adjunct.field("flags")?.integer(i64::MIN)?,
                adjunct.field("skill")?.choice_i64(&[0, 1, 2, 3])?,
                adjunct.field("cvars")?.list(|entry| {
                    Ok((entry.field("name")?.string()?, entry.field("value")?.string()?))
                })?,
            ))
        }
    };
    Ok(ForeignQ1WorldCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        reference: read_provider(&reader.field("reference")?)?,
        edition: reader.field("edition")?.choice(&["classic", "rerelease"])?,
        program: reader
            .field("program")?
            .choice(&["id1", "hipnotic", "rogue", "dopa", "mg1", "mg3", "ctf"])?,
        frame: read_frame(&reader.field("frame")?)?,
        random_kind,
        entities: read_q1_foundation_checkpoint(&reader.field("entities")?)?,
        adjunct,
    })
}

/// Saved authored-monster placement.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedAuthoredMonsterPlacement {
    Ready,
    Teleport { origin: (f64, f64, f64) },
    Waiting {
        barriers: Vec<(SavedActorId, (f64, f64, f64))>,
        activator: Option<SavedActorId>,
    },
}

/// Saved authored-monster activation.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedAuthoredMonsterActivation {
    Active,
    Dormant,
    Scheduled {
        at: f64,
        activator: Option<SavedActorId>,
    },
}

/// Saved authored monster.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedAuthoredMonster {
    pub actor: SavedActorId,
    pub definition_source: ProviderReference,
    pub definition_classname: String,
    pub classname: String,
    pub source_ordinal: i64,
    pub spawnflags: i64,
    pub targetname: String,
    pub target: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
    pub death_target: String,
    pub drop_item: String,
    pub route: String,
    pub route_goal: Option<SavedActorId>,
    pub route_resolved: bool,
    pub counted_death: bool,
    pub combat_target: String,
    pub combat_goal: Option<SavedActorId>,
    pub stand_ground: bool,
    pub placement: SavedAuthoredMonsterPlacement,
    pub activation: SavedAuthoredMonsterActivation,
}

/// Q2 ballistics in a monster source checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterBallistics {
    pub blaster_causes: Vec<(SavedActorId, i64)>,
}

/// One selected-monster source.
#[derive(Clone, Debug)]
pub enum SelectedMonsterSource {
    Q1 {
        reference: ProviderReference,
        frame: FrameContext,
        random: RandomState,
        entities: crate::q1_foundation::Q1FoundationCheckpoint,
    },
    Q2 {
        reference: ProviderReference,
        frame: FrameContext,
        random: RandomState,
        entities: crate::q2_foundation::Q2FoundationCheckpoint,
        monsters: crate::q2_monsters::Q2MonstersCheckpoint,
        movers: Option<crate::q2_movers::Q2MoversCheckpoint>,
        packs: Vec<(String, crate::q2_missionpacks::Q2MissionPackMonsters)>,
        ballistics: MonsterBallistics,
    },
}

/// Selected-monsters checkpoint.
#[derive(Clone, Debug)]
pub struct SelectedMonstersCheckpoint {
    pub version: i64,
    pub authored: Vec<SavedAuthoredMonster>,
    pub sources: Vec<SelectedMonsterSource>,
}

/// `readSelectedMonstersCheckpoint`.
pub fn read_selected_monsters_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<SelectedMonstersCheckpoint, SaveFormatError> {
    let version = reader.field("version")?.literal_i64(2)?;

    fn monster_random(reader: &SaveReader<'_>) -> Result<RandomState, SaveFormatError> {
        let kind = reader.field("kind")?.string()?;
        let random = read_random(reader)?;
        if kind != "glibc-random" && kind != "q2-rerelease-mt19937" {
            return reader
                .field("kind")?
                .fail("Unsupported selected monster random stream");
        }
        Ok(random)
    }

    let authored = reader.field("authored")?.list(|value| {
        let activation = value.field("activation")?;
        let activation_kind = activation.field("kind")?.choice(&["active", "dormant", "scheduled"])?;
        let placement = value.field("placement")?;
        let placement_kind = if placement.raw().is_none() {
            "ready".to_string()
        } else {
            placement.field("kind")?.choice(&["ready", "waiting", "teleport"])?
        };
        Ok(SavedAuthoredMonster {
            actor: read_saved_actor(&value.field("actor")?)?,
            definition_source: read_provider(&value.field("definition")?.field("source")?)?,
            definition_classname: value.field("definition")?.field("classname")?.string()?,
            classname: value.field("classname")?.string()?,
            source_ordinal: value.field("sourceOrdinal")?.integer(0)?,
            spawnflags: value.field("spawnflags")?.integer(i64::MIN)?,
            targetname: value.field("targetname")?.string()?,
            target: value.field("target")?.string()?,
            killtarget: value.field("killtarget")?.string()?,
            message: value.field("message")?.string()?,
            delay: value.field("delay")?.finite()?,
            death_target: value.field("deathTarget")?.string()?,
            drop_item: value.field("dropItem")?.string()?,
            route: value.field("route")?.string()?,
            route_goal: value
                .field("routeGoal")?
                .nullable(|actor| read_saved_actor(&actor))?,
            route_resolved: value.field("routeResolved")?.boolean()?,
            counted_death: value.field("countedDeath")?.boolean()?,
            combat_target: value.field("combatTarget")?.string()?,
            combat_goal: value
                .field("combatGoal")?
                .nullable(|actor| read_saved_actor(&actor))?,
            stand_ground: value.field("standGround")?.boolean()?,
            placement: match placement_kind.as_str() {
                "waiting" => SavedAuthoredMonsterPlacement::Waiting {
                    barriers: placement.field("barriers")?.list(|barrier| {
                        Ok((
                            read_saved_actor(&barrier.field("actor")?)?,
                            read_vector(&barrier.field("origin")?)?,
                        ))
                    })?,
                    activator: placement
                        .field("activator")?
                        .nullable(|actor| read_saved_actor(&actor))?,
                },
                "teleport" => SavedAuthoredMonsterPlacement::Teleport {
                    origin: read_vector(&placement.field("origin")?)?,
                },
                _ => SavedAuthoredMonsterPlacement::Ready,
            },
            activation: match activation_kind.as_str() {
                "scheduled" => SavedAuthoredMonsterActivation::Scheduled {
                    at: activation.field("at")?.finite()?,
                    activator: activation
                        .field("activator")?
                        .nullable(|actor| read_saved_actor(&actor))?,
                },
                "dormant" => SavedAuthoredMonsterActivation::Dormant,
                _ => SavedAuthoredMonsterActivation::Active,
            },
        })
    })?;
    let sources = reader.field("sources")?.list(|value| {
        let reference = read_provider(&value.field("reference")?)?;
        let frame = read_frame(&value.field("frame")?)?;
        let random = monster_random(&value.field("random")?)?;
        let kind = value.field("kind")?.choice(&["q1", "q2"])?;
        match kind.as_str() {
            "q1" => Ok(SelectedMonsterSource::Q1 {
                reference,
                frame,
                random,
                entities: read_q1_foundation_checkpoint(&value.field("entities")?)?,
            }),
            _ => Ok(SelectedMonsterSource::Q2 {
                reference,
                frame,
                random,
                entities: read_q2_foundation_checkpoint(&value.field("entities")?)?,
                monsters: read_q2_monsters_checkpoint(&value.field("monsters")?)?,
                movers: if value.field("movers")?.raw().is_none() {
                    None
                } else {
                    Some(read_q2_movers_checkpoint(&value.field("movers")?)?)
                },
                packs: if value.field("packs")?.raw().is_none() {
                    Vec::new()
                } else {
                    value.field("packs")?.list(|pack| {
                        Ok((
                            pack.field("pack")?.choice(&["xatrix", "rogue"])?,
                            read_q2_mission_pack_monsters_checkpoint(&pack.field("state")?)?,
                        ))
                    })?
                },
                ballistics: MonsterBallistics {
                    blaster_causes: value
                        .field("ballistics")?
                        .field("blasterCauses")?
                        .list(|cause| {
                            Ok((
                                read_saved_actor(&cause.field("actor")?)?,
                                cause.field("meansOfDeath")?.integer(i64::MIN)?,
                            ))
                        })?,
                },
            }),
        }
    })?;
    Ok(SelectedMonstersCheckpoint {
        version,
        authored,
        sources,
    })
}

#[cfg(test)]
mod monster_checkpoint_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selected_monsters_checkpoint() {
        let value = json!({
            "version": 2,
            "authored": [{
                "actor": {"slot": 1, "generation": 0},
                "definition": {"source": {"provider": "q1:monsters", "content": "q1:monsters:1:id1"}, "classname": "monster_ogre"},
                "classname": "monster_ogre",
                "sourceOrdinal": 3,
                "spawnflags": 0,
                "targetname": "", "target": "", "killtarget": "", "message": "",
                "delay": 0.0, "deathTarget": "", "dropItem": "", "route": "",
                "routeGoal": null, "routeResolved": true, "countedDeath": true,
                "combatTarget": "", "combatGoal": null, "standGround": true,
                "placement": {"kind": "ready"},
                "activation": {"kind": "active"},
            }],
            "sources": [],
        });
        let checkpoint = read_selected_monsters_checkpoint(&SaveReader::new(&value)).unwrap();
        assert_eq!(checkpoint.authored.len(), 1);
        assert_eq!(checkpoint.authored[0].classname, "monster_ogre");
        assert!(checkpoint.sources.is_empty());
    }

    #[test]
    fn rejects_unsupported_random() {
        let value = json!({
            "version": 1,
            "reference": {"provider": "q2:game", "content": "q2:baseq2:1:baseq2"},
            "edition": "classic",
            "program": "baseq2",
            "frame": {"frame": 0, "phase": "frame-entry", "time": 0.0, "frameMilliseconds": 100},
            "random": {"kind": "q3-lcg", "seed": 1, "draws": 0},
            "entities": {
                "version": 1,
                "nextSourceSlot": 0,
                "sequence": 0,
                "freedSlots": [],
                "counters": {"totalSecrets": 0.0, "foundSecrets": 0.0, "totalGoals": 0.0, "foundGoals": 0.0, "totalMonsters": 0.0, "killedMonsters": 0.0, "serverFlags": 0.0},
                "entities": []
            },
            "monsters": {"version": 1, "actors": [], "monsterActorLimit": 0},
            "ballistics": {"blasterCauses": []},
            "movers": {"version": 1, "actors": []},
            "items": {"version": 1, "actors": []},
            "baseEntities": {"version": 1, "actors": []},
            "packs": []
        });
        assert!(read_foreign_q2_world_checkpoint(&SaveReader::new(&value)).is_err());
    }
}
