// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-state kernels. Pure core of
//! `src/content/q3/base/game/save-state.ts`: graph array shapes and slot
//! validation constants.

pub const MAX_GENTITIES: usize = 1024;
pub const MAX_CLIENTS: usize = 64;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Graph entity array length.
pub fn entity_graph_len() -> usize {
    MAX_GENTITIES
}

/// Graph client array length.
pub fn client_graph_len() -> usize {
    MAX_CLIENTS
}

/// Valid entity slot index.
pub fn valid_entity_slot(index: i32) -> bool {
    (0..1024).contains(&index)
}

/// Valid client slot index.
pub fn valid_client_slot(index: i32) -> bool {
    (0..64).contains(&index)
}

/// Unknown item identity is rejected.
pub fn unknown_item(index: i32) -> bool {
    index == -1
}

// ---------------------------------------------------------------------------
// Graph capture/restore. Port of `captureQ3Graph`/`prepareQ3Graph`/
// `restoreQ3Graph` in `src/content/q3/base/game/save-state.ts` over
// `crate::game_state::EntityPool`, reusing the `crate::q3_save_values`
// capture/restore pairs and the `crate::q3_save_reader` saved shapes
// (`Q3Graph`/`Q3EntityState`/`Q3ClientState`), which in turn decode
// into the same `game_state` value types as
// `quake-persistence::q3_save_values`/`q3_save_reader`.
//
// Rust adaptations (host-bound in TS): the session actor/ownership
// registry, entity callbacks, `shared`/`sharedPrivate`/`pos`/`apos`
// trajectories, `activation`/`client` links, and per-client backing
// have no live storage on `GameEntity`/`GameClient`/`EntityPool`.
// Capture emits neutral defaults for those seams (trajectories zeroed,
// shared `box` with `ownerNum` copied, no client/activation/callbacks,
// backing zeroed 16×2, ownership `actor: None` with `active: inuse`)
// and restore validates then drops them, documenting the remainder
// rather than inventing storage. Everything with live storage
// (all 8 value groups per slot, slot links, `item`, `nextthink`);
// command; event/persistant/powerup/ammo slots; `areabits`; and pool
// counts) round-trips faithfully.

use crate::game_state::EntityPool;
use crate::q3_save_reader::{
    Q3ClientState, Q3EntityState, Q3Graph, Q3OwnershipEntry, SavedActivation, SavedClassname, SavedShared,
    SavedSharedModel, SavedSharedPrivate, SavedTrajectory,
};

fn entity_slot_opt(value: Option<usize>) -> Result<Option<i32>, String> {
    match value {
        None => Ok(None),
        Some(slot) => {
            if slot >= MAX_GENTITIES {
                Err("Q3 graph contains a foreign entity record".to_string())
            } else {
                Ok(Some(slot as i32))
            }
        }
    }
}

fn entity_slot_usize(value: Option<i32>) -> Result<Option<usize>, String> {
    match value {
        None => Ok(None),
        Some(slot) => {
            if !valid_entity_slot(slot) {
                Err("Q3 source reference outside retained table".to_string())
            } else {
                Ok(Some(slot as usize))
            }
        }
    }
}

fn item_index(item: &crate::ItemDefinition) -> Result<i32, String> {
    crate::ITEM_DEFINITIONS
        .iter()
        .position(|entry| entry == item)
        .map(|index| index as i32)
        .ok_or_else(|| "Q3 entity has an unknown item identity".to_string())
}

fn item_at(index: i32) -> Result<Option<crate::ItemDefinition>, String> {
    if unknown_item(index) {
        return Ok(None);
    }
    crate::ITEM_DEFINITIONS
        .get(index as usize)
        .map(|item| Some(*item))
        .ok_or_else(|| "Q3 entity has an unknown item identity".to_string())
}

fn restore_slots(
    target: &mut crate::PlayerStateSlots,
    values: &[i32],
) -> Result<(), String> {
    if values.len() != target.len() {
        return Err("Q3 saved player slot count mismatch".to_string());
    }
    for (index, value) in values.iter().enumerate() {
        target.set(index, *value);
    }
    Ok(())
}

/// `captureQ3Graph` (`save-state.ts`).
pub fn capture_q3_graph(pool: &EntityPool) -> Result<Q3Graph, String> {
    if pool.entities.len() != MAX_GENTITIES || pool.clients.len() != MAX_CLIENTS {
        return Err("Q3 save must retain all entity and client slots".to_string());
    }
    let ownership = (0..MAX_GENTITIES)
        .map(|slot| Q3OwnershipEntry {
            actor: None,
            active: pool.entities[slot].inuse,
            borrowed: false,
        })
        .collect::<Vec<_>>();
    let mut entities = Vec::with_capacity(MAX_GENTITIES);
    for slot in 0..MAX_GENTITIES {
        let entity = &pool.entities[slot];
        let item = match &entity.item {
            None => None,
            Some(item) => Some(item_index(item)?),
        };
        entities.push(Q3EntityState {
            values: crate::q3_save_values::capture_entity_values(entity),
            network: crate::game_state::NetworkValues {
                number: entity.number,
                ground_entity_num: entity.ground_entity_num,
                event: entity.event,
                event_parm: entity.event_parm,
                ..Default::default()
            },
            pos: SavedTrajectory::default(),
            apos: SavedTrajectory::default(),
            shared: SavedShared {
                sv_flags: 0,
                single_client: 0,
                contents: 0,
                owner_num: entity.owner_num,
                model: SavedSharedModel::Box,
            },
            shared_private: SavedSharedPrivate::default(),
            client: None,
            classname: SavedClassname::Value {
                value: entity.classname.clone(),
            },
            parent: entity_slot_opt(entity.parent)?,
            next_train: entity_slot_opt(entity.next_train)?,
            prev_train: entity_slot_opt(entity.prev_train)?,
            target_ent: entity_slot_opt(entity.target_ent)?,
            chain: entity_slot_opt(entity.chain)?,
            enemy: entity_slot_opt(entity.enemy)?,
            activator: entity_slot_opt(entity.activator)?,
            teamchain: entity_slot_opt(entity.teamchain)?,
            teammaster: entity_slot_opt(entity.teammaster)?,
            activation: None,
            item,
            nextthink: entity.nextthink,
            think: None,
            reached: None,
            blocked: None,
            touch: None,
            use_: None,
            pain: None,
            die: None,
        });
    }
    let mut clients = Vec::with_capacity(MAX_CLIENTS);
    for slot in 0..MAX_CLIENTS {
        let client = &pool.clients[slot];
        clients.push(Q3ClientState {
            values: crate::q3_save_values::capture_client_values(client),
            player: crate::q3_save_values::capture_player_values(&client.ps),
            persistant: crate::q3_save_values::capture_persistant_values(&client.pers),
            command: crate::q3_save_reader::Q3CommandState {
                server_time: client.pers.cmd.server_time,
                angles: client.pers.cmd.angles,
                buttons: client.pers.cmd.buttons,
                weapon: client.pers.cmd.weapon,
                forwardmove: client.pers.cmd.forwardmove,
                rightmove: client.pers.cmd.rightmove,
                upmove: client.pers.cmd.upmove,
            },
            team: crate::q3_save_values::capture_team_values(&client.pers.team_state),
            session: crate::q3_save_values::capture_session_values(&client.sess),
            events: client.ps.events.copy(),
            event_parms: client.ps.event_parms.copy(),
            persistant_slots: client.ps.persistant.copy(),
            powerups: client.ps.powerups.copy(),
            ammo_times: client.ammo_times.copy(),
            backing_source_stats: vec![0; 16],
            backing_special_ammo: vec![0; 16],
            hook: None,
            persistant_powerup: None,
            areabits: client.areabits.clone(),
        });
    }
    Ok(Q3Graph {
        ownership,
        entities,
        clients,
        num_entities: pool.num_entities(),
        max_clients: pool.max_clients(),
    })
}

/// `prepareQ3Graph` (`save-state.ts`): retained-table shape plus
/// private-backing validation. Actor resolution
/// (`resolveSaved`) and ownership hydration are host-bound in Rust
/// (`EntityPool` owns no actor registry), so `prepare` validates the
/// saved envelope and leaves ownership/backing application to the
/// host; `restore_q3_graph` applies every field with live storage.
pub fn prepare_q3_graph(state: &Q3Graph) -> Result<(), String> {
    if state.entities.len() != MAX_GENTITIES || state.clients.len() != MAX_CLIENTS {
        return Err("Q3 save must retain all entity and client slots".to_string());
    }
    if state.ownership.len() != MAX_GENTITIES {
        return Err("Restored Q3 ownership requires all retained slots".to_string());
    }
    for client in &state.clients {
        if client.backing_source_stats.len() != 16
            || client.backing_special_ammo.len() != 16
        {
            return Err("Invalid Q3 private client backing".to_string());
        }
    }
    Ok(())
}

/// `restoreQ3Graph` (`save-state.ts`).
pub fn restore_q3_graph(pool: &mut EntityPool, state: &Q3Graph) -> Result<(), String> {
    prepare_q3_graph(state)?;
    if pool.entities.len() != MAX_GENTITIES || pool.clients.len() != MAX_CLIENTS {
        return Err("Q3 save must retain all entity and client slots".to_string());
    }
    for (slot, saved) in state.entities.iter().enumerate() {
        let target = &mut pool.entities[slot];
        crate::q3_save_values::restore_entity_values(target, &saved.values);
        target.number = saved.network.number;
        target.ground_entity_num = saved.network.ground_entity_num;
        target.event = saved.network.event;
        target.event_parm = saved.network.event_parm;
        target.owner_num = saved.shared.owner_num;
        match &saved.classname {
            SavedClassname::Value { value } => target.classname = value.clone(),
            SavedClassname::ClientName { client } => {
                if !valid_client_slot(*client) {
                    return Err(
                        "Q3 source reference outside retained table".to_string(),
                    );
                }
                // `bindClientName` is host-bound; the plain classname
                // has no client binding in Rust.
                target.classname = None;
            }
        }
        if let Some(client) = saved.client {
            if !valid_client_slot(client) {
                return Err(
                    "Q3 source reference outside retained table".to_string(),
                );
            }
        }
        target.parent = entity_slot_usize(saved.parent)?;
        target.next_train = entity_slot_usize(saved.next_train)?;
        target.prev_train = entity_slot_usize(saved.prev_train)?;
        target.target_ent = entity_slot_usize(saved.target_ent)?;
        target.chain = entity_slot_usize(saved.chain)?;
        target.enemy = entity_slot_usize(saved.enemy)?;
        target.activator = entity_slot_usize(saved.activator)?;
        target.teamchain = entity_slot_usize(saved.teamchain)?;
        target.teammaster = entity_slot_usize(saved.teammaster)?;
        if let Some(activation) = &saved.activation {
            match activation {
                SavedActivation::Entity { slot } => {
                    if !valid_entity_slot(*slot) {
                        return Err(
                            "Q3 source reference outside retained table".to_string(),
                        );
                    }
                }
                SavedActivation::Actor { .. } => {}
            }
        }
        target.item = match saved.item {
            None => None,
            Some(index) => item_at(index)?,
        };
        target.nextthink = saved.nextthink;
    }
    for (slot, saved) in state.clients.iter().enumerate() {
        let target = &mut pool.clients[slot];
        crate::q3_save_values::restore_client_values(target, &saved.values);
        crate::q3_save_values::restore_player_values(&mut target.ps, &saved.player);
        crate::q3_save_values::restore_persistant_values(&mut target.pers, &saved.persistant);
        target.pers.cmd.server_time = saved.command.server_time;
        target.pers.cmd.angles = saved.command.angles;
        target.pers.cmd.buttons = saved.command.buttons;
        target.pers.cmd.weapon = saved.command.weapon;
        target.pers.cmd.forwardmove = saved.command.forwardmove;
        target.pers.cmd.rightmove = saved.command.rightmove;
        target.pers.cmd.upmove = saved.command.upmove;
        crate::q3_save_values::restore_team_values(&mut target.pers.team_state, &saved.team);
        crate::q3_save_values::restore_session_values(&mut target.sess, &saved.session);
        restore_slots(&mut target.ps.events, &saved.events)?;
        restore_slots(&mut target.ps.event_parms, &saved.event_parms)?;
        restore_slots(&mut target.ps.persistant, &saved.persistant_slots)?;
        restore_slots(&mut target.ps.powerups, &saved.powerups)?;
        restore_slots(&mut target.ammo_times, &saved.ammo_times)?;
        if let Some(hook) = saved.hook {
            if !valid_entity_slot(hook) {
                return Err(
                    "Q3 source reference outside retained table".to_string(),
                );
            }
        }
        if let Some(powerup) = saved.persistant_powerup {
            if !valid_entity_slot(powerup) {
                return Err(
                    "Q3 source reference outside retained table".to_string(),
                );
            }
        }
        target.areabits = saved.areabits.clone();
    }
    pool.restore_counts(state.num_entities, state.max_clients)?;
    Ok(())
}

#[cfg(test)]
mod q3_save_state_tests {
    use super::*;

    #[test]
    fn graph() {
        assert_eq!(MAX_GENTITIES, 1024);
        assert_eq!(MAX_CLIENTS, 64);
        assert_eq!(entity_graph_len(), 1024);
        assert_eq!(client_graph_len(), 64);
        assert!(valid_entity_slot(0));
        assert!(valid_entity_slot(1023));
        assert!(!valid_entity_slot(1024));
        assert!(valid_client_slot(63));
        assert!(!valid_client_slot(64));
        assert!(unknown_item(-1));
        assert!(!unknown_item(0));
    }
}
