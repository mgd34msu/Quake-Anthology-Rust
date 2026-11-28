// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 motion driver.
//! Port of `src/movement/q3/move.ts` (`movePlayer`, `MoveStep`):
//! command substepping through the MoveStep context with the
//! paired plane-response sweep. The game-code hooks (animation,
//! weapon, torso, firing) are host closures over the shared state.

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::TraceResult;

use crate::q3_types::{Q3Command, Q3Motion, Q3MotionResult};

/// `MoveType` values used by the step selection.
pub const PM_NORMAL: i32 = 0;
pub const PM_NOCLIP: i32 = 1;
pub const PM_SPECTATOR: i32 = 2;
pub const PM_DEAD: i32 = 3;
pub const PM_FREEZE: i32 = 4;
pub const PM_INTERMISSION: i32 = 5;
pub const PM_SPINTERMISSION: i32 = 6;

/// Host hooks for the game-code steps.
pub struct Q3MotionHooks<'a> {
    pub event: Box<dyn FnMut(&mut Q3Motion, i32) + 'a>,
    pub animation: Box<dyn FnMut(&Q3Motion, crate::q3_types::Q3AnimationRequest) + 'a>,
    pub weapon: Box<dyn FnMut(&mut Q3Motion) -> bool + 'a>,
    pub torso: Box<dyn FnMut(&Q3Motion) + 'a>,
    pub firing: Box<dyn FnMut(&Q3Motion) -> bool + 'a>,
    pub contact: Box<dyn FnMut(&Q3Motion, &TraceResult) + 'a>,
}

/// Motion options for one substep.
pub struct Q3MotionOptions<'a> {
    pub pose: Option<quake_contracts::movement::FixedMovementPose>,
    pub trace: Box<
        dyn FnMut(Vec3, Vec3, Bounds, quake_contracts::identity::ActorId, i32) -> TraceResult + 'a,
    >,
    pub point_contents: Box<dyn FnMut(Vec3, quake_contracts::identity::ActorId) -> i32 + 'a>,
    pub standing_bounds: Bounds,
    pub current_bounds: Option<Bounds>,
    pub postures: crate::q3_types::Q3Postures,
    pub trace_mask: i32,
    pub fixed_msec: Option<i32>,
    pub no_footsteps: bool,
    pub ladders: bool,
    pub hooks: Q3MotionHooks<'a>,
}

impl<'a> Q3MotionOptions<'a> {
    pub fn new_hooks(
        trace: Box<
            dyn FnMut(Vec3, Vec3, Bounds, quake_contracts::identity::ActorId, i32) -> TraceResult
                + 'a,
        >,
        point_contents: Box<dyn FnMut(Vec3, quake_contracts::identity::ActorId) -> i32 + 'a>,
        standing_bounds: Bounds,
        postures: crate::q3_types::Q3Postures,
        trace_mask: i32,
        hooks: Q3MotionHooks<'a>,
    ) -> Self {
        Self {
            pose: None,
            trace,
            point_contents,
            standing_bounds,
            current_bounds: None,
            postures,
            trace_mask,
            fixed_msec: None,
            no_footsteps: false,
            ladders: false,
            hooks,
        }
    }
}

/// `movePlayer`: command substeps of at most `fixed` (66) ms.
/// Returns the final continuous step result.
#[allow(clippy::too_many_arguments)]
pub fn move_player<'a>(
    state: &mut Q3Motion,
    command: Q3Command,
    mut options: Q3MotionOptions<'a>,
) -> Result<Q3MotionResult, String> {
    for axis in [command.forward_move, command.right_move, command.up_move] {
        if !axis.is_finite() || axis.fract() != 0.0 || axis < -128.0 || axis > 127.0 {
            return Err("Command movement must be a signed byte".to_string());
        }
    }
    let fixed = options.fixed_msec.unwrap_or(66);
    if fixed < 1 {
        return Err("Movement step must be a positive signed 32-bit integer".to_string());
    }
    let mut result = Q3MotionResult {
        contacts: Vec::new(),
        bounds: options.current_bounds.unwrap_or(options.standing_bounds),
        water_level: 0,
        water_type: 0,
        xy_speed: 0,
    };
    let final_time = command.server_time;
    if final_time < state.command_time {
        return Ok(result);
    }
    if final_time > state.command_time + 1000 {
        state.command_time = final_time - 1000;
    }
    state.pmove_frame_count = state.pmove_frame_count.wrapping_add(1) & 63;
    let mut cmd = command.clone();
    let mut substep = 0i32;
    while state.command_time != final_time {
        cmd.server_time = state.command_time + (final_time - state.command_time).min(fixed);
        substep += 1;
        {
            let mut step = MoveStep::new(state, cmd.clone(), &mut options);
            if substep > 1 {
                step.bounds = result.bounds;
            }
            step.run();
            result = step.result();
            result.water_level = step.water_level;
            result.water_type = step.water_type;
            result.xy_speed = step.xy_speed;
            result.bounds = step.bounds;
        }
        if state.pm_flags & 2 != 0 {
            cmd.up_move = 20.0;
        }
        debug_assert!(state.command_time <= final_time);
    }
    Ok(result)
}

/// `MoveStep` context.
struct MoveStep<'a, 'b> {
    state: &'a mut Q3Motion,
    command: Q3Command,
    options: &'a mut Q3MotionOptions<'b>,
    contacts: Vec<TraceResult>,
    bounds: Bounds,
    ground_normal: Option<Vec3>,
    ground_surface_flags: i32,
    walking: bool,
    ladder: bool,
    impact_speed: f32,
    water_level: i32,
    water_type: i32,
    xy_speed: i32,
    forward: Vec3,
    right: Vec3,
    frame_time: f32,
    msec: i32,
    previous_origin: Vec3,
    previous_velocity: Vec3,
    mask: i32,
}

impl<'a, 'b> MoveStep<'a, 'b> {
    fn new(
        state: &'a mut Q3Motion,
        command: Q3Command,
        options: &'a mut Q3MotionOptions<'b>,
    ) -> Self {
        let msec = (command.server_time - state.command_time).clamp(1, 200);
        let frame_time = msec as f32 * 0.001;
        let previous_origin = state.origin;
        let previous_velocity = state.velocity;
        let mask = if state.health <= 0 {
            options.trace_mask & !0x2000000
        } else {
            options.trace_mask
        };
        let bounds = options.current_bounds.unwrap_or(options.standing_bounds);
        Self {
            state,
            command,
            options,
            contacts: Vec::new(),
            bounds,
            ground_normal: None,
            ground_surface_flags: 0,
            walking: false,
            ladder: false,
            impact_speed: 0.0,
            water_level: 0,
            water_type: 0,
            xy_speed: 0,
            forward: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            right: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            frame_time,
            msec,
            previous_origin,
            previous_velocity,
            mask,
        }
    }

    fn result(&self) -> Q3MotionResult {
        Q3MotionResult {
            contacts: self.contacts.clone(),
            bounds: self.bounds,
            water_level: self.water_level,
            water_type: self.water_type,
            xy_speed: self.xy_speed,
        }
    }

    fn test(&mut self, start: Vec3, end: Vec3) -> TraceResult {
        let bounds = self.bounds;
        let actor = self.state.actor.clone();
        let mask = self.mask;
        (self.options.trace)(start, end, bounds, actor, mask)
    }

    fn contents(&mut self, point: Vec3) -> i32 {
        let actor = self.state.actor.clone();
        (self.options.point_contents)(point, actor)
    }

    fn event(&mut self, event: i32) {
        (self.options.hooks.event)(self.state, event);
    }

    fn legs(&mut self, animation: i32, force: bool) {
        (self.options.hooks.animation)(
            self.state,
            crate::q3_types::Q3AnimationRequest::Legs { animation, force },
        );
    }

    fn debug(&self, _message: &str) {}

    fn touch(&mut self, trace: &TraceResult) {
        let hit = &trace.fields().hit;
        let quake_contracts::scene_trace::TraceHit::Actor { actor: hit_actor } = hit else {
            return;
        };
        if self.contacts.len() >= 32 {
            return;
        }
        if self.contacts.iter().any(|prior| matches!(&prior.fields().hit, quake_contracts::scene_trace::TraceHit::Actor { actor: prior_actor } if prior_actor.equals(hit_actor))) {
            return;
        }
        self.contacts.push(trace.clone());
        (self.options.hooks.contact)(self.state, trace);
    }

    fn jump_animation(&mut self) {
        if self.command.forward_move >= 0.0 {
            self.legs(18, true);
            self.state.pm_flags &= !8;
        } else {
            self.legs(20, true);
            self.state.pm_flags |= 8;
        }
    }

    fn friction(&mut self) {
        let velocity = self.state.velocity;
        let speed = length3(if self.walking {
            Vec3 {
                x: velocity.x,
                y: velocity.y,
                z: 0.0,
            }
        } else {
            velocity
        }) as f64;
        if speed < 1.0 {
            self.state.velocity = Vec3 {
                x: 0.0,
                y: 0.0,
                z: velocity.z,
            };
            return;
        }
        let mut drop = 0.0;
        if self.water_level <= 1
            && self.walking
            && self.ground_surface_flags & 2 == 0
            && self.state.pm_flags & 64 == 0
        {
            drop = (speed.max(100.0) * 6.0) * self.frame_time as f64;
        }
        if self.water_level != 0 {
            drop = (drop + (speed * self.water_level as f64) * self.frame_time as f64)
                .min(f32::MAX as f64);
        }
        if self.state.flight {
            drop += (speed * 3.0) * self.frame_time as f64;
        }
        if self.state.pm_type == PM_SPECTATOR {
            drop += (speed * 5.0) * self.frame_time as f64;
        }
        let scale = ((speed - drop).max(0.0) / speed) as f32;
        self.state.velocity = scale3(velocity, scale);
    }

    fn accelerate(&mut self, direction: Vec3, speed: f32, acceleration: f32) {
        let current_speed = dot3(self.state.velocity, direction);
        let add_speed = speed - current_speed;
        if add_speed <= 0.0 {
            return;
        }
        let amount = (acceleration * self.frame_time * speed).min(add_speed);
        self.state.velocity = add3(self.state.velocity, scale3(direction, amount));
    }

    fn command_scale(&self) -> f32 {
        let f = self.command.forward_move;
        let r = self.command.right_move;
        let u = self.command.up_move;
        let max = f.abs().max(r.abs()).max(u.abs());
        let total = ((f * f + r * r + u * u) as f64).sqrt();
        if max == 0.0 {
            return 0.0;
        }
        ((self.state.speed as f64) * max as f64 / (127.0 * total)) as f32
    }

    fn movement_direction(&mut self) {
        let f = self.command.forward_move;
        let r = self.command.right_move;
        if f != 0.0 || r != 0.0 {
            self.state.movement_dir = if f > 0.0 {
                if r < 0.0 {
                    1
                } else if r > 0.0 {
                    7
                } else {
                    0
                }
            } else if f < 0.0 {
                if r < 0.0 {
                    3
                } else if r > 0.0 {
                    5
                } else {
                    4
                }
            } else if r < 0.0 {
                2
            } else {
                6
            };
        } else if self.state.movement_dir == 2 {
            self.state.movement_dir = 1;
        } else if self.state.movement_dir == 6 {
            self.state.movement_dir = 7;
        }
    }

    fn check_jump(&mut self) -> bool {
        if self.state.pm_flags & 512 != 0 || self.command.up_move < 10.0 {
            return false;
        }
        if self.state.pm_flags & 2 != 0 {
            self.command.up_move = 0.0;
            return false;
        }
        self.ground_normal = None;
        self.walking = false;
        self.state.pm_flags |= 2;
        self.state.ground = quake_contracts::scene_trace::TraceHit::None;
        self.state.velocity = Vec3 {
            x: self.state.velocity.x,
            y: self.state.velocity.y,
            z: 270.0,
        };
        self.event(14);
        self.jump_animation();
        true
    }

    fn check_water_jump(&mut self) -> bool {
        if self.state.pm_time != 0 || self.water_level != 2 {
            return false;
        }
        let flat = normalize3(Vec3 {
            x: self.forward.x,
            y: self.forward.y,
            z: 0.0,
        });
        let point = add3(self.state.origin, scale3(flat, 30.0));
        if self.contents(Vec3 {
            x: point.x,
            y: point.y,
            z: point.z + 4.0,
        }) & 1
            == 0
            || self.contents(Vec3 {
                x: point.x,
                y: point.y,
                z: point.z + 20.0,
            }) != 0
        {
            return false;
        }
        let velocity = scale3(self.forward, 200.0);
        self.state.velocity = Vec3 {
            x: velocity.x,
            y: velocity.y,
            z: 350.0,
        };
        self.state.pm_flags |= 256;
        self.state.pm_time = 2000;
        true
    }

    fn water_jump_move(&mut self) {
        self.step_slide_move(true);
        self.state.velocity = Vec3 {
            x: self.state.velocity.x,
            y: self.state.velocity.y,
            z: self.state.velocity.z - self.state.gravity as f32 * self.frame_time,
        };
        if self.state.velocity.z < 0.0 {
            self.state.pm_flags &= !(256 | 32 | 64);
            self.state.pm_time = 0;
        }
    }

    fn wish_velocity(&self, scale: f32) -> Vec3 {
        let component = |forward: f32, right: f32| -> f32 {
            scale * forward * self.command.forward_move + scale * right * self.command.right_move
        };
        Vec3 {
            x: component(self.forward.x, self.right.x),
            y: component(self.forward.y, self.right.y),
            z: component(self.forward.z, self.right.z) + scale * self.command.up_move,
        }
    }

    fn water_move(&mut self) {
        if self.check_water_jump() {
            self.water_jump_move();
            return;
        }
        self.friction();
        let scale = self.command_scale();
        let wish = if scale == 0.0 {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: -60.0,
            }
        } else {
            self.wish_velocity(scale)
        };
        self.accelerate(
            normalize3(wish),
            length3(wish).min(self.state.speed as f32 * 0.5),
            4.0,
        );
        if let Some(normal) = self.ground_normal {
            if dot3(self.state.velocity, normal) < 0.0 {
                let speed = length3(self.state.velocity);
                self.state.velocity = scale3(
                    normalize3(clip_velocity(self.state.velocity, normal)),
                    speed,
                );
            }
        }
        self.slide_move(false);
    }

    fn fly_move(&mut self) {
        self.friction();
        let wish = self.wish_velocity(self.command_scale());
        self.accelerate(normalize3(wish), length3(wish), 8.0);
        self.step_slide_move(false);
    }

    fn air_move(&mut self) {
        self.friction();
        let scale = self.command_scale();
        self.movement_direction();
        let forward = normalize3(Vec3 {
            x: self.forward.x,
            y: self.forward.y,
            z: 0.0,
        });
        let right = normalize3(Vec3 {
            x: self.right.x,
            y: self.right.y,
            z: 0.0,
        });
        self.forward = forward;
        self.right = right;
        let wish = add3(
            scale3(forward, self.command.forward_move),
            scale3(right, self.command.right_move),
        );
        self.accelerate(normalize3(wish), length3(wish) * scale, 1.0);
        if let Some(normal) = self.ground_normal {
            self.state.velocity = clip_velocity(self.state.velocity, normal);
        }
        self.step_slide_move(true);
    }

    fn check_ladder(&mut self) {
        self.ladder = false;
        if !self.options.ladders || self.state.pm_time != 0 {
            return;
        }
        let flat = normalize3(Vec3 {
            x: self.forward.x,
            y: self.forward.y,
            z: 0.0,
        });
        let origin = self.state.origin;
        let trace = self.test(origin, add3(origin, flat));
        if trace.fields().fraction < 1.0
            && matches!(trace, TraceResult::Q3 { .. })
            && surface_flags(&trace) & 8 != 0
        {
            self.ladder = true;
        }
    }

    fn ladder_move(&mut self) {
        if self.walking && self.check_jump() {
            self.air_move();
            return;
        }
        self.friction();
        let command = self.command.clone();
        let wish = self.wish_velocity(self.command_scale());
        let mut wish_z = wish.z;
        if self.state.velocity.z.abs() <= 200.0 {
            if self.state.view_angles.x <= -15.0 && command.forward_move > 0.0 {
                wish_z = 200.0;
            } else if self.state.view_angles.x >= 15.0 && command.forward_move > 0.0 {
                wish_z = -200.0;
            } else if command.up_move > 0.0 {
                wish_z = 200.0;
            } else if command.up_move < 0.0 {
                wish_z = -200.0;
            }
        }
        let wish_vel = Vec3 {
            x: wish.x,
            y: wish.y,
            z: wish_z,
        };
        self.accelerate(normalize3(wish_vel), length3(wish_vel), 10.0);
        if wish_vel.z == 0.0 {
            if self.state.velocity.z > 0.0 {
                self.state.velocity = Vec3 {
                    x: self.state.velocity.x,
                    y: self.state.velocity.y,
                    z: (self.state.velocity.z - self.state.gravity as f32 * self.frame_time)
                        .max(0.0),
                };
            } else {
                self.state.velocity = Vec3 {
                    x: self.state.velocity.x,
                    y: self.state.velocity.y,
                    z: (self.state.velocity.z + self.state.gravity as f32 * self.frame_time)
                        .min(0.0),
                };
            }
        }
        self.step_slide_move(false);
    }

    fn walk_move(&mut self) {
        let normal = match self.ground_normal {
            Some(normal) => normal,
            None => return,
        };
        if self.water_level > 2 && dot3(self.forward, normal) > 0.0 {
            self.water_move();
            return;
        }
        if self.check_jump() {
            if self.water_level > 1 {
                self.water_move();
            } else {
                self.air_move();
            }
            return;
        }
        self.friction();
        let scale = self.command_scale();
        self.movement_direction();
        self.forward = normalize3(clip_velocity(
            Vec3 {
                x: self.forward.x,
                y: self.forward.y,
                z: 0.0,
            },
            normal,
        ));
        self.right = normalize3(clip_velocity(
            Vec3 {
                x: self.right.x,
                y: self.right.y,
                z: 0.0,
            },
            normal,
        ));
        let wish = add3(
            scale3(self.forward, self.command.forward_move),
            scale3(self.right, self.command.right_move),
        );
        let mut wish_speed = length3(wish) * scale;
        if self.state.pm_flags & 1 != 0 {
            wish_speed = wish_speed.min(self.state.speed as f32 * 0.25);
        }
        if self.water_level != 0 {
            let water_scale = 1.0 - 0.5 * (self.water_level as f32 / 3.0);
            wish_speed = wish_speed.min(self.state.speed as f32 * water_scale);
        }
        let sliding = self.ground_surface_flags & 2 != 0 || self.state.pm_flags & 64 != 0;
        self.accelerate(
            normalize3(wish),
            wish_speed,
            if sliding { 1.0 } else { 10.0 },
        );
        if sliding {
            self.state.velocity = Vec3 {
                x: self.state.velocity.x,
                y: self.state.velocity.y,
                z: self.state.velocity.z - self.state.gravity as f32 * self.frame_time,
            };
        }
        let speed = length3(self.state.velocity);
        self.state.velocity = scale3(
            normalize3(clip_velocity(self.state.velocity, normal)),
            speed,
        );
        if self.state.velocity.x != 0.0 || self.state.velocity.y != 0.0 {
            self.step_slide_move(false);
        }
    }

    fn noclip_move(&mut self) {
        self.state.view_height = self.options.postures.standing_view_height;
        let speed = length3(self.state.velocity);
        self.state.velocity = if speed < 1.0 {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        } else {
            let drop = (speed.max(100.0) * 9.0 * self.frame_time).max(0.0);
            scale3(self.state.velocity, (speed - drop).max(0.0) / speed)
        };
        let wish = self.wish_velocity(1.0);
        self.accelerate(normalize3(wish), length3(wish) * self.command_scale(), 10.0);
        self.state.origin = add3(
            self.state.origin,
            scale3(self.state.velocity, self.frame_time),
        );
    }

    fn footstep_for_surface(&self) -> i32 {
        if self.ground_surface_flags & 8192 != 0 {
            0
        } else if self.ground_surface_flags & 4096 != 0 {
            2
        } else {
            1
        }
    }

    fn crash_land(&mut self) {
        self.legs(if self.state.pm_flags & 8 != 0 { 21 } else { 19 }, true);
        (self.options.hooks.animation)(
            self.state,
            crate::q3_types::Q3AnimationRequest::LegsTimer { milliseconds: 130 },
        );
        let dist = self.state.origin.z - self.previous_origin.z;
        let velocity = self.previous_velocity.z;
        let acceleration = -(self.state.gravity as f32);
        let a = acceleration / 2.0;
        let discriminant = (velocity * velocity - 4.0 * a * -dist) as f64;
        if discriminant < 0.0 {
            return;
        }
        let t = (-velocity - discriminant.sqrt() as f32) / (2.0 * a);
        let mut delta = velocity + t * acceleration;
        delta *= delta;
        delta *= 0.0001;
        if self.state.pm_flags & 1 != 0 {
            delta *= 2.0;
        }
        if self.water_level == 3 {
            return;
        }
        if self.water_level == 2 {
            delta *= 0.25;
        }
        if self.water_level == 1 {
            delta *= 0.5;
        }
        if delta < 1.0 {
            return;
        }
        if self.ground_surface_flags & 1 == 0 {
            if delta > 60.0 {
                self.event(12);
            } else if delta > 40.0 {
                if self.state.health > 0 {
                    self.event(11);
                }
            } else if delta > 7.0 {
                self.event(10);
            } else {
                self.event(self.footstep_for_surface());
            }
        }
        self.state.bob_cycle = 0;
    }

    fn ground_trace(&mut self) {
        let origin = self.state.origin;
        let down = Vec3 {
            x: origin.x,
            y: origin.y,
            z: origin.z - 0.25,
        };
        let mut trace = self.test(origin, down);
        if trace.fields().all_solid {
            self.debug("allsolid");
            let mut corrected = false;
            'outer: for i in -1..=1i32 {
                for j in -1..=1i32 {
                    for k in -1..=1i32 {
                        let point = Vec3 {
                            x: origin.x + i as f32,
                            y: origin.y + j as f32,
                            z: origin.z + k as f32,
                        };
                        if !self.test(point, point).fields().all_solid {
                            trace = self.test(origin, down);
                            corrected = true;
                            break 'outer;
                        }
                    }
                }
            }
            if !corrected {
                self.leave_ground();
                return;
            }
        }
        self.ground_surface_flags = surface_flags(&trace);
        if trace.fields().fraction == 1.0 {
            if !matches!(
                self.state.ground,
                quake_contracts::scene_trace::TraceHit::None
            ) {
                self.debug("lift");
                if self
                    .test(
                        origin,
                        Vec3 {
                            x: origin.x,
                            y: origin.y,
                            z: origin.z - 64.0,
                        },
                    )
                    .fields()
                    .fraction
                    == 1.0
                {
                    self.jump_animation();
                }
            }
            self.leave_ground();
            return;
        }
        if !matches!(
            trace.fields().contact,
            quake_contracts::scene_trace::TraceContact::Plane { .. }
        ) {
            self.leave_ground();
            return;
        }
        let normal = source_plane(&trace);
        if self.state.velocity.z > 0.0 && dot3(self.state.velocity, normal) > 10.0 {
            self.debug("kickoff");
            self.jump_animation();
            self.leave_ground();
            return;
        }
        self.ground_normal = Some(normal);
        if normal.z < 0.7 {
            self.debug("steep");
            self.state.ground = quake_contracts::scene_trace::TraceHit::None;
            self.walking = false;
            return;
        }
        self.walking = true;
        if self.state.pm_flags & 256 != 0 {
            self.state.pm_flags &= !(256 | 32);
            self.state.pm_time = 0;
        }
        if matches!(
            self.state.ground,
            quake_contracts::scene_trace::TraceHit::None
        ) {
            self.debug("Land");
            self.crash_land();
            if self.previous_velocity.z < -200.0 {
                self.state.pm_flags |= 32;
                self.state.pm_time = 250;
            }
        }
        self.state.ground = trace.fields().hit.clone();
        let trace_clone = trace.clone();
        self.touch(&trace_clone);
    }

    fn leave_ground(&mut self) {
        self.state.ground = quake_contracts::scene_trace::TraceHit::None;
        self.ground_normal = None;
        self.walking = false;
    }

    fn set_water_level(&mut self) {
        self.water_level = 0;
        self.water_type = 0;
        let standing_min_z = self.options.standing_bounds.min.z;
        let mut contents = self.contents(Vec3 {
            x: self.state.origin.x,
            y: self.state.origin.y,
            z: self.state.origin.z + standing_min_z + 1.0,
        });
        if contents & 56 == 0 {
            return;
        }
        self.water_type = contents;
        self.water_level = 1;
        let sample2 = self.state.view_height - standing_min_z as i32;
        let sample1 = sample2 / 2;
        contents = self.contents(Vec3 {
            x: self.state.origin.x,
            y: self.state.origin.y,
            z: self.state.origin.z + standing_min_z + sample1 as f32,
        });
        if contents & 56 == 0 {
            return;
        }
        self.water_level = 2;
        contents = self.contents(Vec3 {
            x: self.state.origin.x,
            y: self.state.origin.y,
            z: self.state.origin.z + standing_min_z + sample2 as f32,
        });
        if contents & 56 != 0 {
            self.water_level = 3;
        }
    }

    fn check_duck(&mut self) {
        let standing_bounds = self.options.standing_bounds;
        let postures = self.options.postures.clone();
        if let Some(pose) = self.options.pose.clone() {
            self.bounds = pose.bounds;
            if pose.crouched {
                self.state.pm_flags |= 1;
            } else {
                self.state.pm_flags &= !1;
            }
            self.state.view_height = pose.view_height as i32;
            return;
        }
        if self.state.invulnerable {
            self.bounds = if self.state.pm_flags & 16384 != 0 {
                postures.invulnerability_expanded
            } else {
                postures.crouched.bounds
            };
            self.state.pm_flags |= 1;
            self.state.view_height = postures.crouched.view_height;
            return;
        }
        self.state.pm_flags &= !16384;
        if self.state.pm_type == PM_DEAD {
            self.bounds = postures.dead.bounds;
            self.state.view_height = postures.dead.view_height;
            return;
        }
        if self.command.up_move < 0.0 {
            self.state.pm_flags |= 1;
        } else if self.state.pm_flags & 1 != 0 {
            self.bounds = standing_bounds;
            if !self
                .test(self.state.origin, self.state.origin)
                .fields()
                .all_solid
            {
                self.state.pm_flags &= !1;
            }
        }
        self.bounds = if self.state.pm_flags & 1 != 0 {
            postures.crouched.bounds
        } else {
            standing_bounds
        };
        self.state.view_height = if self.state.pm_flags & 1 != 0 {
            postures.crouched.view_height
        } else {
            postures.standing_view_height
        };
    }

    fn footsteps(&mut self) {
        let x_squared = self.state.velocity.x * self.state.velocity.x;
        let y_squared = self.state.velocity.y * self.state.velocity.y;
        self.xy_speed = (x_squared + y_squared).sqrt() as i32;
        if matches!(
            self.state.ground,
            quake_contracts::scene_trace::TraceHit::None
        ) {
            if self.state.invulnerable {
                self.legs(23, false);
            }
            if self.water_level > 1 {
                self.legs(17, false);
            }
            return;
        }
        if self.command.forward_move == 0.0 && self.command.right_move == 0.0 {
            if self.xy_speed < 5 {
                self.state.bob_cycle = 0;
                self.legs(if self.state.pm_flags & 1 != 0 { 23 } else { 22 }, false);
            }
            return;
        }
        let backwards = self.state.pm_flags & 16 != 0;
        let mut footstep = false;
        let bob = if self.state.pm_flags & 1 != 0 {
            self.legs(if backwards { 32 } else { 13 }, false);
            0.5f32
        } else if self.command.buttons & 16 == 0 {
            footstep = true;
            self.legs(if backwards { 16 } else { 15 }, false);
            0.4f32
        } else {
            self.legs(if backwards { 33 } else { 14 }, false);
            0.3f32
        };
        let old = self.state.bob_cycle as i32;
        let msec = self.msec;
        self.state.bob_cycle = (((old as f32 + bob * msec as f32) as i32) & 255) as u8;
        if ((old + 64) ^ (self.state.bob_cycle as i32 + 64)) & 128 != 0 {
            if self.water_level == 0 && footstep && !self.options.no_footsteps {
                self.event(self.footstep_for_surface());
            } else if self.water_level == 1 {
                self.event(3);
            } else if self.water_level == 2 {
                self.event(5);
            }
        }
    }

    fn water_events(&mut self, previous: i32) {
        if previous == 0 && self.water_level != 0 {
            self.event(15);
        }
        if previous != 0 && self.water_level == 0 {
            self.event(16);
        }
        if previous != 3 && self.water_level == 3 {
            self.event(17);
        }
        if previous == 3 && self.water_level != 3 {
            self.event(18);
        }
    }

    fn drop_timers(&mut self) {
        let (pm_time, pm_flags) = crate::q3_timers::drop_q3_movement_timers(
            self.state.pm_time,
            self.state.pm_flags,
            self.msec,
        );
        self.state.pm_time = pm_time;
        self.state.pm_flags = pm_flags;
        (self.options.hooks.animation)(self.state, crate::q3_types::Q3AnimationRequest::DropTimers);
    }

    fn run(&mut self) {
        if self.command.forward_move.abs() > 64.0 || self.command.right_move.abs() > 64.0 {
            self.command.buttons &= !16;
        }
        if self.command.buttons & 2 != 0 {
            self.state.e_flags |= 0x1000;
        } else {
            self.state.e_flags &= !0x1000;
        }
        if !(self.state.pm_flags & 512 != 0)
            && self.state.pm_type != PM_INTERMISSION
            && self.command.buttons & 1 != 0
            && (self.options.hooks.firing)(self.state)
        {
            self.state.e_flags |= 0x100;
        } else {
            self.state.e_flags &= !0x100;
        }
        if self.state.health > 0 && self.command.buttons & 5 == 0 {
            self.state.pm_flags &= !512;
        }
        if self.command.buttons & 2 != 0 {
            self.command.buttons = 2;
            self.command.forward_move = 0.0;
            self.command.right_move = 0.0;
            self.command.up_move = 0.0;
        }
        self.state.command_time = self.command.server_time;
        crate::q3_types::update_view_angles(self.state, &self.command);
        let axes = quake_core::math::angle_vectors(self.state.view_angles);
        self.forward = axes.forward;
        self.right = axes.right;
        let pm_type = self.state.pm_type;
        if self.command.up_move < 10.0 {
            self.state.pm_flags &= !2;
        }
        if self.command.forward_move < 0.0 {
            self.state.pm_flags |= 16;
        } else if self.command.forward_move > 0.0
            || (self.command.forward_move == 0.0 && self.command.right_move != 0.0)
        {
            self.state.pm_flags &= !16;
        }
        if pm_type >= PM_DEAD {
            self.command.forward_move = 0.0;
            self.command.right_move = 0.0;
            self.command.up_move = 0.0;
        }
        if pm_type == PM_SPECTATOR {
            self.check_duck();
            self.fly_move();
            self.drop_timers();
            return;
        }
        if pm_type == PM_NOCLIP {
            self.noclip_move();
            self.drop_timers();
            return;
        }
        if pm_type == PM_FREEZE || pm_type == PM_INTERMISSION || pm_type == PM_SPINTERMISSION {
            return;
        }
        self.set_water_level();
        let previous_waterlevel = self.water_level;
        self.check_duck();
        self.ground_trace();
        self.check_ladder();
        if pm_type == PM_DEAD && self.walking {
            let speed = length3(self.state.velocity) - 20.0;
            self.state.velocity = if speed <= 0.0 {
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                }
            } else {
                scale3(normalize3(self.state.velocity), speed)
            };
        }
        self.drop_timers();
        if self.options.pose.is_some() || (self.state.missionpack && self.state.invulnerable) {
            self.command.forward_move = 0.0;
            self.command.right_move = 0.0;
            self.command.up_move = 0.0;
            self.state.velocity = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
        } else if self.state.flight {
            self.fly_move();
        } else if self.state.pm_flags & 2048 != 0 {
            self.grapple_move();
            self.air_move();
        } else if self.state.pm_flags & 256 != 0 {
            self.water_jump_move();
        } else if self.water_level > 1 {
            self.water_move();
        } else if self.ladder {
            self.ladder_move();
        } else if self.walking {
            self.walk_move();
        } else {
            self.air_move();
        }
        (self.options.hooks.animation)(self.state, crate::q3_types::Q3AnimationRequest::Gesture);
        self.ground_trace();
        self.set_water_level();
        if !(self.options.hooks.weapon)(self.state) {
            return;
        }
        (self.options.hooks.torso)(self.state);
        self.footsteps();
        self.water_events(previous_waterlevel);
        self.state.velocity = Vec3 {
            x: snap(self.state.velocity.x),
            y: snap(self.state.velocity.y),
            z: snap(self.state.velocity.z),
        };
    }

    fn step_slide_move(&mut self, gravity: bool) {
        let start_origin = self.state.origin;
        let start_velocity = self.state.velocity;
        if !slide_move(self, gravity) {
            return;
        }
        let down = Vec3 {
            x: start_origin.x,
            y: start_origin.y,
            z: start_origin.z - 18.0,
        };
        let ground = self.test(start_origin, down);
        if self.state.velocity.z > 0.0
            && (ground.fields().fraction == 1.0
                || !matches!(
                    ground.fields().contact,
                    quake_contracts::scene_trace::TraceContact::Plane { .. }
                )
                || source_plane(&ground).z < 0.7)
        {
            return;
        }
        let up = Vec3 {
            x: start_origin.x,
            y: start_origin.y,
            z: start_origin.z + 18.0,
        };
        let raised = self.test(start_origin, up);
        if raised.fields().all_solid {
            self.debug("bend can't step");
            return;
        }
        let step_size = raised.fields().end.z - start_origin.z;
        self.state.origin = raised.fields().end;
        self.state.velocity = start_velocity;
        slide_move(self, gravity);
        let dropped = self.test(
            self.state.origin,
            Vec3 {
                x: self.state.origin.x,
                y: self.state.origin.y,
                z: self.state.origin.z - step_size,
            },
        );
        if !dropped.fields().all_solid {
            self.state.origin = dropped.fields().end;
        }
        if dropped.fields().fraction < 1.0
            && matches!(
                dropped.fields().contact,
                quake_contracts::scene_trace::TraceContact::Plane { .. }
            )
        {
            self.state.velocity = clip_velocity(self.state.velocity, source_plane(&dropped));
        }
        let delta = self.state.origin.z - start_origin.z;
        if let Some(event) = crate::q3_slide_kernels::step_event_for_delta(delta as f64) {
            self.event(event);
        }
        self.debug("stepped");
    }

    fn slide_move(&mut self, gravity: bool) {
        slide_move(self, gravity);
    }

    fn grapple_move(&mut self) {
        self.state.velocity = crate::q3_grapple::q3_grapple_velocity(
            self.state.origin,
            self.state.grapple_point,
            self.forward,
        );
        self.ground_normal = None;
    }
}

fn slide_move(context: &mut MoveStep<'_, '_>, gravity: bool) -> bool {
    let mut primal = context.state.velocity;
    let gravity_step = if gravity {
        let g = context.state.gravity as f32;
        primal.z -= g * context.frame_time;
        g
    } else {
        0.0
    };
    let ground_normal = context.ground_normal;
    let frame_time = context.frame_time;
    let bounds = context.bounds;
    let actor = context.state.actor.clone();
    let mask = context.mask;
    let mut touched_traces: Vec<TraceResult> = Vec::new();
    let (stop, impact, bumped) = {
        let state = &mut *context.state;
        let options = &mut *context.options;
        crate::providers::q3_swept_step(
            &mut state.origin,
            &mut state.velocity,
            gravity_step,
            frame_time,
            ground_normal,
            &mut |start: Vec3, end: Vec3| -> crate::sweep_body::BodyTrace {
                let trace = (options.trace)(start, end, bounds, actor.clone(), mask);
                let fields = trace.fields();
                let body = crate::sweep_body::BodyTrace {
                    fraction: fields.fraction,
                    end: fields.end,
                    normal: source_plane(&trace),
                    all_solid: fields.all_solid,
                    start_solid: fields.start_solid,
                };
                if !body.all_solid && body.fraction < 1.0 {
                    touched_traces.push(trace);
                }
                body
            },
        )
    };
    for trace in &touched_traces {
        context.touch(trace);
    }
    context.impact_speed = context.impact_speed.max(impact);
    if stop == crate::sweep_body::SweepStop::Complete && context.state.pm_time != 0 {
        context.state.velocity = primal;
    }
    bumped
}

pub fn length3(velocity: Vec3) -> f32 {
    ((velocity.x * velocity.x + velocity.y * velocity.y + velocity.z * velocity.z) as f64).sqrt()
        as f32
}

pub fn normalize3(velocity: Vec3) -> Vec3 {
    let speed = length3(velocity);
    if speed == 0.0 {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    } else {
        scale3(velocity, 1.0 / speed)
    }
}

pub fn scale3(velocity: Vec3, scale: f32) -> Vec3 {
    Vec3 {
        x: velocity.x * scale,
        y: velocity.y * scale,
        z: velocity.z * scale,
    }
}

pub fn add3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

pub fn dot3(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

pub fn clip_velocity(velocity: Vec3, normal: Vec3) -> Vec3 {
    let out = crate::q3_slide_kernels::q3_clip_velocity(
        [velocity.x as f64, velocity.y as f64, velocity.z as f64],
        [normal.x as f64, normal.y as f64, normal.z as f64],
        crate::q3_slide_kernels::Q3_OVERBOUNCE as f64,
    );
    Vec3 {
        x: out[0] as f32,
        y: out[1] as f32,
        z: out[2] as f32,
    }
}

fn snap(value: f32) -> f32 {
    crate::q3_timers::snap(value as f64) as f32
}

fn source_plane(trace: &TraceResult) -> Vec3 {
    crate::netquake::source_plane_normal(trace)
}

fn surface_flags(trace: &TraceResult) -> i32 {
    match trace {
        TraceResult::Q3 { surface_flags, .. } => *surface_flags,
        TraceResult::Q2 {
            surface: Some(surface),
            ..
        } => surface.flags,
        _ => 0,
    }
}
