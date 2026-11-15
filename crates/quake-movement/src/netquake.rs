// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake step primitives.
//! Port of the trace-driven helpers of
//! `src/movement/q1/netquake.ts` (`flyMove`, `pushEntity`,
//! `checkStuck`, `checkWater`, `wallFriction`, `tryUnstick`).
//! The client-think, walk/fly move, and physics orchestration
//! land with the driver.

use quake_contracts::math::Vec3;
use quake_contracts::movement::{MovementState, OrderedMovementEffect, Q1MovementState};
use quake_contracts::scene_trace::{Q1MoveKind, TraceResult};
use quake_core::math::{add3, dot3, scale3, sub3};

use crate::constants::{Q1_CONTENTS_EMPTY, Q1_CONTENTS_WATER, Q1_MOVE_FLYMISSILE, Q1_STEP_HEIGHT};
use crate::q1_netquake_decisions::{clamp_component, sanitize};
use crate::context::{FixAngleRoll, MovementContext};
use crate::sweep_body::{sweep_body, AllSolidVelocity, BodyTrace, CollisionPolicy, SweepStop};

/// `seconds()` in `src/movement/q1/common.ts`: clock value to seconds.
pub fn source_seconds(time: &quake_contracts::time::SourceTime) -> f32 {
    match time {
        quake_contracts::time::SourceTime::Seconds(seconds) => *seconds as f32,
        quake_contracts::time::SourceTime::Milliseconds(milliseconds) => (*milliseconds / 1000.0) as f32,
    }
}

/// Step-trace result of a fly move.
#[derive(Clone, Debug)]
pub struct FlyResult {
    pub blocked: i32,
    pub step_trace: Option<TraceResult>,
}



/// NetQuake step state: movement context plus the player state.
pub struct NetQuakeStep<'a> {
    pub context: MovementContext<'a>,
    pub state: Q1MovementState,
    pub frame_seconds: f32,
    pub solid: &'static str,
    pub time: quake_contracts::time::SourceTime,
    pub ladder: bool,
    pub time_seconds: f32,
    pub max_velocity: Option<f32>,
    pub no_step: bool,
}

impl<'a> NetQuakeStep<'a> {
    /// `velocityBounds`: sanitize origin, clamp velocity components.
    pub fn velocity_bounds(&mut self, maximum: f32) {
        let origin = self.state.origin;
        self.state.origin = Vec3 {
            x: sanitize(origin.x),
            y: sanitize(origin.y),
            z: sanitize(origin.z),
        };
        let velocity = self.state.velocity;
        self.state.velocity = Vec3 {
            x: clamp_component(velocity.x, maximum),
            y: clamp_component(velocity.y, maximum),
            z: clamp_component(velocity.z, maximum),
        };
    }

    /// `gravity`: profile*entity gravity loss per frame.
    pub fn gravity(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters) {
        let gravity = crate::q1_netquake_decisions::gravity_impulse(
            parameters.entity_gravity as f64,
            self.context.gravity_multiplier() as f64,
            parameters.gravity as f64,
            self.frame_seconds as f64,
        ) as f32;
        self.state.velocity.z -= gravity;
    }

    /// `friction` with the edge-friction trace.
    pub fn friction(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters, edge_friction: f32) {
        let horizontal = crate::q1_netquake_decisions::horizontal_speed(self.state.velocity);
        if horizontal == 0.0 {
            return;
        }
        let bounds = self.context.bounds();
        let start = Vec3 {
            x: self.state.origin.x + self.state.velocity.x / horizontal * 16.0,
            y: self.state.origin.y + self.state.velocity.y / horizontal * 16.0,
            z: bounds.min.z,
        };
        let end = Vec3 { x: start.x, y: start.y, z: start.z - 34.0 };
        let trace = self.context.trace(start, end, quake_contracts::scene_trace::TraceShape::Point, Q1MoveKind::NoMonsters);
        let friction = if trace.fields().fraction == 1.0 { parameters.friction * edge_friction } else { parameters.friction };
        let next = crate::q1_netquake_decisions::friction_step(
            [self.state.velocity.x as f64, self.state.velocity.y as f64, self.state.velocity.z as f64],
            friction as f64,
            parameters.stop_speed as f64,
            self.frame_seconds as f64,
        );
        self.state.velocity = Vec3 { x: next[0] as f32, y: next[1] as f32, z: next[2] as f32 };
    }

    /// `accelerate` ground/air direction scaling (velocity shaping
    /// follows waterMove: friction first, then accelerate).
    pub fn accelerate_ground(&mut self, parameters: &quake_contracts::movement::Q1MovementParameters, wish_speed: f32, direction: Vec3, air: bool, frame_seconds: f32) {
        let next = crate::q1_netquake_decisions::accelerate(
            [self.state.velocity.x as f64, self.state.velocity.y as f64, self.state.velocity.z as f64],
            [direction.x as f64, direction.y as f64, direction.z as f64],
            wish_speed as f64,
            parameters.accelerate as f64,
            frame_seconds as f64,
            air,
        );
        self.state.velocity = Vec3 { x: next[0] as f32, y: next[1] as f32, z: next[2] as f32 };
    }

    /// `walkMove`: fly horizontal, then step up and down.
    pub fn walk_move(&mut self, no_step: bool) {
        let old_on_ground = self.state.flags & crate::constants::Q1_FLAG_ONGROUND as i32 != 0;
        self.state.flags &= !(crate::constants::Q1_FLAG_ONGROUND as i32);
        let original = self.state.origin;
        let old_velocity = self.state.velocity;
        let clip = self.fly_move(self.frame_seconds);
        if self.context.removed
            || clip.blocked & 2 == 0
            || (!old_on_ground && self.state.water_level == 0)
            || self.state.move_type != crate::constants::Q1_MOVE_WALK as i32
            || no_step
            || self.state.flags & crate::constants::Q1_FLAG_WATERJUMP as i32 != 0
        {
            return;
        }
        let no_step_origin = self.state.origin;
        let no_step_velocity = self.state.velocity;
        self.state.origin = original;
        self.push_entity(Vec3 { x: 0.0, y: 0.0, z: Q1_STEP_HEIGHT as f32 });
        if self.context.removed {
            return;
        }
        self.state.velocity = Vec3 { x: old_velocity.x, y: old_velocity.y, z: 0.0 };
        let clip = self.fly_move(self.frame_seconds);
        if self.context.removed {
            return;
        }
        let clip = if clip.blocked != 0
            && (original.y - self.state.origin.y).abs() < 0.03125
            && (original.x - self.state.origin.x).abs() < 0.03125
        {
            let unstick = self.try_unstick(old_velocity);
            FlyResult { blocked: unstick.blocked, step_trace: clip.step_trace }
        } else {
            clip
        };
        if self.context.removed {
            return;
        }
        if clip.blocked & 2 != 0 {
            if let Some(trace) = clip.step_trace.as_ref() {
                let trace = trace.clone();
                self.wall_friction(&trace);
            }
        }
        let down = self.push_entity(Vec3 {
            x: 0.0,
            y: 0.0,
            z: -(Q1_STEP_HEIGHT as f32) + old_velocity.z * self.frame_seconds,
        });
        if self.context.removed {
            return;
        }
        if source_plane_normal(&down).z > 0.7 {
            if self.solid == "bsp" {
                self.state.flags |= crate::constants::Q1_FLAG_ONGROUND as i32;
                self.state.ground = down.fields().hit.clone();
            }
        } else {
            self.state.origin = no_step_origin;
            self.state.velocity = no_step_velocity;
        }
    }

    /// `waterMove`: capped wish with the 0.7 factor, fly shaping.
    pub fn water_move(&mut self, command: &quake_contracts::protocol::Q1UserCommand, parameters: &quake_contracts::movement::Q1MovementParameters) {
        let axes = quake_core::math::angle_vectors(self.state.view_angles);
        let forward = command.forward_move as f32;
        let side = command.side_move as f32;
        let mut wish = Vec3 {
            x: axes.forward.x * self.context.speed(forward) + axes.right.x * self.context.speed(side),
            y: axes.forward.y * self.context.speed(forward) + axes.right.y * self.context.speed(side),
            z: axes.forward.z * self.context.speed(forward) + axes.right.z * self.context.speed(side),
        };
        wish.z += if forward == 0.0 && side == 0.0 && command.up_move == 0.0 {
            -60.0
        } else {
            self.context.speed(command.up_move as f32)
        };
        let (wish, mut wish_speed) = crate::q1_netquake_decisions::cap_wish(
            [wish.x as f64, wish.y as f64, wish.z as f64],
            self.context.speed(parameters.max_speed) as f64,
        );
        wish_speed = wish_speed * 0.7;
        let next = crate::q1_netquake_decisions::fly_shaping(
            [self.state.velocity.x as f64, self.state.velocity.y as f64, self.state.velocity.z as f64],
            wish,
            wish_speed,
            parameters.friction as f64,
            parameters.accelerate as f64,
            self.frame_seconds as f64,
        );
        self.state.velocity = Vec3 { x: next[0] as f32, y: next[1] as f32, z: next[2] as f32 };
    }

    /// `airMove`: noclip freezes velocity; ground friction+accelerate;
    /// air accelerate with the teleport gate.
    pub fn air_move(&mut self, command: &quake_contracts::protocol::Q1UserCommand, parameters: &quake_contracts::movement::Q1MovementParameters, edge_friction: f32, time_seconds: f32) {
        let axes = quake_core::math::angle_vectors(self.state.angles);
        let forward = if time_seconds < self.state.teleport_time_seconds && command.forward_move < 0.0 {
            0.0
        } else {
            command.forward_move as f32
        };
        let side = command.side_move as f32;
        let walk = self.state.move_type == crate::constants::Q1_MOVE_WALK as i32;
        let wish = Vec3 {
            x: axes.forward.x * self.context.speed(forward) + axes.right.x * self.context.speed(side),
            y: axes.forward.y * self.context.speed(forward) + axes.right.y * self.context.speed(side),
            z: if walk { 0.0 } else { self.context.speed(command.up_move as f32) },
        };
        let (wish, wish_speed) = crate::q1_netquake_decisions::cap_wish(
            [wish.x as f64, wish.y as f64, wish.z as f64],
            self.context.speed(parameters.max_speed) as f64,
        );
        let wish_vec = Vec3 { x: wish[0] as f32, y: wish[1] as f32, z: wish[2] as f32 };
        let direction = quake_core::math::normalize3_or_zero(wish_vec);
        let wish_speed = wish_speed as f32;
        if self.state.move_type == crate::constants::Q1_MOVE_NOCLIP as i32 {
            self.state.velocity = wish_vec;
        } else if self.state.flags & crate::constants::Q1_FLAG_ONGROUND as i32 != 0 {
            self.friction(parameters, edge_friction);
            self.accelerate_ground(parameters, wish_speed, direction, false, self.frame_seconds);
        } else {
            self.accelerate_ground(parameters, wish_speed, wish_vec, true, self.frame_seconds);
        }
    }

    /// `alternateNoclip`: doubled up-move wish, capped, frozen.
    pub fn alternate_noclip(&mut self, command: &quake_contracts::protocol::Q1UserCommand, parameters: &quake_contracts::movement::Q1MovementParameters) {
        let axes = quake_core::math::angle_vectors(self.state.view_angles);
        let forward = command.forward_move as f32;
        let side = command.side_move as f32;
        let wish = Vec3 {
            x: axes.forward.x * self.context.speed(forward) + axes.right.x * self.context.speed(side),
            y: axes.forward.y * self.context.speed(forward) + axes.right.y * self.context.speed(side),
            z: axes.forward.z * self.context.speed(forward) + axes.right.z * self.context.speed(side) + self.context.speed(command.up_move as f32) * 2.0,
        };
        let (wish, _) = crate::q1_netquake_decisions::cap_wish(
            [wish.x as f64, wish.y as f64, wish.z as f64],
            self.context.speed(parameters.max_speed) as f64,
        );
        self.state.velocity = Vec3 { x: wish[0] as f32, y: wish[1] as f32, z: wish[2] as f32 };
    }

    /// `ladderMove`: wish shaped by the ladder wish-z rule.
    pub fn ladder_move(&mut self, command: &quake_contracts::protocol::Q1UserCommand, parameters: &quake_contracts::movement::Q1MovementParameters) {
        let axes = quake_core::math::angle_vectors(self.state.view_angles);
        let forward = command.forward_move as f32;
        let side = command.side_move as f32;
        let wish = Vec3 {
            x: axes.forward.x * self.context.speed(forward) + axes.right.x * self.context.speed(side),
            y: axes.forward.y * self.context.speed(forward) + axes.right.y * self.context.speed(side),
            z: axes.forward.z * self.context.speed(forward) + axes.right.z * self.context.speed(side),
        };
        let wish_z = MovementContext::ladder_wish_z(wish.z, forward, command.up_move as f32, self.state.velocity.z);
        let wish_vel = Vec3 { x: wish.x, y: wish.y, z: wish_z };
        let normalized = quake_core::math::normalize3_or_zero(wish_vel);
        let wish_speed = quake_core::math::length3(wish_vel).min(self.context.speed(parameters.max_speed));
        let speed = crate::q1_netquake_decisions::horizontal_speed(self.state.velocity);
        let mut new_speed = 0.0;
        if speed != 0.0 {
            new_speed = (speed as f64 - self.frame_seconds as f64 * speed as f64 * parameters.friction as f64).max(0.0);
            let scale = (new_speed / speed as f64) as f32;
            self.state.velocity = scale3(self.state.velocity, scale);
        }
        if wish_speed > 0.0 {
            let add = wish_speed as f64 - new_speed;
            if add > 0.0 {
                let accel = add.min(parameters.accelerate as f64 * wish_speed as f64 * self.frame_seconds as f64) as f32;
                self.state.velocity = add3(self.state.velocity, scale3(normalized, accel));
            }
        } else if self.state.velocity.z > 0.0 {
            self.state.velocity.z = (self.state.velocity.z - parameters.gravity * self.frame_seconds).max(0.0);
        } else {
            self.state.velocity.z = (self.state.velocity.z + parameters.gravity * self.frame_seconds).min(0.0);
        }
    }

    /// `clientThink`: punch decay, view roll, water jump/drag,
    /// ladder probe, and the water/ladder/air branch.
    pub fn client_think(
        &mut self,
        command: &quake_contracts::protocol::Q1UserCommand,
        parameters: &quake_contracts::movement::Q1MovementParameters,
        source_punch: Option<Vec3>,
        roll_speed: f32,
        roll_angle: f32,
        fix_angle_roll: FixAngleRoll,
        source_water_drag: bool,
        no_clip_angle_hack: bool,
        edge_friction: f32,
        time_seconds: f32,
    ) {
        if self.state.move_type == crate::constants::Q1_MOVE_NONE as i32 {
            return;
        }
        if let Some(punch) = source_punch {
            self.state.punch_angles = punch;
        } else {
            let length = quake_core::math::length3(self.state.punch_angles);
            self.state.punch_angles = scale3(
                quake_core::math::normalize3_or_zero(self.state.punch_angles),
                (length - 10.0 * self.frame_seconds).max(0.0),
            );
        }
        if self.state.health <= 0 {
            return;
        }
        let side = dot3(self.state.velocity, quake_core::math::angle_vectors(self.state.angles).right) as f64;
        let roll = crate::q1_netquake_decisions::client_roll(side, roll_speed as f64, roll_angle as f64) as f32;
        if !self.state.fix_angle {
            self.state.angles = Vec3 {
                x: -(self.state.view_angles.x + self.state.punch_angles.x) / 3.0,
                y: self.state.view_angles.y + self.state.punch_angles.y,
                z: roll,
            };
        } else if fix_angle_roll == FixAngleRoll::Source {
            self.state.angles.z = roll;
        }
        if self.state.flags & crate::constants::Q1_FLAG_WATERJUMP as i32 != 0 {
            if time_seconds > self.state.teleport_time_seconds || self.state.water_level == 0 {
                self.state.flags &= !(crate::constants::Q1_FLAG_WATERJUMP as i32);
                self.state.teleport_time_seconds = 0.0;
            }
            self.state.velocity = Vec3 {
                x: self.state.water_jump_direction.x,
                y: self.state.water_jump_direction.y,
                z: self.state.velocity.z,
            };
            return;
        }
        if source_water_drag && self.state.water_level > 0 && self.state.move_type != crate::constants::Q1_MOVE_NOCLIP as i32 {
            let drag = 0.8 * self.state.water_level as f32 * self.frame_seconds;
            self.state.velocity = add3(self.state.velocity, scale3(self.state.velocity, -drag));
        }
        self.ladder = self.state.move_type == crate::constants::Q1_MOVE_WALK as i32
            && self.state.water_level < 2
            && self.context.ladder_ahead(
                self.state.origin,
                quake_core::math::angle_vectors(self.state.view_angles).forward,
            );
        if self.state.move_type == crate::constants::Q1_MOVE_NOCLIP as i32 && no_clip_angle_hack {
            self.alternate_noclip(command, parameters);
        } else if self.state.water_level >= 2 && self.state.move_type != crate::constants::Q1_MOVE_NOCLIP as i32 {
            self.water_move(command, parameters);
        } else if self.ladder {
            self.ladder_move(command, parameters);
        } else {
            self.air_move(command, parameters, edge_friction, time_seconds);
        }
    }

    /// `toss`: angular turn, push, bounce velocity clip.
    pub fn toss(&mut self, rerelease: bool, gravity: f32) {
        if self.state.flags & crate::constants::Q1_FLAG_ONGROUND as i32 != 0 {
            return;
        }
        self.velocity_bounds(2000.0);
        if self.state.move_type != crate::constants::Q1_MOVE_FLY as i32
            && self.state.move_type != crate::constants::Q1_MOVE_FLYMISSILE as i32
        {
            self.state.velocity.z -= gravity;
        }
        self.state.angles = add3(self.state.angles, scale3(self.state.angular_velocity, self.frame_seconds));
        let trace = self.push_entity(scale3(self.state.velocity, self.frame_seconds));
        if trace.fields().fraction == 1.0 || self.context.removed {
            return;
        }
        let bounces = self.state.move_type == crate::constants::Q1_MOVE_BOUNCE as i32
            || (self.state.move_type == crate::constants::Q1_MOVE_GIB as i32 && rerelease);
        self.state.velocity = clip_velocity(self.state.velocity, source_plane_normal(&trace), if bounces { 1.5 } else { 1.0 });
        if source_plane_normal(&trace).z > 0.7 && (self.state.velocity.z < 60.0 || !bounces) {
            self.state.flags |= crate::constants::Q1_FLAG_ONGROUND as i32;
            self.state.ground = trace.fields().hit.clone();
            self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            self.state.angular_velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        }
        self.water_transition();
    }

    /// `waterTransition`: source water type/level update. Returns
    /// whether a splash sound is owed.
    pub fn water_transition(&mut self) -> bool {
        let contents = self.context.contents(self.state.origin).unwrap_or(Q1_CONTENTS_EMPTY);
        let transition = crate::water_transition::q1_water_transition(self.state.water_type, contents);
        self.state.water_type = transition.water_type;
        self.state.water_level = transition.water_level;
        transition.splash
    }

    /// `idealPitch`: stepped floor heights ahead.
    pub fn ideal_pitch(&mut self, scale: f32, view_height: f32) {
        if self.state.flags & crate::constants::Q1_FLAG_ONGROUND as i32 == 0 {
            return;
        }
        let yaw = self.state.angles.y;
        let radians = (yaw * std::f32::consts::PI * 2.0) / 360.0;
        let sine = radians.sin();
        let cosine = radians.cos();
        let origin = self.state.origin;
        let mut heights = Vec::new();
        for i in 0..6i32 {
            let distance = (i as f32 + 3.0) * 12.0;
            let top = Vec3 { x: origin.x + cosine * distance, y: origin.y + sine * distance, z: origin.z + view_height };
            let bottom = Vec3 { x: top.x, y: top.y, z: top.z - 160.0 };
            let trace = self.context.trace(top, bottom, quake_contracts::scene_trace::TraceShape::Point, Q1MoveKind::NoMonsters);
            if trace.fields().all_solid || trace.fields().fraction == 1.0 {
                return;
            }
            heights.push(top.z + trace.fields().fraction * (bottom.z - top.z));
        }
        let mut direction = 0i32;
        let mut steps = 0i32;
        let mut previous = heights[0];
        for height in heights.iter().skip(1) {
            let step = (height - previous).trunc() as i32;
            previous = *height;
            if (step as f32) > -0.1 && (step as f32) < 0.1 {
                continue;
            }
            if direction != 0 && (step - direction).abs() > 0.1 as i32 {
                return;
            }
            steps += 1;
            direction = step;
        }
        if direction == 0 {
            self.state.ideal_pitch = 0.0;
        } else if steps >= 2 {
            self.state.ideal_pitch = -(direction as f32) * scale;
        }
    }

    /// `playerActions`: water jump and jump-button authority.
    /// Returns the jump action for the host sound hook.
    pub fn player_actions(
        &mut self,
        command: &quake_contracts::protocol::Q1UserCommand,
        jump_authority: crate::context::JumpAuthority,
        view_height: f32,
        time: f64,
    ) -> crate::player_actions::JumpAction {
        if jump_authority == crate::context::JumpAuthority::SourceGamecode
            || self.state.health <= 0
            || view_height == 0.0
            || self.state.move_type != crate::constants::Q1_MOVE_WALK as i32
        {
            return crate::player_actions::JumpAction::None;
        }
        if self.state.water_level == 2 {
            let axes = quake_core::math::angle_vectors(self.state.angles);
            let forward = Vec3 { x: axes.forward.x, y: axes.forward.y, z: 0.0 };
            let start = add3(self.state.origin, Vec3 { x: 0.0, y: 0.0, z: 8.0 });
            let low = self.context.trace(start, add3(start, scale3(forward, 24.0)), quake_contracts::scene_trace::TraceShape::Point, Q1MoveKind::NoMonsters);
            let plane = source_plane_normal(&low);
            let raised = add3(start, Vec3 { x: 0.0, y: 0.0, z: self.context.bounds().max.z - 8.0 });
            let high = self.context.trace(raised, add3(raised, scale3(forward, 24.0)), quake_contracts::scene_trace::TraceShape::Point, Q1MoveKind::NoMonsters);
            if let Some((flags, velocity, direction, teleport_seconds)) = crate::player_actions::q1_check_water_jump(
                self.state.flags as u32,
                [self.state.velocity.x, self.state.velocity.y, self.state.velocity.z],
                low.fields().fraction,
                [plane.x, plane.y, plane.z],
                high.fields().fraction,
                self.context.bounds().max.z,
                time,
            ) {
                self.state.flags = flags as i32;
                self.state.velocity.z = velocity[2];
                self.state.water_jump_direction = Vec3 { x: direction[0], y: direction[1], z: direction[2] };
                self.state.teleport_time_seconds = teleport_seconds as f32;
            }
        }
        if command.buttons as i32 & 2 != 0 {
            let (flags, velocity_z, action) = crate::player_actions::q1_player_jump(
                self.state.flags as u32,
                self.state.water_level,
                self.state.water_type,
                self.state.velocity.z,
            );
            self.state.flags = flags as i32;
            self.state.velocity.z = velocity_z;
            action
        } else {
            self.state.flags |= crate::constants::Q1_FLAG_JUMPRELEASED as i32;
            crate::player_actions::JumpAction::None
        }
    }

    /// `flyMove`: swept slide with onground/step-trace impacts.
    /// Impacts are logged during the sweep and replayed in bump
    /// order afterwards; in the source they run mid-sweep, which
    /// differs only when a touch teleports the actor mid-bump.
    pub fn fly_move(&mut self, time: f32) -> FlyResult {
        let mut bumps: Vec<(TraceResult, Vec3)> = Vec::new();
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
            time,
            &policy,
            true,
            &mut |start, end| {
                let shape = context.shape();
                let trace = context.trace(start, end, shape, Q1MoveKind::Normal);
                bumps.push((trace.clone(), source_plane_normal(&trace)));
                trace_to_body(&trace)
            },
        );
        let mut blocked = 0i32;
        let mut step_trace: Option<TraceResult> = None;
        for (trace, normal) in bumps.iter().filter(|(trace, _)| trace.fields().fraction < 1.0) {
            if normal.z > 0.7 {
                blocked |= 1;
                if self.context.is_bsp(&trace.fields().hit) {
                    self.state.flags |= crate::constants::Q1_FLAG_ONGROUND as i32;
                    self.state.ground = trace.fields().hit.clone();
                }
            }
            if normal.z == 0.0 {
                blocked |= 2;
                step_trace = Some(trace.clone());
            }
            let step_time = self.time;
            let state = self.context.touch(trace, step_time, take_state(&mut self.state), true);
            self.set_state(state);
        }
        match stop {
            SweepStop::Solid | SweepStop::PlaneLimit => blocked = 3,
            SweepStop::CreaseBlocked => blocked = 7,
            _ => {}
        }
        FlyResult { blocked, step_trace }
    }

    /// `pushEntity`: trace to a pushed origin, link, then impact.
    pub fn push_entity(&mut self, push: Vec3) -> TraceResult {
        let end = add3(self.state.origin, push);
        let movement = if self.state.move_type == Q1_MOVE_FLYMISSILE as i32 {
            Q1MoveKind::Missile
        } else if matches!(self.solid, "not" | "trigger") {
            Q1MoveKind::NoMonsters
        } else {
            Q1MoveKind::Normal
        };
        let shape = self.context.shape();
        let trace = self.context.trace(self.state.origin, end, shape, movement);
        self.state.origin = trace.fields().end;
        self.link();
        if !self.context.removed && !matches!(trace.fields().hit, quake_contracts::scene_trace::TraceHit::None) {
            let time = self.time;
            let state = self.context.touch(&trace, time, take_state(&mut self.state), true);
            self.set_state(state);
        }
        trace
    }

    /// `checkStuck`: old-origin fallback, then the 18x3x3 rescan.
    pub fn check_stuck(&mut self) {
        if self.context.position_free(self.state.origin) {
            self.state.old_origin = self.state.origin;
            return;
        }
        let original = self.state.origin;
        self.state.origin = self.state.old_origin;
        if self.context.position_free(self.state.origin) {
            self.link();
            return;
        }
        for z in 0..18i32 {
            for x in -1..=1i32 {
                for y in -1..=1i32 {
                    self.state.origin = add3(original, Vec3 { x: x as f32, y: y as f32, z: z as f32 });
                    if self.context.position_free(self.state.origin) {
                        self.link();
                        return;
                    }
                }
            }
        }
        self.state.origin = original;
    }

    /// `checkWater`: contents cascade; returns true above level 1.
    pub fn check_water(&mut self, view_height: f32) -> bool {
        let bounds = self.context.bounds();
        let origin = self.state.origin;
        let mut point = Vec3 { x: origin.x, y: origin.y, z: origin.z + bounds.min.z + 1.0 };
        self.state.water_level = 0;
        self.state.water_type = Q1_CONTENTS_EMPTY;
        let contents = self.context.contents(point).unwrap_or(Q1_CONTENTS_EMPTY);
        if contents <= Q1_CONTENTS_WATER {
            self.state.water_type = contents;
            self.state.water_level = 1;
            point = Vec3 { x: point.x, y: point.y, z: origin.z + (bounds.min.z + bounds.max.z) * 0.5 };
            if self.context.contents(point).unwrap_or(Q1_CONTENTS_EMPTY) <= Q1_CONTENTS_WATER {
                self.state.water_level = 2;
                point = Vec3 { x: point.x, y: point.y, z: origin.z + view_height };
                if self.context.contents(point).unwrap_or(Q1_CONTENTS_EMPTY) <= Q1_CONTENTS_WATER {
                    self.state.water_level = 3;
                }
            }
        }
        self.state.water_level > 1
    }

    /// `wallFriction`: damp the into-wall slide by `1 + d`.
    pub fn wall_friction(&mut self, trace: &TraceResult) {
        let forward = quake_core::math::angle_vectors(self.state.view_angles).forward;
        let normal = source_plane_normal(trace);
        let d = dot3(normal, forward) + 0.5;
        if d >= 0.0 {
            return;
        }
        let into = scale3(normal, dot3(normal, self.state.velocity));
        let side = sub3(self.state.velocity, into);
        self.state.velocity = Vec3 {
            x: side.x * (1.0 + d),
            y: side.y * (1.0 + d),
            z: self.state.velocity.z,
        };
    }

    /// `tryUnstick`: 8-direction push/rescan; zero velocity on failure.
    pub fn try_unstick(&mut self, old_velocity: Vec3) -> FlyResult {
        let original = self.state.origin;
        let directions = [
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 2.0, z: 0.0 },
            Vec3 { x: -2.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: -2.0, z: 0.0 },
            Vec3 { x: 2.0, y: 2.0, z: 0.0 },
            Vec3 { x: -2.0, y: 2.0, z: 0.0 },
            Vec3 { x: 2.0, y: -2.0, z: 0.0 },
            Vec3 { x: -2.0, y: -2.0, z: 0.0 },
        ];
        for direction in directions {
            self.push_entity(direction);
            if self.context.removed {
                return FlyResult { blocked: 7, step_trace: None };
            }
            self.state.velocity = Vec3 { x: old_velocity.x, y: old_velocity.y, z: 0.0 };
            let clip = self.fly_move(0.1);
            if self.context.removed || (original.y - self.state.origin.y).abs() > 4.0 || (original.x - self.state.origin.x).abs() > 4.0 {
                return clip;
            }
            self.state.origin = original;
        }
        self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        FlyResult { blocked: 7, step_trace: None }
    }

    /// Constructor validation and copies (`NetQuakeMove` ctor).
    pub fn new(
        context: MovementContext<'a>,
        input: &quake_contracts::movement::Q1MovementInput,
        time_seconds: f32,
    ) -> Result<Self, String> {
        match input.profile.edition {
            quake_contracts::movement::Q1MovementEdition::Quake64 => {
                return Err("Quake64 movement requires a qualified source physics profile".to_string())
            }
            _ => {}
        }
        let quake_contracts::time::ClockProfile::Q1Netquake { .. } = input.profile.fields.clock else {
            return Err("NetQuake movement requires a NetQuake frame clock".to_string());
        };
        let mut state = input.state.clone();
        if input.fields.environment.flight && input.fields.environment.health > 0 && state.move_type == crate::constants::Q1_MOVE_WALK as i32 {
            state.move_type = crate::constants::Q1_MOVE_FLY as i32;
        }
        Ok(Self {
            context,
            state,
            frame_seconds: source_seconds(&input.fields.frame.elapsed),
            solid: "bsp",
            time: input.fields.frame.time,
            ladder: false,
            time_seconds,
            max_velocity: None,
            no_step: false,
        })
    }

    fn link(&mut self) {
        let state = self.context.link(take_state(&mut self.state), true);
        self.set_state(state);
    }

    fn set_state(&mut self, state: MovementState) {
        let MovementState::Q1Netquake(netquake) = state else {
            return;
        };
        self.state = netquake;
    }

    fn think(&mut self) -> bool {
        let state = self.context.lifecycle(take_state(&mut self.state), crate::context::LifecyclePhase::Think);
        self.set_state(state);
        !self.context.removed
    }

    /// `prepare`: client think, then the source state.
    pub fn prepare(&mut self, input: &quake_contracts::movement::Q1MovementInput) -> Result<Q1MovementState, String> {
        self.state.view_angles = input.command.view_angles;
        let parameters = &input.profile.parameters;
        self.client_think(
            &input.command,
            parameters,
            None,
            200.0,
            2.0,
            crate::context::FixAngleRoll::Source,
            false,
            input.profile.no_clip_angle_hack,
            input.profile.edge_friction,
            self.time_seconds,
        );
        let state = self.context.source_state(MovementState::Q1Netquake(self.state.clone()));
        match state {
            MovementState::Q1Netquake(netquake) => Ok(netquake),
            _ => Err("NetQuake output changed movement dialect".to_string()),
        }
    }

    /// `physicsStep`: the classic SV_Physics_Client order.
    #[allow(clippy::too_many_arguments)]
    pub fn physics_step(
        &mut self,
        input: &quake_contracts::movement::Q1MovementInput,
        command: &quake_contracts::protocol::Q1UserCommand,
        _splash: &mut dyn FnMut() -> (),
    ) -> Result<quake_contracts::movement::Q1MovementResult, String> {
        let parameters = input.profile.parameters.clone();
        let max_speed = self.context.speed(parameters.max_speed);
        let edge_friction = input.profile.edge_friction;
        let time_seconds = self.time_seconds;
        self.ladder = self.ladder || (self.state.move_type == crate::constants::Q1_MOVE_WALK as i32
            && self.state.water_level < 2
            && self.context.ladder_ahead(self.state.origin, quake_core::math::angle_vectors(self.state.view_angles).forward));
        {
            let state = self.context.lifecycle(take_state(&mut self.state), crate::context::LifecyclePhase::BeforePhysics);
            self.set_state(state);
        }
        if !self.context.removed && input.fields.environment.pose.is_none() {
            self.player_actions(command, crate::context::JumpAuthority::SelectedMovement, 22.0, time_seconds as f64);
        }
        let extension = self.state.move_type == crate::constants::Q1_MOVE_STEP as i32
            || self.state.move_type == crate::constants::Q1_MOVE_FLYMISSILE as i32
            || self.state.move_type == crate::constants::Q1_MOVE_GIB as i32;
        let think = |this: &mut Self| -> bool {
            if extension {
                !this.context.removed
            } else {
                this.think()
            }
        };
        if !self.context.removed {
            self.velocity_bounds(self.max_velocity.unwrap_or(2000.0));
            if input.fields.environment.pose.is_some() {
                if think(self) {
                    self.state.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
                    let _ = self.check_water(22.0);
                }
            } else {
                match self.state.move_type {
                    m if m == crate::constants::Q1_MOVE_NONE as i32 => {
                        think(self);
                    }
                    m if m == crate::constants::Q1_MOVE_WALK as i32 => {
                        if think(self) {
                            if !self.check_water(22.0) && !self.ladder && self.state.flags & crate::constants::Q1_FLAG_WATERJUMP as i32 == 0 {
                                self.gravity(&parameters);
                            }
                            self.check_stuck();
                            if !self.context.removed {
                                self.walk_move(self.no_step);
                            }
                        }
                    }
                    m if m == crate::constants::Q1_MOVE_FLY as i32 => {
                        if think(self) {
                            self.fly_move(self.frame_seconds);
                        }
                    }
                    m if m == crate::constants::Q1_MOVE_NOCLIP as i32 => {
                        if think(self) {
                            self.state.origin = add3(self.state.origin, scale3(self.state.velocity, self.frame_seconds));
                        }
                    }
                    m if m == crate::constants::Q1_MOVE_TOSS as i32 || m == crate::constants::Q1_MOVE_BOUNCE as i32 => {
                        if think(self) {
                            self.toss(false, crate::q1_netquake_decisions::gravity_impulse(parameters.entity_gravity as f64, self.context.gravity_multiplier() as f64, parameters.gravity as f64, self.frame_seconds as f64) as f32);
                        }
                    }
                    m if m == crate::constants::Q1_MOVE_FLYMISSILE as i32 => {
                        self.toss(false, crate::q1_netquake_decisions::gravity_impulse(parameters.entity_gravity as f64, self.context.gravity_multiplier() as f64, parameters.gravity as f64, self.frame_seconds as f64) as f32);
                    }
                    m if m == crate::constants::Q1_MOVE_GIB as i32 => {
                        if input.profile.edition != quake_contracts::movement::Q1MovementEdition::Rerelease {
                            return Err("MOVETYPE_GIB requires Quake rerelease behavior".to_string());
                        }
                        self.toss(true, crate::q1_netquake_decisions::gravity_impulse(parameters.entity_gravity as f64, self.context.gravity_multiplier() as f64, parameters.gravity as f64, self.frame_seconds as f64) as f32);
                    }
                    m if m == crate::constants::Q1_MOVE_STEP as i32 => {
                        if self.state.flags & (crate::constants::Q1_FLAG_ONGROUND as i32 | crate::constants::Q1_FLAG_FLY as i32 | crate::constants::Q1_FLAG_SWIM as i32) == 0 {
                            let hit_sound = self.state.velocity.z < parameters.gravity * -0.1;
                            self.gravity(&parameters);
                            self.velocity_bounds(self.max_velocity.unwrap_or(2000.0));
                            self.fly_move(self.frame_seconds);
                            self.link();
                            if !self.context.removed && hit_sound && self.state.flags & crate::constants::Q1_FLAG_ONGROUND as i32 != 0 {
                                // `demon/dland2.wav` host sound hook.
                            }
                        }
                        if !self.context.removed {
                            let _ = self.water_transition();
                        }
                    }
                    other => return Err(format!("Unsupported NetQuake player movetype {other}")),
                }
            }
        }
        if !self.context.removed {
            self.link();
            let state = self.context.lifecycle(take_state(&mut self.state), crate::context::LifecyclePhase::AfterPhysics);
            self.set_state(state);
        }
        if self.context.removed {
            return Ok(quake_contracts::movement::MovementOutcome::ActorRemoved {
                actor: input.fields.actor.id().clone(),
                command_sequence: input.fields.command_sequence,
                effects: self.context.effects.clone(),
            });
        }
        let view_angles = self.state.view_angles;
        let ground = if self.state.flags & crate::constants::Q1_FLAG_ONGROUND as i32 != 0 {
            self.state.ground.clone()
        } else {
            quake_contracts::scene_trace::TraceHit::None
        };
        self.ideal_pitch(0.8, 22.0);
        self.finish(input, view_angles, ground)
    }

    /// `finishMovement`: weapon step, locomotion, animation step,
    /// result assembly.
    pub fn finish(
        &mut self,
        input: &quake_contracts::movement::Q1MovementInput,
        view_angles: Vec3,
        ground: quake_contracts::scene_trace::TraceHit,
    ) -> Result<quake_contracts::movement::Q1MovementResult, String> {
        let fields = input.fields.clone();
        let mut state = self.context.source_state(MovementState::Q1Netquake(self.state.clone()));
        let MovementState::Q1Netquake(mut netquake) = state.clone() else {
            return Err("Source client output changed movement dialect".to_string());
        };
        let weapon_step = self.context.services().weapon_step(
            &quake_contracts::movement::WeaponStepInput {
                actor: fields.actor.clone(),
                command: quake_contracts::movement::MovementCommand::Q1Netquake(input.command.clone()),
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
            self.context.effects.push(OrderedMovementEffect {
                substep,
                sequence: self.context.effects.len() as u32,
                time,
                effect: effect.clone(),
            });
        }
        if let Some(quake_contracts::movement::MovementContinuation::ActorRemoved) = weapon_step.continuation.clone() {
            return Ok(quake_contracts::movement::MovementOutcome::ActorRemoved {
                actor: fields.actor.id().clone(),
                command_sequence: fields.command_sequence,
                effects: self.context.effects.clone(),
            });
        }
        if let Some(quake_contracts::movement::MovementContinuation::Continue { state: next }) = &weapon_step.continuation.clone() {
            if let MovementState::Q1Netquake(next_netquake) = next {
                netquake = next_netquake.clone();
            } else {
                return Err("Weapon callback changed movement family".to_string());
            }
            state = MovementState::Q1Netquake(netquake.clone());
        }
        let horizontal_speed = crate::q1_netquake_decisions::horizontal_speed(netquake.velocity);
        let locomotion = crate::locomotion::q1_locomotion(
            netquake.water_level,
            matches!(ground, quake_contracts::scene_trace::TraceHit::None),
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
            self.context.effects.push(OrderedMovementEffect {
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
                view_height: view_angles.z,
                ground,
                water_level: netquake.water_level,
                water_type: netquake.water_type,
                horizontal_speed,
                contacts: self.context.contacts.clone(),
                effects: self.context.effects.clone(),
                arsenal: weapon_step.arsenal.clone(),
                animation: animation_step.animation.clone(),
            },
            state: netquake,
        })
    }
}

/// `clipVelocity` with overbounce (plus the 0.1 zeroes).
fn clip_velocity(velocity: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let backoff = dot3(velocity, normal) * overbounce;
    let out = Vec3 {
        x: velocity.x - normal.x * backoff,
        y: velocity.y - normal.y * backoff,
        z: velocity.z - normal.z * backoff,
    };
    Vec3 {
        x: if out.x.abs() < 0.1 { 0.0 } else { out.x },
        y: if out.y.abs() < 0.1 { 0.0 } else { out.y },
        z: if out.z.abs() < 0.1 { 0.0 } else { out.z },
    }
}

fn trace_to_body(trace: &TraceResult) -> BodyTrace {
    BodyTrace {
        fraction: trace.fields().fraction,
        end: trace.fields().end,
        normal: source_plane_normal(trace),
        all_solid: trace.fields().all_solid,
        start_solid: trace.fields().start_solid,
    }
}

pub(crate) fn source_plane_normal(trace: &TraceResult) -> Vec3 {
    match trace {
        TraceResult::Q1 { source_plane, .. } => source_plane.normal,
        TraceResult::Q2 { source_plane, .. } => source_plane.plane.normal,
        TraceResult::Q3 { source_plane, .. } => source_plane.plane.normal,
    }
}

fn take_state(state: &mut Q1MovementState) -> MovementState {
    let old = std::mem::replace(
        state,
        Q1MovementState {
            origin: Vec3::default(),
            velocity: Vec3::default(),
            angles: Vec3::default(),
            old_origin: Vec3::default(),
            angular_velocity: Vec3::default(),
            view_angles: Vec3::default(),
            punch_angles: Vec3::default(),
            move_type: 0,
            flags: 0,
            ground: quake_contracts::scene_trace::TraceHit::None,
            water_level: 0,
            water_type: 0,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3::default(),
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 0,
        },
    );
    MovementState::Q1Netquake(old)
}

fn restore_state(state: &mut Q1MovementState, next: MovementState) {
    if let MovementState::Q1Netquake(netquake) = next {
        *state = netquake;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::movement::{
        AnimationStepInput, AnimationStepResult, MovementServices, MovementTouchContact,
        WeaponStepInput, WeaponStepResult,
    };
    use quake_contracts::scene_trace::{LeafQueryResult, PointContentsQuery, PointContentsResult, TraceContact, TraceFields, TraceQuery};

    struct FakeScene {
        contents: i32,
    }

    impl quake_contracts::scene_trace::SceneQueries for FakeScene {
        fn trace(&self, _query: &TraceQuery) -> TraceResult {
            TraceResult::Q1 {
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

    impl MovementServices for FakeServices {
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

    fn state() -> Q1MovementState {
        Q1MovementState {
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            velocity: Vec3 { x: 100.0, y: 0.0, z: 0.0 },
            angles: Vec3::default(),
            old_origin: Vec3::default(),
            angular_velocity: Vec3::default(),
            view_angles: Vec3::default(),
            punch_angles: Vec3::default(),
            move_type: 0,
            flags: 0,
            ground: quake_contracts::scene_trace::TraceHit::None,
            water_level: 0,
            water_type: -1,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3::default(),
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 100,
        }
    }

    #[test]
    fn open_fly_and_water() {
        let services = FakeServices { scene: FakeScene { contents: -10 } };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let mut step = NetQuakeStep {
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
            state: state(),
            frame_seconds: 0.1,
            solid: "bsp",
            time: quake_contracts::time::SourceTime::Seconds(0.0),
            ladder: false,
            time_seconds: 0.0,
            max_velocity: None,
            no_step: false,
        };
        let result = step.fly_move(0.1);
        assert_eq!(result.blocked, 0);
        assert_eq!(step.state.origin, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        assert!(step.check_water(22.0));
        assert_eq!(step.state.water_level, 3);
        step.state.water_level = 0;
        step.check_stuck();
        assert_eq!(step.state.old_origin, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
    }

    #[test]
    fn velocity_and_gravity() {
        let services = FakeServices { scene: FakeScene { contents: -1 } };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let mut step = NetQuakeStep {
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
            state: state(),
            frame_seconds: 0.1,
            solid: "bsp",
            time: quake_contracts::time::SourceTime::Seconds(0.0),
            ladder: false,
            time_seconds: 0.0,
            max_velocity: None,
            no_step: false,
        };
        step.velocity_bounds(50.0);
        assert_eq!(step.state.velocity, Vec3 { x: 50.0, y: 0.0, z: 0.0 });
        let parameters = quake_contracts::movement::Q1MovementParameters {
            gravity: 800.0,
            stop_speed: 100.0,
            max_speed: 320.0,
            spectator_max_speed: 500.0,
            accelerate: 10.0,
            air_accelerate: 1.0,
            water_accelerate: 10.0,
            friction: 4.0,
            water_friction: 4.0,
            entity_gravity: 1.0,
        };
        step.gravity(&parameters);
        assert_eq!(step.state.velocity.z, -80.0);
        // Full-fraction edge trace: friction doubles to 8, speed stops.
        step.friction(&parameters, 2.0);
        assert_eq!(step.state.velocity.x, 0.0);
        step.walk_move(false);
        assert_eq!(step.state.origin.z, 0.0);
    }

    #[test]
    fn physics_adopts_velocity() {
        let services = FakeServices { scene: FakeScene { contents: -1 } };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let input = quake_contracts::movement::Q1MovementInput {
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
            command: quake_contracts::protocol::Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: Vec3::default(),
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            },
            state: state(),
            profile: quake_contracts::movement::Q1MovementProfile {
                fields: quake_contracts::movement::MovementProfileFields {
                    id: "p".to_string(),
                    clock: quake_contracts::time::ClockProfile::Q1Netquake {
                        minimum_frame_seconds: 0.001,
                        maximum_frame_seconds: 0.1,
                        fixed_frame_seconds: None,
                    },
                    numeric: quake_contracts::numeric::NumericProfile::q1_donor(),
                },
                edition: quake_contracts::movement::Q1MovementEdition::Classic,
                parameters: quake_contracts::movement::Q1MovementParameters {
                    gravity: 800.0,
                    stop_speed: 100.0,
                    max_speed: 320.0,
                    spectator_max_speed: 500.0,
                    accelerate: 10.0,
                    air_accelerate: 1.0,
                    water_accelerate: 10.0,
                    friction: 4.0,
                    water_friction: 4.0,
                    entity_gravity: 1.0,
                },
                edge_friction: 2.0,
                no_clip_angle_hack: false,
            },
        };
        let mut step = NetQuakeStep::new(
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
            0.016,
        )
        .unwrap();
        let prepared = step.prepare(&input).unwrap();
        let mut state = prepared.clone();
        state.move_type = crate::constants::Q1_MOVE_WALK as i32;
        step.state = state;
        let result = step.physics_step(&input, &input.command, &mut || {}).unwrap();
        match &result {
            quake_contracts::movement::MovementOutcome::Active { state, .. } => {
                // Walk keeps its velocity (friction runs only on the
                // air/water/ladder paths); gravity applied for 16ms.
                assert_eq!(state.velocity.x, 100.0);
                assert_eq!(state.velocity.z, -12.8);
            }
            quake_contracts::movement::MovementOutcome::ActorRemoved { .. } => panic!("actor removed"),
        }
    }
}
