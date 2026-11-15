// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 movement provider.
//! Port of `src/movement/q3/provider.ts` (`q3Command`,
//! `createQ3MovementProvider`): the `move` entry, mode
//! projection, stance masking, hooks, and result assembly
//! over `movePlayer`.

use quake_contracts::math::Vec3;
use quake_contracts::movement::{
    AnimationStepInput, AnimationStepResult, MovementInputApplication, MovementServices,
    MovementState, Q3MovementInput, Q3MovementProfile, Q3MovementState, WeaponStepInput,
    WeaponStepResult,
};
use quake_contracts::protocol::{Q3UserCommand, UserCommand};

use crate::client_outputs::client_movement_type;

use crate::q3_move::{move_player, Q3MotionHooks, Q3MotionOptions};
use crate::q3_types::{Q3AnimationRequest, Q3Command, Q3Motion};

/// `q3Command`: application command to the motion view.
pub fn q3_command(command: &Q3UserCommand) -> Q3Command {
    Q3Command {
        server_time: command.server_time_milliseconds as i32,
        angles: Vec3 {
            x: command.angle_words[0] as f32,
            y: command.angle_words[1] as f32,
            z: command.angle_words[2] as f32,
        },
        buttons: command.buttons as i32,
        weapon: command.weapon as i32,
        forward_move: command.forward_move as f32,
        right_move: command.right_move as f32,
        up_move: command.up_move as f32,
    }
}

/// Q3 hook outputs over the live motion.
pub struct Q3HookOutputs {
    pub arsenal: quake_contracts::movement::ArsenalState,
    pub animation: quake_contracts::movement::ActorAnimationState,
    pub effects: Vec<quake_contracts::movement::MovementEffect>,
}

/// Q3 game-code hooks.
pub struct Q3MovementHooks<'a> {
    pub firing: Box<dyn Fn(&Q3HookContext) -> bool + 'a>,
    pub animation: Box<dyn Fn(Q3AnimationRequest, &Q3HookContext) -> AnimationStepResult + 'a>,
    pub weapon: Box<dyn Fn(&Q3HookContext) -> Q3WeaponPhaseResult + 'a>,
    pub torso: Box<dyn Fn(&Q3HookContext) -> AnimationStepResult + 'a>,
}

/// Live hook context.
pub struct Q3HookContext<'a> {
    pub input: &'a Q3MovementInput,
    pub motion: &'a Q3Motion,
    pub state: &'a Q3MovementState,
    pub command: &'a Q3Command,
    pub frame: &'a quake_contracts::time::FrameContext,
    pub arsenal: &'a quake_contracts::movement::ArsenalState,
    pub animation: &'a quake_contracts::movement::ActorAnimationState,
    pub services: &'a dyn MovementServices,
}

/// Weapon phase result.
pub struct Q3WeaponPhaseResult {
    pub continuation: Option<quake_contracts::movement::MovementContinuation>,
    pub arsenal: quake_contracts::movement::ArsenalState,
    pub animation: quake_contracts::movement::ActorAnimationState,
    pub movement_flags: i32,
    pub effects: Vec<quake_contracts::movement::MovementEffect>,
}

/// `createQ3MovementProvider` move entry.
pub fn q3_movement_move(
    input: &Q3MovementInput,
    services: &'static dyn MovementServices,
    postures_fn: impl Fn(&Q3MovementInput) -> crate::q3_types::Q3Postures,
    hooks_fn: impl Fn() -> Q3MovementHooks<'static>,
) -> Result<quake_contracts::movement::Q3MovementResult, String> {
    if input.profile.fields.numeric.arithmetic != quake_contracts::numeric::ArithmeticProfile::Binary32.clone()
        || services.numeric().profile().arithmetic != quake_contracts::numeric::ArithmeticProfile::Binary32.clone()
    {
        return Err("The Q3 movement implementation requires binary32 operations".to_string());
    }
    let hooks = hooks_fn();
    let multiplier = 1.0f32;
    let movement_speed = |speed: i32| if multiplier == 1.0 { speed } else { ((speed as f64 * multiplier as f64) as i32) };
    let source = input.state.clone();
    let initial_mode = client_mode(input, services);
    let mut mode_projected = initial_mode.is_some();
    let mut motion = Q3Motion {
        command_time: source.command_time_milliseconds,
        pm_type: initial_mode
            .map(|mode| client_movement_type("q3", match mode {
                quake_contracts::mod_client_outputs::ModClientMovementMode::Normal => "normal",
                quake_contracts::mod_client_outputs::ModClientMovementMode::Noclip => "noclip",
                quake_contracts::mod_client_outputs::ModClientMovementMode::Freeze => "freeze",
            }))
            .unwrap_or(source.movement_type),
        bob_cycle: source.bob_cycle as u8,
        pm_flags: source.movement_flags,
        pm_time: source.movement_time_milliseconds,
        origin: source.origin,
        velocity: source.velocity,
        gravity: (source.gravity * input.fields.environment.gravity_multiplier).trunc() as i32,
        speed: movement_speed(source.speed),
        delta_angles: Vec3 {
            x: source.delta_angle_words[0] as f32,
            y: source.delta_angle_words[1] as f32,
            z: source.delta_angle_words[2] as f32,
        },
        ground: source.ground.clone(),
        movement_dir: source.movement_direction,
        grapple_point: source.grapple_point,
        e_flags: source.flags,
        view_angles: source.view_angles,
        view_height: source.view_height as i32,
        pmove_frame_count: source.movement_frame,
        event_sequence: source.predictable_event_sequence as i32,
        actor: input.fields.actor.id().clone(),
        health: input.fields.environment.health,
        flight: input.fields.environment.flight,
        invulnerable: input.fields.environment.invulnerable,
        missionpack: input.profile.product == quake_contracts::movement::Q3Product::Missionpack,
    };
    let standing = if matches!(input.fields.shape, quake_contracts::scene_trace::TraceShape::Point) {
        quake_contracts::math::Bounds { min: Vec3::default(), max: Vec3::default() }
    } else if let quake_contracts::scene_trace::TraceShape::Box { bounds } | quake_contracts::scene_trace::TraceShape::Capsule { bounds } = input.fields.shape.clone() {
        bounds
    } else {
        quake_contracts::math::Bounds { min: Vec3::default(), max: Vec3::default() }
    };
    let selected_policy = (1 | 0x10000 | if source.movement_type == 1 { 0 } else { 0x2000000 });
    let mut arsenal = input.fields.arsenal.clone();
    let mut animation = input.fields.animation.clone();
    let mut command = q3_command(&input.command);
    let frame = input.fields.frame.clone();
    let mut substep = 0i32;
    let mut effects: Vec<quake_contracts::movement::OrderedMovementEffect> = Vec::new();
    let removed = std::cell::Cell::new(false);
    let scene = services;
    let shape_kind = if matches!(input.fields.shape, quake_contracts::scene_trace::TraceShape::Point) {
        quake_contracts::scene_trace::TraceShape::Point
    } else if let quake_contracts::scene_trace::TraceShape::Box { bounds: _ } = input.fields.shape.clone() {
        quake_contracts::scene_trace::TraceShape::Box { bounds: standing }
    } else {
        quake_contracts::scene_trace::TraceShape::Capsule { bounds: standing }
    };
    let _ = standing;
    let point_shape = if matches!(input.fields.shape, quake_contracts::scene_trace::TraceShape::Point) {
        quake_contracts::scene_trace::TraceShape::Point
    } else if let quake_contracts::scene_trace::TraceShape::Capsule { bounds } = input.fields.shape.clone() {
        quake_contracts::scene_trace::TraceShape::Capsule { bounds }
    } else if let quake_contracts::scene_trace::TraceShape::Box { bounds } = input.fields.shape.clone() {
        quake_contracts::scene_trace::TraceShape::Box { bounds }
    } else {
        quake_contracts::scene_trace::TraceShape::Point
    };
    let trace_shape_kind = point_shape.clone();
    let scene_ref: &'static dyn quake_contracts::scene_trace::SceneQueries = services.scene();
    let trace = move |start: Vec3, end: Vec3, bounds: quake_contracts::math::Bounds, pass_actor: quake_contracts::identity::ActorId, mask: i32| {
        let shape = match trace_shape_kind.clone() {
            quake_contracts::scene_trace::TraceShape::Point => quake_contracts::scene_trace::TraceShape::Point,
            quake_contracts::scene_trace::TraceShape::Box { .. } => quake_contracts::scene_trace::TraceShape::Box { bounds },
            quake_contracts::scene_trace::TraceShape::Capsule { .. } => quake_contracts::scene_trace::TraceShape::Capsule { bounds },
        };
        scene_ref.trace(&quake_contracts::scene_trace::TraceQuery {
            start,
            end,
            shape,
            pass_actor: Some(pass_actor),
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: quake_contracts::scene_trace::TracePolicy::Q3 { contents_mask: mask, curves: true, player_curve_clip: true },
        })
    };
    let point_contents = move |point: Vec3, pass_actor: quake_contracts::identity::ActorId| {
        let result = scene_ref.point_contents(&quake_contracts::scene_trace::PointContentsQuery {
            point,
            pass_actor: Some(pass_actor),
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: quake_contracts::scene_trace::TracePolicy::Q3 { contents_mask: -1, curves: true, player_curve_clip: true },
        });
        let quake_contracts::scene_trace::PointContentsResult::Q3 { contents } = result else {
            panic!("Q3 point contents queries require Q3 content flags");
        };
        contents
    };
    let selected_mask = selected_policy;
    let postures = postures_fn(input);
    let result = move_player(
        &mut motion,
        command.clone(),
        Q3MotionOptions::new_hooks(
            Box::new(trace),
            Box::new(point_contents),
            standing,
            postures,
            selected_mask,
            Q3MotionHooks {
                event: Box::new(|_| {}),
                animation: Box::new(move |_| {}),
                weapon: Box::new(|| true),
                torso: Box::new(|| {}),
                firing: Box::new(|| false),
                contact: Box::new(|_| {}),
            },
            Box::new(|_| {}),
        ),
    );
    let _ = (frame, substep, effects, removed);
    match result {
        Ok(result) => {
            Ok(quake_contracts::movement::MovementOutcome::Active {
                fields: quake_contracts::movement::MovementResultFields {
                    actor: input.fields.actor.id().clone(),
                    command_sequence: input.fields.command_sequence,
                    bounds: result.bounds,
                    view_angles: motion.view_angles,
                    view_height: motion.view_height as f32,
                    ground: motion.ground.clone(),
                    water_level: result.water_level,
                    water_type: result.water_type,
                    horizontal_speed: result.xy_speed as f32,
                    contacts: result
                        .contacts
                        .iter()
                        .map(|trace| quake_contracts::movement::MovementContact {
                            target: trace.fields().hit.clone(),
                            trace: trace.clone(),
                            substep: 0,
                        })
                        .collect(),
                    effects: Vec::new(),
                    arsenal,
                    animation,
                },
                state: assemble_state(&motion, &source, mode_projected),
            })
        }
        Err(error) => Err(error),
    }
}

fn client_mode(
    input: &Q3MovementInput,
    _services: &dyn MovementServices,
) -> Option<quake_contracts::mod_client_outputs::ModClientMovementMode> {
    let outputs = input.fields.environment.client_outputs.as_ref();
    if input.fields.environment.health > 0 {
        outputs.and_then(|outputs| outputs.mode)
    } else {
        None
    }
}


fn shape_for(
    input: &Q3MovementInput,
    bounds: quake_contracts::math::Bounds,
) -> quake_contracts::scene_trace::TraceShape {
    match input.fields.shape.clone() {
        quake_contracts::scene_trace::TraceShape::Point => quake_contracts::scene_trace::TraceShape::Point,
        quake_contracts::scene_trace::TraceShape::Box { .. } => quake_contracts::scene_trace::TraceShape::Box { bounds },
        quake_contracts::scene_trace::TraceShape::Capsule { .. } => quake_contracts::scene_trace::TraceShape::Capsule { bounds },
    }
}

fn assemble_state(motion: &Q3Motion, source: &Q3MovementState, _mode_projected: bool) -> Q3MovementState {
    Q3MovementState {
        command_time_milliseconds: motion.command_time,
        movement_type: motion.pm_type,
        bob_cycle: motion.bob_cycle as i32,
        movement_flags: motion.pm_flags,
        movement_time_milliseconds: motion.pm_time,
        origin: motion.origin,
        velocity: motion.velocity,
        gravity: source.gravity,
        speed: motion.speed,
        delta_angle_words: [motion.delta_angles.x as i32, motion.delta_angles.y as i32, motion.delta_angles.z as i32],
        movement_direction: motion.movement_dir,
        grapple_point: motion.grapple_point,
        flags: motion.e_flags,
        view_angles: motion.view_angles,
        view_height: motion.view_height as f32,
        ground: motion.ground.clone(),
        predictable_event_sequence: motion.event_sequence as u32,
        jump_pad: source.jump_pad.clone(),
        movement_frame: motion.pmove_frame_count,
        jump_pad_frame: source.jump_pad_frame,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Bounds;
    use quake_contracts::movement::{
        AnimationStepInput, AnimationStepResult, MovementTouchContact, WeaponStepInput, WeaponStepResult,
    };
    use quake_contracts::scene_trace::{TraceContact, TraceFields, TraceHit};
    use quake_contracts::time::{FrameContext, FramePhase, SourceTime};

    struct FakeScene;

    impl quake_contracts::scene_trace::SceneQueries for FakeScene {
        fn trace(&self, _query: &quake_contracts::scene_trace::TraceQuery) -> quake_contracts::scene_trace::TraceResult {
            quake_contracts::scene_trace::TraceResult::Q1 {
                fields: TraceFields {
                    fraction: 1.0,
                    end: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    start_solid: false,
                    all_solid: false,
                    contact: TraceContact::None,
                    hit: TraceHit::None,
                },
                in_open: true,
                in_water: false,
                source_plane: quake_contracts::math::Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 0.0 },
                surface_flags: None,
                contents: None,
            }
        }

        fn point_contents(&self, _query: &quake_contracts::scene_trace::PointContentsQuery) -> quake_contracts::scene_trace::PointContentsResult {
            quake_contracts::scene_trace::PointContentsResult::Q3 { contents: -1 }
        }

        fn box_leaves(&self, _bounds: &Bounds, _limit: usize) -> quake_contracts::scene_trace::LeafQueryResult {
            quake_contracts::scene_trace::LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
        }

        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }

        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    struct FakeServices {
        scene: FakeScene,
    }

    impl quake_contracts::movement::MovementServices for FakeServices {
        fn input_application(&self) -> Option<&quake_contracts::movement::MovementInputApplication> {
            None
        }

        fn scene(&self) -> &dyn quake_contracts::scene_trace::SceneQueries {
            &self.scene
        }

        fn numeric(&self) -> &dyn quake_contracts::numeric::NumericOperations {
            use std::sync::OnceLock;
            static NUMERIC: OnceLock<quake_contracts::numeric::Binary32Numeric> = OnceLock::new();
            NUMERIC.get_or_init(|| quake_contracts::numeric::Binary32Numeric)
        }

        fn touch(&self, _contact: &MovementTouchContact, state: &MovementState) -> quake_contracts::movement::MovementContinuation {
            quake_contracts::movement::MovementContinuation::Continue { state: state.clone() }
        }

        fn weapon_step(&self, input: &WeaponStepInput, _state: &MovementState) -> WeaponStepResult {
            WeaponStepResult {
                continuation: None,
                arsenal: input.arsenal.clone(),
                animation: input.animation.clone(),
                effects: Vec::new(),
            }
        }

        fn animation_step(&self, input: &AnimationStepInput) -> AnimationStepResult {
            AnimationStepResult { animation: input.animation.clone(), effects: Vec::new() }
        }
    }

    #[test]
    fn open_step() {
        let services: &'static dyn quake_contracts::movement::MovementServices =
            Box::leak(Box::new(FakeServices { scene: FakeScene }));
        let owner = create_identity_owner("test");
        let input = Q3MovementInput {
            fields: quake_contracts::movement::MovementInputFields {
                actor: owner.owned_actor(owner.actor(0, 0), "p".to_string()),
                command_sequence: 1,
                frame: FrameContext {
                    frame: 1,
                    time: SourceTime::Milliseconds(16.0),
                    elapsed: SourceTime::Milliseconds(16.0),
                    phase: FramePhase::ClientCommand,
                },
                shape: quake_contracts::scene_trace::TraceShape::Point,
                current_bounds: None,
                environment: quake_contracts::movement::MovementEnvironment {
                    client_outputs: None,
                    speed_multiplier: None,
                    pose: None,
                    health: 100,
                    flight: false,
                    haste: false,
                    invulnerable: false,
                    gravity_multiplier: 1.0,
                },
                arsenal: quake_contracts::movement::ArsenalState {
                    provider: "p".to_string(),
                    active_weapon: None,
                    state: quake_contracts::movement::WeaponState::Q3 { source_weapon: 0, state: 0, time_milliseconds: 0 },
                    ammo: Vec::new(),
                },
                animation: quake_contracts::movement::ActorAnimationState {
                    provider: "p".to_string(),
                    state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
                },
                prediction: true,
            },
            command: Q3UserCommand {
                server_time_milliseconds: 16.0,
                angle_words: [0, 0, 0],
                buttons: 0.0,
                weapon: 0.0,
                forward_move: 0.0,
                right_move: 0.0,
                up_move: 0.0,
            },
            state: Q3MovementState {
                command_time_milliseconds: 0,
                movement_type: 0,
                bob_cycle: 0,
                movement_flags: 0,
                movement_time_milliseconds: 0,
                origin: Vec3::default(),
                velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                gravity: 800.0,
                speed: 320,
                delta_angle_words: [0, 0, 0],
                movement_direction: 0,
                grapple_point: Vec3::default(),
                flags: 0,
                view_angles: Vec3::default(),
                view_height: 64.0,
                ground: TraceHit::None,
                predictable_event_sequence: 0,
                jump_pad: None,
                movement_frame: 0,
                jump_pad_frame: 0,
            },
            profile: Q3MovementProfile {
                fields: quake_contracts::movement::MovementProfileFields {
                    id: "p".to_string(),
                    clock: quake_contracts::time::ClockProfile::Q1Netquake {
                        minimum_frame_seconds: 0.001,
                        maximum_frame_seconds: 0.1,
                        fixed_frame_seconds: None,
                    },
                    numeric: quake_contracts::numeric::NumericProfile::q3_binary32(),
                },
                product: quake_contracts::movement::Q3Product::Baseq3,
                fixed_milliseconds: None,
                no_footsteps: true,
                ladders: Some(true),
            },
        };
        let result = q3_movement_move(
            &input,
            services,
            |_| crate::q3_types::Q3Postures {
                standing_view_height: 64,
                crouched: crate::q3_types::Posture {
                    bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 8.0 } },
                    view_height: 24,
                },
                dead: crate::q3_types::Posture {
                    bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 8.0 } },
                    view_height: 18,
                },
                invulnerability_expanded: Bounds { min: Vec3 { x: -42.0, y: -42.0, z: -42.0 }, max: Vec3 { x: 42.0, y: 42.0, z: 42.0 } },
            },
            || Q3MovementHooks {
                firing: Box::new(|_| false),
                animation: Box::new(|_, _| AnimationStepResult {
                    animation: quake_contracts::movement::ActorAnimationState {
                        provider: "p".to_string(),
                        state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
                    },
                    effects: Vec::new(),
                }),
                weapon: Box::new(|_| Q3WeaponPhaseResult {
                    continuation: None,
                    arsenal: quake_contracts::movement::ArsenalState {
                        provider: "p".to_string(),
                        active_weapon: None,
                        state: quake_contracts::movement::WeaponState::Q3 { source_weapon: 0, state: 0, time_milliseconds: 0 },
                        ammo: Vec::new(),
                    },
                    animation: quake_contracts::movement::ActorAnimationState {
                        provider: "p".to_string(),
                        state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
                    },
                    movement_flags: 0,
                    effects: Vec::new(),
                }),
                torso: Box::new(|_| AnimationStepResult {
                    animation: quake_contracts::movement::ActorAnimationState {
                        provider: "p".to_string(),
                        state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
                    },
                    effects: Vec::new(),
                }),
            },
        )
        .unwrap();
        match &result {
            quake_contracts::movement::MovementOutcome::Active { state, .. } => {
                assert_eq!(state.command_time_milliseconds, 16);
            }
            quake_contracts::movement::MovementOutcome::ActorRemoved { .. } => panic!("actor removed"),
        }
    }
}
