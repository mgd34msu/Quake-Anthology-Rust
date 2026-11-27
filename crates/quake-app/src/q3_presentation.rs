// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation model projection.
//! Port of `q3PoolModels` from
//! `src/app/bootstrap/simulation/q3/presentation.ts`.

use quake_content::{evaluate_trajectory, item_at, Trajectory, TrajectoryType};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::protocol::{Q3EntityState, Q3Trajectory};

use crate::scores::missile_model;

/// `EntityType.ET_ITEM` / `ET_MISSILE` / `ET_GRAPPLE`.
pub const ET_ITEM: i32 = 2;
/// `EntityType.ET_MISSILE`.
pub const ET_MISSILE: i32 = 3;
/// `EntityType.ET_GRAPPLE`.
pub const ET_GRAPPLE: i32 = 11;

/// Q3 entity input to the model projection.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentationEntity {
    pub actor: ActorId,
    pub state: Q3EntityState,
    pub inuse: bool,
    pub client: bool,
    pub linked: bool,
    pub no_client: bool,
    pub inline_model: Option<i32>,
}

/// Q3 model presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ModelPresentation {
    pub actor: ActorId,
    pub content: String,
    pub family: String,
    pub render_owner: String,
    pub path: String,
    pub frame: i32,
    pub old_frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub scale: f32,
    pub visible: bool,
    pub view_weapon: bool,
}

fn trajectory(trajectory: &Q3Trajectory) -> Trajectory {
    Trajectory {
        tr_type: match trajectory.kind.as_str() {
            "interpolate" => TrajectoryType::Interpolate,
            "linear" => TrajectoryType::Linear,
            "linear-stop" => TrajectoryType::LinearStop,
            "sine" => TrajectoryType::Sine,
            "gravity" => TrajectoryType::Gravity,
            _ => TrajectoryType::Stationary,
        },
        time: trajectory.time_milliseconds,
        duration: trajectory.duration_milliseconds,
        base: trajectory.base,
        delta: trajectory.delta,
    }
}

/// Q3 source-pool entity for presentation state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PoolEntity {
    pub actor: ActorId,
    pub state: Q3EntityState,
    pub inuse: bool,
    pub client: Option<quake_content::PlayerStateRecord>,
    pub origin: Vec3,
    pub linked: bool,
    pub server_flags: i32,
    pub single_client: i32,
}

/// One projected source-pool entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourcePresentationEntity {
    pub actor: ActorId,
    pub state: Q3EntityState,
    pub origin: Vec3,
    pub linked: bool,
    pub server_flags: i32,
    pub single_client: i32,
}

/// One projected source-pool client.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourcePresentationClient {
    pub actor: ActorId,
    pub slot: i32,
    pub state: quake_content::PlayerStateRecord,
}

/// Copied source presentation state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourcePresentationState {
    pub product: String,
    pub time: i64,
    pub entities: Vec<Q3SourcePresentationEntity>,
    pub clients: Vec<Q3SourcePresentationClient>,
    pub configstrings: Vec<(i32, String)>,
}

/// `q3PoolPresentationState`.
pub fn q3_pool_presentation_state(
    entities: &[Q3PoolEntity],
    product: &str,
    time: i64,
    configstrings: &dyn Fn(i32) -> String,
) -> Q3SourcePresentationState {
    let mut projected_entities = Vec::new();
    let mut clients = Vec::new();
    for (slot, entity) in entities.iter().enumerate() {
        if !entity.inuse {
            continue;
        }
        projected_entities.push(Q3SourcePresentationEntity {
            actor: entity.actor.clone(),
            state: entity.state.clone(),
            origin: entity.origin,
            linked: entity.linked,
            server_flags: entity.server_flags,
            single_client: entity.single_client,
        });
        if let Some(state) = &entity.client {
            clients.push(Q3SourcePresentationClient {
                actor: entity.actor.clone(),
                slot: slot as i32,
                state: state.clone(),
            });
        }
    }
    let mut strings = Vec::new();
    for index in 0..1024 {
        let value = configstrings(index);
        if !value.is_empty() {
            strings.push((index, value));
        }
    }
    Q3SourcePresentationState {
        product: product.to_string(),
        time,
        entities: projected_entities,
        clients,
        configstrings: strings,
    }
}

/// `q3PoolModels`.
pub fn q3_pool_models(
    entities: &[Q3PresentationEntity],
    product: &str,
    time_milliseconds: i32,
    content: &str,
    configstrings: &dyn Fn(i32) -> String,
) -> Vec<Q3ModelPresentation> {
    let mut presentations = Vec::new();
    for entity in entities {
        let state = &entity.state;
        if !entity.inuse
            || entity.client
            || !entity.linked
            || entity.no_client
            || (state.flags & 0x80) != 0
        {
            continue;
        }
        let paths: Vec<Option<String>> = if state.state_type == ET_ITEM {
            item_at(product, state.model_index as usize)
                .world_models
                .iter()
                .map(|model| model.map(str::to_string))
                .collect()
        } else if state.state_type == ET_MISSILE || state.state_type == ET_GRAPPLE {
            vec![missile_model(state.weapon as i64).map(str::to_string)]
        } else if let Some(index) = entity.inline_model {
            vec![Some(format!("*{index}"))]
        } else if state.model_index > 0 {
            vec![Some(configstrings(32 + state.model_index))]
        } else {
            Vec::new()
        };
        for path in paths.into_iter().flatten() {
            if path.is_empty() {
                continue;
            }
            presentations.push(Q3ModelPresentation {
                actor: entity.actor.clone(),
                content: content.to_string(),
                family: "q3".to_string(),
                render_owner: "source-client".to_string(),
                path,
                frame: state.frame,
                old_frame: state.frame,
                skin: 0,
                effects: state.flags,
                render_flags: 0,
                origin: evaluate_trajectory(&trajectory(&state.position), time_milliseconds),
                angles: evaluate_trajectory(
                    &trajectory(&state.angular_position),
                    time_milliseconds,
                ),
                scale: 1.0,
                visible: true,
                view_weapon: false,
            });
        }
    }
    presentations
}
