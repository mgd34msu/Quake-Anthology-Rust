// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 movement provider.
//! Port of `src/movement/q3/provider.ts` (`q3Command`,
//! `createQ3MovementProvider`): the `move` entry, mode
//! projection, stance masking, hooks, and result assembly
//! over `movePlayer`.

use quake_contracts::math::Vec3;
use quake_contracts::movement::{
    AnimationStepResult, MovementServices, Q3MovementInput, Q3MovementState,
};
use quake_contracts::protocol::Q3UserCommand;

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
    if input.profile.fields.numeric.arithmetic
        != quake_contracts::numeric::ArithmeticProfile::Binary32.clone()
        || services.numeric().profile().arithmetic
            != quake_contracts::numeric::ArithmeticProfile::Binary32.clone()
    {
        return Err("The Q3 movement implementation requires binary32 operations".to_string());
    }
    let hooks = std::rc::Rc::new(hooks_fn());
    let multiplier = input.fields.environment.speed_multiplier.unwrap_or(1.0);
    let movement_speed = |speed: i32| {
        if multiplier == 1.0 {
            speed
        } else {
            (speed as f64 * multiplier as f64) as i32
        }
    };
    let source = input.state.clone();
    let initial_mode = client_mode(input, services);
    let mode_projected = initial_mode.is_some();
    let mut motion = Q3Motion {
        command_time: source.command_time_milliseconds,
        pm_type: initial_mode
            .map(|mode| {
                client_movement_type(
                    "q3",
                    match mode {
                        quake_contracts::mod_client_outputs::ModClientMovementMode::Normal => {
                            "normal"
                        }
                        quake_contracts::mod_client_outputs::ModClientMovementMode::Noclip => {
                            "noclip"
                        }
                        quake_contracts::mod_client_outputs::ModClientMovementMode::Freeze => {
                            "freeze"
                        }
                    },
                )
            })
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
    let standing = if matches!(
        input.fields.shape,
        quake_contracts::scene_trace::TraceShape::Point
    ) {
        quake_contracts::math::Bounds {
            min: Vec3::default(),
            max: Vec3::default(),
        }
    } else if let quake_contracts::scene_trace::TraceShape::Box { bounds }
    | quake_contracts::scene_trace::TraceShape::Capsule { bounds } =
        input.fields.shape.clone()
    {
        bounds
    } else {
        quake_contracts::math::Bounds {
            min: Vec3::default(),
            max: Vec3::default(),
        }
    };
    let selected_policy = 1
        | 0x10000
        | if source.movement_type == 1 {
            0
        } else {
            0x2000000
        };
    let shared_arsenal = std::rc::Rc::new(std::cell::RefCell::new(input.fields.arsenal.clone()));
    let shared_animation =
        std::rc::Rc::new(std::cell::RefCell::new(input.fields.animation.clone()));
    let command = q3_command(&input.command);
    let frame = input.fields.frame.clone();
    let shared_effects = std::rc::Rc::new(std::cell::RefCell::new(Vec::<
        quake_contracts::movement::OrderedMovementEffect,
    >::new()));
    let removed = std::rc::Rc::new(std::cell::Cell::new(false));
    let point_shape = if matches!(
        input.fields.shape,
        quake_contracts::scene_trace::TraceShape::Point
    ) {
        quake_contracts::scene_trace::TraceShape::Point
    } else if let quake_contracts::scene_trace::TraceShape::Capsule { bounds } =
        input.fields.shape.clone()
    {
        quake_contracts::scene_trace::TraceShape::Capsule { bounds }
    } else if let quake_contracts::scene_trace::TraceShape::Box { bounds } =
        input.fields.shape.clone()
    {
        quake_contracts::scene_trace::TraceShape::Box { bounds }
    } else {
        quake_contracts::scene_trace::TraceShape::Point
    };
    let trace_shape_kind = point_shape;
    let scene_ref: &'static dyn quake_contracts::scene_trace::SceneQueries = services.scene();
    let trace = move |start: Vec3,
                      end: Vec3,
                      bounds: quake_contracts::math::Bounds,
                      pass_actor: quake_contracts::identity::ActorId,
                      mask: i32| {
        let shape = match trace_shape_kind.clone() {
            quake_contracts::scene_trace::TraceShape::Point => {
                quake_contracts::scene_trace::TraceShape::Point
            }
            quake_contracts::scene_trace::TraceShape::Box { .. } => {
                quake_contracts::scene_trace::TraceShape::Box { bounds }
            }
            quake_contracts::scene_trace::TraceShape::Capsule { .. } => {
                quake_contracts::scene_trace::TraceShape::Capsule { bounds }
            }
        };
        scene_ref.trace(&quake_contracts::scene_trace::TraceQuery {
            start,
            end,
            shape,
            pass_actor: Some(pass_actor),
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: quake_contracts::scene_trace::TracePolicy::Q3 {
                contents_mask: mask,
                curves: true,
                player_curve_clip: true,
            },
        })
    };
    let point_contents = move |point: Vec3, pass_actor: quake_contracts::identity::ActorId| {
        let result = scene_ref.point_contents(&quake_contracts::scene_trace::PointContentsQuery {
            point,
            pass_actor: Some(pass_actor),
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: quake_contracts::scene_trace::TracePolicy::Q3 {
                contents_mask: -1,
                curves: true,
                player_curve_clip: true,
            },
        });
        let quake_contracts::scene_trace::PointContentsResult::Q3 { contents } = result else {
            panic!("Q3 point contents queries require Q3 content flags");
        };
        contents
    };
    let selected_mask = selected_policy;
    let postures = postures_fn(input);

    let event_effects = std::rc::Rc::clone(&shared_effects);
    let event_provider = input.profile.fields.id.clone();
    let event_time = frame.time;

    let anim_hooks = std::rc::Rc::clone(&hooks);
    let anim_arsenal = std::rc::Rc::clone(&shared_arsenal);
    let anim_animation = std::rc::Rc::clone(&shared_animation);
    let anim_effects = std::rc::Rc::clone(&shared_effects);
    let anim_command = command.clone();
    let anim_frame = frame.clone();
    let anim_source = source.clone();

    let weapon_hooks = std::rc::Rc::clone(&hooks);
    let weapon_arsenal = std::rc::Rc::clone(&shared_arsenal);
    let weapon_animation = std::rc::Rc::clone(&shared_animation);
    let weapon_effects = std::rc::Rc::clone(&shared_effects);
    let weapon_removed = std::rc::Rc::clone(&removed);
    let weapon_command = command.clone();
    let weapon_frame = frame.clone();
    let weapon_source = source.clone();

    let torso_hooks = std::rc::Rc::clone(&hooks);
    let torso_arsenal = std::rc::Rc::clone(&shared_arsenal);
    let torso_animation = std::rc::Rc::clone(&shared_animation);
    let torso_effects = std::rc::Rc::clone(&shared_effects);
    let torso_command = command.clone();
    let torso_frame = frame.clone();
    let torso_source = source.clone();

    let firing_hooks = std::rc::Rc::clone(&hooks);
    let firing_arsenal = std::rc::Rc::clone(&shared_arsenal);
    let firing_animation = std::rc::Rc::clone(&shared_animation);
    let firing_command = command.clone();
    let firing_frame = frame.clone();
    let firing_source = source.clone();

    let contact_effects = std::rc::Rc::clone(&shared_effects);
    let contact_time = frame.time;

    let mut motion_options = Q3MotionOptions::new_hooks(
        Box::new(trace),
        Box::new(point_contents),
        standing,
        postures,
        selected_mask,
        Q3MotionHooks {
            event: Box::new(move |motion, event| {
                motion.event_sequence = motion.event_sequence.wrapping_add(1);
                let mut effects = event_effects.borrow_mut();
                let sequence = effects.len() as u32;
                effects.push(quake_contracts::movement::OrderedMovementEffect {
                    substep: 0,
                    sequence,
                    time: event_time,
                    effect: quake_contracts::movement::MovementEffect::Event(
                        quake_contracts::movement::PredictableMovementEvent {
                            provider: event_provider.clone(),
                            sequence: motion.event_sequence as u32,
                            event,
                            parameter: 0,
                        },
                    ),
                });
            }),
            animation: Box::new(move |motion, request| {
                let state_view = assemble_state(motion, &anim_source, mode_projected);
                let arsenal_ref = anim_arsenal.borrow().clone();
                let animation_ref = anim_animation.borrow().clone();
                let ctx = Q3HookContext {
                    input,
                    motion,
                    state: &state_view,
                    command: &anim_command,
                    frame: &anim_frame,
                    arsenal: &arsenal_ref,
                    animation: &animation_ref,
                    services,
                };
                let step = (anim_hooks.animation)(request, &ctx);
                *anim_animation.borrow_mut() = step.animation;
                let mut effects = anim_effects.borrow_mut();
                for effect in step.effects {
                    let sequence = effects.len() as u32;
                    effects.push(quake_contracts::movement::OrderedMovementEffect {
                        substep: 0,
                        sequence,
                        time: anim_frame.time,
                        effect,
                    });
                }
            }),
            weapon: Box::new(move |motion| {
                let state_view = assemble_state(motion, &weapon_source, mode_projected);
                let arsenal_ref = weapon_arsenal.borrow().clone();
                let animation_ref = weapon_animation.borrow().clone();
                let ctx = Q3HookContext {
                    input,
                    motion,
                    state: &state_view,
                    command: &weapon_command,
                    frame: &weapon_frame,
                    arsenal: &arsenal_ref,
                    animation: &animation_ref,
                    services,
                };
                let phase = (weapon_hooks.weapon)(&ctx);
                *weapon_arsenal.borrow_mut() = phase.arsenal;
                *weapon_animation.borrow_mut() = phase.animation;
                if phase.movement_flags != 0 {
                    motion.pm_flags = phase.movement_flags;
                }
                let mut effects = weapon_effects.borrow_mut();
                for effect in phase.effects {
                    let sequence = effects.len() as u32;
                    effects.push(quake_contracts::movement::OrderedMovementEffect {
                        substep: 0,
                        sequence,
                        time: weapon_frame.time,
                        effect,
                    });
                }
                match phase.continuation {
                    Some(quake_contracts::movement::MovementContinuation::ActorRemoved) => {
                        weapon_removed.set(true);
                        false
                    }
                    Some(quake_contracts::movement::MovementContinuation::Continue {
                        state: quake_contracts::movement::MovementState::Q3(next),
                    }) => {
                        motion.origin = next.origin;
                        motion.velocity = next.velocity;
                        motion.pm_flags = next.movement_flags;
                        motion.pm_time = next.movement_time_milliseconds;
                        motion.view_angles = next.view_angles;
                        motion.view_height = next.view_height as i32;
                        motion.ground = next.ground;
                        true
                    }
                    _ => true,
                }
            }),
            torso: Box::new(move |motion| {
                let state_view = assemble_state(motion, &torso_source, mode_projected);
                let arsenal_ref = torso_arsenal.borrow().clone();
                let animation_ref = torso_animation.borrow().clone();
                let ctx = Q3HookContext {
                    input,
                    motion,
                    state: &state_view,
                    command: &torso_command,
                    frame: &torso_frame,
                    arsenal: &arsenal_ref,
                    animation: &animation_ref,
                    services,
                };
                let step = (torso_hooks.torso)(&ctx);
                *torso_animation.borrow_mut() = step.animation;
                let mut effects = torso_effects.borrow_mut();
                for effect in step.effects {
                    let sequence = effects.len() as u32;
                    effects.push(quake_contracts::movement::OrderedMovementEffect {
                        substep: 0,
                        sequence,
                        time: torso_frame.time,
                        effect,
                    });
                }
            }),
            firing: Box::new(move |motion| {
                let state_view = assemble_state(motion, &firing_source, mode_projected);
                let arsenal_ref = firing_arsenal.borrow().clone();
                let animation_ref = firing_animation.borrow().clone();
                let ctx = Q3HookContext {
                    input,
                    motion,
                    state: &state_view,
                    command: &firing_command,
                    frame: &firing_frame,
                    arsenal: &arsenal_ref,
                    animation: &animation_ref,
                    services,
                };
                (firing_hooks.firing)(&ctx)
            }),
            contact: Box::new(move |_motion, trace| {
                let mut effects = contact_effects.borrow_mut();
                let sequence = effects.len() as u32;
                effects.push(quake_contracts::movement::OrderedMovementEffect {
                    substep: 0,
                    sequence,
                    time: contact_time,
                    effect: quake_contracts::movement::MovementEffect::Touch {
                        target: trace.fields().hit.clone(),
                        substep: 0,
                    },
                });
            }),
        },
    );
    motion_options.pose = input.fields.environment.pose.clone();
    motion_options.current_bounds = input.fields.current_bounds;
    motion_options.fixed_msec = input.profile.fixed_milliseconds;
    motion_options.no_footsteps = input.profile.no_footsteps;
    motion_options.ladders = input.profile.ladders.unwrap_or(true);

    let result = move_player(&mut motion, command, motion_options);
    let effects = shared_effects.borrow().clone();
    if removed.get() {
        return Ok(quake_contracts::movement::MovementOutcome::ActorRemoved {
            actor: input.fields.actor.id().clone(),
            command_sequence: input.fields.command_sequence,
            effects,
        });
    }
    let arsenal = shared_arsenal.borrow().clone();
    let animation = shared_animation.borrow().clone();
    match result {
        Ok(result) => Ok(quake_contracts::movement::MovementOutcome::Active {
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
                effects,
                arsenal,
                animation,
            },
            state: assemble_state(&motion, &source, mode_projected),
        }),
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

fn assemble_state(
    motion: &Q3Motion,
    source: &Q3MovementState,
    mode_projected: bool,
) -> Q3MovementState {
    Q3MovementState {
        command_time_milliseconds: motion.command_time,
        movement_type: if mode_projected {
            source.movement_type
        } else {
            motion.pm_type
        },
        bob_cycle: motion.bob_cycle as i32,
        movement_flags: motion.pm_flags,
        movement_time_milliseconds: motion.pm_time,
        origin: motion.origin,
        velocity: motion.velocity,
        gravity: source.gravity,
        speed: motion.speed,
        delta_angle_words: [
            motion.delta_angles.x as i32,
            motion.delta_angles.y as i32,
            motion.delta_angles.z as i32,
        ],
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
