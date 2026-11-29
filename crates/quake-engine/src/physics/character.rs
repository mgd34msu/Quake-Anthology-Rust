// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric character locomotion kernel (`step_character`).
//!
//! Driven purely by `&MoveProfile` capability data with zero game-family enums
//! or branches, so NetQuake, QuakeWorld, Q2 Classic, Q2 N64, Q2 Rerelease,
//! Q3 Arena, and arbitrary custom profiles execute simultaneously in the same
//! `UnifiedWorld` and tick.

use quake_core::math::{
    add3, angle_vectors, cross3, dot3, length3, normalize3_or_zero, scale3, sub3,
};

use crate::contracts::{
    vec3, AirAccelMode, CharacterTraceShape, ContentMask, CrouchGate, EdgeFrictionProbe, EntityId,
    GroundKickoffRule, InputScaleMode, LadderMode, LandLockoutRule, MoveProfile, SpatialQuery,
    StepSlideMode, SurfaceFlags, TraceOutcome, TraceProfile, TraceShape, Vec3, WadingRule,
    WaistProbeMode, WaterAccelMode, WishAngleProjection,
};

const MAX_CLIP_PLANES: usize = 5;
const NUM_BUMPS: usize = 4;

/// Mutable per-actor locomotion state stepped by [`step_character`].
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterState {
    pub entity: EntityId,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub view_angles: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub view_height: f32,
    pub on_ground: bool,
    pub ground_plane_present: bool,
    pub ground_entity: Option<EntityId>,
    pub ground_normal: Vec3,
    pub ground_surface_flags: SurfaceFlags,
    pub ground_contents: ContentMask,
    pub crouched: bool,
    pub on_ladder: bool,
    pub water_level: u8,
    pub water_type: ContentMask,
    pub jump_held: bool,
    pub land_timer_ms: u32,
    pub trick_timer_ms: u32,
    pub waterjump_timer_ms: u32,
    pub waterjump_dir: Vec3,
    pub teleport_timer_ms: u32,
    pub knockback_timer_ms: u32,
    pub dead: bool,
    pub noclip: bool,
}

impl CharacterState {
    pub fn new(entity: EntityId, origin: Vec3, profile: &MoveProfile) -> Self {
        let (mins, maxs, view_height) = profile.posture_dimensions(false);
        Self {
            entity,
            origin,
            velocity: vec3(0.0, 0.0, 0.0),
            view_angles: vec3(0.0, 0.0, 0.0),
            mins,
            maxs,
            view_height,
            on_ground: false,
            ground_plane_present: false,
            ground_entity: None,
            ground_normal: vec3(0.0, 0.0, 1.0),
            ground_surface_flags: SurfaceFlags::NONE,
            ground_contents: ContentMask::EMPTY,
            crouched: false,
            on_ladder: false,
            water_level: 0,
            water_type: ContentMask::EMPTY,
            jump_held: false,
            land_timer_ms: 0,
            trick_timer_ms: 0,
            waterjump_timer_ms: 0,
            waterjump_dir: vec3(0.0, 0.0, 0.0),
            teleport_timer_ms: 0,
            knockback_timer_ms: 0,
            dead: false,
            noclip: false,
        }
    }
}

/// Per-tick command input for [`step_character`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CharacterInput {
    pub forward_move: f32,
    pub right_move: f32,
    pub up_move: f32,
    pub view_angles: Vec3,
    pub jump: bool,
    pub crouch: bool,
    pub msec: u32,
}

/// Landing impact classification matching `PM_CrashLand` (`bg_pmove.c:924-1001`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrashLandEvent {
    #[default]
    None,
    Footstep,
    FootstepMetal,
    FallShort,
    FallMedium,
    FallFar,
}

/// Observable events produced during a single [`step_character`] tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterStepResult {
    pub jumped: bool,
    pub landed: bool,
    pub entered_waterjump: bool,
    pub stepped_height: f32,
    pub crash_land: CrashLandEvent,
    pub crash_land_delta: f32,
    pub touched_entities: Vec<EntityId>,
}

#[derive(Clone, Copy)]
struct StepCtx {
    want_jump: bool,
    want_crouch: bool,
    dt: f32,
}

/// Advances a character by `input.msec` milliseconds strictly according to `profile`.
pub fn step_character(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    input: &CharacterInput,
    profile: &MoveProfile,
) -> CharacterStepResult {
    let mut result = CharacterStepResult::default();
    let msec = input.msec.clamp(1, 200);
    let dt = msec as f32 * 0.001;

    let prev_origin = state.origin;
    let prev_velocity = state.velocity;
    let was_on_ground = state.on_ground;

    state.view_angles = input.view_angles;

    // Sync posture bounds in case caller changed profile or state.
    let (pmins, pmaxs, pvh) = profile.posture_dimensions(state.crouched);
    state.mins = pmins;
    state.maxs = pmaxs;
    state.view_height = pvh;

    if state.noclip {
        step_noclip(state, input, profile, dt);
        return result;
    }

    if profile.nudge_eighth_grid {
        nudge_eighth_grid(world, state, profile);
    }

    let want_jump = !state.dead && (input.jump || input.up_move >= 10.0);
    let want_crouch = !state.dead && (input.crouch || input.up_move < 0.0);

    // 1. Initial categorization (water level + ground plane/entity)
    categorize_position(world, state, profile, &mut result.touched_entities);

    // 2. Posture / crouch check (re-categorize if posture dimensions changed)
    if check_duck(world, state, profile, want_crouch) {
        categorize_position(world, state, profile, &mut result.touched_entities);
    }

    // 3. Special movement: ladders + waterjump
    check_special_movement(world, state, input, profile, want_jump, &mut result);

    // 4. Drop timers
    state.land_timer_ms = state.land_timer_ms.saturating_sub(msec);
    state.trick_timer_ms = state.trick_timer_ms.saturating_sub(msec);
    state.waterjump_timer_ms = state.waterjump_timer_ms.saturating_sub(msec);
    state.teleport_timer_ms = state.teleport_timer_ms.saturating_sub(msec);
    state.knockback_timer_ms = state.knockback_timer_ms.saturating_sub(msec);

    // 5. Execute active locomotion branch
    if state.teleport_timer_ms > 0 {
        // Teleport freeze holds position.
    } else if state.waterjump_timer_ms > 0 {
        step_waterjump(world, state, profile, dt, &mut result.touched_entities);
    } else {
        let mut is_swimming = is_swimming_mode(state, profile);

        // Jump check (may detach from ground or swim upward)
        if check_jump(state, profile, want_jump) {
            result.jumped = true;
            is_swimming = is_swimming_mode(state, profile);
        }

        let step_ctx = StepCtx {
            want_jump,
            want_crouch,
            dt,
        };
        if is_swimming {
            water_move(
                world,
                state,
                input,
                profile,
                step_ctx,
                &mut result.touched_entities,
            );
        } else {
            // Apply friction (ground, water wading, or ladder)
            apply_friction(world, state, profile, dt);
            ground_or_air_move(world, state, input, profile, step_ctx, &mut result);
        }
    }

    // 6. Final categorization after move
    let was_grounded_for_landing = was_on_ground && !result.jumped;
    categorize_position(world, state, profile, &mut result.touched_entities);

    // 7. Landing hooks: CrashLand, PMF_TIME_LAND, PMF_TIME_TRICK
    if !was_grounded_for_landing && state.on_ground {
        result.landed = true;
        if profile.crash_land_enabled {
            let (ev, delta) = compute_crash_land(state, prev_origin, prev_velocity, profile);
            result.crash_land = ev;
            result.crash_land_delta = delta;
        }
        apply_land_lockout(state, prev_velocity.z, profile);
        let trick_vz = state.velocity.z.max(prev_velocity.z);
        if profile.ramp_trick_jump()
            && trick_vz >= 100.0
            && state.ground_normal.z >= 0.9
            && !state.crouched
        {
            state.trick_timer_ms = profile.trick_jump_ms;
        }
    }

    // 8. Post-categorize trick-jump buffer (Q2 Rerelease `PMF_TIME_TRICK`)
    if state.trick_timer_ms > 0 && check_jump(state, profile, want_jump) {
        result.jumped = true;
    }

    // 9. Network quantization (`0.125` PM_SnapPosition or integer velocity snap)
    if let Some(grid) = profile.quantize_position {
        snap_position(world, state, profile, prev_origin, grid);
    }
    if profile.snap_velocity_int {
        state.velocity = vec3(
            state.velocity.x.round(),
            state.velocity.y.round(),
            state.velocity.z.round(),
        );
    }

    result
}

// ---------------------------------------------------------------------------
// Trace helpers
// ---------------------------------------------------------------------------

fn make_trace_profile(
    state: &CharacterState,
    profile: &MoveProfile,
    mins: Vec3,
    maxs: Vec3,
    mask: ContentMask,
) -> TraceProfile {
    let shape = match profile.trace_shape {
        CharacterTraceShape::Aabb => TraceShape::Aabb { mins, maxs },
        CharacterTraceShape::Capsule => TraceShape::Capsule { mins, maxs },
        CharacterTraceShape::PreExpandedHull => TraceShape::PreExpandedHull {
            hull_index: None,
            mins,
            maxs,
        },
    };
    TraceProfile {
        shape,
        mask,
        pass_entity: Some(state.entity),
        pass_owner: None,
        ignore_non_bsp: false,
        missile_expansion: None,
        source_area: None,
    }
}

fn trace_actor(
    world: &dyn SpatialQuery,
    state: &CharacterState,
    profile: &MoveProfile,
    start: Vec3,
    end: Vec3,
) -> TraceOutcome {
    let tp = make_trace_profile(state, profile, state.mins, state.maxs, profile.trace_mask);
    world.trace(start, end, &tp)
}

fn trace_actor_with_mask(
    world: &dyn SpatialQuery,
    state: &CharacterState,
    profile: &MoveProfile,
    start: Vec3,
    end: Vec3,
    mask: ContentMask,
) -> TraceOutcome {
    let tp = make_trace_profile(state, profile, state.mins, state.maxs, mask);
    world.trace(start, end, &tp)
}

fn record_touch(touches: &mut Vec<EntityId>, tr: &TraceOutcome) {
    if let Some(ent) = tr.entity {
        if !ent.is_world() && !touches.contains(&ent) {
            touches.push(ent);
        }
    }
}

// ---------------------------------------------------------------------------
// Noclip, Nudge, CorrectAllSolid, Categorize, Crouch
// ---------------------------------------------------------------------------

fn step_noclip(state: &mut CharacterState, input: &CharacterInput, profile: &MoveProfile, dt: f32) {
    let axes = angle_vectors(state.view_angles);
    let mut wish = add3(
        scale3(axes.forward, input.forward_move),
        scale3(axes.right, input.right_move),
    );
    wish.z += input.up_move;
    let len = length3(wish);
    if len > profile.max_speed {
        wish = scale3(wish, profile.max_speed / len);
    }
    state.velocity = wish;
    state.origin = add3(state.origin, scale3(wish, dt));
}

fn nudge_eighth_grid(world: &dyn SpatialQuery, state: &mut CharacterState, profile: &MoveProfile) {
    let test = trace_actor(world, state, profile, state.origin, state.origin);
    if !test.all_solid && !test.start_solid {
        return;
    }
    let base = state.origin;
    let offsets = [0.0f32, -0.125, 0.125];
    for dz in offsets {
        for dx in offsets {
            for dy in offsets {
                let candidate = vec3(base.x + dx, base.y + dy, base.z + dz);
                let tr = trace_actor(world, state, profile, candidate, candidate);
                if !tr.all_solid && !tr.start_solid {
                    state.origin = candidate;
                    return;
                }
            }
        }
    }
}

fn correct_all_solid_26(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
) -> Option<TraceOutcome> {
    let base = state.origin;
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let pt = vec3(base.x + dx as f32, base.y + dy as f32, base.z + dz as f32);
                let tr = trace_actor(world, state, profile, pt, pt);
                if !tr.all_solid {
                    state.origin = pt;
                    let down = vec3(pt.x, pt.y, pt.z - profile.ground_probe_dist);
                    return Some(trace_actor(world, state, profile, pt, down));
                }
            }
        }
    }
    state.on_ground = false;
    state.ground_plane_present = false;
    state.ground_entity = None;
    None
}

fn set_water_level(world: &dyn SpatialQuery, state: &mut CharacterState, profile: &MoveProfile) {
    state.water_level = 0;
    state.water_type = ContentMask::EMPTY;

    let feet = vec3(
        state.origin.x,
        state.origin.y,
        state.origin.z + state.mins.z + 1.0,
    );
    let cont = world.point_contents(feet, Some(state.entity));
    if !cont.intersects(ContentMask::MASK_WATER) {
        return;
    }

    state.water_type = cont;
    state.water_level = 1;

    let waist_z = match profile.waist_probe_mode {
        WaistProbeMode::BoundsMidpoint => state.origin.z + 0.5 * (state.mins.z + state.maxs.z),
        WaistProbeMode::HalfToEye => state.origin.z + 0.5 * (state.mins.z + state.view_height),
    };
    let waist = vec3(state.origin.x, state.origin.y, waist_z);
    let cont2 = world.point_contents(waist, Some(state.entity));
    if cont2.intersects(ContentMask::MASK_WATER) {
        state.water_level = 2;
        state.water_type |= cont2;

        let eye = vec3(
            state.origin.x,
            state.origin.y,
            state.origin.z + state.view_height,
        );
        let cont3 = world.point_contents(eye, Some(state.entity));
        if cont3.intersects(ContentMask::MASK_WATER) {
            state.water_level = 3;
            state.water_type |= cont3;
        }
    }
}

fn categorize_position(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    touches: &mut Vec<EntityId>,
) {
    set_water_level(world, state, profile);

    let down_point = vec3(
        state.origin.x,
        state.origin.y,
        state.origin.z - profile.ground_probe_dist,
    );

    if let GroundKickoffRule::VelZAbove(max_vz) = profile.ground_kickoff {
        if state.velocity.z > max_vz {
            state.on_ground = false;
            state.ground_plane_present = false;
            state.ground_entity = None;
            return;
        }
    }

    let mut tr = trace_actor(world, state, profile, state.origin, down_point);
    if tr.all_solid && profile.correct_all_solid_26 {
        if let Some(fixed) = correct_all_solid_26(world, state, profile) {
            tr = fixed;
        } else {
            return;
        }
    }

    state.ground_normal = tr.plane_normal;
    state.ground_surface_flags = tr.surface_flags;
    state.ground_contents = tr.contents;

    if tr.fraction >= 1.0 && !tr.start_solid {
        state.on_ground = false;
        state.ground_plane_present = false;
        state.ground_entity = None;
        return;
    }

    if let GroundKickoffRule::DotNormalAbove { min_vz, min_dot } = profile.ground_kickoff {
        if state.velocity.z > min_vz && dot3(state.velocity, tr.plane_normal) > min_dot {
            state.on_ground = false;
            state.ground_plane_present = false;
            state.ground_entity = None;
            return;
        }
    }

    if tr.plane_normal.z < profile.min_walk_normal_z && !tr.start_solid {
        state.on_ground = false;
        state.ground_plane_present = true;
        state.ground_entity = None;
        return;
    }

    state.on_ground = true;
    state.ground_plane_present = true;
    state.ground_entity = tr.entity.or(Some(EntityId::WORLD));
    record_touch(touches, &tr);

    if state.waterjump_timer_ms > 0 {
        state.waterjump_timer_ms = 0;
        state.land_timer_ms = 0;
        state.teleport_timer_ms = 0;
        state.trick_timer_ms = 0;
    }
}

fn is_above_water(world: &dyn SpatialQuery, state: &CharacterState, profile: &MoveProfile) -> bool {
    let below = vec3(state.origin.x, state.origin.y, state.origin.z - 8.0);
    let solid = trace_actor_with_mask(
        world,
        state,
        profile,
        state.origin,
        below,
        ContentMask::MASK_SOLID,
    );
    if solid.fraction < 1.0 {
        return false;
    }
    let water = trace_actor_with_mask(
        world,
        state,
        profile,
        state.origin,
        below,
        ContentMask::MASK_WATER,
    );
    water.fraction < 1.0
}

fn check_duck(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    want_crouch: bool,
) -> bool {
    let prev = state.crouched;
    match profile.crouch_gate {
        CrouchGate::Disabled => {
            state.crouched = false;
        }
        CrouchGate::GroundOnly => {
            if state.dead || (want_crouch && state.on_ground) {
                state.crouched = true;
            } else if state.crouched {
                let stand_tp = make_trace_profile(
                    state,
                    profile,
                    profile.standing_mins,
                    profile.standing_maxs,
                    profile.trace_mask,
                );
                let tr = world.trace(state.origin, state.origin, &stand_tp);
                if !tr.all_solid {
                    state.crouched = false;
                }
            }
        }
        CrouchGate::GroundOrDryAir => {
            if state.dead {
                state.crouched = true;
            } else if want_crouch
                && !state.on_ladder
                && (state.on_ground
                    || (state.water_level <= 1 && !is_above_water(world, state, profile)))
            {
                if !state.crouched {
                    let crouch_tp = make_trace_profile(
                        state,
                        profile,
                        profile.crouched_mins,
                        profile.crouched_maxs,
                        profile.trace_mask,
                    );
                    if !world
                        .trace(state.origin, state.origin, &crouch_tp)
                        .all_solid
                    {
                        state.crouched = true;
                    }
                }
            } else if state.crouched {
                let stand_tp = make_trace_profile(
                    state,
                    profile,
                    profile.standing_mins,
                    profile.standing_maxs,
                    profile.trace_mask,
                );
                if !world.trace(state.origin, state.origin, &stand_tp).all_solid {
                    state.crouched = false;
                }
            }
        }
        CrouchGate::Unrestricted => {
            if state.dead || want_crouch {
                state.crouched = true;
            } else if state.crouched {
                let stand_tp = make_trace_profile(
                    state,
                    profile,
                    profile.standing_mins,
                    profile.standing_maxs,
                    profile.trace_mask,
                );
                if !world.trace(state.origin, state.origin, &stand_tp).all_solid {
                    state.crouched = false;
                }
            }
        }
    }

    let (mins, maxs, vh) = profile.posture_dimensions(state.crouched);
    state.mins = mins;
    state.maxs = maxs;
    state.view_height = vh;
    state.crouched != prev
}

// ---------------------------------------------------------------------------
// Ladders & Waterjump
// ---------------------------------------------------------------------------

fn check_special_movement(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    input: &CharacterInput,
    profile: &MoveProfile,
    want_jump: bool,
    result: &mut CharacterStepResult,
) {
    if state.land_timer_ms > 0
        || state.trick_timer_ms > 0
        || state.waterjump_timer_ms > 0
        || state.teleport_timer_ms > 0
    {
        return;
    }

    state.on_ladder = false;

    let axes = angle_vectors(state.view_angles);
    let flat_forward = normalize3_or_zero(vec3(axes.forward.x, axes.forward.y, 0.0));

    // Ladder detection
    match profile.ladder_mode {
        LadderMode::Disabled => {}
        LadderMode::ClassicAddCurrents { probe_dist, .. } => {
            let spot = add3(state.origin, scale3(flat_forward, probe_dist));
            let tr = trace_actor_with_mask(
                world,
                state,
                profile,
                state.origin,
                spot,
                profile.trace_mask | ContentMask::LADDER,
            );
            if tr.fraction < 1.0 && tr.contents.contains(ContentMask::LADDER) {
                state.on_ladder = true;
            }
        }
        LadderMode::KexRerelease { probe_dist, .. } => {
            if state.water_level < 2 {
                let spot = add3(state.origin, scale3(flat_forward, probe_dist));
                let tr = trace_actor_with_mask(
                    world,
                    state,
                    profile,
                    state.origin,
                    spot,
                    ContentMask::LADDER,
                );
                if tr.fraction < 1.0 && tr.contents.contains(ContentMask::LADDER) {
                    state.on_ladder = true;
                }
            }
        }
    }

    // Waterjump detection
    let wj = profile.water_jump;
    if state.water_level != 2 || state.water_type.contains(ContentMask::NO_WATERJUMP) {
        return;
    }
    if let Some(min_vz) = wj.min_entry_vz {
        if state.velocity.z < min_vz {
            return;
        }
    }
    if wj.require_forward_or_jump && !want_jump && input.forward_move <= 0.0 {
        return;
    }

    let ahead = add3(state.origin, scale3(flat_forward, wj.forward_dist));
    let solid_probe = vec3(ahead.x, ahead.y, ahead.z + wj.solid_z_offset);
    let solid_cont = world.point_contents(solid_probe, Some(state.entity));
    if !solid_cont.contains(ContentMask::SOLID) {
        return;
    }

    let clear_probe = vec3(ahead.x, ahead.y, ahead.z + wj.clear_z_offset);
    let clear_cont = world.point_contents(clear_probe, Some(state.entity));
    if !clear_cont.is_empty() {
        return;
    }

    let dir = if wj.use_3d_forward {
        axes.forward
    } else {
        flat_forward
    };
    state.velocity = vec3(
        dir.x * wj.forward_speed,
        dir.y * wj.forward_speed,
        wj.up_speed,
    );
    state.waterjump_dir = state.velocity;
    state.waterjump_timer_ms = wj.duration_ms;
    state.on_ground = false;
    state.ground_plane_present = false;
    state.ground_entity = None;
    state.jump_held = true;
    result.entered_waterjump = true;
}

fn step_waterjump(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    dt: f32,
    touches: &mut Vec<EntityId>,
) {
    let wj = profile.water_jump;
    if wj.skip_gravity_during_waterjump {
        if state.water_level == 0 {
            state.waterjump_timer_ms = 0;
        }
        state.velocity.x = state.waterjump_dir.x;
        state.velocity.y = state.waterjump_dir.y;
        let _ = slide_move_core(world, state, profile, dt, false, true, touches);
    } else {
        if profile.gravity_midpoint_split {
            let _ = step_slide_q3(world, state, profile, dt, true, touches);
            state.velocity.z -= profile.gravity * dt;
        } else {
            state.velocity.z -= profile.gravity * dt;
            step_slide_compare_xy(world, state, profile, dt, true, touches);
        }
        if wj.cancel_on_falling && state.velocity.z < 0.0 {
            state.waterjump_timer_ms = 0;
        }
    }
}

// ---------------------------------------------------------------------------
// Swimming vs Wading, Jumping, Friction, Acceleration
// ---------------------------------------------------------------------------

fn is_swimming_mode(state: &CharacterState, profile: &MoveProfile) -> bool {
    match profile.wading_rule {
        WadingRule::SwimAtWaist => state.water_level >= 2,
        WadingRule::GroundWadeAtWaist => {
            state.water_level > 2 || (!state.on_ground && state.water_level >= 2)
        }
    }
}

fn check_jump(state: &mut CharacterState, profile: &MoveProfile, want_jump: bool) -> bool {
    if state.land_timer_ms > 0 && profile.land_lockout.blocks_jump() {
        return false;
    }
    if !want_jump {
        state.jump_held = false;
        return false;
    }
    if state.jump_held || state.dead {
        return false;
    }

    if state.water_level >= 2 && profile.wading_rule == WadingRule::SwimAtWaist {
        state.on_ground = false;
        state.ground_entity = None;
        if let Some([water_v, slime_v, lava_v]) = profile.water_jump_button_speeds {
            if state.velocity.z > -300.0 {
                if state.water_type.contains(ContentMask::WATER) {
                    state.velocity.z = water_v;
                } else if state.water_type.contains(ContentMask::SLIME) {
                    state.velocity.z = slime_v;
                } else {
                    state.velocity.z = lava_v;
                }
            }
        }
        return false;
    }

    if !state.on_ground {
        return false;
    }

    state.jump_held = true;
    state.on_ground = false;
    state.ground_plane_present = false;
    state.ground_entity = None;
    state.trick_timer_ms = 0;

    if profile.jump_adds_to_z {
        state.velocity.z += profile.jump_velocity;
        if profile.jump_clamp_min_to_jump_vel && state.velocity.z < profile.jump_velocity {
            state.velocity.z = profile.jump_velocity;
        }
    } else {
        state.velocity.z = profile.jump_velocity;
    }
    true
}

fn apply_friction(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    dt: f32,
) {
    let mut vec = state.velocity;
    if state.on_ground && profile.friction_ignores_z_on_ground {
        vec.z = 0.0;
    }
    let speed = length3(vec);
    if speed == 0.0 {
        return;
    }
    if profile.friction_stop_snap > 0.0 && speed < profile.friction_stop_snap {
        state.velocity.x = 0.0;
        state.velocity.y = 0.0;
        return;
    }

    let mut drop = 0.0f32;
    let slick = state.ground_surface_flags.contains(SurfaceFlags::SLICK);
    let can_ground_friction = (state.on_ground
        && !slick
        && state.knockback_timer_ms == 0
        && state.water_level <= profile.ground_friction_max_water_level)
        || state.on_ladder;

    if can_ground_friction {
        let mut fric = profile.ground_friction;
        if state.on_ground && !state.on_ladder {
            match profile.edge_friction_probe {
                EdgeFrictionProbe::None => {}
                EdgeFrictionProbe::PointRay {
                    forward_dist,
                    down_dist,
                } => {
                    let start = vec3(
                        state.origin.x + state.velocity.x / speed * forward_dist,
                        state.origin.y + state.velocity.y / speed * forward_dist,
                        state.origin.z + state.mins.z,
                    );
                    let stop = vec3(start.x, start.y, start.z - down_dist);
                    let tp = TraceProfile::point(profile.trace_mask)
                        .with_pass(Some(state.entity), None)
                        .with_ignore_non_bsp(true);
                    let edge_tr = world.trace(start, stop, &tp);
                    if !edge_tr.all_solid && !edge_tr.start_solid && edge_tr.fraction >= 1.0 {
                        fric *= profile.edge_friction;
                    }
                }
                EdgeFrictionProbe::FullHull {
                    forward_dist,
                    down_dist,
                } => {
                    let start = vec3(
                        state.origin.x + state.velocity.x / speed * forward_dist,
                        state.origin.y + state.velocity.y / speed * forward_dist,
                        state.origin.z + state.mins.z,
                    );
                    let stop = vec3(start.x, start.y, start.z - down_dist);
                    let edge_tr = trace_actor(world, state, profile, start, stop);
                    if !edge_tr.all_solid && !edge_tr.start_solid && edge_tr.fraction >= 1.0 {
                        fric *= profile.edge_friction;
                    }
                }
            }
        }
        let control = speed.max(profile.stop_speed);
        drop += control * fric * dt;
    }

    if state.water_level >= profile.water_friction_min_level && !state.on_ladder {
        let wl = if profile.water_friction_scales_by_level {
            state.water_level as f32
        } else {
            1.0
        };
        drop += speed * profile.water_friction * wl * dt;
    }

    let newspeed = (speed - drop).max(0.0);
    let scale = newspeed / speed;
    state.velocity.x *= scale;
    state.velocity.y *= scale;
    state.velocity.z *= scale;
}

fn accelerate_dot(velocity: &mut Vec3, wish_dir: Vec3, wish_speed: f32, accel: f32, dt: f32) {
    let current = dot3(*velocity, wish_dir);
    let add = wish_speed - current;
    if add <= 0.0 {
        return;
    }
    let accel_speed = (accel * wish_speed * dt).min(add);
    velocity.x += wish_dir.x * accel_speed;
    velocity.y += wish_dir.y * accel_speed;
    velocity.z += wish_dir.z * accel_speed;
}

fn air_accelerate_capped(
    velocity: &mut Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    wish_cap: f32,
    accel: f32,
    dt: f32,
) {
    let capped = wish_speed.min(wish_cap);
    let current = dot3(*velocity, wish_dir);
    let add = capped - current;
    if add <= 0.0 {
        return;
    }
    let accel_speed = (accel * wish_speed * dt).min(add);
    velocity.x += wish_dir.x * accel_speed;
    velocity.y += wish_dir.y * accel_speed;
    velocity.z += wish_dir.z * accel_speed;
}

fn cmd_scale_3d(input: &CharacterInput, max_speed: f32) -> f32 {
    let f = input.forward_move;
    let r = input.right_move;
    let u = input.up_move;
    let max_axis = f.abs().max(r.abs()).max(u.abs());
    if max_axis == 0.0 {
        return 0.0;
    }
    let total = (f * f + r * r + u * u).sqrt();
    max_speed * max_axis / (127.0 * total)
}

fn water_move(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    input: &CharacterInput,
    profile: &MoveProfile,
    ctx: StepCtx,
    touches: &mut Vec<EntityId>,
) {
    let StepCtx {
        want_jump,
        want_crouch,
        dt,
    } = ctx;
    let axes = angle_vectors(state.view_angles);
    let mut wish_vel = match profile.input_scale_mode {
        InputScaleMode::DirectClamp => {
            let mut w = add3(
                scale3(axes.forward, input.forward_move),
                scale3(axes.right, input.right_move),
            );
            if input.forward_move == 0.0
                && input.right_move == 0.0
                && input.up_move == 0.0
                && !want_jump
                && !want_crouch
            {
                if !profile.water_sink_only_airborne() || !state.on_ground {
                    w.z -= profile.water_sink_speed;
                }
            } else if input.up_move != 0.0 {
                w.z += input.up_move;
            } else if want_jump {
                w.z += 200.0;
            } else if want_crouch {
                w.z -= 200.0;
            }
            w
        }
        InputScaleMode::CmdScale3D => {
            let scale = cmd_scale_3d(input, profile.max_speed);
            if scale == 0.0 {
                vec3(0.0, 0.0, -profile.water_sink_speed)
            } else {
                let mut w = add3(
                    scale3(axes.forward, scale * input.forward_move),
                    scale3(axes.right, scale * input.right_move),
                );
                w.z += scale * input.up_move;
                w
            }
        }
    };

    add_currents(
        world,
        state,
        input,
        profile,
        want_jump,
        want_crouch,
        &mut wish_vel,
    );

    let mut wish_speed = length3(wish_vel);
    let wish_dir = if wish_speed > 0.0 {
        scale3(wish_vel, 1.0 / wish_speed)
    } else {
        vec3(0.0, 0.0, 0.0)
    };

    match profile.input_scale_mode {
        InputScaleMode::DirectClamp => {
            if wish_speed > profile.max_speed {
                wish_speed = profile.max_speed;
            }
            wish_speed *= profile.water_speed_scale;
            if profile.crouch_clamps_water_speed() && state.crouched {
                let duck_speed = profile.max_speed * profile.crouch_speed_scale;
                if wish_speed > duck_speed {
                    wish_speed = duck_speed;
                }
            }
        }
        InputScaleMode::CmdScale3D => {
            let max_swim = profile.max_speed * profile.water_speed_scale;
            if wish_speed > max_swim {
                wish_speed = max_swim;
            }
        }
    }

    match profile.water_accel_mode {
        WaterAccelMode::ScalarNewSpeed => {
            // Exact WinQuake/sv_user.c:277-305 scalar water friction + `addspeed = wishspeed - newspeed`.
            let speed = length3(state.velocity);
            let newspeed = if speed > 0.0 {
                let ns = (speed - dt * speed * profile.water_friction).max(0.0);
                let s = ns / speed;
                state.velocity = scale3(state.velocity, s);
                ns
            } else {
                0.0
            };
            if wish_speed > 0.0 {
                let add = wish_speed - newspeed;
                if add > 0.0 {
                    let accel = (profile.water_accelerate * wish_speed * dt).min(add);
                    state.velocity = add3(state.velocity, scale3(wish_dir, accel));
                }
            }
        }
        WaterAccelMode::DotProduct => {
            apply_friction(world, state, profile, dt);
            if wish_speed > 0.0 {
                accelerate_dot(
                    &mut state.velocity,
                    wish_dir,
                    wish_speed,
                    profile.water_accelerate,
                    dt,
                );
            }
        }
    }

    if profile.water_step_up {
        // QW `pmove.c:482-490`: try pressing down from `dest + STEPSIZE + 1`.
        let dest = add3(state.origin, scale3(state.velocity, dt));
        let start = vec3(dest.x, dest.y, dest.z + profile.step_height + 1.0);
        let tr = trace_actor(world, state, profile, start, dest);
        if !tr.start_solid && !tr.all_solid {
            state.origin = tr.endpos;
            return;
        }
    }

    if profile.preserve_slope_speed
        && state.ground_plane_present
        && dot3(state.velocity, state.ground_normal) < 0.0
    {
        let spd = length3(state.velocity);
        state.velocity = clip_velocity(state.velocity, state.ground_normal, profile);
        state.velocity = scale3(normalize3_or_zero(state.velocity), spd);
    }

    let _ = slide_move_core(world, state, profile, dt, false, false, touches);
}

fn add_currents(
    world: &dyn SpatialQuery,
    state: &CharacterState,
    input: &CharacterInput,
    profile: &MoveProfile,
    want_jump: bool,
    want_crouch: bool,
    wish_vel: &mut Vec3,
) {
    // 1. Ladders
    if state.on_ladder {
        match profile.ladder_mode {
            LadderMode::Disabled => {}
            LadderMode::ClassicAddCurrents {
                climb_speed,
                lateral_clamp,
                pitch_threshold_deg,
                ..
            } => {
                if state.velocity.z.abs() <= climb_speed {
                    if state.view_angles.x <= -pitch_threshold_deg && input.forward_move > 0.0 {
                        wish_vel.z = climb_speed;
                    } else if state.view_angles.x >= pitch_threshold_deg && input.forward_move > 0.0
                    {
                        wish_vel.z = -climb_speed;
                    } else if want_jump {
                        wish_vel.z = climb_speed;
                    } else if want_crouch {
                        wish_vel.z = -climb_speed;
                    } else {
                        wish_vel.z = 0.0;
                    }
                    wish_vel.x = wish_vel.x.clamp(-lateral_clamp, lateral_clamp);
                    wish_vel.y = wish_vel.y.clamp(-lateral_clamp, lateral_clamp);
                }
            }
            LadderMode::KexRerelease {
                probe_dist,
                climb_speed,
                underwater_climb_speed,
                side_speed_clamp,
                ladder_mod,
                pitch_threshold_deg,
            } => {
                if want_jump || want_crouch {
                    let spd = if state.water_level >= 2 {
                        underwater_climb_speed
                    } else {
                        climb_speed
                    };
                    wish_vel.z = if want_jump { spd } else { -spd };
                } else if input.forward_move != 0.0 {
                    let spd = input.forward_move.clamp(-climb_speed, climb_speed);
                    if input.forward_move > 0.0 {
                        wish_vel.z = if state.view_angles.x < pitch_threshold_deg {
                            spd
                        } else {
                            -spd
                        };
                    } else {
                        if !state.on_ground {
                            wish_vel.x = 0.0;
                            wish_vel.y = 0.0;
                        }
                        wish_vel.z = spd;
                    }
                } else {
                    wish_vel.z = 0.0;
                }

                if !state.on_ground {
                    if input.right_move != 0.0 {
                        let mut side = input.right_move.clamp(-side_speed_clamp, side_speed_clamp);
                        if state.water_level < 2 {
                            side *= ladder_mod;
                        }
                        let axes = angle_vectors(state.view_angles);
                        let flat_fwd =
                            normalize3_or_zero(vec3(axes.forward.x, axes.forward.y, 0.0));
                        let spot = add3(state.origin, scale3(flat_fwd, probe_dist));
                        let tr = trace_actor_with_mask(
                            world,
                            state,
                            profile,
                            state.origin,
                            spot,
                            ContentMask::LADDER,
                        );
                        if tr.fraction < 1.0 && tr.contents.contains(ContentMask::LADDER) {
                            let right = cross3(tr.plane_normal, vec3(0.0, 0.0, 1.0));
                            wish_vel.x = right.x * -side;
                            wish_vel.y = right.y * -side;
                        }
                    } else {
                        wish_vel.x = wish_vel.x.clamp(-25.0, 25.0);
                        wish_vel.y = wish_vel.y.clamp(-25.0, 25.0);
                    }
                }
            }
        }
    }

    // 2. Water currents
    if state.water_type.intersects(ContentMask::MASK_CURRENT) {
        let dir = current_vector(state.water_type);
        let speed = if state.water_level == 1 && state.on_ground {
            200.0
        } else {
            400.0
        };
        *wish_vel = add3(*wish_vel, scale3(dir, speed));
    }

    // 3. Ground conveyor belt currents
    if state.on_ground && state.ground_contents.intersects(ContentMask::MASK_CURRENT) {
        let dir = current_vector(state.ground_contents);
        *wish_vel = add3(*wish_vel, scale3(dir, 100.0));
    }
}

fn current_vector(mask: ContentMask) -> Vec3 {
    let mut v = vec3(0.0, 0.0, 0.0);
    if mask.contains(ContentMask::CURRENT_0) {
        v.x += 1.0;
    }
    if mask.contains(ContentMask::CURRENT_90) {
        v.y += 1.0;
    }
    if mask.contains(ContentMask::CURRENT_180) {
        v.x -= 1.0;
    }
    if mask.contains(ContentMask::CURRENT_270) {
        v.y -= 1.0;
    }
    if mask.contains(ContentMask::CURRENT_UP) {
        v.z += 1.0;
    }
    if mask.contains(ContentMask::CURRENT_DOWN) {
        v.z -= 1.0;
    }
    v
}

fn ground_or_air_move(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    input: &CharacterInput,
    profile: &MoveProfile,
    ctx: StepCtx,
    result: &mut CharacterStepResult,
) {
    let StepCtx {
        want_jump,
        want_crouch,
        dt,
    } = ctx;
    let (mut fwd, mut right) = match profile.wish_projection {
        WishAngleProjection::PitchDivided {
            divisor,
            negate_pitch,
        } => {
            let mut pitch = state.view_angles.x;
            if pitch > 180.0 {
                pitch -= 360.0;
            }
            if negate_pitch {
                pitch = -pitch;
            }
            let axes = angle_vectors(vec3(pitch / divisor, state.view_angles.y, 0.0));
            (axes.forward, axes.right)
        }
        WishAngleProjection::FlatNormalized => {
            let axes = angle_vectors(vec3(0.0, state.view_angles.y, 0.0));
            (
                normalize3_or_zero(vec3(axes.forward.x, axes.forward.y, 0.0)),
                normalize3_or_zero(vec3(axes.right.x, axes.right.y, 0.0)),
            )
        }
    };

    if state.on_ground && profile.ground_wish_on_slope {
        fwd.z = 0.0;
        right.z = 0.0;
        fwd = normalize3_or_zero(clip_velocity(fwd, state.ground_normal, profile));
        right = normalize3_or_zero(clip_velocity(right, state.ground_normal, profile));
    }

    let mut wish_vel = if state.on_ground && profile.ground_wish_on_slope {
        add3(
            scale3(fwd, input.forward_move),
            scale3(right, input.right_move),
        )
    } else {
        vec3(
            fwd.x * input.forward_move + right.x * input.right_move,
            fwd.y * input.forward_move + right.y * input.right_move,
            0.0,
        )
    };

    add_currents(
        world,
        state,
        input,
        profile,
        want_jump,
        want_crouch,
        &mut wish_vel,
    );

    let mut wish_speed = length3(wish_vel);
    let wish_dir = if wish_speed > 0.0 {
        scale3(wish_vel, 1.0 / wish_speed)
    } else {
        vec3(0.0, 0.0, 0.0)
    };

    match profile.input_scale_mode {
        InputScaleMode::DirectClamp => {
            let max_spd = if state.crouched {
                profile.max_speed * profile.crouch_speed_scale
            } else {
                profile.max_speed
            };
            if wish_speed > max_spd {
                wish_vel = scale3(wish_vel, max_spd / wish_speed);
                wish_speed = max_spd;
            }
        }
        InputScaleMode::CmdScale3D => {
            let scale = cmd_scale_3d(input, profile.max_speed);
            wish_speed *= scale;
            if state.on_ground {
                if state.crouched {
                    wish_speed = wish_speed.min(profile.max_speed * profile.crouch_speed_scale);
                }
                if state.water_level > 0 {
                    let water_scale =
                        1.0 - (1.0 - profile.water_speed_scale) * (state.water_level as f32 / 3.0);
                    wish_speed = wish_speed.min(profile.max_speed * water_scale);
                }
            }
        }
    }

    if state.on_ladder {
        accelerate_dot(
            &mut state.velocity,
            wish_dir,
            wish_speed,
            profile.ground_accelerate,
            dt,
        );
        if wish_vel.z == 0.0 {
            if state.velocity.z > 0.0 {
                state.velocity.z = (state.velocity.z - profile.gravity * dt).max(0.0);
            } else {
                state.velocity.z = (state.velocity.z + profile.gravity * dt).min(0.0);
            }
        }
        step_slide_compare_xy(
            world,
            state,
            profile,
            dt,
            false,
            &mut result.touched_entities,
        );
        return;
    }

    if state.on_ground {
        let slick_or_kb = state.ground_surface_flags.contains(SurfaceFlags::SLICK)
            || state.knockback_timer_ms > 0;
        // Authentic `WinQuake/sv_user.c:354-366` + `WinQuake/sv_phys.c:1089-1095`:
        // `WalkWithWallFriction` (`SV_WalkMove`) NEVER zeroes `velocity.z` on ground; instead it preserves
        // slope-parallel upward/downward `velocity.z` across ticks and applies `SV_AddGravity` before
        // `SV_WalkMove` so ramps climb at full run speed without repeated `cos^2(theta)` clipping loss!
        let nq_walk_slope = profile.step_slide_mode == StepSlideMode::WalkWithWallFriction;

        if !profile.preserve_slope_speed && !nq_walk_slope {
            state.velocity.z = 0.0;
        }
        let accel = if slick_or_kb {
            match profile.air_accel {
                AirAccelMode::Uncapped { accel } => accel,
                AirAccelMode::CappedWish { accel, .. } => accel,
                AirAccelMode::DynamicAirAccel { fallback_accel, .. } => fallback_accel,
            }
        } else {
            profile.ground_accelerate
        };
        accelerate_dot(&mut state.velocity, wish_dir, wish_speed, accel, dt);

        if profile.preserve_slope_speed {
            if slick_or_kb {
                state.velocity.z -= profile.gravity * dt;
            }
            let spd = length3(state.velocity);
            state.velocity = clip_velocity(state.velocity, state.ground_normal, profile);
            state.velocity = scale3(normalize3_or_zero(state.velocity), spd);
        } else if nq_walk_slope {
            state.velocity.z -= profile.gravity * dt;
        } else if profile.gravity > 0.0 {
            state.velocity.z = 0.0;
        } else {
            state.velocity.z -= profile.gravity * dt;
        }

        if state.velocity.x == 0.0
            && state.velocity.y == 0.0
            && (!nq_walk_slope || state.velocity.z == 0.0)
        {
            return;
        }

        let start_z = state.origin.z;
        match profile.step_slide_mode {
            StepSlideMode::WalkWithWallFriction => {
                step_walk_with_wall_friction(
                    world,
                    state,
                    profile,
                    dt,
                    &mut result.touched_entities,
                );
            }
            StepSlideMode::CompareHorizontalDist => {
                step_slide_compare_xy(
                    world,
                    state,
                    profile,
                    dt,
                    false,
                    &mut result.touched_entities,
                );
            }
            StepSlideMode::StepUpAndClip => {
                let _ = step_slide_q3(
                    world,
                    state,
                    profile,
                    dt,
                    false,
                    &mut result.touched_entities,
                );
            }
        }

        // Optional downward stair-snap (e.g. Q2 Rerelease `18u` stair snap).
        if let Some(snap_dist) = profile.stair_snap_down {
            if !state.on_ladder
                && (state.water_level < 2 || (!want_jump && state.velocity.z <= 0.0))
            {
                let down = vec3(state.origin.x, state.origin.y, state.origin.z - snap_dist);
                let tr = trace_actor(world, state, profile, state.origin, down);
                if tr.fraction < 1.0
                    && !tr.all_solid
                    && tr.plane_normal.z >= profile.min_walk_normal_z
                {
                    state.origin = tr.endpos;
                }
            }
        }

        result.stepped_height = (state.origin.z - start_z).max(0.0);
    } else {
        // Airborne
        match profile.air_accel {
            AirAccelMode::Uncapped { accel } => {
                accelerate_dot(&mut state.velocity, wish_dir, wish_speed, accel, dt);
            }
            AirAccelMode::CappedWish { accel, wish_cap } => {
                air_accelerate_capped(
                    &mut state.velocity,
                    wish_dir,
                    wish_speed,
                    wish_cap,
                    accel,
                    dt,
                );
            }
            AirAccelMode::DynamicAirAccel {
                sv_airaccelerate,
                fallback_accel,
                wish_cap,
                use_ground_accel_when_nonzero,
            } => {
                if sv_airaccelerate != 0.0 {
                    let accel = if use_ground_accel_when_nonzero {
                        profile.ground_accelerate
                    } else {
                        sv_airaccelerate
                    };
                    air_accelerate_capped(
                        &mut state.velocity,
                        wish_dir,
                        wish_speed,
                        wish_cap,
                        accel,
                        dt,
                    );
                } else {
                    accelerate_dot(
                        &mut state.velocity,
                        wish_dir,
                        wish_speed,
                        fallback_accel,
                        dt,
                    );
                }
            }
        }

        if profile.preserve_slope_speed && state.ground_plane_present {
            state.velocity = clip_velocity(state.velocity, state.ground_normal, profile);
        }

        if profile.gravity_midpoint_split {
            if profile.air_step_slide {
                let _ = step_slide_q3(
                    world,
                    state,
                    profile,
                    dt,
                    true,
                    &mut result.touched_entities,
                );
            } else {
                let _ = slide_move_core(
                    world,
                    state,
                    profile,
                    dt,
                    true,
                    true,
                    &mut result.touched_entities,
                );
            }
        } else {
            state.velocity.z -= profile.gravity * dt;
            if !profile.air_step_slide {
                let _ = slide_move_core(
                    world,
                    state,
                    profile,
                    dt,
                    false,
                    false,
                    &mut result.touched_entities,
                );
            } else {
                match profile.step_slide_mode {
                    StepSlideMode::WalkWithWallFriction => {
                        let _ = slide_move_core(
                            world,
                            state,
                            profile,
                            dt,
                            false,
                            false,
                            &mut result.touched_entities,
                        );
                    }
                    StepSlideMode::CompareHorizontalDist => {
                        step_slide_compare_xy(
                            world,
                            state,
                            profile,
                            dt,
                            false,
                            &mut result.touched_entities,
                        );
                    }
                    StepSlideMode::StepUpAndClip => {
                        let _ = step_slide_q3(
                            world,
                            state,
                            profile,
                            dt,
                            false,
                            &mut result.touched_entities,
                        );
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Clip Velocity & Slide / Step-Slide Kernels
// ---------------------------------------------------------------------------

/// Clips velocity against `normal` using `profile`'s overbounce and stop-epsilon rules.
pub fn clip_velocity(velocity: Vec3, normal: Vec3, profile: &MoveProfile) -> Vec3 {
    let mut backoff = dot3(velocity, normal);
    if profile.symmetric_overclip {
        if backoff < 0.0 {
            backoff *= profile.overbounce;
        } else {
            backoff /= profile.overbounce;
        }
    } else {
        backoff *= profile.overbounce;
    }

    let mut out = vec3(
        velocity.x - normal.x * backoff,
        velocity.y - normal.y * backoff,
        velocity.z - normal.z * backoff,
    );
    if profile.clip_stop_epsilon > 0.0 {
        if out.x.abs() < profile.clip_stop_epsilon {
            out.x = 0.0;
        }
        if out.y.abs() < profile.clip_stop_epsilon {
            out.y = 0.0;
        }
        if out.z.abs() < profile.clip_stop_epsilon {
            out.z = 0.0;
        }
    }
    out
}

struct SlideOutcome {
    bumped: bool,
    blocked_flags: u32,
    step_trace: Option<TraceOutcome>,
}

fn slide_move_core(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    dt: f32,
    apply_gravity: bool,
    preserve_primal_on_timer: bool,
    touches: &mut Vec<EntityId>,
) -> SlideOutcome {
    let mut primal_velocity = state.velocity;
    let mut original_velocity = state.velocity;
    let mut end_velocity = state.velocity;

    if apply_gravity {
        end_velocity.z -= profile.gravity * dt;
        state.velocity.z = 0.5 * (state.velocity.z + end_velocity.z);
        primal_velocity.z = end_velocity.z;
        if state.ground_plane_present {
            state.velocity = clip_velocity(state.velocity, state.ground_normal, profile);
        }
    }

    let mut planes = [vec3(0.0, 0.0, 0.0); MAX_CLIP_PLANES];
    let mut num_planes = 0usize;

    if profile.three_plane_crease_slide {
        if state.ground_plane_present {
            planes[num_planes] = state.ground_normal;
            num_planes += 1;
        }
        let norm_v = normalize3_or_zero(state.velocity);
        if length3(norm_v) > 0.0 && num_planes < MAX_CLIP_PLANES {
            planes[num_planes] = norm_v;
            num_planes += 1;
        }
    }

    let mut time_left = dt;
    let mut blocked_flags = 0u32;
    let mut step_trace: Option<TraceOutcome> = None;
    let mut bump_count = 0usize;

    for b in 0..NUM_BUMPS {
        bump_count = b;
        if !profile.three_plane_crease_slide
            && state.velocity.x == 0.0
            && state.velocity.y == 0.0
            && state.velocity.z == 0.0
        {
            break;
        }

        let end = add3(state.origin, scale3(state.velocity, time_left));
        let tr = trace_actor(world, state, profile, state.origin, end);

        if tr.all_solid {
            if profile.three_plane_crease_slide {
                state.velocity.z = 0.0;
            } else {
                state.velocity = vec3(0.0, 0.0, 0.0);
            }
            return SlideOutcome {
                bumped: true,
                blocked_flags: 3,
                step_trace,
            };
        }

        if tr.fraction > 0.0 {
            state.origin = tr.endpos;
            if !profile.three_plane_crease_slide {
                original_velocity = state.velocity;
                num_planes = 0;
            }
        }

        if tr.fraction >= 1.0 {
            break;
        }

        record_touch(touches, &tr);

        if tr.plane_normal.z > profile.min_walk_normal_z {
            blocked_flags |= 1;
        }
        if tr.plane_normal.z == 0.0 {
            blocked_flags |= 2;
            step_trace = Some(tr);
        }

        time_left -= time_left * tr.fraction;

        if num_planes >= MAX_CLIP_PLANES {
            state.velocity = vec3(0.0, 0.0, 0.0);
            return SlideOutcome {
                bumped: true,
                blocked_flags: blocked_flags | 3,
                step_trace,
            };
        }

        if profile.three_plane_crease_slide {
            // Q3 `bg_slidemove.c:130-212`: duplicate-plane nudge + 3-plane crease interaction.
            let mut duplicate = false;
            for p in &planes[..num_planes] {
                if dot3(tr.plane_normal, *p) > 0.99 {
                    state.velocity = add3(state.velocity, tr.plane_normal);
                    duplicate = true;
                    break;
                }
            }
            if duplicate {
                continue;
            }
            planes[num_planes] = tr.plane_normal;
            num_planes += 1;

            for i in 0..num_planes {
                let into = dot3(state.velocity, planes[i]);
                if into >= 0.1 {
                    continue;
                }
                let mut clip_v = clip_velocity(state.velocity, planes[i], profile);
                let mut end_clip_v = clip_velocity(end_velocity, planes[i], profile);

                for j in 0..num_planes {
                    if j == i || dot3(clip_v, planes[j]) >= 0.1 {
                        continue;
                    }
                    clip_v = clip_velocity(clip_v, planes[j], profile);
                    end_clip_v = clip_velocity(end_clip_v, planes[j], profile);
                    if dot3(clip_v, planes[i]) >= 0.0 {
                        continue;
                    }
                    let crease = normalize3_or_zero(cross3(planes[i], planes[j]));
                    clip_v = scale3(crease, dot3(crease, state.velocity));
                    end_clip_v = scale3(crease, dot3(crease, end_velocity));

                    for (k, pk) in planes[..num_planes].iter().enumerate() {
                        if k == i || k == j {
                            continue;
                        }
                        if dot3(clip_v, *pk) >= 0.1 {
                            continue;
                        }
                        // Triple-plane interaction -> dead stop.
                        state.velocity = vec3(0.0, 0.0, 0.0);
                        return SlideOutcome {
                            bumped: true,
                            blocked_flags: blocked_flags | 4,
                            step_trace,
                        };
                    }
                }
                state.velocity = clip_v;
                end_velocity = end_clip_v;
                break;
            }
        } else {
            // Classic Q1 / QW / Q2 clip loop.
            // Guard against re-hitting the exact same plane (`dot > 0.999`) at `fraction == 0`
            // when `overbounce == 1.0` leaves `-1e-7` float rounding into a non-axial ramp plane
            // (which otherwise pushes 3 copies of the same normal and zeroes `state.velocity`!).
            let mut duplicate = false;
            for p in &planes[..num_planes] {
                if dot3(tr.plane_normal, *p) > 0.999 {
                    state.velocity = add3(state.velocity, scale3(tr.plane_normal, 0.05));
                    duplicate = true;
                    break;
                }
            }
            if duplicate {
                continue;
            }

            planes[num_planes] = tr.plane_normal;
            num_planes += 1;

            let mut resolved = false;
            let mut new_vel = state.velocity;
            for i in 0..num_planes {
                let candidate = clip_velocity(original_velocity, planes[i], profile);
                let mut ok = true;
                for (j, pj) in planes[..num_planes].iter().enumerate() {
                    if j != i && dot3(candidate, *pj) < 0.0 {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    new_vel = candidate;
                    resolved = true;
                    break;
                }
            }

            if resolved {
                state.velocity = new_vel;
            } else if num_planes == 2 {
                let crease = cross3(planes[0], planes[1]);
                let d = dot3(crease, state.velocity);
                state.velocity = scale3(crease, d);
            } else {
                state.velocity = vec3(0.0, 0.0, 0.0);
                return SlideOutcome {
                    bumped: true,
                    blocked_flags: blocked_flags | 7,
                    step_trace,
                };
            }

            if dot3(state.velocity, primal_velocity) <= 0.0 {
                state.velocity = vec3(0.0, 0.0, 0.0);
                break;
            }
        }
    }

    if apply_gravity {
        state.velocity = end_velocity;
    }

    let has_timer = state.land_timer_ms > 0
        || state.waterjump_timer_ms > 0
        || state.teleport_timer_ms > 0
        || state.knockback_timer_ms > 0;
    if preserve_primal_on_timer && has_timer {
        state.velocity = primal_velocity;
    }

    SlideOutcome {
        bumped: bump_count != 0 || blocked_flags != 0,
        blocked_flags,
        step_trace,
    }
}

/// NetQuake `SV_WalkMove` (`WinQuake/sv_phys.c:958-1049`):
/// slide -> if wall-blocked, step up `+18`, fly, `SV_TryUnstick`, `SV_WallFriction`,
/// push down `-18 + oldvel.z * dt`.
fn step_walk_with_wall_friction(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    dt: f32,
    touches: &mut Vec<EntityId>,
) {
    let old_org = state.origin;
    let old_vel = state.velocity;

    let first = slide_move_core(world, state, profile, dt, false, false, touches);
    if (first.blocked_flags & 2) == 0 {
        return;
    }

    let no_step_org = state.origin;
    let no_step_vel = state.velocity;

    // Back to start, push up by step_height
    state.origin = old_org;
    let up_end = vec3(old_org.x, old_org.y, old_org.z + profile.step_height);
    let up_tr = trace_actor(world, state, profile, old_org, up_end);
    state.origin = up_tr.endpos;

    // Fly forward horizontally
    state.velocity = vec3(old_vel.x, old_vel.y, 0.0);
    let mut up_slide = slide_move_core(world, state, profile, dt, false, false, touches);

    // SV_TryUnstick if stepping up made < 1/32 unit horizontal progress
    if up_slide.blocked_flags != 0
        && (old_org.x - state.origin.x).abs() < 0.03125
        && (old_org.y - state.origin.y).abs() < 0.03125
    {
        up_slide = try_unstick_nq(world, state, profile, old_vel, touches);
    }

    // SV_WallFriction when still hitting a vertical wall
    if (up_slide.blocked_flags & 2) != 0 {
        if let Some(wall_tr) = up_slide.step_trace {
            apply_nq_wall_friction(state, wall_tr.plane_normal);
        }
    }

    // Push down `-step_height + old_vel.z * dt`
    let down_end = vec3(
        state.origin.x,
        state.origin.y,
        state.origin.z - profile.step_height + old_vel.z * dt,
    );
    let down_tr = trace_actor(world, state, profile, state.origin, down_end);
    state.origin = down_tr.endpos;

    if down_tr.plane_normal.z > profile.min_walk_normal_z {
        if down_tr.is_bsp {
            state.on_ground = true;
            state.ground_entity = down_tr.entity.or(Some(EntityId::WORLD));
            state.ground_normal = down_tr.plane_normal;
        }
    } else {
        state.origin = no_step_org;
        state.velocity = no_step_vel;
    }
}

fn try_unstick_nq(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    old_vel: Vec3,
    touches: &mut Vec<EntityId>,
) -> SlideOutcome {
    let old_org = state.origin;
    let dirs = [
        vec3(2.0, 0.0, 0.0),
        vec3(0.0, 2.0, 0.0),
        vec3(-2.0, 0.0, 0.0),
        vec3(0.0, -2.0, 0.0),
        vec3(2.0, 2.0, 0.0),
        vec3(-2.0, 2.0, 0.0),
        vec3(2.0, -2.0, 0.0),
        vec3(-2.0, -2.0, 0.0),
    ];

    for dir in dirs {
        let push_tr = trace_actor(world, state, profile, old_org, add3(old_org, dir));
        state.origin = push_tr.endpos;
        state.velocity = vec3(old_vel.x, old_vel.y, 0.0);
        let slide = slide_move_core(world, state, profile, 0.1, false, false, touches);
        if (old_org.x - state.origin.x).abs() > 4.0 || (old_org.y - state.origin.y).abs() > 4.0 {
            return slide;
        }
        state.origin = old_org;
    }

    state.velocity = vec3(0.0, 0.0, 0.0);
    SlideOutcome {
        bumped: true,
        blocked_flags: 7,
        step_trace: None,
    }
}

/// NetQuake `SV_WallFriction` (`WinQuake/sv_phys.c:867-887`).
fn apply_nq_wall_friction(state: &mut CharacterState, wall_normal: Vec3) {
    let axes = angle_vectors(state.view_angles);
    let d = dot3(wall_normal, axes.forward) + 0.5;
    if d >= 0.0 {
        return;
    }
    let into_mag = dot3(wall_normal, state.velocity);
    let into = scale3(wall_normal, into_mag);
    let side = sub3(state.velocity, into);
    state.velocity.x = side.x * (1.0 + d);
    state.velocity.y = side.y * (1.0 + d);
}

/// QW `PM_GroundMove` / Q2 `PM_StepSlideMove`: slide on ground AND slide from `+step_height`,
/// drop `-step_height`, pick whichever went farther horizontally unless floor normal `< 0.7`.
fn step_slide_compare_xy(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    dt: f32,
    preserve_primal_on_timer: bool,
    touches: &mut Vec<EntityId>,
) {
    let start_o = state.origin;
    let start_v = state.velocity;

    let _ = slide_move_core(
        world,
        state,
        profile,
        dt,
        false,
        preserve_primal_on_timer,
        touches,
    );
    let down_o = state.origin;
    let down_v = state.velocity;

    let up_target = vec3(start_o.x, start_o.y, start_o.z + profile.step_height);
    let up_tr = trace_actor(world, state, profile, start_o, up_target);
    if up_tr.all_solid {
        return;
    }
    let actual_step = up_tr.endpos.z - start_o.z;
    state.origin = up_tr.endpos;
    state.velocity = start_v;

    let _ = slide_move_core(
        world,
        state,
        profile,
        dt,
        false,
        preserve_primal_on_timer,
        touches,
    );

    let original_down = vec3(state.origin.x, state.origin.y, state.origin.z - actual_step);
    let mut probe_down = original_down;
    // Authentic `p_move.cpp:483-503` stair-clip / crate double-jump fix: when jumping upward
    // (`start_v.z > 0`), `original_down.z` can stay above `start_o.z`, causing a naive downward
    // trace to miss the step/crate top (`plane_normal.z == 0 < 0.7`) and falsely reject the step-up!
    if start_o.z < probe_down.z {
        probe_down.z = start_o.z - 1.0;
    }
    let down_tr = trace_actor(world, state, profile, state.origin, probe_down);
    if !down_tr.all_solid {
        let real_tr = if (probe_down.z - original_down.z).abs() > 1e-4 {
            trace_actor(world, state, profile, state.origin, original_down)
        } else {
            down_tr
        };
        if !real_tr.all_solid {
            state.origin = real_tr.endpos;
        }
    }
    let up_o = state.origin;

    let down_dist = (down_o.x - start_o.x) * (down_o.x - start_o.x)
        + (down_o.y - start_o.y) * (down_o.y - start_o.y);
    let up_dist =
        (up_o.x - start_o.x) * (up_o.x - start_o.x) + (up_o.y - start_o.y) * (up_o.y - start_o.y);

    if down_dist > up_dist || down_tr.plane_normal.z < profile.min_walk_normal_z {
        state.origin = down_o;
        state.velocity = down_v;
        return;
    }

    state.velocity.z = down_v.z;
}

/// Q3 `PM_StepSlideMove` (`bg_slidemove.c:233-324`).
fn step_slide_q3(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    dt: f32,
    apply_gravity: bool,
    touches: &mut Vec<EntityId>,
) -> f32 {
    let start_o = state.origin;
    let start_v = state.velocity;

    let slide = slide_move_core(world, state, profile, dt, apply_gravity, true, touches);
    if !slide.bumped {
        return 0.0;
    }

    let down_check = vec3(start_o.x, start_o.y, start_o.z - profile.step_height);
    let check_tr = trace_actor(world, state, profile, start_o, down_check);
    if state.velocity.z > 0.0
        && (check_tr.fraction >= 1.0 || check_tr.plane_normal.z < profile.min_walk_normal_z)
    {
        return 0.0;
    }

    let up_target = vec3(start_o.x, start_o.y, start_o.z + profile.step_height);
    let up_tr = trace_actor(world, state, profile, start_o, up_target);
    if up_tr.all_solid {
        return 0.0;
    }

    let step_size = up_tr.endpos.z - start_o.z;
    state.origin = up_tr.endpos;
    state.velocity = start_v;

    let _ = slide_move_core(world, state, profile, dt, apply_gravity, true, touches);

    let down_target = vec3(state.origin.x, state.origin.y, state.origin.z - step_size);
    let down_tr = trace_actor(world, state, profile, state.origin, down_target);
    if !down_tr.all_solid {
        state.origin = down_tr.endpos;
    }
    if down_tr.fraction < 1.0 {
        state.velocity = clip_velocity(state.velocity, down_tr.plane_normal, profile);
    }

    (state.origin.z - start_o.z).max(0.0)
}

// ---------------------------------------------------------------------------
// CrashLand, Land Lockout & 0.125 Position Quantization
// ---------------------------------------------------------------------------

/// Exact `PM_CrashLand` impact energy calculation (`bg_pmove.c:924-1001`).
fn compute_crash_land(
    state: &CharacterState,
    prev_origin: Vec3,
    prev_velocity: Vec3,
    profile: &MoveProfile,
) -> (CrashLandEvent, f32) {
    let dist = state.origin.z - prev_origin.z;
    let vel = prev_velocity.z;
    let acc = -profile.gravity;
    if acc == 0.0 {
        return (CrashLandEvent::None, 0.0);
    }

    let a = acc * 0.5;
    let b = vel;
    let c = -dist;
    let den = b * b - 4.0 * a * c;
    if den < 0.0 {
        return (CrashLandEvent::None, 0.0);
    }

    let t = (-b - den.sqrt()) / (2.0 * a);
    let impact_vel = vel + t * acc;
    let mut delta = impact_vel * impact_vel * 0.0001;

    if state.crouched {
        delta *= 2.0;
    }
    if state.water_level == 3 {
        return (CrashLandEvent::None, delta);
    }
    if state.water_level == 2 {
        delta *= 0.25;
    } else if state.water_level == 1 {
        delta *= 0.5;
    }
    if delta < 1.0 || state.ground_surface_flags.contains(SurfaceFlags::NODAMAGE) {
        return (CrashLandEvent::None, delta);
    }

    let event = if delta > 60.0 {
        CrashLandEvent::FallFar
    } else if delta > 40.0 {
        if state.dead {
            CrashLandEvent::None
        } else {
            CrashLandEvent::FallMedium
        }
    } else if delta > 7.0 {
        CrashLandEvent::FallShort
    } else if state.ground_surface_flags.contains(SurfaceFlags::NOSTEPS) {
        CrashLandEvent::None
    } else if state
        .ground_surface_flags
        .contains(SurfaceFlags::METALSTEPS)
    {
        CrashLandEvent::FootstepMetal
    } else {
        CrashLandEvent::Footstep
    };

    (event, delta)
}

fn apply_land_lockout(state: &mut CharacterState, impact_vz: f32, profile: &MoveProfile) {
    match profile.land_lockout {
        LandLockoutRule::None => {}
        LandLockoutRule::ThresholdMs {
            low_vz,
            low_ms,
            high_vz,
            high_ms,
            require_crouch,
            ..
        } => {
            if require_crouch && !state.crouched {
                return;
            }
            if impact_vz < high_vz {
                state.land_timer_ms = high_ms;
            } else if impact_vz < low_vz {
                state.land_timer_ms = low_ms;
            }
        }
        LandLockoutRule::AlwaysMs {
            ms, require_crouch, ..
        } => {
            if !require_crouch || state.crouched {
                state.land_timer_ms = ms;
            }
        }
    }
}

/// Exact Q2 `PM_SnapPosition` (`quake-2/qcommon/pmove.c:1081-1121`) on `grid` (`0.125`).
fn snap_position(
    world: &dyn SpatialQuery,
    state: &mut CharacterState,
    profile: &MoveProfile,
    prev_origin: Vec3,
    grid: f32,
) {
    let inv = 1.0 / grid;
    state.velocity = vec3(
        (state.velocity.x * inv).trunc() * grid,
        (state.velocity.y * inv).trunc() * grid,
        (state.velocity.z * inv).trunc() * grid,
    );

    let orig = [state.origin.x, state.origin.y, state.origin.z];
    let mut base = [0i32; 3];
    let mut sign = [0i32; 3];
    for i in 0..3 {
        sign[i] = if orig[i] >= 0.0 { 1 } else { -1 };
        base[i] = (orig[i] * inv).trunc() as i32;
        if base[i] as f32 * grid == orig[i] {
            sign[i] = 0;
        }
    }

    const JITTER_BITS: [usize; 8] = [0, 4, 1, 2, 3, 5, 6, 7];
    for bits in JITTER_BITS {
        let mut q = base;
        for i in 0..3 {
            if (bits & (1 << i)) != 0 {
                q[i] += sign[i];
            }
        }
        let candidate = vec3(q[0] as f32 * grid, q[1] as f32 * grid, q[2] as f32 * grid);
        if !trace_actor(world, state, profile, candidate, candidate).all_solid {
            state.origin = candidate;
            return;
        }
    }

    state.origin = prev_origin;
}

#[cfg(test)]
mod slope_ramp_tests {
    use super::*;
    use crate::spatial::{BrushSide, PlanarBrush, UnifiedWorld};

    fn build_ramp_world(angle_deg: f32) -> UnifiedWorld {
        let mut world = UnifiedWorld::new();
        // Flat starting floor `x in -256..0, z <= 0`.
        world.add_brush(PlanarBrush::from_aabb(
            vec3(-512.0, -256.0, -64.0),
            vec3(2048.0, 256.0, 0.0),
            ContentMask::SOLID,
            SurfaceFlags::NONE,
        ));
        // Sloped ramp rising from `(0, *, 0)` at `angle_deg` (`normal = [-sin, 0, cos]`, `dot(p, n) <= 0`).
        let th = angle_deg.to_radians();
        let nx = -th.sin();
        let nz = th.cos();
        let top_x = 1024.0f32;
        let top_z = top_x * th.tan();
        let sides = vec![
            BrushSide {
                plane: crate::contracts::Plane {
                    normal: vec3(nx, 0.0, nz),
                    distance: 0.0,
                },
                surface_flags: SurfaceFlags::NONE,
            },
            BrushSide {
                plane: crate::contracts::Plane {
                    normal: vec3(1.0, 0.0, 0.0),
                    distance: top_x,
                },
                surface_flags: SurfaceFlags::NONE,
            },
            BrushSide {
                plane: crate::contracts::Plane {
                    normal: vec3(-1.0, 0.0, 0.0),
                    distance: 0.0,
                },
                surface_flags: SurfaceFlags::NONE,
            },
            BrushSide {
                plane: crate::contracts::Plane {
                    normal: vec3(0.0, 1.0, 0.0),
                    distance: 256.0,
                },
                surface_flags: SurfaceFlags::NONE,
            },
            BrushSide {
                plane: crate::contracts::Plane {
                    normal: vec3(0.0, -1.0, 0.0),
                    distance: 256.0,
                },
                surface_flags: SurfaceFlags::NONE,
            },
            BrushSide {
                plane: crate::contracts::Plane {
                    normal: vec3(0.0, 0.0, -1.0),
                    distance: 64.0,
                },
                surface_flags: SurfaceFlags::NONE,
            },
        ];
        world.add_brush(PlanarBrush::from_sides(
            sides,
            crate::contracts::Bounds {
                min: vec3(0.0, -256.0, -64.0),
                max: vec3(top_x, 256.0, top_z),
            },
            ContentMask::SOLID,
        ));
        world
    }

    #[test]
    fn running_up_ramp_maintains_run_speed_across_all_profiles() {
        let world = build_ramp_world(28.0);
        for (label, mut profile, fwd_cmd) in [
            ("netquake", MoveProfile::netquake(), 320.0),
            ("quakeworld", MoveProfile::quakeworld(), 320.0),
            ("q2_classic", MoveProfile::q2_classic(), 300.0),
            ("q3_arena", MoveProfile::q3_arena(), 127.0),
        ] {
            // Use AABB trace on synthetic brush ramp (`UnifiedWorld` planar brushes).
            profile.trace_shape = CharacterTraceShape::Aabb;
            let mut st = CharacterState::new(EntityId(1), vec3(-96.0, 0.0, 24.125), &profile);
            let input = CharacterInput {
                forward_move: fwd_cmd,
                right_move: 0.0,
                up_move: 0.0,
                view_angles: vec3(0.0, 0.0, 0.0),
                jump: false,
                crouch: false,
                msec: 14,
            };
            // Run for 1.5s onto and up the 28-degree ramp.
            for _ in 0..108 {
                let _ = step_character(&world, &mut st, &input, &profile);
            }
            let horiz_speed =
                (st.velocity.x * st.velocity.x + st.velocity.y * st.velocity.y).sqrt();
            assert!(
                st.origin.x > 220.0 && st.origin.z > 110.0,
                "{label} failed to climb ramp at run pace: origin={:?}, vel={:?}",
                st.origin,
                st.velocity
            );
            assert!(
                horiz_speed >= 220.0,
                "{label} dropped below walk speed on ramp! horiz_speed={horiz_speed}, vel={:?}",
                st.velocity
            );
        }
    }

    #[test]
    fn q2_crate_double_jump_reaches_megahealth_ledge_height() {
        let aabb_brush = |mn: Vec3, mx: Vec3| -> PlanarBrush {
            let side = |normal: Vec3, distance: f32| BrushSide {
                plane: crate::contracts::Plane { normal, distance },
                surface_flags: SurfaceFlags::NONE,
            };
            PlanarBrush::from_sides(
                vec![
                    side(vec3(1.0, 0.0, 0.0), mx.x),
                    side(vec3(-1.0, 0.0, 0.0), -mn.x),
                    side(vec3(0.0, 1.0, 0.0), mx.y),
                    side(vec3(0.0, -1.0, 0.0), -mn.y),
                    side(vec3(0.0, 0.0, 1.0), mx.z),
                    side(vec3(0.0, 0.0, -1.0), -mn.z),
                ],
                crate::contracts::Bounds { min: mn, max: mx },
                ContentMask::SOLID,
            )
        };
        // Floor `z = -32..0` + q2dm1-style raised crate `x = 96..224, z = 0..40`.
        let mut world = UnifiedWorld::new();
        world.add_brush(aabb_brush(
            vec3(-512.0, -512.0, -32.0),
            vec3(512.0, 512.0, 0.0),
        ));
        world.add_brush(aabb_brush(vec3(96.0, -96.0, 0.0), vec3(224.0, 96.0, 40.0)));

        for (label, profile, msec) in [
            ("q2_classic_90hz", MoveProfile::q2_classic(), 11u32),
            ("q2_rerelease_40hz", MoveProfile::q2_rerelease(), 25u32),
        ] {
            let mut st = CharacterState::new(EntityId(1), vec3(-12.0, 0.0, 24.125), &profile);
            let mut max_vz = 0.0f32;
            let mut max_z = st.origin.z;
            let mut jumps = 0u32;

            // 1. Accelerate forward to run speed, jump before the crate, release jump in mid-air,
            //    and press jump again as we step onto the crate top while `0 < vz <= 180`.
            for tick in 0..160u32 {
                let t_ms = tick * msec;
                let want_jump = if jumps == 0 {
                    st.origin.x >= 32.0
                } else if jumps == 1 {
                    // Release jump briefly after takeoff, then re-press right before touching the crate top!
                    !st.jump_held && st.origin.x >= 68.0 && st.velocity.z <= 190.0
                } else {
                    false
                };
                // Ensure jump is released cleanly on the ticks right after jump 1.
                let jump = if jumps == 1 && st.jump_held {
                    false
                } else {
                    want_jump
                };
                let input = CharacterInput {
                    forward_move: 300.0,
                    right_move: 0.0,
                    up_move: 0.0,
                    view_angles: vec3(0.0, 0.0, 0.0),
                    jump,
                    crouch: false,
                    msec,
                };
                let res = step_character(&world, &mut st, &input, &profile);
                if res.jumped {
                    jumps += 1;
                }
                max_vz = max_vz.max(st.velocity.z);
                max_z = max_z.max(st.origin.z);
                if t_ms > 1500 {
                    break;
                }
            }
            assert_eq!(
                jumps, 2,
                "{label} did not execute both jumps of the Q2 crate double-jump! origin={:?}, max_z={max_z}, max_vz={max_vz}",
                st.origin
            );
            assert!(
                max_vz >= 370.0,
                "{label} second jump did not stack upward velocity (Q2 double-jump)! max_vz={max_vz}, max_z={max_z}"
            );
            assert!(
                max_z >= 145.0,
                "{label} double-jump apex too low to reach q2dm1 100 Megahealth ledge! max_z={max_z}, max_vz={max_vz}"
            );
        }
    }
}
