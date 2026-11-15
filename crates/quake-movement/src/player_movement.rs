// SPDX-License-Identifier: GPL-2.0-or-later
//! Player movement selection helpers.
//! Port of `src/app/bootstrap/simulation/player-movement.ts`
//! (`playerTracePolicy`, `playerStandingBounds`, `playerPostures`,
//! `playerCrouchedBounds`, `selectedMovementProfile`,
//! `playerMovementEnvironment`, `relocated`) with the app-level
//! `MovementPlayer` reduced to narrow parameter structs.
//! Provider construction stays host-side.

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{MovementEnvironment, MovementProfile, MovementState};
use quake_contracts::scene_trace::{LeafContentsKind, Q1MoveKind, TracePolicy};

fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

/// `relocated`: rebase a state on a new origin/velocity.
pub fn relocated(state: &MovementState, origin: Vec3, velocity: Vec3) -> MovementState {
    match state {
        MovementState::Q1Netquake(s) => MovementState::Q1Netquake(quake_contracts::movement::Q1MovementState {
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
        }),
        MovementState::Q1Quakeworld(s) => MovementState::Q1Quakeworld(quake_contracts::movement::QwMovementState {
            origin,
            velocity,
            angles: s.angles,
            old_buttons: s.old_buttons,
            water_jump_time_seconds: s.water_jump_time_seconds,
            dead: s.dead,
            spectator: s.spectator,
            ground: s.ground.clone(),
        }),
        MovementState::Q2Classic(s) => MovementState::Q2Classic(quake_contracts::protocol::Q2MovementState {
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
        }),
        MovementState::Q2Rerelease(s) => MovementState::Q2Rerelease(quake_contracts::protocol::Q2RereleaseMovementState {
            state_type: s.state_type,
            origin,
            velocity,
            flags: s.flags,
            time_milliseconds: s.time_milliseconds,
            gravity: s.gravity,
            delta_angles: s.delta_angles,
            view_height: s.view_height,
        }),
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
            invulnerable: source.invulnerable || invulnerable,
            gravity_multiplier: if state_is_q3 { 1.0 } else { source.gravity_multiplier },
            speed_multiplier: speed_multiplier.or(source.speed_multiplier),
            ..source
        },
    }
}

#[cfg(test)]
mod player_movement_tests {
    use super::*;
    use quake_contracts::movement::{MovementProfileFields, Q1MovementEdition, Q1MovementParameters};
    use quake_contracts::numeric::NumericProfile;

    fn profile() -> MovementProfile {
        MovementProfile::Q1Netquake(quake_contracts::movement::Q1MovementProfile {
            fields: MovementProfileFields {
                id: "q1".to_string(),
                clock: quake_contracts::time::ClockProfile::default(),
                numeric: NumericProfile::q1_donor(),
            },
            edition: Q1MovementEdition::Classic,
            parameters: Q1MovementParameters {
                gravity: 800.0,
                stop_speed: 0.0,
                max_speed: 0.0,
                spectator_max_speed: 0.0,
                accelerate: 0.0,
                air_accelerate: 0.0,
                water_accelerate: 0.0,
                friction: 0.0,
                water_friction: 0.0,
                entity_gravity: 0.0,
            },
            edge_friction: 0.0,
            no_clip_angle_hack: false,
        })
    }

    #[test]
    fn policies_and_bounds() {
        let policy = player_trace_policy(&profile(), None);
        assert!(matches!(policy, TracePolicy::Q1 { .. }));
        let standing = player_standing_bounds("q2");
        assert_eq!(standing.max.z, 32.0);
        let q3 = player_standing_bounds("q3");
        assert_eq!(q3.min.x, -15.0);
        let crouched = player_crouched_bounds("q2", &standing);
        assert_eq!(crouched.max.z, 4.0);
        let postures = player_postures("q3", &q3);
        assert_eq!(postures.standing_view_height, 26.0);
    }

    #[test]
    fn profile_selection_applies_gravity() {
        let selected = selected_movement_profile(profile(), 1000.0, None, None);
        assert!(matches!(selected, MovementProfile::Q1Netquake(ref p) if p.parameters.gravity == 1000.0));
        let env = player_movement_environment(None, 1.0, false, true, 1.0, 100, false);
        assert!(env.flight);
        assert_eq!(env.gravity_multiplier, 1.0);
    }
}
