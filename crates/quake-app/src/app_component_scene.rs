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
pub fn select_component_scene(source: &ComponentSceneSource, viewer: &str) -> Result<ComponentSceneContext, String> {
    let player = source
        .clients
        .iter()
        .find(|client| client.actor == viewer)
        .ok_or_else(|| "Component snapshot has no admitted viewing player".to_string())?;
    let _bounds = entity_bounds(source);
    let area_mask = stage_area_mask(&source.area_bits)?;
    let server_command_sequence = source.commands.last().map(|command| command.sequence).unwrap_or(0);
    let commands = source
        .commands
        .iter()
        .map(|command| {
            let argv = match &command.recipient {
                None => tokenize_command(&command.text, CommandDialect::Q3, CommandTextMode::Source).argv,
                Some(recipient) if recipient == viewer => {
                    tokenize_command(&command.text, CommandDialect::Q3, CommandTextMode::Source).argv
                }
                Some(_) => Vec::new(),
            };
            ComponentSceneCommand { sequence: command.sequence, argv }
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
            .map(|entity| ComponentSceneActor { actor: entity.actor.clone(), slot: entity.number, owned: entity.owned })
            .collect(),
        commands,
    })
}
