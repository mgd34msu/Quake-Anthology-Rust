// SPDX-License-Identifier: GPL-2.0-or-later
//! Transactional brush mover / pusher kernel (`step_pusher`).
//!
//! Faithfully implements `SV_PushMove` / `SV_PushRotate` (`WinQuake/sv_phys.c:439-695`):
//! - Advances the mover submodel in `UnifiedWorld`
//! - Carries riders standing on it and pushes intersecting solid entities with
//!   world collision tracing (never teleporting riders into walls/ceilings)
//! - Tests every carried/pushed rider for remaining obstruction (`test_position`)
//! - On obstruction, rolls back BOTH the mover (`origin`, `angles`, `ltime`) AND
//!   every previously moved rider atomically, then invokes the `blocked` callback
//!   to report crush damage and/or reversal.

use quake_core::math::{add3, angle_vectors, dot3, sub3};

use crate::contracts::{vec3, Bounds, EntityId, PusherProfile, TraceProfile, Vec3};
use crate::spatial::UnifiedWorld;

/// A candidate entity that can ride on or be pushed by a moving submodel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PusherRider {
    pub id: EntityId,
    pub origin: Vec3,
    pub angles: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub on_ground: bool,
    pub ground_entity: Option<EntityId>,
    pub is_walker: bool,
    pub pushable: bool,
    pub nonsolid_or_trigger: bool,
}

impl PusherRider {
    pub fn world_bounds(&self) -> Bounds {
        Bounds {
            min: add3(self.origin, self.mins),
            max: add3(self.origin, self.maxs),
        }
    }
}

/// Callback response when a pusher is obstructed by a rider (`door_blocked` / `plat_crush`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlockedResponse {
    pub crush_damage: f32,
    pub reverse: bool,
}

/// Result of a transactional [`step_pusher`] call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PusherStepResult {
    pub moved: bool,
    pub ltime_delta: f32,
    pub carried_riders: Vec<EntityId>,
    pub blocked_by: Option<EntityId>,
    pub blocked_response: Option<BlockedResponse>,
    pub rolled_back: bool,
}

#[derive(Clone, Copy)]
struct SavedRider {
    index: usize,
    origin: Vec3,
    angles: Vec3,
    on_ground: bool,
    ground_entity: Option<EntityId>,
}

/// Motion parameters for a single transactional [`step_pusher`] tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PusherMotion {
    pub pusher_id: EntityId,
    pub submodel_id: usize,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub dt: f32,
}

/// Executes a transactional push step for `motion.submodel_id` (`motion.pusher_id`) over `motion.dt`.
pub fn step_pusher<F>(
    world: &mut UnifiedWorld,
    motion: &PusherMotion,
    ltime: &mut f32,
    profile: &PusherProfile,
    riders: &mut [PusherRider],
    mut on_blocked: F,
) -> PusherStepResult
where
    F: FnMut(EntityId, EntityId) -> BlockedResponse,
{
    let PusherMotion {
        pusher_id,
        submodel_id,
        linear_velocity,
        angular_velocity,
        dt,
    } = *motion;
    let mut result = PusherStepResult::default();
    if dt <= 0.0 {
        return result;
    }

    let move_delta = vec3(
        linear_velocity.x * dt,
        linear_velocity.y * dt,
        linear_velocity.z * dt,
    );
    let angle_delta = vec3(
        angular_velocity.x * dt,
        angular_velocity.y * dt,
        angular_velocity.z * dt,
    );
    let has_linear = move_delta.x != 0.0 || move_delta.y != 0.0 || move_delta.z != 0.0;
    let has_angular = angle_delta.x != 0.0 || angle_delta.y != 0.0 || angle_delta.z != 0.0;

    if !has_linear && !has_angular {
        *ltime += dt;
        result.ltime_delta = dt;
        return result;
    }

    let Some(sm_snapshot) = world
        .submodel(submodel_id)
        .map(|sm| (sm.origin, sm.angles, sm.pivot))
    else {
        return result;
    };
    let (orig_origin, orig_angles, pivot) = sm_snapshot;
    let new_origin = add3(orig_origin, move_delta);
    let new_angles = add3(orig_angles, angle_delta);

    // Move the pusher to its tentative final position and advance local time.
    world.set_submodel_transform(submodel_id, new_origin, new_angles);
    *ltime += dt;

    let pusher_bounds = world
        .submodel(submodel_id)
        .map(|sm| sm.world_bounds())
        .unwrap_or(Bounds {
            min: new_origin,
            max: new_origin,
        });

    let rot_axes = if has_angular && profile.rotate_riders {
        let neg_amove = vec3(-angle_delta.x, -angle_delta.y, -angle_delta.z);
        Some(angle_vectors(neg_amove))
    } else {
        None
    };

    let mut moved_log: Vec<SavedRider> = Vec::new();
    let world_pivot = add3(new_origin, pivot);

    for idx in 0..riders.len() {
        let rider = riders[idx];
        if !rider.pushable || rider.id == pusher_id {
            continue;
        }

        let standing_on_pusher = rider.on_ground && rider.ground_entity == Some(pusher_id);
        if !standing_on_pusher {
            let rb = rider.world_bounds();
            if rb.min.x >= pusher_bounds.max.x
                || rb.min.y >= pusher_bounds.max.y
                || rb.min.z >= pusher_bounds.max.z
                || rb.max.x <= pusher_bounds.min.x
                || rb.max.y <= pusher_bounds.min.y
                || rb.max.z <= pusher_bounds.min.z
            {
                continue;
            }
            if !is_stuck(world, &rider, profile) {
                continue;
            }
        }

        moved_log.push(SavedRider {
            index: idx,
            origin: rider.origin,
            angles: rider.angles,
            on_ground: rider.on_ground,
            ground_entity: rider.ground_entity,
        });

        if profile.clear_onground_for_non_walkers && !rider.is_walker {
            riders[idx].on_ground = false;
            riders[idx].ground_entity = None;
        }

        // Compute total displacement (linear + optional orbital rotation around pivot).
        let mut total_push = move_delta;
        if let Some(axes) = rot_axes {
            let rel = sub3(add3(rider.origin, move_delta), world_pivot);
            let rotated = vec3(
                dot3(rel, axes.forward),
                -dot3(rel, axes.right),
                dot3(rel, axes.up),
            );
            let rot_delta = sub3(rotated, rel);
            total_push = add3(total_push, rot_delta);
        }

        // Sweep rider through the world with the pusher temporarily non-solid.
        world.set_submodel_solid(submodel_id, false);
        let tp = TraceProfile::aabb(rider.mins, rider.maxs, profile.rider_trace_mask)
            .with_pass(Some(rider.id), None)
            .with_ignore_non_bsp(rider.nonsolid_or_trigger);
        let target = add3(rider.origin, total_push);
        let sweep = world.trace(rider.origin, target, &tp);
        riders[idx].origin = sweep.endpos;
        if has_angular && profile.rotate_riders {
            riders[idx].angles = add3(riders[idx].angles, angle_delta);
        }
        sync_rider_entity(world, &riders[idx]);
        world.set_submodel_solid(submodel_id, true);

        // Verify the rider is no longer trapped inside the pusher's final volume.
        if is_stuck(world, &riders[idx], profile) {
            if riders[idx].mins.x == riders[idx].maxs.x {
                continue;
            }
            if profile.collapse_nonsolid_corpses && riders[idx].nonsolid_or_trigger {
                riders[idx].mins.x = 0.0;
                riders[idx].mins.y = 0.0;
                riders[idx].maxs = riders[idx].mins;
                sync_rider_entity(world, &riders[idx]);
                continue;
            }

            // OBSTRUCTION: Atomic rollback of pusher and every moved rider.
            world.set_submodel_transform(submodel_id, orig_origin, orig_angles);
            *ltime -= dt;

            for saved in &moved_log {
                let r = &mut riders[saved.index];
                r.origin = saved.origin;
                r.angles = saved.angles;
                r.on_ground = saved.on_ground;
                r.ground_entity = saved.ground_entity;
                sync_rider_entity(world, r);
            }

            let blocker_id = riders[idx].id;
            let response = on_blocked(pusher_id, blocker_id);
            result.moved = false;
            result.ltime_delta = 0.0;
            result.blocked_by = Some(blocker_id);
            result.blocked_response = Some(response);
            result.rolled_back = true;
            return result;
        }

        result.carried_riders.push(riders[idx].id);
    }

    result.moved = true;
    result.ltime_delta = dt;
    result
}

fn is_stuck(world: &UnifiedWorld, rider: &PusherRider, profile: &PusherProfile) -> bool {
    let tp = TraceProfile::aabb(rider.mins, rider.maxs, profile.rider_trace_mask)
        .with_pass(Some(rider.id), None)
        .with_ignore_non_bsp(rider.nonsolid_or_trigger);
    let tr = world.trace(rider.origin, rider.origin, &tp);
    tr.start_solid || tr.all_solid
}

fn sync_rider_entity(world: &mut UnifiedWorld, rider: &PusherRider) {
    if let Some(ent) = world.entity_mut(rider.id) {
        ent.origin = rider.origin;
        ent.mins = rider.mins;
        ent.maxs = rider.maxs;
    }
}
