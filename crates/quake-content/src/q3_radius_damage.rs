// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 radius damage over `EntityPool`. Port of
//! `src/content/q3/base/game/radius-damage.ts` (`q3CanDamage` +
//! `q3RadiusDamage`): clamped radius falloff, axis-clearance distance,
//! trace-to-center/corners visibility, and the damage loop over in-use
//! pool entities. `EntityPool` entities carry no absbounds, so each
//! candidate is treated as a point at its origin (mins == maxs, as in
//! `q3_weapon::kamikaze_area_live`); callers with real bounds should
//! migrate to `q3_grapple::can_damage` with explicit `mins`/`maxs`.
//! Without a world trace, `q3_radius_damage_live` treats every candidate
//! as visible; `q3_radius_damage_live_with_trace` threads a caller trace
//! closure through `q3CanDamage`.

use crate::game_state::{EntityPool, MAX_CLIENTS};
use crate::q3_grapple::{
    can_damage, radius_amount, radius_clamped, radius_direction, radius_distance, radius_points,
};

pub use crate::q3_grapple::can_damage as q3_can_damage;

fn entity_origin(entity: &crate::game_state::GameEntity) -> [f64; 3] {
    [
        entity.origin.x as f64,
        entity.origin.y as f64,
        entity.origin.z as f64,
    ]
}

fn damageable_candidate(entity: &crate::game_state::GameEntity, slot: usize) -> bool {
    entity.inuse && (entity.takedamage || slot < MAX_CLIENTS)
}

/// `q3CanDamage` over `EntityPool`: bounds are the candidate's point
/// origin, so the center trace ends at the origin and corners land at
/// `origin + (+/-15, +/-15, 0)`. `trace` returns `(fraction, hit_slot)`
/// exactly as in `q3_grapple::can_damage`.
pub fn q3_can_damage_entity<F>(
    pool: &EntityPool,
    actor_slot: usize,
    origin: [f64; 3],
    trace: &mut F,
) -> bool
where
    F: FnMut([f64; 3], [f64; 3]) -> (f64, Option<usize>),
{
    match pool.entities.get(actor_slot) {
        Some(entity) => {
            let point = entity_origin(entity);
            can_damage(origin, point, point, actor_slot, trace)
        }
        None => false,
    }
}

/// `q3RadiusDamage` over `EntityPool` without occlusion (always-visible
/// trace). Returns `true` when any client-slot candidate took damage.
pub fn q3_radius_damage_live(
    pool: &mut EntityPool,
    origin: [f64; 3],
    amount: f64,
    radius: f64,
    ignore: Option<usize>,
) -> bool {
    let mut always_clear =
        |_start: [f64; 3], _end: [f64; 3]| -> (f64, Option<usize>) { (1.0, None) };
    q3_radius_damage_live_with_trace(pool, origin, amount, radius, ignore, &mut always_clear)
}

/// `q3RadiusDamage` over `EntityPool` with a caller-supplied visibility
/// trace threaded through `q3CanDamage` center/corners checks.
pub fn q3_radius_damage_live_with_trace<F>(
    pool: &mut EntityPool,
    origin: [f64; 3],
    amount: f64,
    radius: f64,
    ignore: Option<usize>,
    trace: &mut F,
) -> bool
where
    F: FnMut([f64; 3], [f64; 3]) -> (f64, Option<usize>),
{
    let radius = radius_clamped(radius);
    let amount = radius_amount(amount);
    struct Candidate {
        slot: usize,
        points: i32,
        target_origin: [f64; 3],
        direction: [f64; 3],
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for (slot, entity) in pool.entities.iter().enumerate() {
        if Some(slot) == ignore || !damageable_candidate(entity, slot) {
            continue;
        }
        let target_origin = entity_origin(entity);
        let distance = radius_distance(origin, target_origin, target_origin);
        if distance >= radius {
            continue;
        }
        if !q3_can_damage_entity(pool, slot, origin, trace) {
            continue;
        }
        let points = radius_points(amount, distance, radius);
        let direction = radius_direction(target_origin, origin);
        candidates.push(Candidate {
            slot,
            points,
            target_origin,
            direction,
        });
    }
    let mut hit_client = false;
    for candidate in candidates {
        if candidate.slot < MAX_CLIENTS {
            hit_client = true;
        }
        if candidate.slot < pool.entities.len() {
            let entity = &mut pool.entities[candidate.slot];
            entity.health = entity.health.wrapping_sub(candidate.points);
        }
        if candidate.slot < MAX_CLIENTS && candidate.slot < pool.clients.len() {
            pool.clients[candidate.slot].damage_from = quake_contracts::math::Vec3 {
                x: candidate.direction[0] as f32,
                y: candidate.direction[1] as f32,
                z: candidate.direction[2] as f32,
            };
            let _ = candidate.target_origin;
        }
    }
    hit_client
}
