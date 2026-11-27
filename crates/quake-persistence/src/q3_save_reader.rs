// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-reader with `SaveReader`. Port of
//! `src/content/q3/base/game/save-reader.ts` (`readQ3Actor`/`readQ3Graph`).
//!
//! The capture/restore halves (`captureEntityValues` etc.) live in
//! `quake-content::game_state`; this file needs `SaveReader` which
//! content cannot depend on, so the decode bodies live here and reuse
//! `crate::q3_save_values` readers.

use quake_contracts::math::{Bounds, Vec3};

use crate::save_value::{SaveFormatError, SaveReader};

/// `SavedActorId` in `src/contracts/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3SavedActorId {
    pub slot: i32,
    pub generation: i32,
}

/// Trajectory (`pos`/`apos`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q3SavedTrajectory {
    pub type_: i32,
    pub time: i32,
    pub duration: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SavedSharedModel {
    Inline { index: i32 },
    Box,
    Capsule,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3SavedShared {
    pub sv_flags: i32,
    pub single_client: i32,
    pub contents: i32,
    pub owner_num: i32,
    pub model: Q3SavedSharedModel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3SavedPreviousLink {
    pub actor: Q3SavedActorId,
    pub link_count: i32,
    pub absolute_bounds: Bounds,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: Bounds,
    pub ground: Option<Q3SavedActorId>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q3SavedSharedPrivate {
    pub abs_min_override: Option<Vec3>,
    pub abs_max_override: Option<Vec3>,
    pub previous_link: Option<Q3SavedPreviousLink>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q3SavedClassname {
    Value { value: Option<String> },
    ClientName { client: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q3SavedActivation {
    Entity { slot: i32 },
    Actor { actor: Q3SavedActorId },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3SavedEntity {
    pub values: quake_content::game_state::EntityValues,
    pub network: quake_content::game_state::NetworkValues,
    pub pos: Q3SavedTrajectory,
    pub apos: Q3SavedTrajectory,
    pub shared: Q3SavedShared,
    pub shared_private: Q3SavedSharedPrivate,
    pub client: Option<i32>,
    pub classname: Q3SavedClassname,
    pub parent: Option<i32>,
    pub next_train: Option<i32>,
    pub prev_train: Option<i32>,
    pub target_ent: Option<i32>,
    pub chain: Option<i32>,
    pub enemy: Option<i32>,
    pub activator: Option<i32>,
    pub teamchain: Option<i32>,
    pub teammaster: Option<i32>,
    pub activation: Option<Q3SavedActivation>,
    pub item: Option<i32>,
    pub nextthink: i32,
    pub think: Option<String>,
    pub reached: Option<String>,
    pub blocked: Option<String>,
    pub touch: Option<String>,
    pub use_: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q3SavedCommand {
    pub server_time: i32,
    pub angles: Vec3,
    pub buttons: i32,
    pub weapon: i32,
    pub forwardmove: i32,
    pub rightmove: i32,
    pub upmove: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3SavedClient {
    pub values: quake_content::game_state::ClientValues,
    pub player: quake_content::game_state::PlayerValues,
    pub persistant: quake_content::game_state::PersistantValues,
    pub command: Q3SavedCommand,
    pub team: quake_content::game_state::TeamValues,
    pub session: quake_content::game_state::SessionValues,
    pub events: Vec<i32>,
    pub event_parms: Vec<i32>,
    pub persistant_slots: Vec<i32>,
    pub powerups: Vec<i32>,
    pub ammo_times: Vec<i32>,
    pub backing_source_stats: Vec<i32>,
    pub backing_special_ammo: Vec<i32>,
    pub hook: Option<i32>,
    pub persistant_powerup: Option<i32>,
    pub areabits: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3SavedOwnership {
    pub actor: Option<Q3SavedActorId>,
    pub active: bool,
    pub borrowed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3SavedGraph {
    pub ownership: Vec<Q3SavedOwnership>,
    pub entities: Vec<Q3SavedEntity>,
    pub clients: Vec<Q3SavedClient>,
    pub num_entities: i32,
    pub max_clients: i32,
}

/// `readQ3Actor` in `save-reader.ts`.
pub fn read_q3_actor(reader: SaveReader<'_>) -> Result<Q3SavedActorId, SaveFormatError> {
    Ok(Q3SavedActorId {
        slot: reader.field("slot")?.integer(0)? as i32,
        generation: reader.field("generation")?.integer(0)? as i32,
    })
}

fn read_vector(reader: SaveReader<'_>) -> Result<Vec3, SaveFormatError> {
    Ok(Vec3 {
        x: reader.field("x")?.number()? as f32,
        y: reader.field("y")?.number()? as f32,
        z: reader.field("z")?.number()? as f32,
    })
}

fn read_trajectory(reader: SaveReader<'_>) -> Result<Q3SavedTrajectory, SaveFormatError> {
    Ok(Q3SavedTrajectory {
        type_: reader.field("type")?.number()? as i32,
        time: reader.field("time")?.number()? as i32,
        duration: reader.field("duration")?.number()? as i32,
        base: read_vector(reader.field("base")?)?,
        delta: read_vector(reader.field("delta")?)?,
    })
}

fn read_entity_slot(reader: SaveReader<'_>) -> Result<i32, SaveFormatError> {
    let value = reader.integer(0)? as i32;
    if value >= 1024 {
        return reader.fail("Q3 source reference outside retained table");
    }
    Ok(value)
}

fn read_client_slot(reader: SaveReader<'_>) -> Result<i32, SaveFormatError> {
    let value = reader.integer(0)? as i32;
    if value >= 64 {
        return reader.fail("Q3 source reference outside retained table");
    }
    Ok(value)
}

fn read_nullable_entity_slot(reader: SaveReader<'_>) -> Result<Option<i32>, SaveFormatError> {
    reader.nullable(read_entity_slot)
}

fn read_nullable_client_slot(reader: SaveReader<'_>) -> Result<Option<i32>, SaveFormatError> {
    reader.nullable(read_client_slot)
}

fn read_numbers(reader: SaveReader<'_>) -> Result<Vec<i32>, SaveFormatError> {
    reader.list(|v| Ok(v.number()? as i32))
}

fn read_q3_entity(reader: SaveReader<'_>) -> Result<Q3SavedEntity, SaveFormatError> {
    let shared = reader.field("shared")?;
    let model = shared.field("model")?;
    let kind = model.field("kind")?.choice(&["inline", "box", "capsule"])?;
    let saved_model = if kind == "inline" {
        Q3SavedSharedModel::Inline {
            index: model.field("index")?.integer(0)? as i32,
        }
    } else if kind == "box" {
        Q3SavedSharedModel::Box
    } else {
        Q3SavedSharedModel::Capsule
    };
    let classname = reader.field("classname")?;
    let name_kind = classname.field("kind")?.choice(&["value", "client-name"])?;
    let saved_classname = if name_kind == "value" {
        Q3SavedClassname::Value {
            value: classname.field("value")?.nullable(|v| v.string())?,
        }
    } else {
        Q3SavedClassname::ClientName {
            client: read_client_slot(classname.field("client")?)?,
        }
    };
    let sp = reader.field("sharedPrivate")?;
    let previous_link = sp.field("previousLink")?.nullable(|link| {
        let state = link.field("state")?;
        let abs = link.field("absoluteBounds")?;
        let ground = state.field("ground")?.nullable(read_q3_actor)?;
        Ok(Q3SavedPreviousLink {
            actor: read_q3_actor(link.field("actor")?)?,
            link_count: link.field("linkCount")?.integer(0)? as i32,
            absolute_bounds: Bounds {
                min: read_vector(abs.field("min")?)?,
                max: read_vector(abs.field("max")?)?,
            },
            origin: read_vector(state.field("origin")?)?,
            angles: read_vector(state.field("angles")?)?,
            velocity: read_vector(state.field("velocity")?)?,
            bounds: Bounds {
                min: read_vector(state.field("bounds")?.field("min")?)?,
                max: read_vector(state.field("bounds")?.field("max")?)?,
            },
            ground,
        })
    })?;
    let activation = reader.field("activation")?.nullable(|value| {
        let kind = value.field("kind")?.choice(&["entity", "actor"])?;
        if kind == "entity" {
            Ok(Q3SavedActivation::Entity {
                slot: read_entity_slot(value.field("slot")?)?,
            })
        } else {
            Ok(Q3SavedActivation::Actor {
                actor: read_q3_actor(value.field("actor")?)?,
            })
        }
    })?;
    Ok(Q3SavedEntity {
        values: crate::q3_save_values::read_entity_values(&reader.field("values")?)?,
        network: crate::q3_save_values::read_network_values(&reader.field("network")?)?,
        pos: read_trajectory(reader.field("pos")?)?,
        apos: read_trajectory(reader.field("apos")?)?,
        shared: Q3SavedShared {
            sv_flags: shared.field("svFlags")?.number()? as i32,
            single_client: shared.field("singleClient")?.number()? as i32,
            contents: shared.field("contents")?.number()? as i32,
            owner_num: shared.field("ownerNum")?.number()? as i32,
            model: saved_model,
        },
        shared_private: Q3SavedSharedPrivate {
            abs_min_override: sp.field("absMinOverride")?.nullable(read_vector)?,
            abs_max_override: sp.field("absMaxOverride")?.nullable(read_vector)?,
            previous_link,
        },
        client: read_nullable_client_slot(reader.field("client")?)?,
        classname: saved_classname,
        parent: read_nullable_entity_slot(reader.field("parent")?)?,
        next_train: read_nullable_entity_slot(reader.field("nextTrain")?)?,
        prev_train: read_nullable_entity_slot(reader.field("prevTrain")?)?,
        target_ent: read_nullable_entity_slot(reader.field("targetEnt")?)?,
        chain: read_nullable_entity_slot(reader.field("chain")?)?,
        enemy: read_nullable_entity_slot(reader.field("enemy")?)?,
        activator: read_nullable_entity_slot(reader.field("activator")?)?,
        teamchain: read_nullable_entity_slot(reader.field("teamchain")?)?,
        teammaster: read_nullable_entity_slot(reader.field("teammaster")?)?,
        activation,
        item: reader
            .field("item")?
            .nullable(|v| Ok(v.integer(0)? as i32))?,
        nextthink: reader.field("nextthink")?.number()? as i32,
        think: reader.field("think")?.nullable(|v| v.string())?,
        reached: reader.field("reached")?.nullable(|v| v.string())?,
        blocked: reader.field("blocked")?.nullable(|v| v.string())?,
        touch: reader.field("touch")?.nullable(|v| v.string())?,
        use_: reader.field("use")?.nullable(|v| v.string())?,
        pain: reader.field("pain")?.nullable(|v| v.string())?,
        die: reader.field("die")?.nullable(|v| v.string())?,
    })
}

fn read_q3_client(reader: SaveReader<'_>) -> Result<Q3SavedClient, SaveFormatError> {
    let command = reader.field("command")?;
    let backing = reader.field("backing")?;
    Ok(Q3SavedClient {
        values: crate::q3_save_values::read_client_values(&reader.field("values")?)?,
        player: crate::q3_save_values::read_player_values(&reader.field("player")?)?,
        persistant: crate::q3_save_values::read_persistant_values(&reader.field("persistant")?)?,
        command: Q3SavedCommand {
            server_time: command.field("serverTime")?.number()? as i32,
            angles: read_vector(command.field("angles")?)?,
            buttons: command.field("buttons")?.number()? as i32,
            weapon: command.field("weapon")?.number()? as i32,
            forwardmove: command.field("forwardmove")?.number()? as i32,
            rightmove: command.field("rightmove")?.number()? as i32,
            upmove: command.field("upmove")?.number()? as i32,
        },
        team: crate::q3_save_values::read_team_values(&reader.field("team")?)?,
        session: crate::q3_save_values::read_session_values(&reader.field("session")?)?,
        events: read_numbers(reader.field("events")?)?,
        event_parms: read_numbers(reader.field("eventParms")?)?,
        persistant_slots: read_numbers(reader.field("persistantSlots")?)?,
        powerups: read_numbers(reader.field("powerups")?)?,
        ammo_times: read_numbers(reader.field("ammoTimes")?)?,
        backing_source_stats: read_numbers(backing.field("sourceStats")?)?,
        backing_special_ammo: read_numbers(backing.field("specialAmmo")?)?,
        hook: read_nullable_entity_slot(reader.field("hook")?)?,
        persistant_powerup: read_nullable_entity_slot(reader.field("persistantPowerup")?)?,
        areabits: reader.field("areabits")?.nullable(|v| v.bytes())?,
    })
}

/// `readQ3Graph` in `save-reader.ts`.
pub fn read_q3_graph(value: &serde_json::Value) -> Result<Q3SavedGraph, SaveFormatError> {
    let reader = SaveReader::with_path(value, "q3.graph");
    let ownership = reader.field("ownership")?.list(|entry| {
        let actor = entry.field("actor")?.nullable(read_q3_actor)?;
        Ok(Q3SavedOwnership {
            actor,
            active: entry.field("active")?.boolean()?,
            borrowed: entry.field("borrowed")?.boolean()?,
        })
    })?;
    let entities = reader.field("entities")?.list(read_q3_entity)?;
    let clients = reader.field("clients")?.list(read_q3_client)?;
    Ok(Q3SavedGraph {
        ownership,
        entities,
        clients,
        num_entities: reader.field("numEntities")?.integer(64)? as i32,
        max_clients: reader.field("maxClients")?.integer(1)? as i32,
    })
}
