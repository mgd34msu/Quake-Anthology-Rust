// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld movement driver.
//! Port of `src/movement/q1/quakeworld.ts` (`QuakeWorldMove`):
//! command-sliced player physics over the shared context.
//!
//! The driver always consumes a full command; the command-slice
//! iterator (`quakeWorldCommandSlices`) and the input-application
//! hook live with the caller/host (see `q1_quakeworld_decisions`).

use quake_contracts::math::Vec3;
use quake_contracts::movement::{MovementState, QwMovementState};
use quake_contracts::time::ClockProfile;
use quake_contracts::protocol::QwUserCommand;
use quake_contracts::scene_trace::TraceHit;
use quake_core::math::{add3, dot3, length3, scale3, sub3};

use crate::constants::{Q1_CONTENTS_EMPTY, Q1_CONTENTS_SLIME, Q1_CONTENTS_SOLID, Q1_CONTENTS_WATER, Q1_STEP_HEIGHT};
use crate::context::{MovementContext, MovementOptions};
use crate::sweep_body::{sweep_body, AllSolidVelocity, BodyTrace, CollisionPolicy, SweepStop};

/// QuakeWorld step driver.
pub struct QuakeWorldStep<'a> {
    pub context: MovementContext<'a>,
    pub state: QwMovementState,
    pub command: QwUserCommand,
    pub frame_seconds: f32,
    pub forward: Vec3,
    pub right: Vec3,
    pub water_level: i32,
    pub water_type: i32,
    pub ladder: bool,
    pub touched: Vec<TraceHit>,
}

impl<'a> QuakeWorldStep<'a> {
    /// `flyMove`: swept slide; water-jump restores primal velocity.
    pub fn fly_move(&mut self) -> i32 {
        let primal = self.state.velocity;
        let mut blocked = 0i32;
        let policy = CollisionPolicy {
            stop_on_start_solid: true,
            original_velocity_initial: true,
            all_solid_velocity: AllSolidVelocity::Zero,
            candidate_sequential: false,
            crease_last_candidate: true,
        };
        let context = &self.context;
        let stop = sweep_body(
            &mut self.state.origin,
            &mut self.state.velocity,
            self.frame_seconds,
            &policy,
            false,
            &mut |start, end| {
                let shape = context.shape();
                trace_to_body(&context.trace(start, end, shape, quake_contracts::scene_trace::Q1MoveKind::Normal))
            },
        );
        if stop == SweepStop::Solid {
            return 3;
        }
        // Impacts replay in bump order: the sweep logged none of the
        // per-bump blocking here (QW records contacts only).
        if self.state.water_jump_time_seconds != 0.0 {
            self.state.velocity = primal;
        }
        blocked
    }

    /// `record`: collect a contact.
    pub fn record(&mut self, trace: &quake_contracts::scene_trace::TraceResult) {
        self.context.contacts.push(crate::context::MovementContact {
            target: trace.fields().hit.clone(),
            trace: trace.clone(),
            substep: self.context.substep,
        });
    }

    /// `groundMove`: horizontal fly, then step up/down with the
    /// smaller horizontal displacement winning.
    pub fn ground_move(&mut self) {
        self.state.velocity = Vec3 { x: self.state.velocity.x, y: self.state.velocity.y, z: 0.0 };
        if self.state.velocity.x == 0.0 && self.state.velocity.y == 0.0 {
            return;
        }
        let frame = self.frame_seconds;
        let destination = add3(self.state.origin, scale3(self.state.velocity, frame));
        let trace = self.context.trace_selected(self.state.origin, destination);
        if trace.fields().fraction == 1.0 {
            self.state.origin = trace.fields().end;
            return;
        }
        let original = self.state.origin;
        let original_velocity = self.state.velocity;
        let downed = self.fly_move();
        let _ = downed;
        let down = self.state.origin;
        let down_velocity = self.state.velocity;
        self.state.origin = original;
        self.state.velocity = original_velocity;
        let up = self.context.trace_selected(original, add3(original, Vec3 { x: 0.0, y: 0.0, z: Q1_STEP_HEIGHT as f32 }));
        if !up.fields().start_solid && !up.fields().all_solid {
            self.state.origin = up.fields().end;
        }
        self.fly_move();
        let down_trace = self.context.trace_selected(self.state.origin, add3(self.state.origin, Vec3 { x: 0.0, y: 0.0, z: -(Q1_STEP_HEIGHT as f32) }));
        let mut use_down = source_plane_normal(&down_trace).z < 0.7;
        if !use_down {
            if !down_trace.fields().start_solid && !down_trace.fields().all_solid {
                self.state.origin = down_trace.fields().end;
            }
            let down_delta = sub3(down, original);
            let up_delta = sub3(self.state.origin, original);
            let down_distance = down_delta.x * down_delta.x + down_delta.y * down_delta.y;
            let up_distance = up_delta.x * up_delta.x + up_delta.y * up_delta.y;
            use_down = down_distance > up_distance;
        }
        if use_down {
            self.state.origin = down;
            self.state.velocity = down_velocity;
        } else {
            self.state.velocity = Vec3 { x: self.state.velocity.x, y: self.state.velocity.y, z: down_velocity.z };
        }
    }

    /// `friction`: water/ground variants with the player-hull
    /// edge trace.
    pub fn friction(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters) {
        if self.state.water_jump_time_seconds != 0.0 {
            return;
        }
        let speed = length3(self.state.velocity);
        if speed < 1.0 {
            self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: self.state.velocity.z };
            return;
        }
        let mut friction = parameters.friction;
        if !matches!(self.state.ground, TraceHit::None) {
            let bounds = self.context.bounds();
            let start = Vec3 {
                x: self.state.origin.x + self.state.velocity.x / speed * 16.0,
                y: self.state.origin.y + self.state.velocity.y / speed * 16.0,
                z: self.state.origin.z + bounds.min.z,
            };
            let end = Vec3 { x: start.x, y: start.y, z: start.z - 34.0 };
            let shape = self.context.shape();
            if self.context.trace(start, end, shape, quake_contracts::scene_trace::Q1MoveKind::Normal).fields().fraction == 1.0 {
                friction *= 2.0;
            }
        }
        let drop = if self.water_level >= 2 {
            speed * parameters.water_friction * self.water_level as f32 * self.frame_seconds
        } else if !matches!(self.state.ground, TraceHit::None) {
            speed.max(parameters.stop_speed) * friction * self.frame_seconds
        } else {
            0.0
        };
        let scale = (speed - drop).max(0.0) / speed;
        self.state.velocity = scale3(self.state.velocity, scale);
    }

    /// `accelerate`: dead/water-jumped return; accel caps at 30 in air.
    pub fn accelerate(&mut self, direction: Vec3, speed: f32, acceleration: f32, air: bool) {
        if self.state.dead || self.state.water_jump_time_seconds != 0.0 {
            return;
        }
        let wish = if air { speed.min(30.0) } else { speed };
        let add = wish - dot3(self.state.velocity, direction);
        if add <= 0.0 {
            return;
        }
        let amount = if air {
            add.min(acceleration * speed * self.frame_seconds)
        } else {
            add.min(acceleration * self.frame_seconds * speed)
        };
        self.state.velocity = add3(self.state.velocity, scale3(direction, amount));
    }

    /// `wishVelocity`: input wish from the current axes.
    pub fn wish_velocity(&self) -> Vec3 {
        let forward = self.command.forward_move as f32;
        let side = self.command.side_move as f32;
        Vec3 {
            x: self.forward.x * self.context.speed(forward) + self.right.x * self.context.speed(side),
            y: self.forward.y * self.context.speed(forward) + self.right.y * self.context.speed(side),
            z: self.forward.z * self.context.speed(forward) + self.right.z * self.context.speed(side),
        }
    }

    /// `waterMove`: capped wish with the 0.7 factor, then a trace
    /// to the ship-fixed destination, flying on collision.
    pub fn water_move(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters) {
        let forward = self.command.forward_move as f32;
        let side = self.command.side_move as f32;
        let mut wish = self.wish_velocity();
        wish.z += if forward == 0.0 && side == 0.0 && self.command.up_move == 0.0 {
            -60.0
        } else {
            self.context.speed(self.command.up_move as f32)
        };
        let normalized = quake_core::math::normalize3_or_zero(wish);
        let speed = length3(wish).min(self.context.speed(parameters.max_speed)) * 0.7;
        self.accelerate(normalized, speed, parameters.water_accelerate, false);
        let destination = add3(self.state.origin, scale3(self.state.velocity, self.frame_seconds));
        let start = add3(destination, Vec3 { x: 0.0, y: 0.0, z: (Q1_STEP_HEIGHT as f32) + 1.0 });
        let trace = self.context.trace_selected(start, destination);
        if !trace.fields().start_solid && !trace.fields().all_solid {
            self.state.origin = trace.fields().end;
            return;
        }
        self.fly_move();
    }

    /// `ladderMove`: accelerate toward the ladder wish; gravity
    /// settles vertical velocity at a dead wish.
    pub fn ladder_move(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters) {
        let wish = self.wish_velocity();
        let wish_z = crate::context::MovementContext::ladder_wish_z(
            wish.z,
            self.command.forward_move as f32,
            self.command.up_move as f32,
            self.state.velocity.z,
        );
        let wish_vel = Vec3 { x: wish.x, y: wish.y, z: wish_z };
        let normalized = quake_core::math::normalize3_or_zero(wish_vel);
        let speed = length3(wish_vel).min(self.context.speed(parameters.max_speed));
        self.accelerate(normalized, speed, parameters.accelerate, false);
        if wish_vel.z == 0.0 {
            let gravity = parameters.entity_gravity * parameters.gravity * self.frame_seconds;
            if self.state.velocity.z > 0.0 {
                self.state.velocity.z = (self.state.velocity.z - gravity).max(0.0);
            } else {
                self.state.velocity.z = (self.state.velocity.z + gravity).min(0.0);
            }
        }
        self.fly_move();
    }

    /// `airMove`: ground slide or air accelerate, each under gravity,
    /// followed by the ground/air move.
    pub fn air_move(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters) {
        self.forward = quake_core::math::normalize3_or_zero(Vec3 { x: self.forward.x, y: self.forward.y, z: 0.0 });
        self.right = quake_core::math::normalize3_or_zero(Vec3 { x: self.right.x, y: self.right.y, z: 0.0 });
        let wish = quake_core::math::normalize3_or_zero(self.wish_velocity());
        let speed = length3(wish).min(self.context.speed(parameters.max_speed));
        let gravity = parameters.entity_gravity * parameters.gravity * self.frame_seconds;
        if !matches!(self.state.ground, TraceHit::None) {
            self.state.velocity.z = 0.0;
            self.accelerate(wish, speed, parameters.accelerate, false);
            self.state.velocity.z -= gravity;
            self.ground_move();
        } else {
            self.accelerate(wish, speed, parameters.accelerate, true);
            self.state.velocity.z -= gravity;
            self.fly_move();
        }
    }

    /// `categorize`: ground resolve plus contents/level update.
    pub fn categorize(&mut self, options: &MovementOptions, view_height: f32) {
        if self.state.velocity.z > 180.0 {
            self.state.ground = TraceHit::None;
        } else {
            let trace = self.context.trace_selected(self.state.origin, add3(self.state.origin, Vec3 { x: 0.0, y: 0.0, z: -1.0 }));
            self.state.ground = if source_plane_normal(&trace).z < 0.7 { TraceHit::None } else { trace.fields().hit.clone() };
            if !matches!(self.state.ground, TraceHit::None) {
                self.state.water_jump_time_seconds = 0.0;
                if !trace.fields().start_solid && !trace.fields().all_solid {
                    self.state.origin = trace.fields().end;
                }
            }
            if let TraceHit::Actor { .. } = trace.fields().hit {
                self.record(&trace);
            }
        }
        self.ladder = self.state.water_jump_time_seconds == 0.0
            && self.context.ladder_ahead(self.state.origin, self.forward);
        self.water_level = 0;
        self.water_type = Q1_CONTENTS_EMPTY;
        let bounds = self.context.bounds();
        let mut point = Vec3 { x: self.state.origin.x, y: self.state.origin.y, z: self.state.origin.z + bounds.min.z + 1.0 };
        let contents = self.context.contents(point).unwrap_or(Q1_CONTENTS_EMPTY);
        if contents > Q1_CONTENTS_WATER {
            return;
        }
        self.water_type = contents;
        self.water_level = 1;
        point = Vec3 { x: point.x, y: point.y, z: self.state.origin.z + (bounds.min.z + bounds.max.z) * 0.5 };
        if self.context.contents(point).unwrap_or(Q1_CONTENTS_EMPTY) > Q1_CONTENTS_WATER {
            return;
        }
        self.water_level = 2;
        point = Vec3 { x: point.x, y: point.y, z: self.state.origin.z + view_height };
        if self.context.contents(point).unwrap_or(Q1_CONTENTS_EMPTY) <= Q1_CONTENTS_WATER {
            self.water_level = 3;
        }
        let _ = options;
    }

    /// `jump`: dead freezes; water-jump countdown; swim/ground launch.
    pub fn jump(&mut self) {
        if self.state.dead {
            self.state.old_buttons |= 2;
            return;
        }
        if self.state.water_jump_time_seconds != 0.0 {
            self.state.water_jump_time_seconds = (self.state.water_jump_time_seconds - self.frame_seconds).max(0.0);
            return;
        }
        if self.water_level >= 2 {
            self.state.ground = TraceHit::None;
            self.state.velocity.z = if self.water_type == Q1_CONTENTS_WATER {
                100.0
            } else if self.water_type == Q1_CONTENTS_SLIME {
                80.0
            } else {
                50.0
            };
            return;
        }
        if matches!(self.state.ground, TraceHit::None) || self.state.old_buttons & 2 != 0 {
            return;
        }
        self.state.ground = TraceHit::None;
        self.state.velocity.z += 270.0;
        self.state.old_buttons |= 2;
    }

    /// `checkWaterJump`: spot check for the water-jump launch.
    pub fn check_water_jump(&mut self) {
        if self.state.water_jump_time_seconds != 0.0 || self.state.velocity.z < -180.0 {
            return;
        }
        let forward = quake_core::math::normalize3_or_zero(Vec3 { x: self.forward.x, y: self.forward.y, z: 0.0 });
        let spot = add3(add3(self.state.origin, scale3(forward, 24.0)), Vec3 { x: 0.0, y: 0.0, z: 8.0 });
        if self.context.contents(spot).unwrap_or(Q1_CONTENTS_EMPTY) != Q1_CONTENTS_SOLID
            || self.context.contents(add3(spot, Vec3 { x: 0.0, y: 0.0, z: 24.0 })).unwrap_or(Q1_CONTENTS_EMPTY) != Q1_CONTENTS_EMPTY
        {
            return;
        }
        let velocity = scale3(forward, 50.0);
        self.state.velocity = Vec3 { x: velocity.x, y: velocity.y, z: 310.0 };
        self.state.water_jump_time_seconds = 2.0;
        self.state.old_buttons |= 2;
    }

    /// `nudge`: 27-point sub-eighth rescan around the unsnapped base.
    pub fn nudge(&mut self) {
        let base = self.state.origin;
        for z in [0.0f32, -1.0, 1.0] {
            for x in [0.0f32, -1.0, 1.0] {
                for y in [0.0f32, -1.0, 1.0] {
                    self.state.origin = add3(base, Vec3 { x: x / 8.0, y: y / 8.0, z: z / 8.0 });
                    if self.context.position_free(self.state.origin) {
                        return;
                    }
                }
            }
        }
        self.state.origin = base;
    }

    /// `spectatorMove`: friction slide with collide/no-collide.
    pub fn spectator_move(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters, collide: bool) {
        let speed = length3(self.state.velocity);
        if speed < 1.0 {
            self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        } else {
            let friction = parameters.friction * 1.5;
            let drop = speed.max(parameters.stop_speed) * friction * self.frame_seconds;
            self.state.velocity = scale3(self.state.velocity, (speed - drop).max(0.0) / speed);
        }
        self.forward = quake_core::math::normalize3_or_zero(self.forward);
        self.right = quake_core::math::normalize3_or_zero(self.right);
        let wish = self.wish_velocity();
        let capacity = if collide { self.context.speed(parameters.max_speed) } else { self.context.speed(parameters.spectator_max_speed) };
        let normalized = quake_core::math::normalize3_or_zero(wish);
        let wish_speed = length3(wish).min(capacity);
        let add = wish_speed - dot3(self.state.velocity, normalized);
        if add <= 0.0 && !collide {
            return;
        }
        let acceleration = add.min(parameters.accelerate * self.frame_seconds * wish_speed).max(0.0);
        self.state.velocity = add3(self.state.velocity, scale3(normalized, acceleration));
        if collide {
            self.fly_move();
        } else {
            self.state.origin = add3(self.state.origin, scale3(self.state.velocity, self.frame_seconds));
        }
    }
}

impl<'a> QuakeWorldStep<'a> {
    /// `QuakeWorldMove` constructor validation.
    pub fn new(
        context: MovementContext<'a>,
        input: &quake_contracts::movement::QwMovementInput,
    ) -> Result<Self, String> {
        let ClockProfile::Q1Quakeworld { .. } = input.profile.fields.clock else {
            return Err("QuakeWorld movement requires a QuakeWorld frame clock".to_string());
        };
        let state = input.state.clone();
        Ok(Self {
            context,
            state,
            command: input.command.clone(),
            frame_seconds: 0.0,
            forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            right: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            water_level: 0,
            water_type: -1,
            ladder: false,
            touched: Vec::new(),
        })
    }

    /// `stepPhysics`: one command slice.
    pub fn step_physics(&mut self, input: &quake_contracts::movement::QwMovementInput, command: QwUserCommand, view_height: f32) {
        self.command = command.clone();
        self.frame_seconds = command.milliseconds as f32 * 0.001;
        let state = self.context.lifecycle(MovementState::Q1Quakeworld(self.state.clone()), crate::context::LifecyclePhase::BeforePhysics);
        self.set_state(state);
        if self.context.removed {
            return;
        }
        let crouched = input.fields.environment.pose.as_ref().map(|pose| pose.crouched);
        let effective = crate::client_outputs::client_stance_command(
            &quake_contracts::protocol::UserCommand::Q1Quakeworld(command.clone()),
            crouched,
        )
        .ok();
        let command = match effective {
            Some(quake_contracts::protocol::UserCommand::Q1Quakeworld(inner)) => inner,
            Some(_) => return,
            None => command,
        };
        self.command = command.clone();
        if input.fields.prediction {
            self.state.angles = Vec3 { x: command.angles.x as f32, y: command.angles.y as f32, z: command.angles.z as f32 };
        }
        let axes = quake_core::math::angle_vectors(self.state.angles);
        self.forward = axes.forward;
        self.right = axes.right;
        let mode = crate::client_outputs::client_movement_mode(
            input.fields.environment.client_outputs.as_ref(),
            input.fields.environment.health as f64,
        );
        if mode == Some(quake_contracts::mod_client_outputs::ModClientMovementMode::Freeze) {
            self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            return;
        }
        if self.state.spectator != 0 {
            self.spectator_move(&input.profile.parameters, false);
            return;
        }
        let parameters = input.profile.parameters.clone();
        let contact_start = self.context.contacts.len();
        if input.fields.environment.pose.is_none() {
            self.nudge();
        }
        self.state.angles = Vec3 { x: command.angles.x as f32, y: command.angles.y as f32, z: command.angles.z as f32 };
        self.categorize(&crate::context::MovementOptions::default(), view_height);
        if input.fields.environment.pose.is_some() {
            self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        } else if input.fields.environment.flight && input.fields.environment.health > 0 {
            self.state.ground = TraceHit::None;
            self.state.water_jump_time_seconds = 0.0;
            self.spectator_move(&parameters, true);
        } else {
            if self.water_level == 2 {
                self.check_water_jump();
            }
            if self.state.velocity.z < 0.0 {
                self.state.water_jump_time_seconds = 0.0;
            }
            if command.buttons as i32 & 2 != 0 {
                self.jump();
            } else {
                self.state.old_buttons &= !2;
            }
            self.friction(&parameters);
            if self.water_level >= 2 {
                self.water_move(&parameters);
            } else if self.ladder {
                self.ladder_move(&parameters);
            } else {
                self.air_move(&parameters);
            }
        }
        self.categorize(&crate::context::MovementOptions::default(), view_height);
        self.link(true);
        for contact in self.context.contacts[contact_start..].to_vec() {
            if self.context.removed {
                break;
            }
            if matches!(contact.target, TraceHit::None) || self.already_touched(&contact.target) {
                continue;
            }
            self.touched.push(contact.target.clone());
            let state = self.context.touch(&contact.trace, self.time_slot(), MovementState::Q1Quakeworld(self.state.clone()), false);
            self.set_state(state);
        }
    }

    fn time_slot(&self) -> quake_contracts::time::SourceTime {
        quake_contracts::time::SourceTime::Seconds(0.0)
    }

    /// `run`: run the command through its slices, then finish.
    pub fn run(&mut self, input: &quake_contracts::movement::QwMovementInput, view_height: f32) -> Result<quake_contracts::movement::QwMovementResult, String> {
        let milliseconds = input.command.milliseconds;
        if milliseconds != milliseconds.trunc() || !(0.0..=255.0).contains(&milliseconds) {
            return Err("QuakeWorld command milliseconds must fit its source byte".to_string());
        }
        let ClockProfile::Q1Quakeworld { maximum_command_milliseconds } = input.profile.fields.clock else {
            return Err("QuakeWorld movement needs a QuakeWorld command clock".to_string());
        };
        let slices = crate::q1_quakeworld_decisions::command_slices(milliseconds as i32, maximum_command_milliseconds as i32)?;
        for slice in slices {
            if self.context.removed {
                break;
            }
            let mut command = input.command.clone();
            command.milliseconds = slice.milliseconds as f64;
            if slice.impulse_cleared {
                command.impulse = 0.0;
            }
            self.step_physics(input, command, view_height);
            self.context.substep += 1;
        }
        {
            let state = self.context.lifecycle(MovementState::Q1Quakeworld(self.state.clone()), crate::context::LifecyclePhase::AfterPhysics);
            self.set_state(state);
        }
        if self.context.removed {
            return Ok(quake_contracts::movement::MovementOutcome::ActorRemoved {
                actor: input.fields.actor.id().clone(),
                command_sequence: input.fields.command_sequence,
                effects: self.context.effects.clone(),
            });
        }
        self.finish(input, self.state.angles, self.state.ground.clone(), view_height)
    }

    /// `finishMovement` for the QW family.
    pub fn finish(
        &mut self,
        input: &quake_contracts::movement::QwMovementInput,
        view_angles: Vec3,
        ground: TraceHit,
        view_height: f32,
    ) -> Result<quake_contracts::movement::QwMovementResult, String> {
        let fields = input.fields.clone();
        let mut state = self.context.source_state(MovementState::Q1Quakeworld(self.state.clone()));
        let MovementState::Q1Quakeworld(mut netquake) = state.clone() else {
            return Err("Source client output changed movement dialect".to_string());
        };
        let weapon_step = self.context.services().weapon_step(
            &quake_contracts::movement::WeaponStepInput {
                actor: fields.actor.clone(),
                command: quake_contracts::movement::MovementCommand::Q1Quakeworld(input.command.clone()),
                frame: fields.frame.clone(),
                arsenal: fields.arsenal.clone(),
                animation: fields.animation.clone(),
                environment: fields.environment.clone(),
                gauntlet_hit: false,
            },
            &state,
        );
        for effect in &weapon_step.effects {
            let time = fields.frame.time;
            let substep = self.context.substep;
            self.context.effects.push(quake_contracts::movement::OrderedMovementEffect {
                substep,
                sequence: self.context.effects.len() as u32,
                time,
                effect: effect.clone(),
            });
        }
        if matches!(weapon_step.continuation, Some(quake_contracts::movement::MovementContinuation::ActorRemoved)) {
            return Ok(quake_contracts::movement::MovementOutcome::ActorRemoved {
                actor: fields.actor.id().clone(),
                command_sequence: fields.command_sequence,
                effects: self.context.effects.clone(),
            });
        }
        if let Some(quake_contracts::movement::MovementContinuation::Continue { state: next }) = &weapon_step.continuation.clone() {
            if let MovementState::Q1Quakeworld(next_netquake) = next {
                netquake = next_netquake.clone();
            } else {
                return Err("Weapon callback changed movement family".to_string());
            }
            state = MovementState::Q1Quakeworld(netquake.clone());
        }
        let horizontal_speed = crate::q1_netquake_decisions::horizontal_speed(netquake.velocity);
        let locomotion = crate::locomotion::q1_locomotion(
            self.water_level,
            matches!(ground, TraceHit::None),
            horizontal_speed,
            input.command.forward_move as f32,
        );
        let locomotion = match locomotion {
            crate::locomotion::Locomotion::Swim => quake_contracts::movement::LocomotionAnimation::Swim,
            crate::locomotion::Locomotion::Jump => quake_contracts::movement::LocomotionAnimation::Jump,
            crate::locomotion::Locomotion::Run => quake_contracts::movement::LocomotionAnimation::Run,
            crate::locomotion::Locomotion::Backward => quake_contracts::movement::LocomotionAnimation::Backward,
            crate::locomotion::Locomotion::Idle => quake_contracts::movement::LocomotionAnimation::Idle,
        };
        let animation_step = self.context.services().animation_step(&quake_contracts::movement::AnimationStepInput {
            actor: fields.actor.clone(),
            frame: fields.frame.clone(),
            animation: weapon_step.animation.clone(),
            locomotion,
            backwards: input.command.forward_move < 0.0,
            force: false,
        });
        for effect in &animation_step.effects {
            let time = fields.frame.time;
            let substep = self.context.substep;
            self.context.effects.push(quake_contracts::movement::OrderedMovementEffect {
                substep,
                sequence: self.context.effects.len() as u32,
                time,
                effect: effect.clone(),
            });
        }
        Ok(quake_contracts::movement::MovementOutcome::Active {
            fields: quake_contracts::movement::MovementResultFields {
                actor: fields.actor.id().clone(),
                command_sequence: fields.command_sequence,
                bounds: self.context.bounds(),
                view_angles,
                view_height,
                ground,
                water_level: self.water_level,
                water_type: self.water_type,
                horizontal_speed,
                contacts: self.context.contacts.clone(),
                effects: self.context.effects.clone(),
                arsenal: weapon_step.arsenal.clone(),
                animation: animation_step.animation.clone(),
            },
            state: netquake,
        })
    }

    fn already_touched(&self, hit: &TraceHit) -> bool {
        self.touched.iter().any(|prior| match (prior, hit) {
            (TraceHit::World { model: a }, TraceHit::World { model: b }) => a == b,
            (TraceHit::Actor { actor: a }, TraceHit::Actor { actor: b }) => a.equals(b),
            _ => false,
        })
    }

    fn link(&mut self, touch_triggers: bool) {
        let state = self.context.link(take_state(&mut self.state), touch_triggers);
        self.set_state(state);
    }

    fn set_state(&mut self, state: MovementState) {
        let MovementState::Q1Quakeworld(quakeworld) = state else {
            return;
        };
        self.state = quakeworld;
    }
}

fn take_state(state: &mut QwMovementState) -> MovementState {
    let old = std::mem::replace(
        state,
        QwMovementState {
            origin: Vec3::default(),
            velocity: Vec3::default(),
            angles: Vec3::default(),
            old_buttons: 0,
            water_jump_time_seconds: 0.0,
            dead: false,
            spectator: 0,
            ground: quake_contracts::scene_trace::TraceHit::None,
        },
    );
    MovementState::Q1Quakeworld(old)
}

fn trace_to_body(trace: &quake_contracts::scene_trace::TraceResult) -> BodyTrace {
    BodyTrace {
        fraction: trace.fields().fraction,
        end: trace.fields().end,
        normal: source_plane_normal(trace),
        all_solid: trace.fields().all_solid,
        start_solid: trace.fields().start_solid,
    }
}

fn source_plane_normal(trace: &quake_contracts::scene_trace::TraceResult) -> Vec3 {
    crate::netquake::source_plane_normal(trace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::MovementContext;
    use quake_contracts::movement::{
        AnimationStepInput, AnimationStepResult, MovementTouchContact, WeaponStepInput, WeaponStepResult,
    };
    use quake_contracts::scene_trace::{LeafQueryResult, PointContentsQuery, PointContentsResult, TraceContact, TraceFields, TraceQuery};

    struct FakeScene {
        contents: i32,
    }

    impl quake_contracts::scene_trace::SceneQueries for FakeScene {
        fn trace(&self, _query: &TraceQuery) -> quake_contracts::scene_trace::TraceResult {
            quake_contracts::scene_trace::TraceResult::Q1 {
                fields: TraceFields {
                    fraction: 1.0,
                    end: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    start_solid: false,
                    all_solid: false,
                    contact: TraceContact::None,
                    hit: quake_contracts::scene_trace::TraceHit::None,
                },
                in_open: true,
                in_water: false,
                source_plane: quake_contracts::math::Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 0.0 },
                surface_flags: None,
                contents: None,
            }
        }

        fn point_contents(&self, _query: &PointContentsQuery) -> PointContentsResult {
            PointContentsResult::Q1 { contents: self.contents }
        }

        fn box_leaves(&self, _bounds: &quake_contracts::math::Bounds, _limit: usize) -> LeafQueryResult {
            LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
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
            panic!("unused")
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
    fn open_friction_and_categorize() {
        let services = FakeServices { scene: FakeScene { contents: -1 } };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let mut step = QuakeWorldStep {
            context: MovementContext::new(
                &services,
                owner.owned_actor(owner.actor(0, 0), "p".to_string()),
                quake_contracts::movement::MovementEnvironment {
                    client_outputs: None,
                    speed_multiplier: None,
                    pose: None,
                    health: 100,
                    flight: false,
                    haste: false,
                    invulnerable: false,
                    gravity_multiplier: 1.0,
                },
                quake_contracts::scene_trace::TraceShape::Point,
                None,
                0,
                crate::context::MovementOptions::default(),
            ),
            state: QwMovementState {
                origin: Vec3::default(),
                velocity: Vec3 { x: 100.0, y: 0.0, z: 0.0 },
                angles: Vec3::default(),
                old_buttons: 0,
                water_jump_time_seconds: 0.0,
                dead: false,
                spectator: 0,
                ground: quake_contracts::scene_trace::TraceHit::World { model: 1 },
            },
            command: QwUserCommand {
                milliseconds: 16.0,
                angles: Vec3::default(),
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            },
            frame_seconds: 0.1,
            forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            right: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            water_level: 0,
            water_type: -1,
            ladder: false,
            touched: Vec::new(),
        };
        let parameters = quake_contracts::movement::Q1MovementParameters {
            gravity: 800.0,
            stop_speed: 100.0,
            max_speed: 320.0,
            spectator_max_speed: 500.0,
            accelerate: 10.0,
            air_accelerate: 0.7,
            water_accelerate: 10.0,
            friction: 4.0,
            water_friction: 4.0,
            entity_gravity: 1.0,
        };
        step.friction(&parameters);
        assert_eq!(step.state.velocity.x, 20.0);
        step.categorize(&crate::context::MovementOptions::default(), 22.0);
        assert_eq!(step.water_level, 0);
    }

    #[test]
    fn run_steps() {
        let services = FakeServices { scene: FakeScene { contents: -1 } };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let input = quake_contracts::movement::QwMovementInput {
            fields: quake_contracts::movement::MovementInputFields {
                actor: owner.owned_actor(owner.actor(0, 0), "p".to_string()),
                command_sequence: 1,
                frame: quake_contracts::time::FrameContext {
                    frame: 1,
                    time: quake_contracts::time::SourceTime::Milliseconds(16.0),
                    elapsed: quake_contracts::time::SourceTime::Milliseconds(16.0),
                    phase: quake_contracts::time::FramePhase::FrameEntry,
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
                    state: quake_contracts::movement::WeaponState::Q1 { frame: 0, attack_finished_seconds: 0.0, source_weapon: 0 },
                    ammo: Vec::new(),
                },
                animation: quake_contracts::movement::ActorAnimationState {
                    provider: "p".to_string(),
                    state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
                },
                prediction: true,
            },
            command: QwUserCommand {
                milliseconds: 16.0,
                angles: Vec3::default(),
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            },
            state: QwMovementState {
                origin: Vec3::default(),
                velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angles: Vec3::default(),
                old_buttons: 0,
                water_jump_time_seconds: 0.0,
                dead: false,
                spectator: 0,
                ground: quake_contracts::scene_trace::TraceHit::World { model: 1 },
            },
            profile: quake_contracts::movement::QwMovementProfile {
                fields: quake_contracts::movement::MovementProfileFields {
                    id: "p".to_string(),
                    clock: quake_contracts::time::ClockProfile::Q1Quakeworld { maximum_command_milliseconds: 50 },
                    numeric: quake_contracts::numeric::NumericProfile::q1_donor(),
                },
                parameters: quake_contracts::movement::Q1MovementParameters {
                    gravity: 800.0,
                    stop_speed: 100.0,
                    max_speed: 320.0,
                    spectator_max_speed: 500.0,
                    accelerate: 10.0,
                    air_accelerate: 0.7,
                    water_accelerate: 10.0,
                    friction: 4.0,
                    water_friction: 4.0,
                    entity_gravity: 1.0,
                },
            },
        };
        let mut step = QuakeWorldStep::new(
            MovementContext::new(
                &services,
                owner.owned_actor(owner.actor(0, 0), "p".to_string()),
                input.fields.environment.clone(),
                input.fields.shape.clone(),
                None,
                0,
                crate::context::MovementOptions::default(),
            ),
            &input,
        )
        .unwrap();
        let result = step.run(&input, 22.0).unwrap();
        match &result {
            quake_contracts::movement::MovementOutcome::Active { state, .. } => {
                assert_eq!(state.velocity.x, 0.0);
            }
            quake_contracts::movement::MovementOutcome::ActorRemoved { .. } => panic!("actor removed"),
        }
    }
}
