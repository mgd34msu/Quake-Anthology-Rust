// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game engine surface and source presentation snapshots.
//! Port of `src/app/bootstrap/simulation/q3/engine.ts`
//! (`Q3GameEngine`, `Q3GuestCheckpoint`) and the pure presentation
//! builders of `src/app/bootstrap/simulation/q3/presentation.ts`
//! (`q3SourcePresentationState`, `q3PoolPresentationState`,
//! `missileModel`, `q3SourceModels`, `q3PoolModels`). The `Q3SourceRuntime`
//! host class in `q3/runtime.ts` remains a cross-crate remainder: it is
//! bound to the Q3 entity pool, records, settings, combat bridge, and
//! trap host, none of which live in this crate.

use quake_contracts::execution::{ModuleIdentity, NativeGuestCheckpoint, QvmCheckpoint};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;

/// `Q3GuestCheckpoint` in `q3/engine.ts`: a saved qagame in either form.
#[derive(Clone, Debug)]
pub enum Q3GuestCheckpoint {
    Qvm(QvmCheckpoint),
    Native(NativeGuestCheckpoint),
}

/// The game module as the Q3 server game drives it (`Q3GameEngine` in
/// `q3/engine.ts`). Traps the module issues reach the server game's
/// shared trap table; the host implements this trait.
pub trait Q3GameEngine {
    fn engine_kind(&self) -> &'static str;
    fn module(&self) -> &ModuleIdentity;
    fn active(&self) -> bool;
    fn initialize(
        &mut self,
        level_time: i64,
        random_seed: i64,
        restart: bool,
    ) -> Result<(), String>;
    fn shutdown(&mut self, restart: bool) -> Result<(), String>;
    fn client_connect(
        &mut self,
        client: i64,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<String>, String>;
    fn client_begin(&mut self, client: i64) -> Result<(), String>;
    fn client_userinfo_changed(&mut self, client: i64) -> Result<(), String>;
    /// From inside a trap this enters the module again (`SV_DropClient`).
    fn client_disconnect(&mut self, client: i64) -> Result<(), String>;
    fn client_command(&mut self, client: i64, argv: &[String]) -> Result<(), String>;
    fn client_think(&mut self, client: i64) -> Result<(), String>;
    fn run_frame(&mut self, time: i64) -> Result<(), String>;
    fn console_command(&mut self, argv: &[String]) -> Result<bool, String>;
    fn bot_frame(&mut self, time: i64) -> Result<(), String>;
    fn checkpoint(&self) -> Q3GuestCheckpoint;
    fn restore(&mut self, checkpoint: Q3GuestCheckpoint) -> Result<(), String>;
    /// Releases the module without running its shutdown entry point.
    fn retire(&mut self) -> Result<(), String>;
}

/// Entity types (`EntityType` in `content/q3/base/shared/definitions.ts`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3EntityType {
    Item = 2,
    Missile = 3,
    Grapple = 11,
    Other(i32),
}

impl Q3EntityType {
    pub fn from_raw(value: i32) -> Self {
        match value {
            2 => Self::Item,
            3 => Self::Missile,
            11 => Self::Grapple,
            other => Self::Other(other),
        }
    }
}

/// Weapon numbers (`movement/q3/constants.ts` `Weapon`).
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;

/// `ServerEntityFlags.NOCLIENT` in `content/q3/base/shared/entity-shared.ts`.
pub const SV_NOCLIENT: i32 = 1;
/// EF_BONUS? No: `eFlags & 0x80` hides source models in `q3PoolModels`.
pub const EF_HIDDEN_SOURCE: i32 = 0x80;

/// `missileModel` in `q3/presentation.ts`.
pub fn missile_model(weapon: i32) -> Option<&'static str> {
    match weapon {
        WP_GRAPPLING_HOOK | WP_ROCKET_LAUNCHER => Some("models/ammo/rocket/rocket.md3"),
        WP_GRENADE_LAUNCHER => Some("models/ammo/grenade1.md3"),
        WP_PROX_LAUNCHER => Some("models/weaphits/proxmine.md3"),
        WP_NAILGUN => Some("models/weaphits/nail.md3"),
        WP_BFG => Some("models/weaphits/bfg.md3"),
        _ => None,
    }
}

/// One pool row as consumed by the presentation builders (the fields of
/// `content/q3/base/game/entities.ts` the TS presentation reads).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PoolRow {
    pub slot: i64,
    pub in_use: bool,
    pub actor: ActorId,
    pub e_type: i32,
    pub e_flags: i32,
    pub model_index: i64,
    pub weapon: i32,
    pub frame: i64,
    pub linked: bool,
    pub server_flags: i64,
    pub single_client: i64,
    pub inline_model: Option<i64>,
    pub origin: Vec3,
    pub angles: Vec3,
    pub is_client: bool,
}

/// One copied client row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentationClient {
    pub actor: ActorId,
    pub slot: i64,
    pub command_time: i64,
    pub origin: Vec3,
}

/// `Q3SourcePresentationState` in `q3/presentation.ts` (copies source
/// state for cgame/network consumers; owns no authoritative state).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourcePresentationState {
    pub product: String,
    pub time: i64,
    pub entities: Vec<Q3PresentationEntity>,
    pub clients: Vec<Q3PresentationClient>,
    pub config_strings: Vec<(i64, String)>,
}

/// One copied entity row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentationEntity {
    pub actor: ActorId,
    pub e_type: i32,
    pub e_flags: i32,
    pub model_index: i64,
    pub weapon: i32,
    pub frame: i64,
    pub origin: Vec3,
    pub linked: bool,
    pub server_flags: i64,
    pub single_client: i64,
}

/// `q3PoolPresentationState` in `q3/presentation.ts`: copies in-use pool
/// rows, records client rows, and collects non-empty configstrings 0..1024.
pub fn q3_pool_presentation_state(
    pool: &[Q3PoolRow],
    product: &str,
    time: i64,
    config_strings: &dyn Fn(i64) -> String,
) -> Q3SourcePresentationState {
    let mut entities = Vec::new();
    let mut clients = Vec::new();
    for row in pool {
        if !row.in_use {
            continue;
        }
        entities.push(Q3PresentationEntity {
            actor: row.actor.clone(),
            e_type: row.e_type,
            e_flags: row.e_flags,
            model_index: row.model_index,
            weapon: row.weapon,
            frame: row.frame,
            origin: row.origin,
            linked: row.linked,
            server_flags: row.server_flags,
            single_client: row.single_client,
        });
        if row.is_client {
            clients.push(Q3PresentationClient {
                actor: row.actor.clone(),
                slot: row.slot,
                command_time: time,
                origin: row.origin,
            });
        }
    }
    let mut config = Vec::new();
    for index in 0..1024 {
        let value = config_strings(index);
        if !value.is_empty() {
            config.push((index, value));
        }
    }
    Q3SourcePresentationState {
        product: product.to_string(),
        time,
        entities,
        clients,
        config_strings: config,
    }
}

/// One renderer model row (`SimulationPresentation` for family `q3`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ModelPresentation {
    pub actor: ActorId,
    pub path: String,
    pub frame: i64,
    pub effects: i32,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// `q3PoolModels` in `q3/presentation.ts`: model access for the shared
/// renderer. Item world models need the item registry (injected as
/// `item_models`); sprites, trails, and portals stay with cgame state.
pub fn q3_pool_models(
    pool: &[Q3PoolRow],
    item_models: &dyn Fn(i64) -> Vec<&'static str>,
    config_strings: &dyn Fn(i64) -> String,
) -> Vec<Q3ModelPresentation> {
    let mut presentations = Vec::new();
    for row in pool {
        if !row.in_use
            || row.is_client
            || !row.linked
            || row.server_flags & SV_NOCLIENT as i64 != 0
            || row.e_flags & EF_HIDDEN_SOURCE != 0
        {
            continue;
        }
        let mut owned_paths: Vec<String> = Vec::new();
        let paths: Vec<Option<&str>> = match Q3EntityType::from_raw(row.e_type) {
            Q3EntityType::Item => item_models(row.model_index).into_iter().map(Some).collect(),
            Q3EntityType::Missile | Q3EntityType::Grapple => vec![missile_model(row.weapon)],
            _ if row.inline_model.is_some() => {
                owned_paths.push(format!("*{}", row.inline_model.unwrap()));
                vec![Some(owned_paths.last().map(String::as_str).unwrap())]
            }
            _ => {
                if row.model_index > 0 {
                    let stored = config_strings(32 + row.model_index);
                    if stored.is_empty() {
                        Vec::new()
                    } else {
                        owned_paths.push(stored);
                        vec![Some(owned_paths.last().map(String::as_str).unwrap())]
                    }
                } else {
                    Vec::new()
                }
            }
        };
        for path in paths {
            if let Some(path) = path {
                if !path.is_empty() {
                    presentations.push(Q3ModelPresentation {
                        actor: row.actor.clone(),
                        path: path.to_string(),
                        frame: row.frame,
                        effects: row.e_flags,
                        origin: row.origin,
                        angles: row.angles,
                    });
                }
            }
        }
    }
    presentations
}

#[cfg(test)]
mod q3_engine_world_tests {
    use super::*;

    #[test]
    fn missile_table() {
        assert_eq!(missile_model(5), Some("models/ammo/rocket/rocket.md3"));
        assert_eq!(missile_model(10), Some("models/ammo/rocket/rocket.md3"));
        assert_eq!(missile_model(9), Some("models/weaphits/bfg.md3"));
        assert_eq!(missile_model(1), None);
    }

    #[test]
    fn pool_filters_hidden_and_client_rows() {
        let pool = vec![
            Q3PoolRow {
                slot: 0,
                in_use: true,
                actor: actor(1),
                e_type: 3,
                e_flags: 0,
                model_index: 0,
                weapon: 5,
                frame: 0,
                linked: true,
                server_flags: 0,
                single_client: 0,
                inline_model: None,
                origin: Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                is_client: false,
            },
            Q3PoolRow {
                slot: 1,
                in_use: true,
                actor: actor(2),
                e_type: 3,
                e_flags: EF_HIDDEN_SOURCE,
                model_index: 0,
                weapon: 5,
                frame: 0,
                linked: true,
                server_flags: 0,
                single_client: 0,
                inline_model: None,
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                is_client: false,
            },
            Q3PoolRow {
                slot: 2,
                in_use: true,
                actor: actor(3),
                e_type: 3,
                e_flags: 0,
                model_index: 0,
                weapon: 5,
                frame: 0,
                linked: true,
                server_flags: 0,
                single_client: 0,
                inline_model: None,
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                is_client: true,
            },
        ];
        let models = q3_pool_models(&pool, &|_| Vec::new(), &|_| String::new());
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].path, "models/ammo/rocket/rocket.md3");
    }

    fn actor(slot: u32) -> ActorId {
        quake_contracts::identity::create_identity_owner("q3-engine-world-test").actor(slot, 1)
    }
}
