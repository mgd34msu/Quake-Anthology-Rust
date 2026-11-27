// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease movement driver.
//! Port of `src/movement/q2/rerelease.ts` (`createRereleaseMovement`,
//! `pmoveRerelease`): the `Pmove` orchestration over the classic
//! step inventory. The dual-plane trace adaptation at the host
//! falls back to the primary plane.

use crate::q2_masks::{
    CONTENTS_CURRENT_0, CONTENTS_CURRENT_180, CONTENTS_CURRENT_270, CONTENTS_CURRENT_90,
    CONTENTS_CURRENT_DOWN, CONTENTS_CURRENT_UP, CONTENTS_LADDER, CONTENTS_NO_WATERJUMP,
    CONTENTS_PLAYER, MASK_CURRENT, MASK_DEADSOLID, MASK_PLAYERSOLID, MASK_SOLID, MASK_WATER,
    PMF_IGNORE_PLAYER_COLLISION,
};
use crate::q2_math::MovementMath;
use crate::q2_rerelease::{RereleaseMovementContext, StuckResultT};
use crate::q2_types::{KexPmTypeT, KexPmoveT, PmConfigT, TraceT, Vec3, WaterLevelT};

/// PMove step state.
struct PmlT {
    origin: Vec3,
    velocity: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    frametime: f64,
    ground_surface: Option<crate::q2_types::CsurfaceT>,
    ground_contents: i32,
    previous_origin: Vec3,
    start_velocity: Vec3,
}

/// The rerelease driver with its speed configuration.
pub struct RereleaseMove<'n, 't> {
    pm: KexPmoveT<'t>,
    math: MovementMath<'n>,
    config: PmConfigT,
    context: RereleaseMovementContext,
    pml: PmlT,
    pm_stopspeed: f64,
    pm_maxspeed: f64,
    pm_duckspeed: f64,
    pm_accelerate: f64,
    pm_wateraccelerate: f64,
    pm_friction: f64,
    pm_waterfriction: f64,
    pm_waterspeed: f64,
    flight: bool,
    #[allow(dead_code)]
    strafejump: bool,
    speed_multiplier: f64,
    accepted_bounds: Option<quake_contracts::math::Bounds>,
    accepted_duck: i32,
    accepted_height: f64,
}

impl<'n, 't> RereleaseMove<'n, 't> {
    /// `pmoveRerelease` entry.
    pub fn run(
        pm: KexPmoveT<'t>,
        math: MovementMath<'n>,
        config: PmConfigT,
        context: RereleaseMovementContext,
        flight: bool,
        speed_multiplier: f64,
    ) -> (KexPmoveT<'t>, RereleaseMovementContext) {
        let speed = |value: f64| {
            if speed_multiplier == 1.0 {
                value
            } else {
                math.scalar_multiply(value, speed_multiplier)
            }
        };
        let mut driver = RereleaseMove {
            pml: PmlT {
                origin: [0.0; 3],
                velocity: [0.0; 3],
                forward: [0.0; 3],
                right: [0.0; 3],
                up: [0.0; 3],
                frametime: 0.0,
                ground_surface: None,
                ground_contents: 0,
                previous_origin: [0.0; 3],
                start_velocity: [0.0; 3],
            },
            pm_stopspeed: 100.0,
            pm_maxspeed: speed(300.0),
            pm_duckspeed: speed(100.0),
            pm_accelerate: 10.0,
            pm_wateraccelerate: 10.0,
            pm_friction: 6.0,
            pm_waterfriction: 1.0,
            pm_waterspeed: 400.0,
            strafejump: false,
            flight,
            speed_multiplier,
            accepted_bounds: pm.previous_bounds,
            accepted_duck: pm.state.pm_flags & 1,
            accepted_height: pm.state.viewheight,
            pm,
            math,
            config,
            context,
        };
        driver.step();
        (driver.pm, driver.context)
    }

    fn equipment_speed(&self, value: f64) -> f64 {
        if self.speed_multiplier == 1.0 {
            value
        } else {
            self.math.scalar_multiply(value, self.speed_multiplier)
        }
    }

    /// `PM_Clip` (`src/movement/q2/rerelease.ts`): world-only clip with mask.
    fn pm_clip(&mut self, start: Vec3, mins: Vec3, maxs: Vec3, end: Vec3, mask: i32) -> TraceT {
        self.pm.clip(start, mins, maxs, end, mask)
    }

    /// `PM_Trace` (`src/movement/q2/rerelease.ts`): spectator clips with
    /// `MASK_SOLID`; a zero mask selects `MASK_DEADSOLID` for dead/gib and
    /// `MASK_PLAYERSOLID` otherwise (sans `CONTENTS_PLAYER` when
    /// `PMF_IGNORE_PLAYER_COLLISION` is set); an explicit mask passes through.
    fn pm_trace(
        &mut self,
        start: Vec3,
        mins: Vec3,
        maxs: Vec3,
        end: Vec3,
        mask_arg: i32,
    ) -> TraceT {
        if self.pm.state.pm_type == KexPmTypeT::Spectator {
            return self.pm_clip(start, mins, maxs, end, MASK_SOLID);
        }
        let mut mask = mask_arg;
        if mask == 0 {
            if self.pm.state.pm_type == KexPmTypeT::Dead || self.pm.state.pm_type == KexPmTypeT::Gib
            {
                mask = MASK_DEADSOLID;
            } else {
                mask = MASK_PLAYERSOLID;
            }
            if self.pm.state.pm_flags & PMF_IGNORE_PLAYER_COLLISION != 0 {
                mask &= !CONTENTS_PLAYER;
            }
        }
        let pass = self.pm.player.clone();
        self.pm.trace_with_mask(start, mins, maxs, end, pass, mask)
    }

    /// `PM_Trace_Auto` (`src/movement/q2/rerelease.ts`): trace with the default mask.
    fn pm_trace_auto(&mut self, start: Vec3, mins: Vec3, maxs: Vec3, end: Vec3) -> TraceT {
        self.pm_trace(start, mins, maxs, end, 0)
    }

    fn step(&mut self) {
        self.pm.touch.num = 0;
        self.pm.viewangles = [self.math.scalar_store(0.0); 3];
        self.pm.state.viewheight = 0.0;
        self.pm.groundentity = None;
        self.pm.watertype = 0;
        self.pm.waterlevel = 0;
        self.pm.screen_blend = [0.0; 4];
        self.pm.rdflags = 0;
        self.pm.jump_sound = false;
        self.pm.step_clip = false;
        self.pm.impact_delta = 0.0;
        self.context.restore(self.pm.state.origin);
        self.pml = PmlT {
            origin: self.context.pml_origin,
            velocity: self.pm.state.velocity,
            forward: [0.0; 3],
            right: [0.0; 3],
            up: [0.0; 3],
            frametime: self.math.scalar_multiply(self.pm.cmd.msec as f64, 0.001),
            ground_surface: None,
            ground_contents: 0,
            previous_origin: self.pm.state.origin,
            start_velocity: self.pm.state.velocity,
        };
        self.pml.start_velocity = self.pml.velocity;
        self.accepted_bounds = self.pm.previous_bounds;
        self.accepted_duck = self.pm.state.pm_flags & 1;
        self.accepted_height = self.pm.state.viewheight;
        self.clamp_angles();
        if self.flight && self.pm.state.pm_type == KexPmTypeT::Normal {
            self.pm.state.pm_flags &= !(4 | 1 | 8);
            self.pm.state.pm_time = 0;
            self.fly_move(true);
            self.snap_position();
            return;
        }
        if self.pm.state.pm_type == KexPmTypeT::Spectator
            || self.pm.state.pm_type == KexPmTypeT::Noclip
        {
            self.pm.state.pm_flags = 0;
            if self.pm.state.pm_type == KexPmTypeT::Spectator {
                let bounds = &self.pm.character_bounds;
                self.pm.mins = [
                    self.math.scalar_multiply(bounds.min.x as f64, 0.5),
                    self.math.scalar_multiply(bounds.min.y as f64, 0.5),
                    self.character_height(-8.0),
                ];
                self.pm.maxs = [
                    self.math.scalar_multiply(bounds.max.x as f64, 0.5),
                    self.math.scalar_multiply(bounds.max.y as f64, 0.5),
                    self.character_height(8.0),
                ];
            }
            self.fly_move(self.pm.state.pm_type == KexPmTypeT::Spectator);
            self.snap_position();
            return;
        }
        if (self.pm.state.pm_type as i32) >= (KexPmTypeT::Dead as i32) {
            self.pm.cmd.forwardmove = 0.0;
            self.pm.cmd.sidemove = 0.0;
            self.pm.cmd.buttons &= !(8 | 16);
        }
        if self.pm.state.pm_type == KexPmTypeT::Freeze {
            return;
        }
        self.set_dimensions();
        self.categorize_position();
        if self.pm.snapinitial {
            self.initial_snap_position();
        }
        if self.check_duck() {
            self.categorize_position();
        }
        if self.pm.state.pm_type == KexPmTypeT::Dead {
            self.dead_move();
        }
        self.check_special_movement();
        if self.pm.state.pm_time != 0 {
            if self.pm.cmd.msec >= self.pm.state.pm_time {
                self.pm.state.pm_flags &= !(8 | 16 | 32 | 1024);
                self.pm.state.pm_time = 0;
            } else {
                self.pm.state.pm_time = self
                    .math
                    .scalar_subtract(self.pm.state.pm_time as f64, self.pm.cmd.msec as f64)
                    as i32;
            }
        }
        if self.pm.state.pm_flags & 32 != 0 {
        } else if self.pm.state.pm_flags & 8 != 0 {
            self.pml.velocity[2] = self
                .math
                .scalar_store(self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime);
            if self.pml.velocity[2] < 0.0 {
                self.pm.state.pm_flags &= !(8 | 16 | 32 | 1024);
                self.pm.state.pm_time = 0;
            }
            self.step_slide_move();
        } else {
            self.check_jump();
            self.friction();
            if self.pm.waterlevel >= WaterLevelT::Waist as i32 {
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
        if self.pm.state.pm_flags & 1024 != 0 {
            self.check_jump();
        }
        self.screen_effects();
        self.snap_position();
    }

    fn character_height(&self, offset: f64) -> f64 {
        crate::q2_dimensions::character_height(
            self.pm.character_bounds.min.z as f64,
            self.pm.character_bounds.max.z as f64,
            offset,
        )
    }

    fn clamp_angles(&mut self) {
        self.pm.viewangles = crate::q2_view::rerelease_view_angles_f64(
            self.pm.cmd.angles,
            self.pm.state.delta_angles,
            self.pm.state.pm_flags,
            self.math.n,
        );
        let (forward, right, up) = self.math.angle_vectors(self.pm.viewangles);
        self.pml.forward = forward;
        self.pml.right = right;
        self.pml.up = up;
    }

    fn check_duck(&mut self) -> bool {
        if self.pm.state.pm_type == KexPmTypeT::Gib {
            return false;
        }
        let mut changed = false;
        if self.pm.state.pm_type == KexPmTypeT::Dead {
            if self.pm.state.pm_flags & 1 == 0 {
                self.pm.state.pm_flags |= 1;
                changed = true;
            }
        } else if self.pm.cmd.buttons & 16 != 0
            && (self.pm.groundentity.is_some()
                || (self.pm.waterlevel <= WaterLevelT::Feet as i32 && !self.above_water()))
            && self.pm.state.pm_flags & 128 == 0
            && !self.config.n64_physics
        {
            if self.pm.state.pm_flags & 1 == 0 {
                let maxs = self
                    .pm
                    .body_bounds
                    .map(|bounds| {
                        [
                            bounds.max.x as f64,
                            bounds.max.y as f64,
                            bounds.max.z as f64,
                        ]
                    })
                    .unwrap_or([self.pm.maxs[0], self.pm.maxs[1], self.character_height(4.0)]);
                let mins = self
                    .pm
                    .body_bounds
                    .map(|bounds| {
                        [
                            bounds.min.x as f64,
                            bounds.min.y as f64,
                            bounds.min.z as f64,
                        ]
                    })
                    .unwrap_or(self.pm.mins);
                let trace = self.pm_trace_auto(self.pml.origin, mins, maxs, self.pml.origin);
                if !trace.all_solid {
                    self.pm.state.pm_flags |= 1;
                    changed = true;
                }
            }
        } else if self.pm.state.pm_flags & 1 != 0 {
            let maxs = self
                .pm
                .body_bounds
                .map(|bounds| {
                    [
                        bounds.max.x as f64,
                        bounds.max.y as f64,
                        bounds.max.z as f64,
                    ]
                })
                .unwrap_or([
                    self.pm.maxs[0],
                    self.pm.maxs[1],
                    self.pm.character_bounds.max.z as f64,
                ]);
            let mins = self
                .pm
                .body_bounds
                .map(|bounds| {
                    [
                        bounds.min.x as f64,
                        bounds.min.y as f64,
                        bounds.min.z as f64,
                    ]
                })
                .unwrap_or(self.pm.mins);
            let trace = self.pm_trace_auto(self.pml.origin, mins, maxs, self.pml.origin);
            if !trace.all_solid {
                self.pm.state.pm_flags &= !1;
                changed = true;
            }
        }
        if changed {
            self.set_dimensions();
        }
        changed
    }

    fn set_dimensions(&mut self) {
        let bounds = &self.pm.character_bounds;
        if self.pm.state.pm_type == KexPmTypeT::Gib {
            self.pm.mins[2] = self.character_height(0.0);
            self.pm.maxs[2] = self.character_height(16.0);
            self.pm.state.viewheight = self.character_height(8.0);
            return;
        }
        self.pm.mins[2] = self.character_height(-24.0);
        if self.pm.state.pm_flags & 1 != 0 || self.pm.state.pm_type == KexPmTypeT::Dead {
            self.pm.maxs[2] = self.character_height(4.0);
            self.pm.state.viewheight = self.character_height(-2.0);
        } else {
            self.pm.maxs[2] = self.character_height(32.0);
            self.pm.state.viewheight = self.character_height(22.0);
        }
        self.pm.mins[0] = bounds.min.x as f64;
        self.pm.mins[1] = bounds.min.y as f64;
        self.pm.maxs[0] = bounds.max.x as f64;
        self.pm.maxs[1] = bounds.max.y as f64;
    }

    fn above_water(&mut self) -> bool {
        let below = [
            self.pml.origin[0],
            self.pml.origin[1],
            self.pml.origin[2] - 8.0,
        ];
        let origin = self.pml.origin;
        let mins = self.pm.mins;
        let maxs = self.pm.maxs;
        let pass = self.pm.player.clone();
        let solid_below = self
            .pm
            .trace_with_mask(origin, mins, maxs, below, pass.clone(), MASK_SOLID)
            .fraction
            < 1.0;
        if solid_below {
            return false;
        }
        self.pm
            .trace_with_mask(origin, mins, maxs, below, pass, MASK_WATER)
            .fraction
            < 1.0
    }

    fn dead_move(&mut self) {
        if self.pm.groundentity.is_none() {
            return;
        }
        let forward = self.math.length(self.pml.velocity) - 20.0;
        if forward <= 0.0 {
            self.pml.velocity = [self.math.scalar_store(0.0); 3];
        } else {
            self.math.normalize(&mut self.pml.velocity);
            self.pml.velocity = self.math.scale(self.pml.velocity, forward);
        }
    }

    fn check_special_movement(&mut self) {
        if self.pm.state.pm_time != 0 {
            return;
        }
        self.pm.state.pm_flags &= !128;
        let mut flatforward = [self.pml.forward[0], self.pml.forward[1], 0.0];
        self.math.normalize(&mut flatforward);
        let spot = [
            self.pml.origin[0] + flatforward[0],
            self.pml.origin[1] + flatforward[1],
            self.pml.origin[2],
        ];
        let trace = self.pm_trace(
            self.pml.origin,
            self.pm.mins,
            self.pm.maxs,
            spot,
            CONTENTS_LADDER,
        );
        if trace.fraction < 1.0
            && trace.contents & CONTENTS_LADDER != 0
            && self.pm.waterlevel < WaterLevelT::Waist as i32
        {
            self.pm.state.pm_flags |= 128;
            return;
        }
        if self.pm.state.gravity == 0.0 {
            return;
        }
        if self.pm.cmd.buttons & 8 == 0 && self.pm.cmd.forwardmove <= 0.0 {
            return;
        }
        if self.pm.waterlevel != WaterLevelT::Waist as i32 {
            return;
        }
        if self.pm.watertype & CONTENTS_NO_WATERJUMP != 0 {
            return;
        }
        let far = [
            self.pml.origin[0] + flatforward[0] * 40.0,
            self.pml.origin[1] + flatforward[1] * 40.0,
            self.pml.origin[2],
        ];
        let trace = self.pm_trace(self.pml.origin, self.pm.mins, self.pm.maxs, far, MASK_SOLID);
        if trace.fraction == 1.0 || trace.plane.normal[2] >= 0.7 {
            return;
        }
        let mut waterjump_vel = [flatforward[0] * 50.0, flatforward[1] * 50.0, 350.0];
        let mut waterjump_origin = self.pml.origin;
        let time = 0.1;
        let mut has_time = true;
        let safe_gravity = if self.pm.state.gravity > 0.0 && self.pm.state.gravity.is_finite() {
            self.pm.state.gravity
        } else {
            800.0
        };
        let iter_count = 50.min((10.0 * (800.0 / safe_gravity)).trunc().max(1.0) as usize);
        let spectator = self.pm.state.pm_type == KexPmTypeT::Spectator;
        let auto_mask = if self.pm.state.pm_type == KexPmTypeT::Dead
            || self.pm.state.pm_type == KexPmTypeT::Gib
        {
            MASK_DEADSOLID
        } else {
            let mut mask = MASK_PLAYERSOLID;
            if self.pm.state.pm_flags & PMF_IGNORE_PLAYER_COLLISION != 0 {
                mask &= !CONTENTS_PLAYER;
            }
            mask
        };
        let player_for_trace = self.pm.player.clone();
        let mut scratch_touch = crate::q2_rerelease::TouchList::default();
        for _ in 0..iter_count {
            waterjump_vel[2] = self
                .math
                .scalar_store(waterjump_vel[2] - safe_gravity * time);
            if waterjump_vel[2] < 0.0 {
                has_time = false;
            }
            let (next_origin, next_vel) = crate::q2_rerelease::step_slide_move_generic(
                waterjump_origin,
                waterjump_vel,
                time,
                self.pm.mins,
                self.pm.maxs,
                &self.math,
                &mut scratch_touch,
                has_time,
                &mut |a: Vec3, b: Vec3, c: Vec3, d: Vec3| {
                    if spectator {
                        (self.pm.clip)(a, b, c, d, MASK_SOLID)
                    } else {
                        (self.pm.trace)(a, b, c, d, player_for_trace.clone(), auto_mask)
                    }
                },
                &mut self.context,
            );
            waterjump_origin = next_origin;
            waterjump_vel = next_vel;
        }
        let trace = self.pm_trace(
            waterjump_origin,
            self.pm.mins,
            self.pm.maxs,
            [
                waterjump_origin[0],
                waterjump_origin[1],
                waterjump_origin[2] - 2.0,
            ],
            MASK_SOLID,
        );
        if trace.fraction == 1.0
            || trace.plane.normal[2] < 0.7
            || trace.end_pos[2] < self.pml.origin[2]
        {
            return;
        }
        if self.pm.groundentity.is_some()
            && (self.pml.origin[2] - trace.end_pos[2]).abs() <= crate::q2_masks::STEP_SIZE as f64
        {
            return;
        }
        let (water_level, _) = self.get_water_level_at(trace.end_pos);
        if water_level >= WaterLevelT::Waist as i32 {
            return;
        }
        self.pml.velocity = [flatforward[0] * 50.0, flatforward[1] * 50.0, 350.0];
        self.pm.state.pm_flags |= 8;
        self.pm.state.pm_time = 2048;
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
        if (self.pm.groundentity.is_some()
            && self
                .pml
                .ground_surface
                .as_ref()
                .is_none_or(|surface| surface.flags & crate::q2_masks::SURF_SLICK == 0))
            || self.pm.state.pm_flags & 128 != 0
        {
            let control = if speed < self.pm_stopspeed {
                self.pm_stopspeed
            } else {
                speed
            };
            drop = self.math.scalar_add(
                drop,
                self.math.scalar_multiply(
                    self.math.scalar_multiply(control, self.pm_friction),
                    self.pml.frametime,
                ),
            );
        }
        if self.pm.waterlevel != 0 && self.pm.state.pm_flags & 128 == 0 {
            drop = self.math.scalar_add(
                drop,
                self.math.scalar_multiply(
                    self.math.scalar_multiply(
                        self.math.scalar_multiply(speed, self.pm_waterfriction),
                        self.pm.waterlevel as f64,
                    ),
                    self.pml.frametime,
                ),
            );
        }
        let mut newspeed = self.math.scalar_subtract(speed, drop);
        if newspeed < 0.0 {
            newspeed = 0.0;
        }
        newspeed = self.math.scalar_divide(newspeed, speed);
        for v in vel.iter_mut().take(3) {
            *v = self
                .math
                .scalar_store(self.math.scalar_multiply(*v, newspeed));
        }
    }

    fn accelerate(&mut self, wishdir: Vec3, wishspeed: f64, accel: f64) {
        let currentspeed = self.math.dot(self.pml.velocity, wishdir);
        let addspeed = self.math.scalar_subtract(wishspeed, currentspeed);
        if addspeed <= 0.0 {
            return;
        }
        let mut accelspeed = self.math.scalar_multiply(
            self.math.scalar_multiply(accel, self.pml.frametime),
            wishspeed,
        );
        if accelspeed > addspeed {
            accelspeed = addspeed;
        }
        for (i, &w) in wishdir.iter().enumerate() {
            self.pml.velocity[i] = self.math.scalar_store(self.math.scalar_add(
                self.pml.velocity[i],
                self.math.scalar_multiply(accelspeed, w),
            ));
        }
    }

    fn air_accelerate(&mut self, wishdir: Vec3, wishspeed: f64, accel: f64) {
        let wishspd = if wishspeed > 30.0 { 30.0 } else { wishspeed };
        let currentspeed = self.math.dot(self.pml.velocity, wishdir);
        let addspeed = self.math.scalar_subtract(wishspd, currentspeed);
        if addspeed <= 0.0 {
            return;
        }
        let mut accelspeed = self.math.scalar_multiply(
            self.math.scalar_multiply(accel, wishspeed),
            self.pml.frametime,
        );
        if accelspeed > addspeed {
            accelspeed = addspeed;
        }
        for (i, &w) in wishdir.iter().enumerate() {
            self.pml.velocity[i] = self.math.scalar_store(self.math.scalar_add(
                self.pml.velocity[i],
                self.math.scalar_multiply(accelspeed, w),
            ));
        }
    }

    fn add_currents(&mut self, wishvel: &mut Vec3) {
        if self.pm.state.pm_flags & 128 != 0 {
            if self.pm.cmd.buttons & (8 | 16) != 0 {
                let ladder_speed = if self.pm.waterlevel >= WaterLevelT::Waist as i32 {
                    self.pm_maxspeed
                } else {
                    200.0
                };
                if self.pm.cmd.buttons & 8 != 0 {
                    wishvel[2] = self.math.scalar_store(ladder_speed);
                } else {
                    wishvel[2] = self.math.scalar_store(-ladder_speed);
                }
            } else if self.pm.cmd.forwardmove != 0.0 {
                let ladder_speed = self.pm.cmd.forwardmove.clamp(-200.0, 200.0);
                if self.pm.cmd.forwardmove > 0.0 {
                    if self.pm.viewangles[0] < 15.0 {
                        wishvel[2] = self.math.scalar_store(ladder_speed);
                    } else {
                        wishvel[2] = self.math.scalar_store(-ladder_speed);
                    }
                } else {
                    if self.pm.groundentity.is_none() {
                        wishvel[0] = self.math.scalar_store(0.0);
                        wishvel[1] = self.math.scalar_store(0.0);
                    }
                    wishvel[2] = self.math.scalar_store(ladder_speed);
                }
            } else {
                wishvel[2] = self.math.scalar_store(0.0);
            }
            if self.pm.groundentity.is_none() {
                if self.pm.cmd.sidemove != 0.0 {
                    let mut ladder_speed = self.pm.cmd.sidemove.clamp(-150.0, 150.0);
                    if self.pm.waterlevel < WaterLevelT::Waist as i32 {
                        ladder_speed = self.math.scalar_multiply(ladder_speed, 0.5);
                    }
                    let mut flatforward = [self.pml.forward[0], self.pml.forward[1], 0.0];
                    self.math.normalize(&mut flatforward);
                    let spot = [
                        self.math.scalar_add(self.pml.origin[0], flatforward[0]),
                        self.math.scalar_add(self.pml.origin[1], flatforward[1]),
                        self.pml.origin[2],
                    ];
                    let trace = self.pm_trace(
                        self.pml.origin,
                        self.pm.mins,
                        self.pm.maxs,
                        spot,
                        CONTENTS_LADDER,
                    );
                    if trace.fraction != 1.0 && trace.contents & CONTENTS_LADDER != 0 {
                        let right = self.math.cross(trace.plane.normal, [0.0, 0.0, 1.0]);
                        wishvel[0] = self.math.scalar_store(0.0);
                        wishvel[1] = self.math.scalar_store(0.0);
                        wishvel[0] = self.math.scalar_add(
                            wishvel[0],
                            self.math.scalar_multiply(right[0], -ladder_speed),
                        );
                        wishvel[1] = self.math.scalar_add(
                            wishvel[1],
                            self.math.scalar_multiply(right[1], -ladder_speed),
                        );
                    }
                } else {
                    wishvel[0] = wishvel[0].clamp(-25.0, 25.0);
                    wishvel[1] = wishvel[1].clamp(-25.0, 25.0);
                }
            }
        }
        if self.pm.watertype & MASK_CURRENT != 0 {
            let mut v = [self.math.scalar_store(0.0); 3];
            if self.pm.watertype & CONTENTS_CURRENT_0 != 0 {
                v[0] = self.math.scalar_add(v[0], 1.0);
            }
            if self.pm.watertype & CONTENTS_CURRENT_90 != 0 {
                v[1] = self.math.scalar_add(v[1], 1.0);
            }
            if self.pm.watertype & CONTENTS_CURRENT_180 != 0 {
                v[0] = self.math.scalar_subtract(v[0], 1.0);
            }
            if self.pm.watertype & CONTENTS_CURRENT_270 != 0 {
                v[1] = self.math.scalar_subtract(v[1], 1.0);
            }
            if self.pm.watertype & CONTENTS_CURRENT_UP != 0 {
                v[2] = self.math.scalar_add(v[2], 1.0);
            }
            if self.pm.watertype & CONTENTS_CURRENT_DOWN != 0 {
                v[2] = self.math.scalar_subtract(v[2], 1.0);
            }
            let mut s = self.pm_waterspeed;
            if self.pm.waterlevel == WaterLevelT::Feet as i32 && self.pm.groundentity.is_some() {
                s = self.math.scalar_divide(s, 2.0);
            }
            for i in 0..3 {
                wishvel[i] = self
                    .math
                    .scalar_add(wishvel[i], self.math.scalar_multiply(v[i], s));
            }
        }
        if self.pm.groundentity.is_some() {
            let mut v = [self.math.scalar_store(0.0); 3];
            if self.pml.ground_contents & CONTENTS_CURRENT_0 != 0 {
                v[0] = self.math.scalar_add(v[0], 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_90 != 0 {
                v[1] = self.math.scalar_add(v[1], 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_180 != 0 {
                v[0] = self.math.scalar_subtract(v[0], 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_270 != 0 {
                v[1] = self.math.scalar_subtract(v[1], 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_UP != 0 {
                v[2] = self.math.scalar_add(v[2], 1.0);
            }
            if self.pml.ground_contents & CONTENTS_CURRENT_DOWN != 0 {
                v[2] = self.math.scalar_subtract(v[2], 1.0);
            }
            for i in 0..3 {
                wishvel[i] = self
                    .math
                    .scalar_add(wishvel[i], self.math.scalar_multiply(v[i], 100.0));
            }
        }
    }

    fn water_move(&mut self) {
        let fmove = self.equipment_speed(self.pm.cmd.forwardmove);
        let smove = self.equipment_speed(self.pm.cmd.sidemove);
        let mut wishvel = [
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[0], fmove),
                self.math.scalar_multiply(self.pml.right[0], smove),
            ),
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[1], fmove),
                self.math.scalar_multiply(self.pml.right[1], smove),
            ),
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[2], fmove),
                self.math.scalar_multiply(self.pml.right[2], smove),
            ),
        ];
        if self.pm.cmd.forwardmove == 0.0
            && self.pm.cmd.sidemove == 0.0
            && self.pm.cmd.buttons & (8 | 16) == 0
        {
            if self.pm.groundentity.is_none() {
                wishvel[2] = self
                    .math
                    .scalar_store(self.math.scalar_subtract(wishvel[2], 60.0));
            }
        } else if self.pm.cmd.buttons & 16 != 0 {
            wishvel[2] = self.math.scalar_store(self.math.scalar_subtract(
                wishvel[2],
                self.equipment_speed(self.math.scalar_multiply(self.pm_waterspeed, 0.5)),
            ));
        } else if self.pm.cmd.buttons & 8 != 0 {
            wishvel[2] = self.math.scalar_store(self.math.scalar_add(
                wishvel[2],
                self.equipment_speed(self.math.scalar_multiply(self.pm_waterspeed, 0.5)),
            ));
        }
        self.add_currents(&mut wishvel);
        let mut wishdir = wishvel;
        let mut wishspeed = self.math.normalize(&mut wishdir);
        if wishspeed > self.pm_maxspeed {
            let _ = self.math.scale(
                wishvel,
                self.math.scalar_divide(self.pm_maxspeed, wishspeed),
            );
            wishspeed = self.pm_maxspeed;
        }
        wishspeed = self.math.scalar_multiply(wishspeed, 0.5);
        if self.pm.state.pm_flags & 1 != 0 && wishspeed > self.pm_duckspeed {
            let _ = self.math.scale(
                wishvel,
                self.math.scalar_divide(self.pm_duckspeed, wishspeed),
            );
            wishspeed = self.pm_duckspeed;
        }
        self.accelerate(wishdir, wishspeed, self.pm_wateraccelerate);
        self.step_slide_move();
    }

    fn air_move(&mut self) {
        let fmove = self.equipment_speed(self.pm.cmd.forwardmove);
        let smove = self.equipment_speed(self.pm.cmd.sidemove);
        let mut wishvel = [
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[0], fmove),
                self.math.scalar_multiply(self.pml.right[0], smove),
            ),
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[1], fmove),
                self.math.scalar_multiply(self.pml.right[1], smove),
            ),
            0.0,
        ];
        self.add_currents(&mut wishvel);
        let mut wishdir = wishvel;
        let mut wishspeed = self.math.normalize(&mut wishdir);
        let maxspeed = if self.pm.state.pm_flags & 1 != 0 {
            self.pm_duckspeed
        } else {
            self.pm_maxspeed
        };
        if wishspeed > maxspeed {
            wishvel = self
                .math
                .scale(wishvel, self.math.scalar_divide(maxspeed, wishspeed));
            wishspeed = maxspeed;
        }
        if self.pm.state.pm_flags & 128 != 0 {
            self.accelerate(wishdir, wishspeed, self.pm_accelerate);
            if wishvel[2] == 0.0 {
                if self.pml.velocity[2] > 0.0 {
                    self.pml.velocity[2] = self.math.scalar_store(
                        (self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime)
                            .max(0.0),
                    );
                } else {
                    self.pml.velocity[2] = self.math.scalar_store(
                        (self.pml.velocity[2] + self.pm.state.gravity * self.pml.frametime)
                            .min(0.0),
                    );
                }
            }
            self.step_slide_move();
        } else if self.pm.groundentity.is_some() {
            self.pml.velocity[2] = self.math.scalar_store(0.0);
            self.accelerate(wishdir, wishspeed, self.pm_accelerate);
            if self.pm.state.gravity > 0.0 {
                self.pml.velocity[2] = self.math.scalar_store(0.0);
            } else {
                self.pml.velocity[2] = self.math.scalar_store(
                    self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime,
                );
            }
            if self.pml.velocity[0] == 0.0 && self.pml.velocity[1] == 0.0 {
                return;
            }
            self.step_slide_move();
        } else {
            if self.config.airaccel != 0.0 {
                self.air_accelerate(wishdir, wishspeed, self.config.airaccel);
            } else {
                self.accelerate(wishdir, wishspeed, 1.0);
            }
            if self.pm.state.pm_type != KexPmTypeT::Grapple {
                self.pml.velocity[2] = self.math.scalar_store(
                    self.pml.velocity[2] - self.pm.state.gravity * self.pml.frametime,
                );
            }
            self.step_slide_move();
        }
    }

    fn categorize_position(&mut self) {
        let point = [
            self.pml.origin[0],
            self.pml.origin[1],
            self.pml.origin[2] - 0.25,
        ];
        if self.pml.velocity[2] > 180.0 || self.pm.state.pm_type == KexPmTypeT::Grapple {
            self.pm.state.pm_flags &= !4;
            self.pm.groundentity = None;
        } else {
            let trace = self.pm_trace_auto(self.pml.origin, self.pm.mins, self.pm.maxs, point);
            self.pml.ground_surface = trace.surface.clone();
            self.pml.ground_contents = trace.contents;
            let mut slanted_ground = trace.fraction < 1.0 && trace.plane.normal[2] < 0.7;
            if slanted_ground {
                let slant = self.pm_trace_auto(
                    self.pml.origin,
                    self.pm.mins,
                    self.pm.maxs,
                    vec3_add(self.pml.origin, trace.plane.normal),
                );
                if slant.fraction < 1.0 && !slant.start_solid {
                    slanted_ground = false;
                }
            }
            if trace.fraction == 1.0 || (slanted_ground && !trace.start_solid) {
                self.pm.groundentity = None;
                self.pm.state.pm_flags &= !4;
            } else {
                self.pm.groundentity = trace.ent.clone();
                if self.pm.state.pm_flags & 8 != 0 {
                    self.pm.state.pm_flags &= !(8 | 16 | 32 | 1024);
                    self.pm.state.pm_time = 0;
                }
                if self.pm.state.pm_flags & 4 == 0 {
                    if !self.config.n64_physics
                        && self.pml.velocity[2] >= 100.0
                        && trace.plane.normal[2] >= 0.9
                        && self.pm.state.pm_flags & 1 == 0
                    {
                        self.pm.state.pm_flags |= 1024;
                        self.pm.state.pm_time = 64;
                    }
                    let clipped =
                        self.math
                            .slide_clip_velocity(self.pml.velocity, trace.plane.normal, 1.01);
                    self.pm.impact_delta = self
                        .math
                        .scalar_subtract(self.pml.start_velocity[2], clipped[2]);
                    self.pm.state.pm_flags |= 4;
                    if self.config.n64_physics || self.pm.state.pm_flags & 1 != 0 {
                        self.pm.state.pm_flags |= 16;
                        self.pm.state.pm_time = 128;
                    }
                }
            }
            self.pm.touch.record(trace);
        }
        let water = self.get_water_level_at(self.pml.origin);
        self.pm.waterlevel = water.0;
        self.pm.watertype = water.1;
    }

    fn get_water_level_at(&self, position: Vec3) -> (i32, i32) {
        let mut level = 0i32;
        let mut contents = 0i32;
        let sample2 = (self.pm.state.viewheight - self.pm.mins[2]).trunc() as i32;
        let sample1 = sample2 / 2;
        let mut point = [
            position[0],
            position[1],
            position[2] + self.pm.mins[2] + 1.0,
        ];
        let mut water = (self.pm.pointcontents)(point);
        if water & crate::q2_masks::MASK_WATER != 0 {
            contents = water;
            level = 1;
            point = [
                point[0],
                point[1],
                position[2] + self.pm.mins[2] + sample1 as f64,
            ];
            water = (self.pm.pointcontents)(point);
            if water & crate::q2_masks::MASK_WATER != 0 {
                level = 2;
                point = [
                    point[0],
                    point[1],
                    position[2] + self.pm.mins[2] + sample2 as f64,
                ];
                water = (self.pm.pointcontents)(point);
                if water & crate::q2_masks::MASK_WATER != 0 {
                    level = 3;
                }
            }
        }
        (level, contents)
    }

    fn fly_move(&mut self, doclip: bool) {
        self.pm.state.viewheight = if doclip { 0.0 } else { 22.0 };
        let speed = self.math.length(self.pml.velocity);
        if speed < 1.0 {
            self.pml.velocity = [self.math.scalar_store(0.0); 3];
        } else {
            let friction = self.math.scalar_multiply(self.pm_friction, 1.5);
            let control = if speed < self.pm_stopspeed {
                self.pm_stopspeed
            } else {
                speed
            };
            let drop = self.math.scalar_multiply(
                self.math.scalar_multiply(control, friction),
                self.pml.frametime,
            );
            let mut newspeed = self.math.scalar_subtract(speed, drop);
            if newspeed < 0.0 {
                newspeed = 0.0;
            }
            newspeed = self.math.scalar_divide(newspeed, speed);
            self.pml.velocity = self.math.scale(self.pml.velocity, newspeed);
        }
        let fmove = self.equipment_speed(self.pm.cmd.forwardmove);
        let smove = self.equipment_speed(self.pm.cmd.sidemove);
        let mut wishvel = [
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[0], fmove),
                self.math.scalar_multiply(self.pml.right[0], smove),
            ),
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[1], fmove),
                self.math.scalar_multiply(self.pml.right[1], smove),
            ),
            self.math.scalar_add(
                self.math.scalar_multiply(self.pml.forward[2], fmove),
                self.math.scalar_multiply(self.pml.right[2], smove),
            ),
        ];
        if self.pm.cmd.buttons & 8 != 0 {
            wishvel[2] = self.math.scalar_store(self.math.scalar_add(
                wishvel[2],
                self.equipment_speed(self.math.scalar_multiply(self.pm_waterspeed, 0.5)),
            ));
        }
        if self.pm.cmd.buttons & 16 != 0 {
            wishvel[2] = self.math.scalar_store(self.math.scalar_subtract(
                wishvel[2],
                self.equipment_speed(self.math.scalar_multiply(self.pm_waterspeed, 0.5)),
            ));
        }
        let mut wishdir = wishvel;
        let mut wishspeed = self.math.normalize(&mut wishdir);
        if wishspeed > self.pm_maxspeed {
            let _ = self.math.scale(
                wishvel,
                self.math.scalar_divide(self.pm_maxspeed, wishspeed),
            );
            wishspeed = self.pm_maxspeed;
        }
        wishspeed = self.math.scalar_multiply(wishspeed, 2.0);
        let currentspeed = self.math.dot(self.pml.velocity, wishdir);
        let addspeed = self.math.scalar_subtract(wishspeed, currentspeed);
        if addspeed > 0.0 {
            let mut accelspeed = self.math.scalar_multiply(
                self.math
                    .scalar_multiply(self.pm_accelerate, self.pml.frametime),
                wishspeed,
            );
            if accelspeed > addspeed {
                accelspeed = addspeed;
            }
            for (i, &w) in wishdir.iter().enumerate() {
                self.pml.velocity[i] = self.math.scalar_store(self.math.scalar_add(
                    self.pml.velocity[i],
                    self.math.scalar_multiply(accelspeed, w),
                ));
            }
        }
        if doclip {
            self.step_slide_move();
        } else {
            for i in 0..3 {
                self.pml.origin[i] = self.math.scalar_store(
                    self.math.scalar_add(
                        self.pml.origin[i],
                        self.math
                            .scalar_multiply(self.pml.velocity[i], self.pml.frametime),
                    ),
                );
            }
        }
    }

    fn good_position(&mut self) -> bool {
        if self.pm.state.pm_type == KexPmTypeT::Noclip {
            return true;
        }
        !self
            .pm_trace_auto(
                self.pm.state.origin,
                self.pm.mins,
                self.pm.maxs,
                self.pm.state.origin,
            )
            .all_solid
    }

    fn snap_position(&mut self) {
        self.pm.state.velocity = self.pml.velocity;
        self.pm.state.origin = self.pml.origin;
        if self.good_position() {
            return;
        }
        let spectator = self.pm.state.pm_type == KexPmTypeT::Spectator;
        let auto_mask = if self.pm.state.pm_type == KexPmTypeT::Dead
            || self.pm.state.pm_type == KexPmTypeT::Gib
        {
            MASK_DEADSOLID
        } else {
            let mut mask = MASK_PLAYERSOLID;
            if self.pm.state.pm_flags & PMF_IGNORE_PLAYER_COLLISION != 0 {
                mask &= !CONTENTS_PLAYER;
            }
            mask
        };
        let player_for_trace = self.pm.player.clone();
        let (result, fixed) = crate::q2_rerelease::fix_stuck_object_generic(
            self.pm.state.origin,
            self.pm.mins,
            self.pm.maxs,
            &self.math,
            &mut |a: Vec3, b: Vec3, c: Vec3, d: Vec3| {
                if spectator {
                    (self.pm.clip)(a, b, c, d, MASK_SOLID)
                } else {
                    (self.pm.trace)(a, b, c, d, player_for_trace.clone(), auto_mask)
                }
            },
        );
        if result == StuckResultT::NoGoodPosition {
            self.pm.state.origin = self.pml.previous_origin;
            return;
        }
        self.pm.state.origin = fixed;
    }

    fn initial_snap_position(&mut self) {
        let offset = [0.0, -1.0, 1.0];
        let base = self.pm.state.origin;
        for &z in offset.iter() {
            self.pm.state.origin[2] = self.math.scalar_store(self.math.scalar_add(base[2], z));
            for &y in offset.iter() {
                self.pm.state.origin[1] = self.math.scalar_store(self.math.scalar_add(base[1], y));
                for &x in offset.iter() {
                    self.pm.state.origin[0] =
                        self.math.scalar_store(self.math.scalar_add(base[0], x));
                    if self.good_position() {
                        self.pml.origin = self.pm.state.origin;
                        self.pml.previous_origin = self.pm.state.origin;
                        return;
                    }
                }
            }
        }
        self.pm.state.origin = base;
    }

    fn step_slide_move(&mut self) {
        let start_o = self.pml.origin;
        let start_v = self.pml.velocity;
        self.step_slide_move_inner();
        let down_o = self.pml.origin;
        let down_v = self.pml.velocity;
        let mut up = start_o;
        up[2] = self.math.scalar_store(self.math.scalar_add(up[2], 18.0));
        let trace = self.pm_trace_auto(start_o, self.pm.mins, self.pm.maxs, up);
        if trace.all_solid {
            return;
        }
        let step_size = trace.end_pos[2] - start_o[2];
        self.pml.origin = trace.end_pos;
        self.pml.velocity = start_v;
        self.step_slide_move_inner();
        let mut down = self.pml.origin;
        down[2] = self.math.scalar_store(down[2] - step_size);
        let original_down = down;
        if start_o[2] < down[2] {
            down[2] = self.math.scalar_store(start_o[2] - 1.0);
        }
        let trace = self.pm_trace_auto(self.pml.origin, self.pm.mins, self.pm.maxs, down);
        if !trace.all_solid {
            let real =
                self.pm_trace_auto(self.pml.origin, self.pm.mins, self.pm.maxs, original_down);
            self.pml.origin = real.end_pos;
            if self.pml.velocity[2] > 0.0 {
                self.pm.step_clip = true;
            }
        }
        let down_dist = (down_o[0] - start_o[0]).powi(2) + (down_o[1] - start_o[1]).powi(2);
        let up_dist =
            (self.pml.origin[0] - start_o[0]).powi(2) + (self.pml.origin[1] - start_o[1]).powi(2);
        if down_dist > up_dist || trace.plane.normal[2] < 0.7 {
            self.pml.origin = down_o;
            self.pml.velocity = down_v;
        } else {
            self.pml.velocity[2] = down_v[2];
        }
        if self.pm.state.pm_flags & 4 != 0
            && self.pm.state.pm_flags & 128 == 0
            && (self.pm.waterlevel < WaterLevelT::Waist as i32
                || (self.pm.cmd.buttons & 8 == 0 && self.pml.velocity[2] <= 0.0))
        {
            let down_stairs = [
                self.pml.origin[0],
                self.pml.origin[1],
                self.pml.origin[2] - 18.0,
            ];
            let trace =
                self.pm_trace_auto(self.pml.origin, self.pm.mins, self.pm.maxs, down_stairs);
            if trace.fraction < 1.0 {
                self.pml.origin = trace.end_pos;
            }
        }
    }

    fn step_slide_move_inner(&mut self) {
        let spectator = self.pm.state.pm_type == KexPmTypeT::Spectator;
        let auto_mask = if self.pm.state.pm_type == KexPmTypeT::Dead
            || self.pm.state.pm_type == KexPmTypeT::Gib
        {
            MASK_DEADSOLID
        } else {
            let mut mask = MASK_PLAYERSOLID;
            if self.pm.state.pm_flags & PMF_IGNORE_PLAYER_COLLISION != 0 {
                mask &= !CONTENTS_PLAYER;
            }
            mask
        };
        let player_for_trace = self.pm.player.clone();
        let (origin, velocity) = crate::q2_rerelease::step_slide_move_generic(
            self.pml.origin,
            self.pml.velocity,
            self.pml.frametime,
            self.pm.mins,
            self.pm.maxs,
            &self.math,
            &mut self.pm.touch,
            self.pm.state.pm_time != 0,
            &mut |a: Vec3, b: Vec3, c: Vec3, d: Vec3| {
                if spectator {
                    (self.pm.clip)(a, b, c, d, MASK_SOLID)
                } else {
                    (self.pm.trace)(a, b, c, d, player_for_trace.clone(), auto_mask)
                }
            },
            &mut self.context,
        );
        self.pml.origin = origin;
        self.pml.velocity = velocity;
    }

    fn screen_effects(&mut self) {
        let vieworg = [
            self.math
                .scalar_add(self.pml.origin[0], self.pm.viewoffset[0]),
            self.math
                .scalar_add(self.pml.origin[1], self.pm.viewoffset[1]),
            self.math.scalar_add(
                self.math
                    .scalar_add(self.pml.origin[2], self.pm.viewoffset[2]),
                0.0,
            ),
        ];
        let vieworg = [
            vieworg[0],
            vieworg[1],
            self.math.scalar_add(vieworg[2], self.pm.state.viewheight),
        ];
        let contents = (self.pm.pointcontents)(vieworg);
        if contents & (8 | 16 | 32) != 0 {
            self.pm.rdflags |= 1;
        } else {
            self.pm.rdflags &= !1;
        }
        if contents & (1 | 8) != 0 {
            self.math
                .add_blend(1.0, 0.3, 0.0, 0.6, &mut self.pm.screen_blend);
        } else if contents & 16 != 0 {
            self.math
                .add_blend(0.0, 0.1, 0.05, 0.6, &mut self.pm.screen_blend);
        } else if contents & 32 != 0 {
            self.math
                .add_blend(0.5, 0.3, 0.2, 0.4, &mut self.pm.screen_blend);
        }
    }

    fn check_jump(&mut self) {
        if self.pm.state.pm_flags & 16 != 0 {
            return;
        }
        if self.pm.cmd.buttons & 8 == 0 {
            self.pm.state.pm_flags &= !2;
            return;
        }
        if self.pm.state.pm_flags & 2 != 0 {
            return;
        }
        if self.pm.state.pm_type == KexPmTypeT::Dead {
            return;
        }
        if self.pm.waterlevel >= WaterLevelT::Waist as i32 {
            self.pm.groundentity = None;
            return;
        }
        if self.pm.groundentity.is_none() {
            return;
        }
        self.pm.state.pm_flags |= 2;
        self.pm.jump_sound = true;
        self.pm.groundentity = None;
        self.pm.state.pm_flags &= !4;
        self.pml.velocity[2] = self.math.scalar_store(self.pml.velocity[2] + 270.0);
        if self.pml.velocity[2] < 270.0 {
            self.pml.velocity[2] = self.math.scalar_store(270.0);
        }
    }
}

fn vec3_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
