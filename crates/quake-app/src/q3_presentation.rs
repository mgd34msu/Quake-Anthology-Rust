// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation model projection.
//! Port of `q3PoolModels` from
//! `src/app/bootstrap/simulation/q3/presentation.ts`.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::protocol::{Q3EntityState, Q3Trajectory};
use quake_content::{evaluate_trajectory, item_at, Trajectory, TrajectoryType};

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
        if !entity.inuse || entity.client || !entity.linked || entity.no_client || (state.flags & 0x80) != 0 {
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
                angles: evaluate_trajectory(&trajectory(&state.angular_position), time_milliseconds),
                scale: 1.0,
                visible: true,
                view_weapon: false,
            });
        }
    }
    presentations
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn test_state(overrides: impl Fn(&mut Q3EntityState)) -> Q3EntityState {
        let mut state = Q3EntityState {
            number: 1,
            state_type: 0,
            flags: 0,
            position: Q3Trajectory {
                kind: "stationary".to_string(),
                time_milliseconds: 0,
                duration_milliseconds: 0,
                base: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                delta: Vec3::default(),
            },
            angular_position: Q3Trajectory {
                kind: "stationary".to_string(),
                time_milliseconds: 0,
                duration_milliseconds: 0,
                base: Vec3::default(),
                delta: Vec3::default(),
            },
            time_milliseconds: 0,
            time2_milliseconds: 0,
            origin: Vec3::default(),
            origin2: Vec3::default(),
            angles: Vec3::default(),
            angles2: Vec3::default(),
            other_entity_number: 0,
            other_entity_number2: 0,
            ground_entity_number: 0,
            constant_light: 0,
            loop_sound: 0,
            model_index: 1,
            model_index2: 0,
            client_number: 0,
            frame: 2,
            solid: 0,
            event: 0,
            event_parameter: 0,
            powerups: 0,
            weapon: 0,
            legs_animation: 0,
            torso_animation: 0,
            generic1: 0,
        };
        overrides(&mut state);
        state
    }

    fn make_entity(actor: ActorId, state: Q3EntityState) -> Q3PresentationEntity {
        Q3PresentationEntity { actor, state, inuse: true, client: false, linked: true, no_client: false, inline_model: None }
    }

    #[test]
    fn pool_presentation_state_projects_active_entities_and_strings() {
        use quake_content::PlayerStateRecord;
        let owner = create_identity_owner("presentation-pool");
        let actor = owner.actor(0, 0);
        let pool = Q3PoolEntity {
            actor: actor.clone(),
            state: test_state(|_| {}),
            inuse: true,
            client: Some(PlayerStateRecord::new("baseq3", 0, 0, 0)),
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            linked: true,
            server_flags: 4,
            single_client: 5,
        };
        let state = q3_pool_presentation_state(
            &[pool.clone()],
            "baseq3",
            100,
            &|index| if index == 2 { "map".to_string() } else { String::new() },
        );
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities[0].origin, pool.origin);
        assert_eq!(state.clients.len(), 1);
        assert_eq!(state.clients[0].slot, 0);
        assert_eq!(state.configstrings, vec![(2, "map".to_string())]);
    }

    #[test]
    fn inline_model_projects_before_configstring() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let mut entity = make_entity(actor.clone(), test_state(|_| {}));
        entity.inline_model = Some(7);
        let presentations = q3_pool_models(&[entity], "baseq3", 0, "q3:base:id1:1", &|_| "unused".to_string());
        assert_eq!(presentations.len(), 1);
        assert_eq!(presentations[0].path, "*7");
        assert_eq!(presentations[0].actor, actor);
    }

    #[test]
    fn item_projects_item_world_model() {
        let owner = create_identity_owner("test");
        let entity = make_entity(
            owner.actor(0, 0),
            test_state(|state| state.state_type = ET_ITEM),
        );
        let presentations = q3_pool_models(&[entity], "baseq3", 0, "q3:base:id1:1", &|_| "unused".to_string());
        assert_eq!(presentations.len(), 2);
        assert_eq!(presentations[0].path, "models/powerups/armor/shard.md3");
    }

    #[test]
    fn missile_projects_weapon_model() {
        let owner = create_identity_owner("test");
        let entity = make_entity(
            owner.actor(0, 0),
            test_state(|state| {
                state.state_type = ET_MISSILE;
                state.weapon = 5;
            }),
        );
        let presentations = q3_pool_models(&[entity], "baseq3", 0, "q3:base:id1:1", &|_| "unused".to_string());
        assert_eq!(presentations.len(), 1);
        assert_eq!(presentations[0].path, "models/ammo/rocket/rocket.md3");
    }

    #[test]
    fn configstring_model_and_visibility_filter() {
        let owner = create_identity_owner("test");
        let entity = make_entity(owner.actor(0, 0), test_state(|state| state.model_index = 3));
        let presentations = q3_pool_models(&[entity], "baseq3", 0, "q3:base:id1:1", &|index| {
            if index == 35 { "models/map/model.md3".to_string() } else { String::new() }
        });
        assert_eq!(presentations.len(), 1);
        assert_eq!(presentations[0].path, "models/map/model.md3");

        let mut hidden = make_entity(owner.actor(0, 1), test_state(|_| {}));
        hidden.no_client = true;
        assert!(q3_pool_models(&[hidden], "baseq3", 0, "q3:base:id1:1", &|_| "unused".to_string()).is_empty());
    }
}
