// SPDX-License-Identifier: GPL-2.0-or-later
//! Pure-data presets for `MoveProfile`, `BallisticProfile`, and `PusherProfile`.
//!
//! Every classic and rerelease ruleset (`netquake`, `quakeworld`, `q2_classic`,
//! `q2_n64`, `q2_rerelease`, `q3_arena`) is simply a constructor returning
//! data values on the same capability structs.

use crate::contracts::{
    vec3, AirAccelMode, BallisticProfile, BallisticStopRule, CharacterTraceShape, ContentMask,
    CrouchGate, EdgeFrictionProbe, GroundKickoffRule, InputScaleMode, LadderMode, LandLockoutRule,
    MoveProfile, StepSlideMode, TraceShape, Vec3, WadingRule, WaistProbeMode, WaterAccelMode,
    WaterJumpSpec, WishAngleProjection,
};

impl MoveProfile {
    /// NetQuake (`WinQuake/sv_user.c`, `WinQuake/sv_phys.c`).
    pub fn netquake() -> Self {
        Self {
            standing_mins: vec3(-16.0, -16.0, -24.0),
            standing_maxs: vec3(16.0, 16.0, 32.0),
            standing_view_height: 22.0,
            crouched_mins: vec3(-16.0, -16.0, -24.0),
            crouched_maxs: vec3(16.0, 16.0, 32.0),
            crouched_view_height: 22.0,
            crouch_gate: CrouchGate::Disabled,
            crouch_speed_scale: 1.0,
            trace_shape: CharacterTraceShape::PreExpandedHull,
            trace_mask: ContentMask::MASK_PLAYERSOLID,

            gravity: 800.0,
            max_speed: 320.0,
            stop_speed: 100.0,
            ground_friction: 4.0,
            ground_friction_max_water_level: 1,
            water_friction: 4.0,
            water_friction_min_level: 2,
            water_friction_scales_by_level: false,
            friction_stop_snap: 0.0,
            friction_ignores_z_on_ground: true,
            ground_accelerate: 10.0,
            air_accel: AirAccelMode::CappedWish {
                accel: 10.0,
                wish_cap: 30.0,
            },
            water_accelerate: 10.0,
            water_speed_scale: 0.7,
            water_accel_mode: WaterAccelMode::ScalarNewSpeed,
            water_sink_speed: 60.0,
            water_step_up: false,

            jump_velocity: 270.0,
            jump_adds_to_z: true,
            jump_clamp_min_to_jump_vel: false,
            water_jump_button_speeds: Some([100.0, 80.0, 50.0]),

            wish_projection: WishAngleProjection::PitchDivided {
                divisor: 3.0,
                negate_pitch: true,
            },
            ground_wish_on_slope: false,
            preserve_slope_speed: false,
            input_scale_mode: InputScaleMode::DirectClamp,
            edge_friction: 2.0,
            edge_friction_probe: EdgeFrictionProbe::PointRay {
                forward_dist: 16.0,
                down_dist: 34.0,
            },

            ground_probe_dist: 1.0,
            ground_kickoff: GroundKickoffRule::VelZAbove(180.0),
            min_walk_normal_z: 0.7,
            waist_probe_mode: WaistProbeMode::BoundsMidpoint,
            wading_rule: WadingRule::SwimAtWaist,

            step_height: 18.0,
            overbounce: 1.0,
            symmetric_overclip: false,
            clip_stop_epsilon: 0.1,
            gravity_midpoint_split: false,
            three_plane_crease_slide: false,
            step_slide_mode: StepSlideMode::WalkWithWallFriction,
            air_step_slide: false,
            stair_snap_down: None,
            correct_all_solid_26: false,
            nudge_eighth_grid: false,
            quantize_position: None,
            snap_velocity_int: false,

            land_lockout: LandLockoutRule::None,
            trick_jump_ms: 0,
            crash_land_enabled: false,
            water_jump: WaterJumpSpec {
                forward_dist: 24.0,
                solid_z_offset: 8.0,
                clear_z_offset: 32.0,
                forward_speed: 50.0,
                use_3d_forward: false,
                up_speed: 225.0,
                duration_ms: 2000,
                min_entry_vz: None,
                cancel_on_falling: false,
                skip_gravity_during_waterjump: true,
                require_forward_or_jump: false,
            },
            ladder_mode: LadderMode::Disabled,
        }
    }

    /// QuakeWorld (`QW/client/pmove.c`, `QW/server/sv_phys.c`: `sv_friction = 4.0`).
    pub fn quakeworld() -> Self {
        Self {
            standing_mins: vec3(-16.0, -16.0, -24.0),
            standing_maxs: vec3(16.0, 16.0, 32.0),
            standing_view_height: 22.0,
            crouched_mins: vec3(-16.0, -16.0, -24.0),
            crouched_maxs: vec3(16.0, 16.0, 32.0),
            crouched_view_height: 22.0,
            crouch_gate: CrouchGate::Disabled,
            crouch_speed_scale: 1.0,
            trace_shape: CharacterTraceShape::PreExpandedHull,
            trace_mask: ContentMask::MASK_PLAYERSOLID,

            gravity: 800.0,
            max_speed: 320.0,
            stop_speed: 100.0,
            ground_friction: 4.0,
            ground_friction_max_water_level: 1,
            water_friction: 1.0,
            water_friction_min_level: 2,
            water_friction_scales_by_level: true,
            friction_stop_snap: 1.0,
            friction_ignores_z_on_ground: false,
            ground_accelerate: 10.0,
            air_accel: AirAccelMode::CappedWish {
                accel: 10.0,
                wish_cap: 30.0,
            },
            water_accelerate: 10.0,
            water_speed_scale: 0.7,
            water_accel_mode: WaterAccelMode::DotProduct,
            water_sink_speed: 60.0,
            water_step_up: true,

            jump_velocity: 270.0,
            jump_adds_to_z: true,
            jump_clamp_min_to_jump_vel: false,
            water_jump_button_speeds: Some([100.0, 80.0, 50.0]),

            wish_projection: WishAngleProjection::FlatNormalized,
            ground_wish_on_slope: false,
            preserve_slope_speed: false,
            input_scale_mode: InputScaleMode::DirectClamp,
            edge_friction: 2.0,
            edge_friction_probe: EdgeFrictionProbe::FullHull {
                forward_dist: 16.0,
                down_dist: 34.0,
            },

            ground_probe_dist: 1.0,
            ground_kickoff: GroundKickoffRule::VelZAbove(180.0),
            min_walk_normal_z: 0.7,
            waist_probe_mode: WaistProbeMode::BoundsMidpoint,
            wading_rule: WadingRule::SwimAtWaist,

            step_height: 18.0,
            overbounce: 1.0,
            symmetric_overclip: false,
            clip_stop_epsilon: 0.1,
            gravity_midpoint_split: false,
            three_plane_crease_slide: false,
            step_slide_mode: StepSlideMode::CompareHorizontalDist,
            air_step_slide: false,
            stair_snap_down: None,
            correct_all_solid_26: false,
            nudge_eighth_grid: true,
            quantize_position: None,
            snap_velocity_int: false,

            land_lockout: LandLockoutRule::None,
            trick_jump_ms: 0,
            crash_land_enabled: false,
            water_jump: WaterJumpSpec {
                forward_dist: 24.0,
                solid_z_offset: 8.0,
                clear_z_offset: 32.0,
                forward_speed: 50.0,
                use_3d_forward: false,
                up_speed: 310.0,
                duration_ms: 2000,
                min_entry_vz: Some(-180.0),
                cancel_on_falling: true,
                skip_gravity_during_waterjump: false,
                require_forward_or_jump: false,
            },
            ladder_mode: LadderMode::Disabled,
        }
    }

    /// Classic Quake II (`quake-2/qcommon/pmove.c`).
    pub fn q2_classic() -> Self {
        Self {
            standing_mins: vec3(-16.0, -16.0, -24.0),
            standing_maxs: vec3(16.0, 16.0, 32.0),
            standing_view_height: 22.0,
            crouched_mins: vec3(-16.0, -16.0, -24.0),
            crouched_maxs: vec3(16.0, 16.0, 4.0),
            crouched_view_height: -2.0,
            crouch_gate: CrouchGate::GroundOnly,
            crouch_speed_scale: 100.0 / 300.0,
            trace_shape: CharacterTraceShape::Aabb,
            trace_mask: ContentMask::MASK_PLAYERSOLID,

            gravity: 800.0,
            max_speed: 300.0,
            stop_speed: 100.0,
            ground_friction: 6.0,
            ground_friction_max_water_level: 3,
            water_friction: 1.0,
            water_friction_min_level: 1,
            water_friction_scales_by_level: true,
            friction_stop_snap: 1.0,
            friction_ignores_z_on_ground: false,
            ground_accelerate: 10.0,
            air_accel: AirAccelMode::DynamicAirAccel {
                sv_airaccelerate: 0.0,
                fallback_accel: 1.0,
                wish_cap: 30.0,
                use_ground_accel_when_nonzero: true,
            },
            water_accelerate: 10.0,
            water_speed_scale: 0.5,
            water_accel_mode: WaterAccelMode::DotProduct,
            water_sink_speed: 60.0,
            water_step_up: false,

            jump_velocity: 270.0,
            jump_adds_to_z: true,
            jump_clamp_min_to_jump_vel: true,
            water_jump_button_speeds: Some([100.0, 80.0, 50.0]),

            wish_projection: WishAngleProjection::PitchDivided {
                divisor: 3.0,
                negate_pitch: false,
            },
            ground_wish_on_slope: false,
            preserve_slope_speed: false,
            input_scale_mode: InputScaleMode::DirectClamp,
            edge_friction: 1.0,
            edge_friction_probe: EdgeFrictionProbe::None,

            ground_probe_dist: 0.25,
            ground_kickoff: GroundKickoffRule::VelZAbove(180.0),
            min_walk_normal_z: 0.7,
            waist_probe_mode: WaistProbeMode::HalfToEye,
            wading_rule: WadingRule::SwimAtWaist,

            step_height: 18.0,
            overbounce: 1.01,
            symmetric_overclip: false,
            clip_stop_epsilon: 0.1,
            gravity_midpoint_split: false,
            three_plane_crease_slide: false,
            step_slide_mode: StepSlideMode::CompareHorizontalDist,
            air_step_slide: true,
            stair_snap_down: None,
            correct_all_solid_26: false,
            nudge_eighth_grid: false,
            quantize_position: Some(0.125),
            snap_velocity_int: false,

            land_lockout: LandLockoutRule::ThresholdMs {
                low_vz: -200.0,
                low_ms: 144,
                high_vz: -400.0,
                high_ms: 200,
                require_crouch: false,
                blocks_jump: true,
            },
            trick_jump_ms: 0,
            crash_land_enabled: false,
            water_jump: WaterJumpSpec {
                forward_dist: 30.0,
                solid_z_offset: 4.0,
                clear_z_offset: 20.0,
                forward_speed: 50.0,
                use_3d_forward: false,
                up_speed: 350.0,
                duration_ms: 2040,
                min_entry_vz: None,
                cancel_on_falling: true,
                skip_gravity_during_waterjump: false,
                require_forward_or_jump: false,
            },
            ladder_mode: LadderMode::ClassicAddCurrents {
                probe_dist: 1.0,
                climb_speed: 200.0,
                lateral_clamp: 25.0,
                pitch_threshold_deg: 15.0,
            },
        }
    }

    /// Quake II 64 (`pm_config.n64_physics` in `rerelease/p_move.cpp`).
    pub fn q2_n64() -> Self {
        let mut p = Self::q2_rerelease();
        p.crouch_gate = CrouchGate::Disabled;
        p.trick_jump_ms = 0;
        p.land_lockout = LandLockoutRule::AlwaysMs {
            ms: 128,
            require_crouch: false,
            blocks_jump: true,
        };
        p
    }

    /// Quake II KEX Rerelease (`quake2-rerelease-dll/rerelease/p_move.cpp`).
    pub fn q2_rerelease() -> Self {
        let mut p = Self::q2_classic();
        p.crouch_gate = CrouchGate::GroundOrDryAir;
        p.air_accel = AirAccelMode::DynamicAirAccel {
            sv_airaccelerate: 0.0,
            fallback_accel: 1.0,
            wish_cap: 30.0,
            use_ground_accel_when_nonzero: false,
        };
        p.water_jump_button_speeds = None;
        p.stair_snap_down = Some(18.0);
        p.quantize_position = None;
        p.land_lockout = LandLockoutRule::AlwaysMs {
            ms: 128,
            require_crouch: true,
            blocks_jump: true,
        };
        p.trick_jump_ms = 64;
        p.water_jump = WaterJumpSpec {
            forward_dist: 30.0,
            solid_z_offset: 4.0,
            clear_z_offset: 20.0,
            forward_speed: 50.0,
            use_3d_forward: false,
            up_speed: 350.0,
            duration_ms: 2048,
            min_entry_vz: None,
            cancel_on_falling: true,
            skip_gravity_during_waterjump: false,
            require_forward_or_jump: true,
        };
        p.ladder_mode = LadderMode::KexRerelease {
            probe_dist: 1.0,
            climb_speed: 200.0,
            underwater_climb_speed: 300.0,
            side_speed_clamp: 150.0,
            ladder_mod: 0.5,
            pitch_threshold_deg: 15.0,
        };
        p
    }

    /// Quake III Arena (`quake-iii-arena/code/game/{bg_pmove.c, bg_slidemove.c}`).
    pub fn q3_arena() -> Self {
        Self {
            standing_mins: vec3(-15.0, -15.0, -24.0),
            standing_maxs: vec3(15.0, 15.0, 32.0),
            standing_view_height: 26.0,
            crouched_mins: vec3(-15.0, -15.0, -24.0),
            crouched_maxs: vec3(15.0, 15.0, 16.0),
            crouched_view_height: 12.0,
            crouch_gate: CrouchGate::Unrestricted,
            crouch_speed_scale: 0.25,
            trace_shape: CharacterTraceShape::Aabb,
            trace_mask: ContentMask::MASK_PLAYERSOLID,

            gravity: 800.0,
            max_speed: 320.0,
            stop_speed: 100.0,
            ground_friction: 6.0,
            ground_friction_max_water_level: 1,
            water_friction: 1.0,
            water_friction_min_level: 1,
            water_friction_scales_by_level: true,
            friction_stop_snap: 1.0,
            friction_ignores_z_on_ground: true,
            ground_accelerate: 10.0,
            air_accel: AirAccelMode::Uncapped { accel: 1.0 },
            water_accelerate: 4.0,
            water_speed_scale: 0.5,
            water_accel_mode: WaterAccelMode::DotProduct,
            water_sink_speed: 60.0,
            water_step_up: false,

            jump_velocity: 270.0,
            jump_adds_to_z: false,
            jump_clamp_min_to_jump_vel: false,
            water_jump_button_speeds: None,

            wish_projection: WishAngleProjection::FlatNormalized,
            ground_wish_on_slope: true,
            preserve_slope_speed: true,
            input_scale_mode: InputScaleMode::CmdScale3D,
            edge_friction: 1.0,
            edge_friction_probe: EdgeFrictionProbe::None,

            ground_probe_dist: 0.25,
            ground_kickoff: GroundKickoffRule::DotNormalAbove {
                min_vz: 0.0,
                min_dot: 10.0,
            },
            min_walk_normal_z: 0.7,
            waist_probe_mode: WaistProbeMode::HalfToEye,
            wading_rule: WadingRule::GroundWadeAtWaist,

            step_height: 18.0,
            overbounce: 1.001,
            symmetric_overclip: true,
            clip_stop_epsilon: 0.0,
            gravity_midpoint_split: true,
            three_plane_crease_slide: true,
            step_slide_mode: StepSlideMode::StepUpAndClip,
            air_step_slide: true,
            stair_snap_down: None,
            correct_all_solid_26: true,
            nudge_eighth_grid: false,
            quantize_position: None,
            snap_velocity_int: true,

            land_lockout: LandLockoutRule::ThresholdMs {
                low_vz: -200.0,
                low_ms: 250,
                high_vz: -200.0,
                high_ms: 250,
                require_crouch: false,
                blocks_jump: false,
            },
            trick_jump_ms: 0,
            crash_land_enabled: true,
            water_jump: WaterJumpSpec {
                forward_dist: 30.0,
                solid_z_offset: 4.0,
                clear_z_offset: 20.0,
                forward_speed: 200.0,
                use_3d_forward: true,
                up_speed: 350.0,
                duration_ms: 2000,
                min_entry_vz: None,
                cancel_on_falling: true,
                skip_gravity_during_waterjump: false,
                require_forward_or_jump: false,
            },
            ladder_mode: LadderMode::Disabled,
        }
    }

    /// Convenience helper to configure `sv_airaccelerate` on a dynamic air-accel profile.
    pub fn with_sv_airaccelerate(mut self, sv_airaccelerate: f32) -> Self {
        if let AirAccelMode::DynamicAirAccel {
            sv_airaccelerate: ref mut v,
            ..
        } = self.air_accel
        {
            *v = sv_airaccelerate;
        }
        self
    }

    /// Returns `(mins, maxs, view_height)` for the current posture.
    #[inline]
    pub fn posture_dimensions(&self, crouched: bool) -> (Vec3, Vec3, f32) {
        if crouched && self.crouch_gate != CrouchGate::Disabled {
            (
                self.crouched_mins,
                self.crouched_maxs,
                self.crouched_view_height,
            )
        } else {
            (
                self.standing_mins,
                self.standing_maxs,
                self.standing_view_height,
            )
        }
    }

    /// Q2 Rerelease water crouch speed clamp (`p_move.cpp:828-832`):
    /// `true` on `q2_rerelease` (`CrouchGate::GroundOrDryAir`), clamping `wish_speed`
    /// to `duck_speed` (`100.0`) when `state.crouched` in `water_move`.
    #[inline]
    pub const fn crouch_clamps_water_speed(&self) -> bool {
        matches!(self.crouch_gate, CrouchGate::GroundOrDryAir)
    }

    /// Q2 Rerelease / N64 airborne-only water sink (`p_move.cpp:805`):
    /// `true` on `q2_rerelease` and `q2_n64`, applying `-60` water sink only when `!state.on_ground`.
    #[inline]
    pub const fn water_sink_only_airborne(&self) -> bool {
        matches!(self.ladder_mode, LadderMode::KexRerelease { .. })
    }

    /// Q2 Rerelease ramp trick-jump window (`p_move.cpp:1023-1047, 1701`):
    /// `true` on `q2_rerelease` (`64 ms` `PMF_TIME_TRICK`), `false` on `q2_classic` and `q2_n64`.
    #[inline]
    pub const fn ramp_trick_jump(&self) -> bool {
        self.trick_jump_ms > 0
    }

    /// Q2 Rerelease crouched-only land lockout (`p_move.cpp:1039-1044`):
    /// `true` on `q2_rerelease` (`require_crouch: true`), `false` on `q2_n64` (`require_crouch: false`).
    #[inline]
    pub const fn land_lockout_only_crouched(&self) -> bool {
        matches!(
            self.land_lockout,
            LandLockoutRule::AlwaysMs {
                require_crouch: true,
                ..
            }
        )
    }
}

impl BallisticProfile {
    /// Q1/Q2 `MOVETYPE_BOUNCE` grenade (`backoff = 1.5`, stops at `n.z > 0.7 && vz < 60`).
    pub fn grenade_bounce_1_5() -> Self {
        Self {
            gravity: 800.0,
            gravity_scale: 1.0,
            backoff: 1.5,
            post_reflect_scale: 1.0,
            stop_epsilon: 0.1,
            surface_clearance: 0.0,
            stop_rule: BallisticStopRule::FloorNormalAndVelZ {
                min_normal_z: 0.7,
                max_vel_z: 60.0,
            },
            max_bounces: None,
            max_velocity: 2000.0,
            trace_shape: TraceShape::Point,
            trace_mask: ContentMask::MASK_SHOT,
            missile_expansion: None,
            ignore_noimpact_sky: true,
        }
    }

    /// Q3 `EF_BOUNCE_HALF` grenade (`0.65` reflection scale, stops at `n.z > 0.2 && speed < 40`, `0.05` clearance).
    pub fn grenade_bounce_half() -> Self {
        Self {
            gravity: 800.0,
            gravity_scale: 1.0,
            backoff: 2.0,
            post_reflect_scale: 0.65,
            stop_epsilon: 0.0,
            surface_clearance: 0.05,
            stop_rule: BallisticStopRule::FloorNormalAndSpeed {
                min_normal_z: 0.2,
                max_speed: 40.0,
            },
            max_bounces: None,
            max_velocity: 2000.0,
            trace_shape: TraceShape::Point,
            trace_mask: ContentMask::MASK_SHOT,
            missile_expansion: None,
            ignore_noimpact_sky: true,
        }
    }

    /// Unlimited wallbounce projectile (`backoff = 2.0`, zero gravity, never comes to rest).
    pub fn wallbounce() -> Self {
        Self {
            gravity: 0.0,
            gravity_scale: 1.0,
            backoff: 2.0,
            post_reflect_scale: 1.0,
            stop_epsilon: 0.0,
            surface_clearance: 0.05,
            stop_rule: BallisticStopRule::Never,
            max_bounces: None,
            max_velocity: 2000.0,
            trace_shape: TraceShape::Point,
            trace_mask: ContentMask::MASK_SHOT,
            missile_expansion: None,
            ignore_noimpact_sky: true,
        }
    }

    /// Straight flying missile (rocket / bolt / nail) that stops immediately on impact.
    pub fn missile() -> Self {
        Self {
            gravity: 0.0,
            gravity_scale: 1.0,
            backoff: 1.0,
            post_reflect_scale: 1.0,
            stop_epsilon: 0.0,
            surface_clearance: 0.0,
            stop_rule: BallisticStopRule::StopOnImpact,
            max_bounces: Some(0),
            max_velocity: 2000.0,
            trace_shape: TraceShape::Point,
            trace_mask: ContentMask::MASK_SHOT,
            missile_expansion: Some(15.0),
            ignore_noimpact_sky: true,
        }
    }

    /// Gravity-affected tossed entity (`MOVETYPE_TOSS`) that stops on any floor (`n.z > 0.7`).
    pub fn toss() -> Self {
        Self {
            gravity: 800.0,
            gravity_scale: 1.0,
            backoff: 1.0,
            post_reflect_scale: 1.0,
            stop_epsilon: 0.1,
            surface_clearance: 0.0,
            stop_rule: BallisticStopRule::FloorNormalAlways { min_normal_z: 0.7 },
            max_bounces: None,
            max_velocity: 2000.0,
            trace_shape: TraceShape::Point,
            trace_mask: ContentMask::MASK_SOLID,
            missile_expansion: None,
            ignore_noimpact_sky: false,
        }
    }
}
