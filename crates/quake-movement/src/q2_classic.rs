// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic movement driver.
//! Port of `src/movement/q2/classic.ts` (`pmoveClassic`): the
//! pmove.c step sequence over the classic kernel decisions and
//! the Q2 swept body. Numeric profiles round every assignment
//! through `store` where the classic path requires it.

use quake_contracts::math::Vec3 as ContractVec3;
use quake_core::math::angle_vectors;

use crate::q2_math::MovementMath;
use crate::q2_masks::{
    CONTENTS_CURRENT_0, CONTENTS_CURRENT_180, CONTENTS_CURRENT_270, CONTENTS_CURRENT_90,
    CONTENTS_CURRENT_DOWN, CONTENTS_CURRENT_UP, CONTENTS_LADDER, CONTENTS_SLIME, CONTENTS_SOLID,
    CONTENTS_WATER, MASK_CURRENT, MAX_TOUCH, PITCH, PMF_DUCKED, PMF_JUMP_HELD, PMF_ON_GROUND,
    PMF_TIME_LAND, PMF_TIME_TELEPORT, PMF_TIME_WATERJUMP, SURF_SLICK,
};
use crate::q2_types::{plane, ClassicPmove, CplaneT, PmTypeT, TraceT};

/// Classic sweep state.
struct PmlT {
    origin: [f64; 3],
    velocity: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    previous_origin: [f64; 3],
    frametime: f64,
    ground_surface: Option<crate::q2_types::CsurfaceT>,
    ground_plane: CplaneT,
    ground_contents: i32,
    ladder: bool,
}

/// The classic driver with its classic speed configuration.
pub struct ClassicMove<'n> {
    pm: ClassicPmove,
    math: MovementMath<'n>,
    strafejump_hack: bool,
    flight: bool,
    speed_multiplier: f64,
    pm_airaccelerate: f64,
    pml: PmlT,
    pm_stopspeed: f64,
    pm_maxspeed: f64,
    pm_duckspeed: f64,
    pm_accelerate: f64,
    pm_wateraccelerate: f64,
    pm_friction: f64,
    pm_waterfriction: f64,
    pm_waterspeed: f64,
}

fn to_short(x: i32) -> i32 {
    ((x << 16) >> 16) as i32
}

impl<'n> ClassicMove<'n> {
    /// `pmoveClassic` entry.
    pub fn run(
        mut pm: ClassicPmove,
        math: MovementMath<'n>,
        air_accelerate: f64,
        strafejump: bool,
        flying: bool,
        multiplier: f64,
    ) -> ClassicPmove {
        let pm_stopspeed = 100.0;
        let speed = |value: f64| if multiplier == 1.0 { value } else { math.scalar_multiply(value, multiplier) };
        let pm_maxspeed = speed(300.0);
        let pm_duckspeed = speed(100.0);
        let pm_accelerate = 10.0;
        let pm_wateraccelerate = 10.0;
        let pm_friction = 6.0;
        let pm_waterfriction = 1.0;
        let pm_waterspeed = 400.0;
        let mut driver = ClassicMove {
            pml: PmlT {
                origin: [0.0, 0.0, 0.0],
                velocity: [0.0, 0.0, 0.0],
                forward: [0.0, 0.0, 0.0],
                right: [0.0, 0.0, 0.0],
                up: [0.0, 0.0, 0.0],
                previous_origin: [0.0, 0.0, 0.0],
                frametime: 0.0,
                ground_surface: None,
                ground_plane: plane(),
                ground_contents: 0,
                ladder: false,
            },
            pm_stopspeed,
            pm_maxspeed,
            pm_duckspeed,
            pm_accelerate,
            pm_wateraccelerate,
            pm_friction,
            pm_waterfriction,
            pm_waterspeed,
            strafejump_hack: strafejump,
            flight: flying,
            speed_multiplier: multiplier,
            pm_airaccelerate: air_accelerate,
            pm,
            math,
        };
        driver.step();
        driver.pm
    }

    fn equipment_speed(&self, value: f64) -> f64 {
        if self.speed_multiplier == 1.0 {
            value
        } else {
            self.math.scalar_multiply(value, self.speed_multiplier)
        }
    }

    fn step(&mut self) {
        self.pm.num_touch = 0;
        self.pm.viewangles = [self.math.scalar_store(0.0), self.math.scalar_store(0.0), self.math.scalar_store(0.0)];
        self.pm.viewheight = 0.0;
        self.pm.ground_entity = None;
        self.pm.water_type = 0;
        self.pm.water_level = 0;
        self.pml.origin = [
            self.math.scalar_store(self.pm.state.origin[0] * 0.125),
            self.math.scalar_store(self.pm.state.origin[1] * 0.125),
            self.math.scalar_store(self.pm.state.origin[2] * 0.125),
        ];
        self.pml.velocity = [
            self.math.scalar_store(self.pm.state.velocity[0] * 0.125),
            self.math.scalar_store(self.pm.state.velocity[1] * 0.125),
            self.math.scalar_store(self.pm.state.velocity[2] * 0.125),
        ];
        self.pml.previous_origin = self.pm.state.origin;
        self.pml.frametime = self.math.scalar_multiply(self.pm.cmd.msec as f64, 0.001);
        self.clamp_angles();
        if self.flight && self.pm.state.pm_type == PmTypeT::Normal {
            self.pm.state.pm_flags &= !(PMF_ON_GROUND | PMF_DUCKED | PMF_TIME_WATERJUMP);
            self.pm.state.pm_time = 0;
            self.fly_move(true);
            self.snap_position();
            return;
        }
        if self.pm.state.pm_type == PmTypeT::Spectator {
            self.fly_move(false);
            self.snap_position();
            return;
        }
        if (self.pm.state.pm_type as i32) >= (PmTypeT::Dead as i32) {
            self.pm.cmd.forward_move = 0.0;
            self.pm.cmd.side_move = 0.0;
            self.pm.cmd.up_move = 0.0;
        }
        if self.pm.state.pm_type == PmTypeT::Freeze {
            return;
        }
        self.check_duck();
        if self.pm.snapinitial {
            self.initial_snap_position();
        }
        self.categorize_position();
        if self.pm.state.pm_type == PmTypeT::Dead {
            self.dead_move();
        }
        self.check_special_movement();
        if self.pm.state.pm_time != 0 {
            let mut msec = self.pm.cmd.msec >> 3;
            if msec == 0 {
                msec = 1;
            }
            if msec >= self.pm.state.pm_time {
                self.pm.state.pm_flags &= !(PMF_TIME_WATERJUMP | PMF_TIME_LAND | PMF_TIME_TELEPORT);
                self.pm.state.pm_time = 0;
            } else {
                self.pm.state.pm_time -= msec;
            }
        }
        if self.pm.state.pm_flags & PMF_TIME_TELEPORT != 0 {
        } else if self.pm.state.pm_flags & PMF_TIME_WATERJUMP != 0 {
            self.pml.velocity[2] = self.math.scalar_store(self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime);
            if self.pml.velocity[2] < 0.0 {
                self.pm.state.pm_flags &= !(PMF_TIME_WATERJUMP | PMF_TIME_LAND | PMF_TIME_TELEPORT);
                self.pm.state.pm_time = 0;
            }
            self.step_slide_move();
        } else {
            self.check_jump();
            self.friction();
            if self.pm.water_level >= 2 {
                self.water_move();
            } else {
                let mut angles = self.pm.viewangles;
                if angles[0] > 180.0 {
                    angles[0] = self.math.scalar_store(angles[0] - 360.0);
                }
                angles[0] = self.math.scalar_store(angles[0] / 3.0);
                let (forward, right, up) = self.math.angle_vectors(angles);
                self.pml.forward = forward;
                self.pml.right = right;
                self.pml.up = up;
                self.air_move();
            }
        }
        self.categorize_position();
        self.snap_position();
    }

    fn clamp_angles(&mut self) {
        self.pm.viewangles = crate::q2_view::classic_view_angles_f64(
            self.pm.cmd.angles,
            self.pm.state.delta_angles,
            self.pm.state.pm_flags,
            self.math.n,
        );
    }

    fn check_duck(&mut self) {
        if self.pm.state.pm_flags & PMF_DUCKED != 0 {
            return;
        }
        if self.pm.cmd.buttons & 16 == 0 {
            return;
        }
        let max_speed = if self.pm.cmd.buttons & 2 != 0 {
            self.pm_duckspeed
        } else {
            (self.pm_maxspeed / 3.0).min(self.pm_duckspeed)
        };
        if self.math.length(self.pml.velocity) > max_speed {
            return;
        }
        if (self.pm.cmd.buttons & 2) != 0 && self.pm.state.pm_flags & PMF_JUMP_HELD != 0 {
            return;
        }
        let start = self.pml.origin;
        let mut trace = (self.pm.trace)(start, self.pm.mins, self.pm.maxs, add(start, [0.0, 0.0, 4.0]));
        if !trace.all_solid && !trace.start_solid {
            self.pm.state.pm_flags |= PMF_DUCKED;
            trace = (self.pm.trace)(start, self.pm.mins, [self.pm.maxs[0], self.pm.maxs[1], self.pm.maxs[2] - 8.0], start);
            self.pm.ground_entity = trace.ent;
            self.pm.viewheight = self.math.scalar_store(4.0);
        }
    }

    fn initial_snap_position(&mut self) {
        let mut offset = [0.0; 3];
        for &comp in [0.0, -1.0, 1.0].iter() {
            offset[2] = comp;
            self.pml.origin = add(self.pml.previous_origin, offset);
            if self.good_position() {
                return;
            }
        }
        self.pml.origin = self.pml.previous_origin;
    }

    fn good_position(&mut self) -> bool {
        let trace = (self.pm.trace)(self.pml.origin, self.pm.mins, self.pm.maxs, self.pml.origin);
        !trace.all_solid && !trace.start_solid
    }

    fn snap_position(&mut self) {
        const JITTER: [i32; 8] = [0, 4, 1, 2, 3, 5, 6, 7];
        let mover = self.pm.cmd.msec & 7;
        let mut offset = [0.0; 3];
        for &jitter in JITTER.iter() {
            offset = [0.0; 3];
            let i = mover ^ jitter;
            offset[(i >> 2) as usize] = if ((i ^ 4) & 2) != 0 { 1.0 } else { -1.0 };
            self.pml.origin = add(self.pml.previous_origin, offset);
            if self.good_position() {
                self.pm.state.origin = [
                    self.math.scalar_store(self.pml.origin[0] * 8.0),
                    self.math.scalar_store(self.pml.origin[1] * 8.0),
                    self.math.scalar_store(self.pml.origin[2] * 8.0),
                ];
                return;
            }
        }
        self.pml.origin = self.pml.previous_origin;
    }

    fn categorize_position(&mut self) {
        let point = self.pml.origin;
        let point = [point[0], point[1], point[2] + self.pm.mins[2] + 1.0];
        self.pm.water_type = 0;
        self.pm.water_level = 0;
        let mut contents = (self.pm.pointcontents)(point);
        if contents <= CONTENTS_WATER {
            self.pm.water_type = contents;
            self.pm.water_level = 1;
            let point = [point[0], point[1], self.pml.origin[2] + (self.pm.mins[2] + self.pm.maxs[2]) * 0.5];
            contents = (self.pm.pointcontents)(point);
            if contents <= CONTENTS_WATER {
                self.pm.water_level = 2;
                let point = [point[0], point[1], self.pml.origin[2] + self.pm.viewheight];
                if (self.pm.pointcontents)(point) <= CONTENTS_WATER {
                    self.pm.water_level = 3;
                }
            }
        }
    }

    fn dead_move(&mut self) {
        if self.pm.state.pm_time != 0 {
            return;
        }
        self.pm.state.pm_type = PmTypeT::Dead;
        self.pm.cmd.buttons &= !2;
    }

    fn check_special_movement(&mut self) {
        self.pml.ladder = false;
        let contents = (self.pm.pointcontents)(add(self.pml.origin, [0.0, 0.0, 1.0]));
        if contents != CONTENTS_LADDER {
            return;
        }
        const OFFSET: [i32; 5] = [0, -1, 1, -2, 2];
        let forward = self.pml.forward;
        for &i in OFFSET.iter() {
            let end = add3d(self.pml.origin, scale3d(forward, i as f64));
            let trace = (self.pm.trace)(self.pml.origin, self.pm.mins, self.pm.maxs, end);
            if trace.contents != CONTENTS_LADDER {
                continue;
            }
            if f64::abs(trace.end_pos[2] - self.pml.origin[2]) > 24.0 {
                continue;
            }
            self.pml.ladder = true;
            return;
        }
    }

    fn fly_move(&mut self, doclip: bool) {
        self.pm.state.pm_flags = self.pm.state.pm_flags & !PMF_ON_GROUND;
        let origin = ContractVec3 { x: self.pml.origin[0] as f32, y: self.pml.origin[1] as f32, z: self.pml.origin[2] as f32 };
        let velocity = ContractVec3 { x: self.pml.velocity[0] as f32, y: self.pml.velocity[1] as f32, z: self.pml.velocity[2] as f32 };
        let mut o = origin;
        let mut v = velocity;
        let elapsed = self.pml.frametime as f32;
        let policy = crate::sweep_body::CollisionPolicy::q2();
        let mut trace = |start: ContractVec3, end: ContractVec3| -> crate::sweep_body::BodyTrace {
            let start = [start.x as f64, start.y as f64, start.z as f64];
            let end = [end.x as f64, end.y as f64, end.z as f64];
            let hit = (self.pm.trace)(start, self.pm.mins, self.pm.maxs, end);
            crate::sweep_body::BodyTrace {
                fraction: hit.fraction as f32,
                end: ContractVec3 { x: hit.end_pos[0] as f32, y: hit.end_pos[1] as f32, z: hit.end_pos[2] as f32 },
                normal: ContractVec3 { x: hit.plane.normal[0] as f32, y: hit.plane.normal[1] as f32, z: hit.plane.normal[2] as f32 },
                all_solid: hit.all_solid,
                start_solid: hit.start_solid,
            }
        };
        let stop = crate::sweep_body::sweep_body(&mut o, &mut v, elapsed, &policy, false, &mut trace);
        let _ = (doclip, stop);
        self.pml.origin = [o.x as f64, o.y as f64, o.z as f64];
        self.pml.velocity = [v.x as f64, v.y as f64, v.z as f64];
        if !doclip {
            return;
        }
    }

    fn step_slide_move_(&mut self) {
        let primal = self.pml.velocity;
        let origin = ContractVec3 { x: self.pml.origin[0] as f32, y: self.pml.origin[1] as f32, z: self.pml.origin[2] as f32 };
        let velocity = ContractVec3 { x: self.pml.velocity[0] as f32, y: self.pml.velocity[1] as f32, z: self.pml.velocity[2] as f32 };
        let mut o = origin;
        let mut v = velocity;
        let mut trace = |start: ContractVec3, end: ContractVec3| -> crate::sweep_body::BodyTrace {
            let start = [start.x as f64, start.y as f64, start.z as f64];
            let end = [end.x as f64, end.y as f64, end.z as f64];
            let hit = (self.pm.trace)(start, self.pm.mins, self.pm.maxs, end);
            if self.pm.num_touch < MAX_TOUCH {
                if let Some(ent) = hit.ent.clone() {
                    self.pm.touch_ents.push(ent);
                    self.pm.touch_traces.push(hit.clone());
                    self.pm.num_touch += 1;
                }
            }
            crate::sweep_body::BodyTrace {
                fraction: hit.fraction as f32,
                end: ContractVec3 { x: hit.end_pos[0] as f32, y: hit.end_pos[1] as f32, z: hit.end_pos[2] as f32 },
                normal: ContractVec3 { x: hit.plane.normal[0] as f32, y: hit.plane.normal[1] as f32, z: hit.plane.normal[2] as f32 },
                all_solid: hit.all_solid,
                start_solid: hit.start_solid,
            }
        };
        let policy = crate::sweep_body::CollisionPolicy::q2();
        let stop = crate::sweep_body::sweep_body(&mut o, &mut v, self.pml.frametime as f32, &policy, false, &mut trace);
        self.pml.origin = [o.x as f64, o.y as f64, o.z as f64];
        self.pml.velocity = [v.x as f64, v.y as f64, v.z as f64];
        if stop != crate::sweep_body::SweepStop::Solid && self.pm.state.pm_time != 0 {
            self.pml.velocity = primal;
        }
    }

    fn step_slide_move(&mut self) {
        let start_o = self.pml.origin;
        let start_v = self.pml.velocity;
        self.step_slide_move_();
        let down_o = self.pml.origin;
        let down_v = self.pml.velocity;
        let mut up = start_o;
        up[2] = self.math.scalar_store(up[2] + 18.0);
        let up3 = [up[0] as f32, up[1] as f32, up[2] as f32];
        let mut trace = (self.pm.trace)(up, self.pm.mins, self.pm.maxs, up);
        if trace.all_solid {
            return;
        }
        self.pml.origin = up;
        self.pml.velocity = start_v;
        self.step_slide_move_();
        let mut down = self.pml.origin;
        down[2] = self.math.scalar_store(down[2] - 18.0);
        trace = (self.pm.trace)(down, self.pm.mins, self.pm.maxs, down);
        if !trace.all_solid {
            self.pml.origin = trace.end_pos;
        }
        let up_dist = (self.pml.origin[0] - start_o[0]).powi(2) + (self.pml.origin[1] - start_o[1]).powi(2);
        let down_dist = (down_o[0] - start_o[0]).powi(2) + (down_o[1] - start_o[1]).powi(2);
        if down_dist > up_dist || trace.plane.normal[2] < 0.7 {
            self.pml.origin = down_o;
            self.pml.velocity = down_v;
        } else {
            self.pml.velocity[2] = down_v[2];
        }
        let _ = up3;
    }

    fn friction(&mut self) {
        let vel = &mut self.pml.velocity;
        let speed = self.math.scalar_square_root(self.math.dot(*vel, *vel));
        if speed < 1.0 {
            vel[0] = self.math.scalar_store(0.0);
            vel[1] = self.math.scalar_store(0.0);
            return;
        }
        let mut drop = 0.0;
        if self.pm.ground_entity.is_some() && self.pml.ground_surface.as_ref().map_or(true, |surface| surface.flags & SURF_SLICK == 0) || self.pml.ladder {
            let control = if speed < self.pm_stopspeed { self.pm_stopspeed } else { speed };
            drop += self.math.scalar_multiply(self.math.scalar_multiply(control, self.pm_friction), self.pml.frametime);
        }
        if self.pm.water_level != 0 && !self.pml.ladder {
            drop += self.math.scalar_multiply(
                self.math.scalar_multiply(self.math.scalar_multiply(speed, self.pm_waterfriction), self.pm.water_level as f64),
                self.pml.frametime,
            );
        }
        let mut newspeed = speed - drop;
        if newspeed < 0.0 {
            newspeed = 0.0;
        }
        newspeed = self.math.scalar_divide(newspeed, speed);
        for i in 0..3 {
            vel[i] = self.math.scalar_store(vel[i] * newspeed);
        }
    }

    fn accelerate(&mut self, wishdir: [f64; 3], wishspeed: f64, accel: f64) {
        let currentspeed = self.math.dot(self.pml.velocity, wishdir);
        let addspeed = wishspeed - currentspeed;
        if addspeed <= 0.0 {
            return;
        }
        let mut accelspeed = self.math.scalar_multiply(self.math.scalar_multiply(accel, self.pml.frametime), wishspeed);
        if accelspeed > addspeed {
            accelspeed = addspeed;
        }
        for i in 0..3 {
            self.pml.velocity[i] = self.math.scalar_store(self.pml.velocity[i] + accelspeed * wishdir[i]);
        }
    }

    fn air_accelerate(&mut self, wishdir: [f64; 3], wishspeed: f64, accel: f64) {
        let wishspd = if wishspeed > 30.0 { 30.0 } else { wishspeed };
        let currentspeed = self.math.dot(self.pml.velocity, wishdir);
        let addspeed = wishspd - currentspeed;
        if addspeed <= 0.0 {
            return;
        }
        let mut accelspeed = self.math.scalar_multiply(self.math.scalar_multiply(accel, wishspeed), self.pml.frametime);
        if accelspeed > addspeed {
            accelspeed = addspeed;
        }
        for i in 0..3 {
            self.pml.velocity[i] = self.math.scalar_store(self.pml.velocity[i] + accelspeed * wishdir[i]);
        }
    }

    fn add_currents(&mut self, wishvel: &mut [f64; 3]) {
        let mut v = [0.0; 3];
        if self.pml.ladder && self.pml.velocity[2].abs() <= 200.0 {
            if self.pm.viewangles[0] <= -15.0 && self.pm.cmd.forward_move > 0.0 {
                wishvel[2] = self.math.scalar_store(200.0);
            } else if self.pm.viewangles[0] >= 15.0 && self.pm.cmd.forward_move > 0.0 {
                wishvel[2] = self.math.scalar_store(-200.0);
            } else if self.pm.cmd.up_move > 0.0 {
                wishvel[2] = self.math.scalar_store(200.0);
            } else if self.pm.cmd.up_move < 0.0 {
                wishvel[2] = self.math.scalar_store(-200.0);
            } else {
                wishvel[2] = self.math.scalar_store(0.0);
            }
            if wishvel[0] < -25.0 {
                wishvel[0] = self.math.scalar_store(-25.0);
            } else if wishvel[0] > 25.0 {
                wishvel[0] = self.math.scalar_store(25.0);
            }
            if wishvel[1] < -25.0 {
                wishvel[1] = self.math.scalar_store(-25.0);
            } else if wishvel[1] > 25.0 {
                wishvel[1] = self.math.scalar_store(25.0);
            }
        }
        if self.pm.water_type & MASK_CURRENT != 0 {
            v = [self.math.scalar_store(0.0), self.math.scalar_store(0.0), self.math.scalar_store(0.0)];
            if self.pm.water_type & CONTENTS_CURRENT_0 != 0 {
                v[0] = self.math.scalar_store(v[0] + 1.0);
            }
            if self.pm.water_type & CONTENTS_CURRENT_90 != 0 {
                v[1] = self.math.scalar_store(v[1] + 1.0);
            }
            if self.pm.water_type & CONTENTS_CURRENT_180 != 0 {
                v[0] = self.math.scalar_store(v[0] - 1.0);
            }
            if self.pm.water_type & CONTENTS_CURRENT_270 != 0 {
                v[1] = self.math.scalar_store(v[1] - 1.0);
            }
            if self.pm.water_type & CONTENTS_CURRENT_UP != 0 {
                v[2] = self.math.scalar_store(v[2] + 1.0);
            }
            if self.pm.water_type & CONTENTS_CURRENT_DOWN != 0 {
                v[2] = self.math.scalar_store(v[2] - 1.0);
            }
            let mut s = self.pm_waterspeed;
            if self.pm.water_level == 1 && self.pm.ground_entity.is_some() {
                s = self.math.scalar_divide(s, 2.0);
            }
            *wishvel = self.math.ma(*wishvel, s, v);
        }
        if self.pm.ground_entity.is_some() {
            v = [self.math.scalar_store(0.0), self.math.scalar_store(0.0), self.math.scalar_store(0.0)];
            if self.pml.ground_contents & CONTENTS_CURRENT_0 != 0 {
                v[0] = self.math.scalar_store(v[0] + 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_90 != 0 {
                v[1] = self.math.scalar_store(v[1] + 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_180 != 0 {
                v[0] = self.math.scalar_store(v[0] - 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_270 != 0 {
                v[1] = self.math.scalar_store(v[1] - 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_UP != 0 {
                v[2] = self.math.scalar_store(v[2] + 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_DOWN != 0 {
                v[2] = self.math.scalar_store(v[2] - 1.0);
            }
            *wishvel = self.math.ma(*wishvel, 100.0, v);
        }
    }

    fn water_move(&mut self) {
        let fmove = self.equipment_speed(self.pm.cmd.forward_move);
        let smove = self.equipment_speed(self.pm.cmd.side_move);
        let mut wishvel = [
            self.math.scalar_store(self.pml.forward[0] * fmove + self.pml.right[0] * smove),
            self.math.scalar_store(self.pml.forward[1] * fmove + self.pml.right[1] * smove),
            self.math.scalar_store(self.pml.forward[2] * fmove + self.pml.right[2] * smove),
        ];
        if self.pm.cmd.forward_move == 0.0 && self.pm.cmd.side_move == 0.0 && self.pm.cmd.up_move == 0.0 {
            wishvel[2] = self.math.scalar_store(wishvel[2] - 60.0);
        } else {
            wishvel[2] = self.math.scalar_store(wishvel[2] + self.equipment_speed(self.pm.cmd.up_move));
        }
        self.add_currents(&mut wishvel);
        let mut wishdir = wishvel;
        let mut wishspeed = self.math.normalize(&mut wishdir);
        if wishspeed > self.pm_maxspeed {
            wishvel = self.math.scale(wishvel, self.math.scalar_divide(self.pm_maxspeed, wishspeed));
            wishspeed = self.pm_maxspeed;
        }
        wishspeed = self.math.scalar_multiply(wishspeed, 0.5);
        self.accelerate(wishdir, wishspeed, self.pm_wateraccelerate);
        self.step_slide_move();
    }

    fn air_move(&mut self) {
        let fmove = self.equipment_speed(self.pm.cmd.forward_move);
        let smove = self.equipment_speed(self.pm.cmd.side_move);
        let mut wishvel = [
            self.math.scalar_store(self.pml.forward[0] * fmove + self.pml.right[0] * smove),
            self.math.scalar_store(self.pml.forward[1] * fmove + self.pml.right[1] * smove),
            self.math.scalar_store(0.0),
        ];
        self.add_currents(&mut wishvel);
        let mut wishdir = wishvel;
        let mut wishspeed = self.math.normalize(&mut wishdir);
        let maxspeed = if self.pm.state.pm_flags & PMF_DUCKED != 0 {
            self.pm_duckspeed
        } else {
            self.pm_maxspeed
        };
        if wishspeed > maxspeed {
            wishvel = self.math.scale(wishvel, self.math.scalar_divide(maxspeed, wishspeed));
            wishspeed = maxspeed;
        }
        if self.pml.ladder {
            self.accelerate(wishdir, wishspeed, self.pm_accelerate);
            if wishvel[2] == 0.0 {
                if self.pml.velocity[2] > 0.0 {
                    self.pml.velocity[2] = self.math.scalar_store((self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime).max(0.0));
                } else {
                    self.pml.velocity[2] = self.math.scalar_store((self.pml.velocity[2] + self.pm.state.gravity * self.pml.frametime).min(0.0));
                }
            }
            self.step_slide_move();
        } else if self.pm.ground_entity.is_some() {
            self.pml.velocity[2] = self.math.scalar_store(0.0);
            self.accelerate(wishdir, wishspeed, self.pm_accelerate);
            if self.pm.state.gravity > 0.0 {
                self.pml.velocity[2] = self.math.scalar_store(0.0);
            } else {
                self.pml.velocity[2] = self.math.scalar_store(self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime);
            }
            if self.pml.velocity[0] == 0.0 && self.pml.velocity[1] == 0.0 {
                return;
            }
            self.step_slide_move();
        } else {
            if self.pm_airaccelerate != 0.0 {
                self.air_accelerate(wishdir, wishspeed, self.pm_accelerate);
            } else {
                self.accelerate(wishdir, wishspeed, 1.0);
            }
            self.pml.velocity[2] = self.math.scalar_store(self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime);
            self.step_slide_move();
        }
    }

    fn check_jump(&mut self) {
        if self.pml.ladder {
            return;
        }
        if self.pm.state.pm_flags & PMF_TIME_WATERJUMP != 0 {
            return;
        }
        if self.pm.cmd.buttons & 2 == 0 {
            return;
        }
        if self.pml.velocity[2] < 0.0 {
            self.pm.state.pm_flags |= PMF_TIME_WATERJUMP;
            self.pm.state.pm_time = 200;
        }
        self.pm.state.pm_flags &= !PMF_ON_GROUND;
    }
}

fn add(start: [f64; 3], delta: [f64; 3]) -> [f64; 3] {
    [start[0] + delta[0], start[1] + delta[1], start[2] + delta[2]]
}

fn add3d(start: [f64; 3], delta: [f64; 3]) -> [f64; 3] {
    add(start, delta)
}

fn scale3d(a: [f64; 3], scale: f64) -> [f64; 3] {
    [a[0] * scale, a[1] * scale, a[2] * scale]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_types::{plane, ClassicCommand, ClassicPmoveState, TraceT};
    use quake_contracts::numeric::Binary64Numeric;

    fn hit(fraction: f64) -> TraceT {
        TraceT {
            all_solid: false,
            start_solid: false,
            fraction,
            end_pos: [0.0, 0.0, 0.0],
            plane: plane(),
            surface: None,
            contents: -1,
            ent: None,
            plane2: plane(),
            surface2: None,
            source: quake_contracts::scene_trace::TraceResult::Q1 {
                fields: quake_contracts::scene_trace::TraceFields {
                    fraction: 1.0,
                    end: quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    start_solid: false,
                    all_solid: false,
                    contact: quake_contracts::scene_trace::TraceContact::None,
                    hit: quake_contracts::scene_trace::TraceHit::None,
                },
                in_open: true,
                in_water: false,
                source_plane: quake_contracts::math::Plane {
                    normal: quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                    distance: 0.0,
                },
                surface_flags: None,
                contents: None,
            },
        }
    }

    #[test]
    fn open_step() {
        let pm = ClassicPmove {
            state: ClassicPmoveState {
                pm_type: PmTypeT::Normal,
                origin: [0.0, 0.0, 0.0],
                velocity: [0.0, 0.0, 0.0],
                pm_flags: 0,
                pm_time: 0,
                gravity: 800.0,
                delta_angles: [0.0, 0.0, 0.0],
            },
            cmd: ClassicCommand {
                msec: 16,
                angles: [0.0, 0.0, 0.0],
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0,
                impulse: 0,
                light_level: 0,
            },
            snapinitial: false,
            num_touch: 0,
            touch_ents: Vec::new(),
            touch_traces: Vec::new(),
            viewangles: [0.0, 0.0, 0.0],
            viewheight: 0.0,
            mins: [-16.0, -16.0, -24.0],
            maxs: [16.0, 16.0, 32.0],
            ground_entity: None,
            water_type: 0,
            water_level: 0,
            trace: Box::new(|_, _, _, start| hit(1.0)),
            pointcontents: Box::new(|_| -1),
            character_bounds: quake_contracts::math::Bounds {
                min: quake_contracts::math::Vec3 { x: -16.0, y: -16.0, z: -24.0 },
                max: quake_contracts::math::Vec3 { x: 16.0, y: 16.0, z: 32.0 },
            },
            body_bounds: None,
            previous_bounds: None,
        };
        let numeric = Binary64Numeric;
        let math = MovementMath::new(&numeric, crate::q2_math::Edition::Classic);
        let out = ClassicMove::run(pm, math, 0.6, false, false, 1.0);
        assert_eq!(out.state.pm_flags & crate::q2_masks::PMF_ON_GROUND, 0);
    }
}
