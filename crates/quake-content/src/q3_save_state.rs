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
// registry, entity callbacks, `shared`/`sharedPrivate`, the `apos`
// trajectory, the `activation` participant, cross-slot `client`
// links, and per-client backing have no live storage on
// `GameEntity`/`GameClient`/`EntityPool`. Capture emits neutral
// defaults for those seams (shared `box` with `ownerNum` copied, no
// activation/callbacks, backing zeroed 16×2, ownership `actor: None`
// with `active: inuse`) and restore validates then drops them,
// documenting the remainder rather than inventing storage.
//
// Representable seams are wired: `setOrigin` (`entities.ts`) stores
// a stationary `pos` trajectory at the entity origin, which Rust
// keeps as the single `GameEntity::origin` (collapsing TS
// `s.origin`/`s.pos.base`/`r.currentOrigin`), so capture emits that
// stationary `pos` plus `network.origin` and restore writes
// `pos.base` back (TS order: network values, then trajectories, so
// `pos` wins). The pool links `entities[i]` to `clients[i]` for
// `i < maxClients` (constructor/`initializeClients` in
// `entities.ts`), so capture emits that same-slot `client` link; a
// `client-name` classname restores as a snapshot of the bound
// client's restored `netname` (the live binding itself has no Rust
// storage). `prepare_q3_graph` performs every pure pre-mutation
// check TS makes across `prepareQ3Graph`/`restoreQ3Graph` (retained
// shape, ownership length and duplicate actors, backing shape, all
// entity/client/activation/item/hook references), leaving actor
// liveness, ownership hydration, backing application, and callback
// resolution to the host. Everything with live storage (all 8 value
// groups per slot, slot links, `item`, `nextthink`, command,
// event/persistant/powerup/ammo slots, `persistantPowerup`,
// `areabits`, and pool counts)
// round-trips faithfully.

use crate::game_state::EntityPool;
use crate::q3_save_reader::{
    Q3ClientState, Q3EntityState, Q3Graph, Q3OwnershipEntry, SavedActivation, SavedClassname,
    SavedShared, SavedSharedModel, SavedSharedPrivate, SavedTrajectory,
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

/// `itemAt` (`shared/items.ts`): any index outside the retained
/// item table (including the `-1` capture sentinel, which a saved
/// graph can only carry when corrupt) is out of range. The product
/// split (`itemList`) is not representable here: `EntityPool`
/// retains no product, so the full table is the retained table.
fn item_at(index: i32) -> Result<crate::ItemDefinition, String> {
    usize::try_from(index)
        .ok()
        .and_then(|index| crate::ITEM_DEFINITIONS.get(index).copied())
        .ok_or_else(|| format!("Item index out of range: {index}"))
}

fn check_entity_slot(value: Option<i32>) -> Result<(), String> {
    match value {
        None => Ok(()),
        Some(slot) if valid_entity_slot(slot) => Ok(()),
        Some(_) => Err("Q3 source reference outside retained table".to_string()),
    }
}

fn check_client_slot(value: Option<i32>) -> Result<(), String> {
    match value {
        None => Ok(()),
        Some(slot) if valid_client_slot(slot) => Ok(()),
        Some(_) => Err("Q3 source reference outside retained table".to_string()),
    }
}

fn restore_slots(target: &mut crate::PlayerStateSlots, values: &[i32]) -> Result<(), String> {
    if values.len() != target.len() {
        return Err("Q3 saved player slot count mismatch".to_string());
    }
    for (index, value) in values.iter().enumerate() {
        target.set(index, *value);
    }
    Ok(())
}

/// `trajectory` (`save-state.ts`): field-by-field copy of a saved
/// trajectory (`type/time/duration/base/delta`).
pub fn trajectory(value: &SavedTrajectory) -> SavedTrajectory {
    SavedTrajectory {
        type_: value.type_,
        time: value.time,
        duration: value.duration,
        base: value.base,
        delta: value.delta,
    }
}

/// Capture a live `crate::Trajectory` into its saved shape.
pub fn capture_trajectory(value: &crate::Trajectory) -> SavedTrajectory {
    SavedTrajectory {
        type_: value.tr_type as i32,
        time: value.time,
        duration: value.duration,
        base: value.base,
        delta: value.delta,
    }
}

/// Restore a saved trajectory into the live shape. A `type` tag
/// outside `TrajectoryType` (0..=5) fails with the
/// `BG_EvaluateTrajectory` message from `shared/trajectory.ts`
/// (the source interpolates `tr.time` there).
pub fn restore_trajectory(value: &SavedTrajectory) -> Result<crate::Trajectory, String> {
    let tr_type = match value.type_ {
        0 => crate::TrajectoryType::Stationary,
        1 => crate::TrajectoryType::Interpolate,
        2 => crate::TrajectoryType::Linear,
        3 => crate::TrajectoryType::LinearStop,
        4 => crate::TrajectoryType::Sine,
        5 => crate::TrajectoryType::Gravity,
        _ => {
            return Err(format!(
                "BG_EvaluateTrajectory: unknown trType: {}",
                value.time
            ))
        }
    };
    Ok(crate::Trajectory {
        tr_type,
        time: value.time,
        duration: value.duration,
        base: value.base,
        delta: value.delta,
    })
}

/// The fixed trajectory `setOrigin` (`entities.ts`) stores:
/// stationary at the entity origin. This is the only `pos` shape
/// `GameEntity::origin` can represent.
fn stationary_trajectory(base: quake_contracts::math::Vec3) -> SavedTrajectory {
    SavedTrajectory {
        type_: crate::TrajectoryType::Stationary as i32,
        time: 0,
        duration: 0,
        base,
        delta: quake_contracts::math::Vec3::default(),
    }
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
    let max_clients = pool.max_clients();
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
                origin: entity.origin,
                ground_entity_num: entity.ground_entity_num,
                event: entity.event,
                event_parm: entity.event_parm,
                ..Default::default()
            },
            // `entity.s.pos` via `trajectory(...)`: Rust keeps only
            // the `setOrigin` stationary form at `entity.origin`.
            // `apos` (angle trajectory) has no live storage.
            pos: stationary_trajectory(entity.origin),
            apos: SavedTrajectory::default(),
            shared: SavedShared {
                sv_flags: 0,
                single_client: 0,
                contents: 0,
                owner_num: entity.owner_num,
                model: SavedSharedModel::Box,
            },
            shared_private: SavedSharedPrivate::default(),
            // `clientSlot(entity.client)`: the pool's only client
            // link is the same-slot link it installs for
            // `slot < maxClients`; cross-slot links (e.g. victory
            // pad bodies) have no Rust storage.
            client: if (slot as i32) < max_clients {
                Some(slot as i32)
            } else {
                None
            },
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
            persistant_powerup: entity_slot_opt(client.persistant_powerup)?,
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

/// `prepareQ3Graph` (`save-state.ts`): retained-table shape,
/// ownership length and duplicate-actor checks
/// (`records.restoreOwnership`), and private-backing validation
/// (`records.restoreClientBacking`), plus every reference
/// `restoreQ3Graph` dereferences (`pool.at`/`pool.clientAt`/
/// `itemAt`), so a corrupt graph fails before any live state is
/// mutated. Actor resolution (`resolveSaved`, including the
/// "Q3 saved ownership actor is not live" and active-without-actor
/// checks, which need the live registry) and ownership/backing
/// application are host-bound in Rust (`EntityPool` owns no actor
/// registry or client backing), so `prepare` validates the saved
/// envelope and leaves application to the host;
/// `restore_q3_graph` applies every field with live storage.
pub fn prepare_q3_graph(state: &Q3Graph) -> Result<(), String> {
    if state.entities.len() != MAX_GENTITIES || state.clients.len() != MAX_CLIENTS {
        return Err("Q3 save must retain all entity and client slots".to_string());
    }
    if state.ownership.len() != MAX_GENTITIES {
        return Err("Restored Q3 ownership requires all retained slots".to_string());
    }
    let mut seen_actors: Vec<crate::q3_save_reader::SavedActorId> = Vec::new();
    for entry in &state.ownership {
        if let Some(actor) = entry.actor {
            if seen_actors.contains(&actor) {
                return Err("Duplicate restored Q3 actor".to_string());
            }
            seen_actors.push(actor);
        }
    }
    for client in &state.clients {
        if client.backing_source_stats.len() != 16 || client.backing_special_ammo.len() != 16 {
            return Err("Invalid Q3 private client backing".to_string());
        }
        check_entity_slot(client.hook)?;
        check_entity_slot(client.persistant_powerup)?;
    }
    for saved in &state.entities {
        check_client_slot(saved.client)?;
        if let SavedClassname::ClientName { client } = &saved.classname {
            check_client_slot(Some(*client))?;
        }
        for link in [
            saved.parent,
            saved.next_train,
            saved.prev_train,
            saved.target_ent,
            saved.chain,
            saved.enemy,
            saved.activator,
            saved.teamchain,
            saved.teammaster,
        ] {
            check_entity_slot(link)?;
        }
        if let Some(SavedActivation::Entity { slot }) = &saved.activation {
            check_entity_slot(Some(*slot))?;
        }
        if let Some(index) = saved.item {
            item_at(index)?;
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
    // `bindClientName` targets, applied after the client loop so
    // each name snapshots the bound client's restored `netname`
    // (TS binds the live client; Rust has no binding storage).
    let mut bound_names: Vec<(usize, usize)> = Vec::new();
    for (slot, saved) in state.entities.iter().enumerate() {
        let target = &mut pool.entities[slot];
        crate::q3_save_values::restore_entity_values(target, &saved.values);
        // `restoreNetworkValues` onto the fields `GameEntity`
        // retains, then `s.pos = trajectory(...)`: both write the
        // single Rust `origin`, so `pos.base` wins as in TS order.
        // `s.apos` and the remaining network fields have no live
        // storage. All references were validated by
        // `prepare_q3_graph`; `client` (pool same-slot link only),
        // `activation` (participant), `shared`/`sharedPrivate`
        // beyond `ownerNum`, and the callback names likewise have
        // no live storage and drop after validation.
        target.number = saved.network.number;
        target.origin = trajectory(&saved.pos).base;
        target.ground_entity_num = saved.network.ground_entity_num;
        target.event = saved.network.event;
        target.event_parm = saved.network.event_parm;
        target.owner_num = saved.shared.owner_num;
        match &saved.classname {
            SavedClassname::Value { value } => target.classname = value.clone(),
            SavedClassname::ClientName { client } => {
                bound_names.push((slot, *client as usize));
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
        target.item = match saved.item {
            None => None,
            Some(index) => Some(item_at(index)?),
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
        // `hook` has no live storage on `GameClient`
        // (validated by `prepare_q3_graph`); `persistantPowerup`
        // round-trips through its live entity-slot link.
        target.persistant_powerup = entity_slot_usize(saved.persistant_powerup)?;
        target.areabits = saved.areabits.clone();
    }
    for (slot, client) in bound_names {
        let netname = pool.clients[client].pers.netname.clone();
        pool.entities[slot].classname = Some(netname);
    }
    pool.restore_counts(state.num_entities, state.max_clients)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Save-graph coverage. Port of the `Q3*StateCoverage` asserts in
// `src/content/q3/base/game/save-state.ts`
// (`CompleteCoverage<Exclude<keyof T, ...>>`): every live-struct key is
// either in its `*Values` table or saved directly in the graph record.
// Rust has no `keyof` exclusion, so each assert is a marker struct plus
// the graph-direct remainder as a `&[&str]` inventory, mirroring the
// `crate::q3_save_values` field tables. The `*Values` half is reused
// from there (`ENTITY_VALUES` / `CLIENT_VALUES` / `PLAYER_VALUES` /
// `PERSISTANT_VALUES` / `TEAM_VALUES` / `SESSION_VALUES` /
// `NETWORK_VALUES` / `LEVEL_VALUES`); the
// lists below transcribe the TS exclusion remainder verbatim, so a new
// live field without a graph entry is visible here. The state records
// themselves live in `crate::q3_save_reader` (`Q3EntityState`,
// `Q3ClientState`, `Q3Graph`) and are not duplicated here.

/// `Q3EntityStateCoverage` (`save-state.ts`): `keyof GameEntity` minus
/// `keyof EntityValues` and the graph-direct fields in
/// `Q3_ENTITY_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3EntityStateCoverage;

/// Graph-direct `GameEntity` fields (`save-state.ts`
/// `Q3EntityStateCoverage` exclusion remainder, TS spelling).
pub const Q3_ENTITY_STATE_GRAPH_FIELDS: &[&str] = &[
    "s",
    "r",
    "client",
    "inuse",
    "actor",
    "classname",
    "captureClassname",
    "bindClientName",
    "restoreNextThink",
    "parent",
    "nextTrain",
    "prevTrain",
    "targetEnt",
    "nextthink",
    "think",
    "reached",
    "blocked",
    "touch",
    "use",
    "pain",
    "die",
    "health",
    "takedamage",
    "chain",
    "enemy",
    "activator",
    "activation",
    "teamchain",
    "teammaster",
    "item",
    "slot",
    "binding",
];

/// `Q3ClientStateCoverage` (`save-state.ts`): `keyof GameClient` minus
/// `keyof ClientValues` and the graph-direct fields in
/// `Q3_CLIENT_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3ClientStateCoverage;

/// Graph-direct `GameClient` fields (`save-state.ts`
/// `Q3ClientStateCoverage` exclusion remainder, TS spelling).
pub const Q3_CLIENT_STATE_GRAPH_FIELDS: &[&str] = &[
    "ps",
    "pers",
    "sess",
    "hook",
    "persistantPowerup",
    "ammoTimes",
    "areabits",
];

/// `Q3PlayerStateCoverage` (`save-state.ts`): `keyof PlayerState` minus
/// `keyof PlayerValues` and the graph-direct fields in
/// `Q3_PLAYER_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3PlayerStateCoverage;

/// Graph-direct `PlayerState` fields (`save-state.ts`
/// `Q3PlayerStateCoverage` exclusion remainder, TS spelling).
pub const Q3_PLAYER_STATE_GRAPH_FIELDS: &[&str] = &[
    "origin",
    "velocity",
    "stats",
    "ammo",
    "events",
    "eventParms",
    "persistant",
    "powerups",
    "product",
    "copy",
    "copyFrom",
    "health",
    "setEventDebug",
    "addEvent",
];

/// `Q3PersistantStateCoverage` (`save-state.ts`): `keyof ClientPersistant`
/// minus `keyof PersistantValues` and the graph-direct fields in
/// `Q3_PERSISTANT_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3PersistantStateCoverage;

/// Graph-direct `ClientPersistant` fields (`save-state.ts`
/// `Q3PersistantStateCoverage` exclusion remainder, TS spelling).
pub const Q3_PERSISTANT_STATE_GRAPH_FIELDS: &[&str] = &["cmd", "teamState"];

/// `Q3TeamStateCoverage` (`save-state.ts`): `keyof PlayerTeamState` minus
/// `keyof TeamValues` and the graph-direct fields in
/// `Q3_TEAM_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3TeamStateCoverage;

/// Graph-direct `PlayerTeamState` fields (`save-state.ts`
/// `Q3TeamStateCoverage` exclusion remainder, TS spelling).
pub const Q3_TEAM_STATE_GRAPH_FIELDS: &[&str] = &[];

/// `Q3SessionStateCoverage` (`save-state.ts`): `keyof ClientSession` minus
/// `keyof SessionValues` and the graph-direct fields in
/// `Q3_SESSION_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3SessionStateCoverage;

/// Graph-direct `ClientSession` fields (`save-state.ts`
/// `Q3SessionStateCoverage` exclusion remainder, TS spelling).
pub const Q3_SESSION_STATE_GRAPH_FIELDS: &[&str] = &[];

/// `Q3NetworkStateCoverage` (`save-state.ts`): `keyof EntityStateFields`
/// minus `keyof NetworkValues` and the graph-direct fields in
/// `Q3_NETWORK_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3NetworkStateCoverage;

/// Graph-direct `EntityStateFields` fields (`save-state.ts`
/// `Q3NetworkStateCoverage` exclusion remainder, TS spelling).
pub const Q3_NETWORK_STATE_GRAPH_FIELDS: &[&str] = &["pos", "apos"];

/// `Q3LevelStateCoverage` (`save-state.ts`): `keyof GameLevel` minus
/// `keyof LevelValues` and the graph-direct fields in
/// `Q3_LEVEL_STATE_GRAPH_FIELDS` is `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Q3LevelStateCoverage;

/// Graph-direct `GameLevel` fields (`save-state.ts`
/// `Q3LevelStateCoverage` exclusion remainder, TS spelling).
pub const Q3_LEVEL_STATE_GRAPH_FIELDS: &[&str] = &[
    "clear",
    "teamScores",
    "numTeamVotingClients",
    "sortedClients",
    "vote",
    "teamVotes",
];
