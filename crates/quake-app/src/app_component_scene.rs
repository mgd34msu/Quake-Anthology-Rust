// NEEDS-LIB-REGISTRATION: pub mod app_component_scene; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Component scene snapshot assembly.
//! Port of `src/app/bootstrap/component-scene.ts`
//! (`selectComponentScene`).
//!
//! The host supplies a `QvmModScenePublication` snapshot: linked/link-age
//! and visibility selection stay with the Q3 visibility kernels (link
//! building over `quake-world`); this module owns viewer admission,
//! snapshot/context assembly, area-mask staging, last-command sequencing
//! and recipient command filtering.

use std::collections::HashMap;

use quake_contracts::common::CommandDialect;
use quake_contracts::math::{Bounds, Vec3};
use quake_core::command_text::{tokenize_command, CommandTextMode};
use quake_network::q3_state::{EntityState, PlayerState};
use quake_network::q3_visibility::VisibilityEntity;

/// Snapshot area-mask bytes (`new Uint8Array(32)` in TS).
pub const AREA_MASK_LEN: usize = 32;

/// One published entity in the component snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSnapshotEntity {
    pub number: i32,
    pub linked: bool,
    pub server_flags: i32,
    pub single_client: i32,
    pub actor: String,
    pub owned: bool,
    pub bounds: Option<Bounds>,
}

/// One admitted viewing candidate (`source.clients` row).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentPlayer {
    pub actor: String,
    pub slot: i32,
    pub origin: Vec3,
    pub view_height: f32,
}

/// One component command publication.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentCommandPublication {
    pub sequence: u64,
    pub recipient: Option<String>,
    pub text: String,
}

/// Component snapshot input (`QvmModScenePublication` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSceneSource {
    pub revision: u64,
    pub game_state: String,
    pub game_state_revision: u64,
    pub server_time: i64,
    pub player_state: Vec3,
    pub player_view_height: f32,
    pub entities: Vec<ComponentSnapshotEntity>,
    pub clients: Vec<ComponentPlayer>,
    pub commands: Vec<ComponentCommandPublication>,
    /// Visible entity numbers after visibility selection (host kernel).
    pub visible_entities: Vec<i32>,
    /// Merged area bits from the visibility link stage.
    pub area_bits: Vec<u8>,
}

/// One assembled snapshot command (`commands` row).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSceneCommand {
    pub sequence: u64,
    pub argv: Vec<String>,
}

/// One assembled scene actor (`actors` row).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSceneActor {
    pub actor: String,
    pub slot: i32,
    pub owned: bool,
}

/// Assembled component scene context (`QvmSceneContext` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSceneContext {
    pub revision: u64,
    pub game_state: String,
    pub game_state_revision: u64,
    pub server_time: i64,
    pub area_mask: [u8; AREA_MASK_LEN],
    pub visible_entities: Vec<i32>,
    pub server_command_sequence: u64,
    pub client_number: i32,
    pub actors: Vec<ComponentSceneActor>,
    pub commands: Vec<ComponentSceneCommand>,
}

/// Area mask staged from merged bits (`visible.areaMask` copy).
///
/// Capacity is enforced by the visibility kernel
/// ([`crate::app_q3client_visibility::check_area_bits`]); short masks
/// zero-pad, longer ones error like the `Uint8Array(32)` copy.
pub fn stage_area_mask(bits: &[u8]) -> Result<[u8; AREA_MASK_LEN], String> {
    crate::app_q3client_visibility::check_area_bits(bits.len(), AREA_MASK_LEN)?;
    let mut mask = [0u8; AREA_MASK_LEN];
    crate::app_q3client_visibility::merge_area_bits(&mut mask, bits);
    Ok(mask)
}

/// Entity bounds map (`new Map(entities.map(...))` in TS).
pub fn entity_bounds(source: &ComponentSceneSource) -> HashMap<i32, Bounds> {
    source
        .entities
        .iter()
        .filter_map(|entity| entity.bounds.map(|bounds| (entity.number, bounds)))
        .collect()
}

/// Assemble the viewer scene (`selectComponentScene` in TS).
///
/// Errors with the TS message when the viewer is not admitted. Command
/// argv is tokenized for the viewer only (`tokenizeCommand(text, "q3")`);
/// other recipients receive an empty argv.
pub fn select_component_scene(
    source: &ComponentSceneSource,
    viewer: &str,
) -> Result<ComponentSceneContext, String> {
    let player = source
        .clients
        .iter()
        .find(|client| client.actor == viewer)
        .ok_or_else(|| "Component snapshot has no admitted viewing player".to_string())?;
    let _bounds = entity_bounds(source);
    let area_mask = stage_area_mask(&source.area_bits)?;
    let server_command_sequence = source
        .commands
        .last()
        .map(|command| command.sequence)
        .unwrap_or(0);
    let commands = source
        .commands
        .iter()
        .map(|command| {
            let argv = match &command.recipient {
                None => {
                    tokenize_command(&command.text, CommandDialect::Q3, CommandTextMode::Source)
                        .argv
                }
                Some(recipient) if recipient == viewer => {
                    tokenize_command(&command.text, CommandDialect::Q3, CommandTextMode::Source)
                        .argv
                }
                Some(_) => Vec::new(),
            };
            ComponentSceneCommand {
                sequence: command.sequence,
                argv,
            }
        })
        .collect::<Vec<_>>();
    Ok(ComponentSceneContext {
        revision: source.revision,
        game_state: source.game_state.clone(),
        game_state_revision: source.game_state_revision,
        server_time: source.server_time,
        area_mask,
        visible_entities: source.visible_entities.clone(),
        server_command_sequence,
        client_number: player.slot,
        actors: source
            .entities
            .iter()
            .map(|entity| ComponentSceneActor {
                actor: entity.actor.clone(),
                slot: entity.number,
                owned: entity.owned,
            })
            .collect(),
        commands,
    })
}

// ---------------------------------------------------------------------------
// Live remainder: the full TS `selectComponentScene` signature
// `(source, viewer, queries, leafCount, print)`. Unlike the flattened
// `select_component_scene` above (host-supplied `visible_entities` /
// `area_bits`), this runs `selectApplicationQ3Snapshot` itself over
// `quake-world` scene queries and returns the nested
// `QvmSceneContext.snapshot` (`Omit<QvmSourceSnapshot, "number">`).
// ---------------------------------------------------------------------------

/// One live client row (`source.clients` in TS: actor, slot, state).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentLivePlayer {
    pub actor: String,
    pub slot: i32,
    pub state: PlayerState,
}

/// One live entity row (`source.entities` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentLiveEntity {
    pub actor: String,
    pub state: EntityState,
    pub owned: bool,
    pub linked: bool,
    pub server_flags: i32,
    pub single_client: i32,
    pub bounds: Bounds,
}

/// Live component publication (`QvmModScenePublication`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentLiveSource {
    pub revision: u64,
    pub server_time: i64,
    pub game_state: String,
    pub game_state_revision: u64,
    pub clients: Vec<ComponentLivePlayer>,
    pub entities: Vec<ComponentLiveEntity>,
    pub commands: Vec<ComponentCommandPublication>,
}

/// Assembled live snapshot (`QvmSceneContext.snapshot`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentLiveSnapshot {
    pub server_time: i64,
    /// TS `flags: 0`.
    pub flags: i32,
    pub area_mask: [u8; AREA_MASK_LEN],
    pub player_state: PlayerState,
    pub entities: Vec<EntityState>,
    pub server_command_sequence: u64,
}

/// Assembled live scene context (`QvmSceneContext`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentSceneContextLive {
    pub revision: u64,
    pub game_state: String,
    pub game_state_revision: u64,
    pub snapshot: ComponentLiveSnapshot,
    pub actors: Vec<ComponentSceneActor>,
    pub commands: Vec<ComponentSceneCommand>,
}

/// Live viewer scene (`selectComponentScene` in TS, full signature).
///
/// Builds the bounds map (`state.number -> bounds`), runs
/// [`crate::app_q3client_visibility::select_application_q3_snapshot`]
/// for `{ clientNum: player.slot, origin, viewheight }` (the slot is
/// stamped onto the cloned player state), stages `visible.areaMask`
/// into the 32-byte snapshot mask, and filters commands to the viewer.
pub fn select_component_scene_live<
    Q: crate::app_q3client_visibility::ApplicationQ3SnapshotQueries,
>(
    source: &ComponentLiveSource,
    viewer: &str,
    queries: &Q,
    leaf_count: usize,
    print: &dyn Fn(String),
) -> Result<ComponentSceneContextLive, String> {
    let player = source
        .clients
        .iter()
        .find(|client| client.actor == viewer)
        .ok_or_else(|| "Component snapshot has no admitted viewing player".to_string())?;
    let bounds: HashMap<i32, Bounds> = source
        .entities
        .iter()
        .map(|row| (row.state.number, row.bounds))
        .collect();
    let rows: Vec<VisibilityEntity> = source
        .entities
        .iter()
        .map(|row| VisibilityEntity {
            state: row.state.clone(),
            linked: row.linked,
            flags: row.server_flags,
            single_client: row.single_client,
        })
        .collect();
    let mut viewer_state = player.state.clone();
    viewer_state.client_num = player.slot;
    let visible = crate::app_q3client_visibility::select_application_q3_snapshot(
        &viewer_state,
        &rows,
        queries,
        &|slot| bounds.get(&slot).copied(),
        leaf_count,
        print,
    )?;
    let area_mask = stage_area_mask(&visible.area_mask)?;
    Ok(ComponentSceneContextLive {
        revision: source.revision,
        game_state: source.game_state.clone(),
        game_state_revision: source.game_state_revision,
        snapshot: ComponentLiveSnapshot {
            server_time: source.server_time,
            flags: 0,
            area_mask,
            player_state: player.state.clone(),
            entities: visible.entities,
            server_command_sequence: source
                .commands
                .last()
                .map(|command| command.sequence)
                .unwrap_or(0),
        },
        actors: source
            .entities
            .iter()
            .map(|row| ComponentSceneActor {
                actor: row.actor.clone(),
                slot: row.state.number,
                owned: row.owned,
            })
            .collect(),
        commands: source
            .commands
            .iter()
            .map(|command| {
                let argv = match &command.recipient {
                    None => {
                        tokenize_command(&command.text, CommandDialect::Q3, CommandTextMode::Source)
                            .argv
                    }
                    Some(recipient) if recipient == viewer => {
                        tokenize_command(&command.text, CommandDialect::Q3, CommandTextMode::Source)
                            .argv
                    }
                    Some(_) => Vec::new(),
                };
                ComponentSceneCommand {
                    sequence: command.sequence,
                    argv,
                }
            })
            .collect(),
    })
}
