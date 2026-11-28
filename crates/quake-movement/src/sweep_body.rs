// SPDX-License-Identifier: GPL-2.0-or-later
//! Swept-body solver + collision policies.
//! Port of `src/movement/swept-body.ts`, including the `paired`
//! plane-response used by Q3 `slide-move.ts` ([`sweep_body_paired`]),
//! with the Q2 policy from `src/movement/q2/swept.ts` and the Q3
//! policy from `src/movement/q3/slide-move.ts`.
//!
//! Divergences: TS `samePlane` is object identity; here planes are
//! compared by parallel normals. Slide-clip uses `slide_clip`, whose
//! overbounce matches `clipVelocity`. The "removed" stop (entity
//! released mid-sweep) has no counterpart: callers own the entity
//! lifetime here.

use quake_contracts::math::Vec3;
use quake_core::math::{add3, cross3, dot3, scale3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SweepStop {
    Complete,
    Solid,
    PlaneLimit,
    CreaseBlocked,
    Reversed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllSolidVelocity {
    Zero,
    ZeroZ,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionPolicy {
    pub stop_on_start_solid: bool,
    /// true = keep the initial velocity as the clip basis ("initial");
    /// false = take each bump's pre-trace velocity ("last-progress").
    pub original_velocity_initial: bool,
    pub all_solid_velocity: AllSolidVelocity,
    /// true = clip the previous candidate each plane ("sequential").
    pub candidate_sequential: bool,
    /// true = crease projects "last-candidate"; false = "current".
    pub crease_last_candidate: bool,
    /// Overbounce factor (`1.0` Q1/QW, `1.01` Q2, `1.001` Q3).
    pub overbounce: f32,
    /// true = Q3 sign-aware `q3_clip_velocity` (no `< 0.1` zeroing);
    /// false = Q1/QW/Q2 `clip_velocity` with `0.1` stop epsilon.
    pub q3_clip: bool,
}

impl CollisionPolicy {
    /// Q1: `SV_FlyMove` in `WinQuake/sv_phys.c`.
    pub fn q1() -> Self {
        Self {
            stop_on_start_solid: false,
            original_velocity_initial: false,
            all_solid_velocity: AllSolidVelocity::Zero,
            candidate_sequential: false,
            crease_last_candidate: false,
            overbounce: 1.0,
            q3_clip: false,
        }
    }

    /// Q2: `collisionPolicy` in `q2/swept.ts`.
    pub fn q2() -> Self {
        Self {
            stop_on_start_solid: false,
            original_velocity_initial: true,
            all_solid_velocity: AllSolidVelocity::ZeroZ,
            candidate_sequential: true,
            crease_last_candidate: true,
            overbounce: 1.01,
            q3_clip: false,
        }
    }

    /// Q3: `collisionPolicy` in `q3/slide-move.ts`.
    pub fn q3() -> Self {
        Self {
            stop_on_start_solid: false,
            original_velocity_initial: true,
            all_solid_velocity: AllSolidVelocity::ZeroZ,
            candidate_sequential: false,
            crease_last_candidate: false,
            overbounce: crate::q3_slide_kernels::Q3_OVERBOUNCE,
            q3_clip: true,
        }
    }
}

fn clip_with_policy(velocity: Vec3, normal: Vec3, policy: &CollisionPolicy) -> Vec3 {
    if policy.q3_clip {
        let out = crate::q3_slide_kernels::q3_clip_velocity(
            [velocity.x as f64, velocity.y as f64, velocity.z as f64],
            [normal.x as f64, normal.y as f64, normal.z as f64],
            policy.overbounce as f64,
        );
        Vec3 {
            x: out[0] as f32,
            y: out[1] as f32,
            z: out[2] as f32,
        }
    } else {
        crate::walk::clip_velocity(velocity, normal, policy.overbounce)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BodyTrace {
    pub fraction: f32,
    pub end: Vec3,
    pub normal: Vec3,
    pub all_solid: bool,
    pub start_solid: bool,
}

/// Parallel planes count as the same plane (divergence from TS identity).
fn same_plane(a: Vec3, b: Vec3) -> bool {
    dot3(a, b) > 0.999999
}

fn advance(origin: Vec3, time: f32, velocity: Vec3) -> Vec3 {
    add3(origin, scale3(velocity, time))
}

/// Runs the swept solver, mutating `origin` and `velocity`.
/// `trace` must return the fraction of `elapsed` traveled before the hit.
pub fn sweep_body(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    elapsed: f32,
    policy: &CollisionPolicy,
    stop_when_still: bool,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> SweepStop {
    let primal = *velocity;
    let mut original = *velocity;
    let mut remaining = elapsed;
    let mut planes: Vec<Vec3> = Vec::new();
    for _ in 0..4 {
        if stop_when_still && velocity.x == 0.0 && velocity.y == 0.0 && velocity.z == 0.0 {
            break;
        }
        let bump = trace(*origin, advance(*origin, remaining, *velocity));
        if bump.all_solid || (policy.stop_on_start_solid && bump.start_solid) {
            if policy.all_solid_velocity == AllSolidVelocity::ZeroZ {
                velocity.z = 0.0;
            } else {
                *velocity = Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                };
            }
            return SweepStop::Solid;
        }
        if bump.fraction > 0.0 {
            *origin = bump.end;
            if !policy.original_velocity_initial {
                original = *velocity;
            }
            planes.clear();
        }
        if bump.fraction == 1.0 {
            break;
        }
        remaining -= remaining * bump.fraction;
        if planes.len() >= 5 {
            *velocity = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            return SweepStop::PlaneLimit;
        }
        let normal = bump.normal;
        planes.push(normal);
        let current = *velocity;
        let mut chosen: Option<Vec3> = None;
        let mut last_candidate = current;
        for &plane in planes.iter() {
            let basis = if policy.candidate_sequential {
                last_candidate
            } else {
                original
            };
            let candidate = clip_with_policy(basis, plane, policy);
            last_candidate = candidate;
            if planes
                .iter()
                .all(|other| same_plane(*other, plane) || dot3(candidate, *other) >= 0.0)
            {
                chosen = Some(candidate);
                break;
            }
        }
        let result = match chosen {
            Some(candidate) => candidate,
            None => {
                if planes.len() != 2 {
                    *velocity = Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    };
                    return SweepStop::CreaseBlocked;
                }
                let direction = cross3(planes[0], planes[1]);
                let basis = if policy.crease_last_candidate {
                    last_candidate
                } else {
                    current
                };
                scale3(direction, dot3(direction, basis))
            }
        };
        if dot3(result, primal) <= 0.0 {
            *velocity = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            return SweepStop::Reversed;
        }
        *velocity = result;
    }
    SweepStop::Complete
}

/// Paired plane-response inputs (Q3 `slide-move.ts` `planeResponse`).
#[derive(Clone, Debug)]
pub struct PairedResponse {
    /// Seed planes (ground normal, then normalized velocity).
    pub seeds: Vec<Vec3>,
    pub enter_threshold: f32,
    /// End velocity when gravity is applied by the caller.
    pub end_velocity: Vec3,
    /// Duplicate-plane threshold (`duplicatePlane.threshold`, 0.99 in
    /// slide-move): a bump whose normal duplicates an accumulated
    /// plane adds the normal to velocity and skips the clip.
    pub duplicate_threshold: Option<f32>,
}

/// Paired variant used by Q3 `slideMove`: picks the velocity against
/// the first plane whose clip stays out of the others, with crease
/// projection onto the cross direction. Planes accumulate across bumps
/// (TS `sweepBody` only clears them in the single-plane path);
/// `impact_speed` is the max impact speed (TS `impactSpeed` callback).
/// Returns `(stop, bumped)` where `bumped` matches `PM_SlideMove`'s
/// `bumpcount != 0` (or early solid/limit/crease return).
pub fn sweep_body_paired(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    end_velocity: &mut Vec3,
    elapsed: f32,
    paired: &PairedResponse,
    policy: &CollisionPolicy,
    stop_when_still: bool,
    impact_speed: &mut f32,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> (SweepStop, bool) {
    let mut remaining = elapsed;
    let mut planes = paired.seeds.clone();
    let mut bump_count = 0usize;
    for _ in 0..4 {
        if stop_when_still && velocity.x == 0.0 && velocity.y == 0.0 && velocity.z == 0.0 {
            break;
        }
        let bump = trace(*origin, advance(*origin, remaining, *velocity));
        if bump.all_solid || (policy.stop_on_start_solid && bump.start_solid) {
            if policy.all_solid_velocity == AllSolidVelocity::ZeroZ {
                velocity.z = 0.0;
            } else {
                *velocity = Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                };
            }
            return (SweepStop::Solid, true);
        }
        if bump.fraction > 0.0 {
            *origin = bump.end;
        }
        if bump.fraction == 1.0 {
            break;
        }
        bump_count += 1;
        remaining -= remaining * bump.fraction;
        if planes.len() >= 5 {
            *velocity = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            return (SweepStop::PlaneLimit, true);
        }
        let normal = bump.normal;
        if let Some(threshold) = paired.duplicate_threshold {
            if planes.iter().any(|plane| dot3(normal, *plane) > threshold) {
                *velocity = add3(*velocity, normal);
                continue;
            }
        }
        planes.push(normal);
        let current = *velocity;
        let mut chosen: Option<Vec3> = None;
        for (index, &plane) in planes.iter().enumerate() {
            let into = dot3(current, plane);
            if into >= paired.enter_threshold {
                continue;
            }
            *impact_speed = impact_speed.max(-into);
            let mut clipped = clip_with_policy(current, plane, policy);
            let mut end_clipped = clip_with_policy(*end_velocity, plane, policy);
            for (second_index, &second) in planes.iter().enumerate() {
                if second_index == index || dot3(clipped, second) >= paired.enter_threshold {
                    continue;
                }
                clipped = clip_with_policy(clipped, second, policy);
                end_clipped = clip_with_policy(end_clipped, second, policy);
                if dot3(clipped, plane) >= 0.0 {
                    continue;
                }
                let direction0 = cross3(plane, second);
                let length = (direction0.x * direction0.x
                    + direction0.y * direction0.y
                    + direction0.z * direction0.z)
                    .sqrt();
                if length == 0.0 {
                    continue;
                }
                let direction = scale3(direction0, 1.0 / length);
                clipped = scale3(direction, dot3(direction, current));
                end_clipped = scale3(direction, dot3(direction, *end_velocity));
                if planes.iter().enumerate().any(|(third_index, &third)| {
                    third_index != index
                        && third_index != second_index
                        && dot3(clipped, third) < paired.enter_threshold
                }) {
                    *velocity = Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    };
                    return (SweepStop::CreaseBlocked, true);
                }
            }
            chosen = Some(clipped);
            *end_velocity = end_clipped;
            break;
        }
        if let Some(next) = chosen {
            *velocity = next;
        }
    }
    (SweepStop::Complete, bump_count > 0)
}
