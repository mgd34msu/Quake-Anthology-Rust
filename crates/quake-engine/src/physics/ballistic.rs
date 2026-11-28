// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric ballistic / bounce projectile kernel (`step_ballistic`).
//!
//! Driven purely by `&BallisticProfile` covering Q1/Q2 `MOVETYPE_BOUNCE`
//! (`backoff = 1.5`, stop `n.z > 0.7 && vz < 60`), Q3 `EF_BOUNCE_HALF`
//! (`0.65` scale, stop `n.z > 0.2 && speed < 40`, `0.05` clearance),
//! unlimited `wallbounce` (`backoff = 2.0`), straight missiles, and `MOVETYPE_TOSS`.

use quake_core::math::{add3, dot3, length3, scale3};

use crate::contracts::{
    vec3, BallisticProfile, BallisticStopRule, EntityId, SpatialQuery, SurfaceFlags, TraceProfile,
    Vec3,
};

/// Mutable ballistic projectile state stepped by [`step_ballistic`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallisticState {
    pub entity: EntityId,
    pub owner: Option<EntityId>,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub avelocity: Vec3,
    pub at_rest: bool,
    pub ground_entity: Option<EntityId>,
    pub bounces: u32,
}

impl BallisticState {
    pub fn new(entity: EntityId, owner: Option<EntityId>, origin: Vec3, velocity: Vec3) -> Self {
        Self {
            entity,
            owner,
            origin,
            velocity,
            angles: vec3(0.0, 0.0, 0.0),
            avelocity: vec3(0.0, 0.0, 0.0),
            at_rest: false,
            ground_entity: None,
            bounces: 0,
        }
    }
}

/// Outcome of a single [`step_ballistic`] integration tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BallisticStepResult {
    pub impacted: bool,
    pub bounced: bool,
    pub stopped: bool,
    pub removed_on_sky: bool,
    pub hit_entity: Option<EntityId>,
    pub hit_normal: Vec3,
    pub hit_surface_flags: SurfaceFlags,
}

/// Integrates a ballistic entity for `dt` seconds strictly according to `profile`.
pub fn step_ballistic(
    world: &dyn SpatialQuery,
    state: &mut BallisticState,
    profile: &BallisticProfile,
    dt: f32,
) -> BallisticStepResult {
    let mut result = BallisticStepResult::default();
    if state.at_rest || dt <= 0.0 {
        return result;
    }

    // Clamp runaway velocities per `SV_CheckVelocity`.
    let max_v = profile.max_velocity;
    state.velocity.x = state.velocity.x.clamp(-max_v, max_v);
    state.velocity.y = state.velocity.y.clamp(-max_v, max_v);
    state.velocity.z = state.velocity.z.clamp(-max_v, max_v);

    // Apply gravity
    if profile.gravity != 0.0 {
        state.velocity.z -= profile.gravity * profile.gravity_scale * dt;
    }

    // Advance angular orientation
    state.angles = add3(state.angles, scale3(state.avelocity, dt));

    let end = add3(state.origin, scale3(state.velocity, dt));
    let tp = TraceProfile {
        shape: profile.trace_shape,
        mask: profile.trace_mask,
        pass_entity: Some(state.entity),
        pass_owner: state.owner,
        ignore_non_bsp: false,
        missile_expansion: profile.missile_expansion,
        source_area: None,
    };

    let tr = world.trace(state.origin, end, &tp);
    state.origin = tr.endpos;

    if tr.fraction >= 1.0 && !tr.start_solid {
        return result;
    }

    result.impacted = true;
    result.hit_entity = tr.entity;
    result.hit_normal = tr.plane_normal;
    result.hit_surface_flags = tr.surface_flags;

    if profile.ignore_noimpact_sky
        && tr
            .surface_flags
            .intersects(SurfaceFlags::NOIMPACT | SurfaceFlags::SKY)
    {
        result.removed_on_sky = true;
        state.at_rest = true;
        state.velocity = vec3(0.0, 0.0, 0.0);
        return result;
    }

    if matches!(profile.stop_rule, BallisticStopRule::StopOnImpact)
        || profile.max_bounces.is_some_and(|max| state.bounces >= max)
    {
        state.at_rest = true;
        state.ground_entity = tr.entity;
        state.velocity = vec3(0.0, 0.0, 0.0);
        state.avelocity = vec3(0.0, 0.0, 0.0);
        result.stopped = true;
        return result;
    }

    // Reflect velocity: `out = v - n * (dot(v, n) * backoff)`, then scale by `post_reflect_scale`.
    let n = tr.plane_normal;
    let backoff = dot3(state.velocity, n) * profile.backoff;
    let mut reflected = vec3(
        state.velocity.x - n.x * backoff,
        state.velocity.y - n.y * backoff,
        state.velocity.z - n.z * backoff,
    );
    if profile.stop_epsilon > 0.0 {
        if reflected.x.abs() < profile.stop_epsilon {
            reflected.x = 0.0;
        }
        if reflected.y.abs() < profile.stop_epsilon {
            reflected.y = 0.0;
        }
        if reflected.z.abs() < profile.stop_epsilon {
            reflected.z = 0.0;
        }
    }
    if profile.post_reflect_scale != 1.0 {
        reflected = scale3(reflected, profile.post_reflect_scale);
    }
    state.velocity = reflected;

    let should_stop = match profile.stop_rule {
        BallisticStopRule::Never => false,
        BallisticStopRule::StopOnImpact => true,
        BallisticStopRule::FloorNormalAndVelZ {
            min_normal_z,
            max_vel_z,
        } => n.z > min_normal_z && state.velocity.z < max_vel_z,
        BallisticStopRule::FloorNormalAndSpeed {
            min_normal_z,
            max_speed,
        } => n.z > min_normal_z && length3(state.velocity) < max_speed,
        BallisticStopRule::FloorNormalAlways { min_normal_z } => n.z > min_normal_z,
    };

    if should_stop {
        state.at_rest = true;
        state.ground_entity = tr.entity;
        state.velocity = vec3(0.0, 0.0, 0.0);
        state.avelocity = vec3(0.0, 0.0, 0.0);
        result.stopped = true;
    } else {
        if profile.surface_clearance > 0.0 {
            state.origin = add3(state.origin, scale3(n, profile.surface_clearance));
        }
        state.bounces += 1;
        result.bounced = true;
    }

    result
}
