// SPDX-License-Identifier: GPL-2.0-or-later
//! Player movement selection helpers.
//! Port of `src/app/bootstrap/simulation/player-movement.ts`
//! (`LocomotionPlayer`, `capturePlayerLocomotion`,
//! `playerLocomotionMatches`, `locomotionTemplate`,
//! `PlayerMovementHooks`, `playerTracePolicy`, `playerStandingBounds`,
//! `playerPostures`, `playerCrouchedBounds`, `selectedMovementProfile`,
//! `playerMovementEnvironment`, `movementObservation`, `relocated`) with
//! the app-level `MovementPlayer` reduced to narrow parameter structs.
//! Provider construction stays host-side.

use quake_contracts::content::GameFamily;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    MovementEffect, MovementEnvironment, MovementOutcome, MovementProfile, MovementResult,
    MovementState, Q2RereleaseMovementResult,
};
use quake_contracts::scene_trace::{LeafContentsKind, Q1MoveKind, TraceHit, TracePolicy};

use crate::constants::EntityEvent;

use crate::context::MovementOptions;
use crate::q2_rerelease::RereleaseMovementContext;
use crate::q3_provider::Q3MovementHooks;

fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

/// `relocated`: rebase a state on a new origin/velocity.
pub fn relocated(state: &MovementState, origin: Vec3, velocity: Vec3) -> MovementState {
    match state {
        MovementState::Q1Netquake(s) => {
            MovementState::Q1Netquake(quake_contracts::movement::Q1MovementState {
                origin,
                velocity,
                angles: s.angles,
                old_origin: s.old_origin,
                angular_velocity: s.angular_velocity,
                view_angles: s.view_angles,
                punch_angles: s.punch_angles,
                move_type: s.move_type,
                flags: s.flags,
                ground: s.ground.clone(),
                water_level: s.water_level,
                water_type: s.water_type,
                teleport_time_seconds: s.teleport_time_seconds,
                water_jump_direction: s.water_jump_direction,
                ideal_pitch: s.ideal_pitch,
                fix_angle: s.fix_angle,
                health: s.health,
            })
        }
        MovementState::Q1Quakeworld(s) => {
            MovementState::Q1Quakeworld(quake_contracts::movement::QwMovementState {
                origin,
                velocity,
                angles: s.angles,
                old_buttons: s.old_buttons,
                water_jump_time_seconds: s.water_jump_time_seconds,
                dead: s.dead,
                spectator: s.spectator,
                ground: s.ground.clone(),
            })
        }
        MovementState::Q2Classic(s) => {
            MovementState::Q2Classic(quake_contracts::protocol::Q2MovementState {
                state_type: s.state_type,
                origin_eighths: [
                    (origin.x * 8.0).trunc() as i32,
                    (origin.y * 8.0).trunc() as i32,
                    (origin.z * 8.0).trunc() as i32,
                ],
                velocity_eighths: [
                    (velocity.x * 8.0).trunc() as i32,
                    (velocity.y * 8.0).trunc() as i32,
                    (velocity.z * 8.0).trunc() as i32,
                ],
                flags: s.flags,
                time_eight_milliseconds: s.time_eight_milliseconds,
                gravity: s.gravity,
                delta_angle_shorts: s.delta_angle_shorts,
            })
        }
        MovementState::Q2Rerelease(s) => {
            MovementState::Q2Rerelease(quake_contracts::protocol::Q2RereleaseMovementState {
                state_type: s.state_type,
                origin,
                velocity,
                flags: s.flags,
                time_milliseconds: s.time_milliseconds,
                gravity: s.gravity,
                delta_angles: s.delta_angles,
                view_height: s.view_height,
            })
        }
        MovementState::Q3(s) => {
            let mut moved = s.clone();
            moved.origin = origin;
            moved.velocity = velocity;
            MovementState::Q3(moved)
        }
    }
}

/// `playerTracePolicy`.
pub fn player_trace_policy(profile: &MovementProfile, trace_mask: Option<i32>) -> TracePolicy {
    match profile {
        MovementProfile::Q1Netquake(_) | MovementProfile::Q1Quakeworld(_) => TracePolicy::Q1 {
            movement: Q1MoveKind::Normal,
            hull: None,
            derived: false,
        },
        MovementProfile::Q2Classic(_) => TracePolicy::Q2 {
            contents_mask: 0x0201_0003,
            leaf_contents: LeafContentsKind::Stored,
        },
        MovementProfile::Q2Rerelease(_) => TracePolicy::Q2 {
            contents_mask: 0x0201_0003,
            leaf_contents: LeafContentsKind::Merged,
        },
        MovementProfile::Q3(_) => TracePolicy::Q3 {
            contents_mask: trace_mask.unwrap_or(0x0201_0001),
            curves: true,
            player_curve_clip: true,
        },
    }
}

/// `playerStandingBounds`.
pub fn player_standing_bounds(character: &str) -> Bounds {
    if character == "q3" {
        Bounds {
            min: vec3(-15.0, -15.0, -24.0),
            max: vec3(15.0, 15.0, 32.0),
        }
    } else {
        Bounds {
            min: vec3(-16.0, -16.0, -24.0),
            max: vec3(16.0, 16.0, 32.0),
        }
    }
}

/// `Q3Postures` (`movement/q3/types.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3Postures {
    pub standing_view_height: f32,
    pub crouched: (Bounds, f32),
    pub dead: (Bounds, f32),
    pub invulnerability_expanded: Bounds,
}

/// `Q3_SOURCE_POSTURES`: standing eye 26, source crouch/dead bounds.
pub fn q3_source_postures() -> Q3Postures {
    let min = vec3(-15.0, -15.0, -24.0);
    Q3Postures {
        standing_view_height: 26.0,
        crouched: (
            Bounds {
                min,
                max: vec3(15.0, 15.0, 16.0),
            },
            12.0,
        ),
        dead: (
            Bounds {
                min,
                max: vec3(15.0, 15.0, -8.0),
            },
            -16.0,
        ),
        invulnerability_expanded: Bounds {
            min: vec3(-42.0, -42.0, -42.0),
            max: vec3(42.0, 42.0, 42.0),
        },
    }
}

/// `playerPostures` (character constant eye height; the player's
/// current view height is deliberately not snapshotted).
pub fn player_postures(character: &str, standing: &Bounds) -> Q3Postures {
    if character == "q3" {
        q3_source_postures()
    } else {
        let source = q3_source_postures();
        Q3Postures {
            standing_view_height: 22.0,
            crouched: (
                Bounds {
                    min: standing.min,
                    max: vec3(standing.max.x, standing.max.y, 4.0),
                },
                -2.0,
            ),
            dead: (
                Bounds {
                    min: standing.min,
                    max: vec3(standing.max.x, standing.max.y, -8.0),
                },
                -16.0,
            ),
            invulnerability_expanded: source.invulnerability_expanded,
        }
    }
}

/// `playerCrouchedBounds`.
pub fn player_crouched_bounds(character: &str, standing: &Bounds) -> Bounds {
    player_postures(character, standing).crouched.0
}

/// Source movement overrides (`sourceMovement`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SourceMovement {
    pub trace_mask: Option<i32>,
    pub fixed_msec: Option<i32>,
    pub no_footsteps: bool,
    pub ladders: Option<bool>,
}

/// Q2 movement config overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2MovementConfig {
    pub air_accelerate: f32,
    pub n64_physics: bool,
}

/// `LocomotionPlayer` (`Pick<MovementPlayer, ...>`): the locomotion-owned
/// subset that moves together when the player's movement settings change.
#[derive(Clone, Debug, PartialEq)]
pub struct LocomotionPlayer {
    pub profile: MovementProfile,
    pub standing_bounds: Bounds,
    pub source_movement: Option<SourceMovement>,
    pub character: GameFamily,
    pub world_gravity: f32,
    pub q2_movement_config: Option<Q2MovementConfig>,
    pub flight: bool,
}

/// `capturePlayerLocomotion`: the fields move together as one value.
pub fn capture_player_locomotion(player: &LocomotionPlayer) -> LocomotionPlayer {
    player.clone()
}

/// `playerLocomotionMatches`: compares the locomotion-owned fields,
/// with the same optional-chaining semantics for the Q2 config and the
/// source movement (`None` equals `None`; any set-vs-unset mismatch fails).
pub fn player_locomotion_matches(player: &LocomotionPlayer, previous: &LocomotionPlayer) -> bool {
    player.flight == previous.flight
        && player.profile == previous.profile
        && player.character == previous.character
        && player.standing_bounds == previous.standing_bounds
        && player.world_gravity == previous.world_gravity
        && player
            .q2_movement_config
            .map(|config| config.air_accelerate)
            == previous
                .q2_movement_config
                .map(|config| config.air_accelerate)
        && player.q2_movement_config.map(|config| config.n64_physics)
            == previous.q2_movement_config.map(|config| config.n64_physics)
        && player.source_movement.map(|source| source.trace_mask)
            == previous.source_movement.map(|source| source.trace_mask)
        && player.source_movement.map(|source| source.fixed_msec)
            == previous.source_movement.map(|source| source.fixed_msec)
        && player.source_movement.map(|source| source.no_footsteps)
            == previous.source_movement.map(|source| source.no_footsteps)
        && player.source_movement.map(|source| source.ladders)
            == previous.source_movement.map(|source| source.ladders)
}

/// `locomotionTemplate`: template defaults for the locomotion player.
/// The caller resolves `character` / `profile` from the executable recipe
/// host-side (`providerFamily(recipe.character.definition.provider)`,
/// `movementProfile(recipe)`); the template itself only supplies the
/// defaults: no source movement, no Q2 config, gravity 800, no flight,
/// and the character's standing bounds.
pub fn locomotion_template(character: GameFamily, profile: MovementProfile) -> LocomotionPlayer {
    LocomotionPlayer {
        profile,
        standing_bounds: player_standing_bounds(character.as_str()),
        source_movement: None,
        character,
        world_gravity: 800.0,
        q2_movement_config: None,
        flight: false,
    }
}

/// `PlayerMovementHooks`: the per-family hook bundle the provider factory
/// consumes (`createPlayerMovementProvider`'s `hooks` argument).
pub struct PlayerMovementHooks<'a> {
    pub native_quakeworld: bool,
    pub publish_posture: Option<&'a (dyn Fn(Bounds, f32) + 'a)>,
    pub q1: MovementOptions<'a>,
    pub q2: RereleaseMovementContext,
    pub q3: Q3MovementHooks<'a>,
}

/// `selectedMovementProfile`.
pub fn selected_movement_profile(
    profile: MovementProfile,
    world_gravity: f32,
    source: Option<SourceMovement>,
    q2: Option<Q2MovementConfig>,
) -> MovementProfile {
    match profile {
        MovementProfile::Q1Netquake(mut profile) => {
            profile.parameters.gravity = world_gravity;
            MovementProfile::Q1Netquake(profile)
        }
        MovementProfile::Q1Quakeworld(mut profile) => {
            profile.parameters.gravity = world_gravity;
            MovementProfile::Q1Quakeworld(profile)
        }
        MovementProfile::Q3(mut profile) => {
            if let Some(source) = source {
                profile.fixed_milliseconds = source.fixed_msec;
                profile.no_footsteps = source.no_footsteps;
                profile.ladders = Some(source.ladders.unwrap_or(true));
            }
            MovementProfile::Q3(profile)
        }
        MovementProfile::Q2Classic(mut profile) => {
            if let Some(q2) = q2 {
                profile.air_accelerate = q2.air_accelerate;
            }
            MovementProfile::Q2Classic(profile)
        }
        MovementProfile::Q2Rerelease(mut profile) => {
            if let Some(q2) = q2 {
                profile.air_accelerate = q2.air_accelerate;
                profile.n64_physics = q2.n64_physics;
            }
            MovementProfile::Q2Rerelease(profile)
        }
    }
}

/// `playerMovementEnvironment`.
pub fn player_movement_environment(
    source_environment: Option<MovementEnvironment>,
    gravity_multiplier: f32,
    state_is_q3: bool,
    flight: bool,
    movement_speed_multiplier: f32,
    health: i32,
    invulnerable: bool,
) -> MovementEnvironment {
    let speed_multiplier = if movement_speed_multiplier == 1.0 {
        None
    } else {
        Some(movement_speed_multiplier)
    };
    let gravity = if state_is_q3 { 1.0 } else { gravity_multiplier };
    match source_environment {
        None => MovementEnvironment {
            client_outputs: None,
            speed_multiplier,
            pose: None,
            health,
            flight: flight && health > 0,
            haste: false,
            invulnerable,
            gravity_multiplier: gravity,
        },
        Some(source) => MovementEnvironment {
            flight: (source.flight || flight) && health > 0,
            health,
            invulnerable: source.invulnerable || invulnerable,
            gravity_multiplier: if state_is_q3 {
                1.0
            } else {
                source.gravity_multiplier
            },
            speed_multiplier: speed_multiplier.or(source.speed_multiplier),
            ..source
        },
    }
}

/// `movementObservation` medium: dry ground or the liquid filling it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementMedium {
    Dry,
    Slime,
    Lava,
    Water,
}

/// `movementObservation`: the active movement result projected down to the
/// fields gameplay predicates read (origin, grounded, medium, damaging
/// fall). Returns `None` for an actor-removed outcome, which the TS type
/// excludes up front.
pub struct MovementObservation {
    pub origin: Vec3,
    pub grounded: bool,
    pub medium: MovementMedium,
    pub damaging_fall: bool,
}

pub fn movement_observation(result: &MovementResult) -> Option<MovementObservation> {
    let (fields, q1_kind, origin) = match result {
        MovementResult::Q1Netquake(MovementOutcome::Active { fields, state }) => {
            (fields, true, state.origin)
        }
        MovementResult::Q1Quakeworld(MovementOutcome::Active { fields, state }) => {
            (fields, true, state.origin)
        }
        MovementResult::Q2Classic(MovementOutcome::Active { fields, state }) => (
            fields,
            false,
            vec3(
                state.origin_eighths[0] as f32 / 8.0,
                state.origin_eighths[1] as f32 / 8.0,
                state.origin_eighths[2] as f32 / 8.0,
            ),
        ),
        MovementResult::Q2Rerelease(Q2RereleaseMovementResult::Active {
            fields, state, ..
        }) => (fields, false, state.origin),
        MovementResult::Q3(MovementOutcome::Active { fields, state }) => {
            (fields, false, state.origin)
        }
        _ => return None,
    };
    let medium = if fields.water_level == 0 {
        MovementMedium::Dry
    } else if q1_kind {
        match fields.water_type {
            -4 => MovementMedium::Slime,
            -5 => MovementMedium::Lava,
            _ => MovementMedium::Water,
        }
    } else if fields.water_type & 16 != 0 {
        MovementMedium::Slime
    } else if fields.water_type & 8 != 0 {
        MovementMedium::Lava
    } else {
        MovementMedium::Water
    };
    let damaging_fall = fields.effects.iter().any(|effect| match &effect.effect {
        MovementEffect::Event(event) => matches!(
            EntityEvent::from_i32(event.event),
            Some(EntityEvent::FallMedium) | Some(EntityEvent::FallFar)
        ),
        _ => false,
    });
    Some(MovementObservation {
        origin,
        grounded: !matches!(fields.ground, TraceHit::None),
        medium,
        damaging_fall,
    })
}
