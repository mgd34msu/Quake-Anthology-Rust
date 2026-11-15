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
use quake_core::math::{add3, cross3, dot3, normalize3_or_zero, scale3};

use crate::slide::slide_clip;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

impl CollisionPolicy {
    /// Q2: `collisionPolicy` in `q2/swept.ts`.
    pub fn q2() -> Self {
        Self {
            stop_on_start_solid: false,
            original_velocity_initial: true,
            all_solid_velocity: AllSolidVelocity::ZeroZ,
            candidate_sequential: true,
            crease_last_candidate: true,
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
        }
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
            let candidate = slide_clip(basis, plane);
            last_candidate = candidate;
            if planes
                .iter()
                .all(|other| same_plane(*other, plane) || dot3(candidate, *other) >= 0.0)
            {
                chosen = Some(candidate);
                break;
            }
        }
        let mut result = match chosen {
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
) -> SweepStop {
    let mut remaining = elapsed;
    let mut planes = paired.seeds.clone();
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
            let mut clipped = slide_clip(current, plane);
            let mut end_clipped = slide_clip(*end_velocity, plane);
            for (second_index, &second) in planes.iter().enumerate() {
                if second_index == index || dot3(clipped, second) >= paired.enter_threshold {
                    continue;
                }
                clipped = slide_clip(clipped, second);
                end_clipped = slide_clip(end_clipped, second);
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
                    return SweepStop::CreaseBlocked;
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
    SweepStop::Complete
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    /// Trace against the wall `x + 5` (normal (-1, 0, 0)).
    fn wall(x: f32) -> impl FnMut(Vec3, Vec3) -> BodyTrace {
        move |start: Vec3, end: Vec3| {
            if end.x > x && start.x <= x {
                let fraction = (x - start.x) / (end.x - start.x);
                let point = advance(
                    start,
                    fraction * 1.0,
                    Vec3 {
                        x: end.x - start.x,
                        y: end.y - start.y,
                        z: end.z - start.z,
                    },
                );
                BodyTrace {
                    fraction,
                    end: point,
                    normal: vec3(-1.0, 0.0, 0.0),
                    all_solid: false,
                    start_solid: false,
                }
            } else if start.x > x {
                BodyTrace {
                    fraction: 0.0,
                    end: start,
                    normal: vec3(-1.0, 0.0, 0.0),
                    all_solid: false,
                    start_solid: false,
                }
            } else {
                BodyTrace {
                    fraction: 1.0,
                    end,
                    normal: vec3(0.0, 0.0, 1.0),
                    all_solid: false,
                    start_solid: false,
                }
            }
        }
    }

    #[test]
    fn stops_at_wall_and_slides() {
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(100.0, 50.0, 0.0);
        let mut trace = wall(5.0);
        let stop = sweep_body(
            &mut origin,
            &mut velocity,
            1.0,
            &CollisionPolicy::q2(),
            false,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        // Overbounce (1.001) parks the stop a hair behind the wall.
        assert!((origin.x - 5.0).abs() < 0.1);
        assert!(origin.y > 0.0);
        assert!(velocity.x.abs() < 0.5);
    }

    #[test]
    fn free_flight_completes() {
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(10.0, 0.0, 0.0);
        let mut trace = wall(1000.0);
        let stop = sweep_body(
            &mut origin,
            &mut velocity,
            1.0,
            &CollisionPolicy::q3(),
            false,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        assert!((origin.x - 10.0).abs() < 0.01);
    }

    #[test]
    fn paired_wall_keeps_slide() {
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(100.0, 50.0, 0.0);
        let mut end_velocity = vec3(100.0, 50.0, -20.0);
        let paired = PairedResponse {
            seeds: vec![],
            enter_threshold: 0.1,
            end_velocity,
            duplicate_threshold: Some(0.99),
        };
        let mut impact = 0.0;
        let mut trace = wall(5.0);
        let stop = sweep_body_paired(
            &mut origin,
            &mut velocity,
            &mut end_velocity,
            1.0,
            &paired,
            &CollisionPolicy::q3(),
            false,
            &mut impact,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        assert!((origin.x - 5.0).abs() < 0.1);
        assert!(origin.y > 0.0);
        assert!(velocity.x.abs() < 0.5);
    }

    #[test]
    fn paired_planes_persist_across_bumps() {
        // Corner: x-wall at 5 (f=0.5), then y-wall at 5 (f=0.5), then free.
        // TS keeps accumulated planes across bumps in paired mode; the
        // second bump must clip against the x-plane too, so v.x ends at
        // ~0 (not -0.1 from a single-plane clip).
        let mut calls = 0;
        let mut trace = |start: Vec3, end: Vec3| {
            calls += 1;
            match calls {
                1 => BodyTrace {
                    fraction: 0.5,
                    end: vec3(5.0, start.y + (end.y - start.y) * 0.5, start.z),
                    normal: vec3(-1.0, 0.0, 0.0),
                    all_solid: false,
                    start_solid: false,
                },
                2 => BodyTrace {
                    fraction: 0.5,
                    end: vec3(start.x, 5.0, start.z),
                    normal: vec3(0.0, -1.0, 0.0),
                    all_solid: false,
                    start_solid: false,
                },
                _ => BodyTrace {
                    fraction: 1.0,
                    end,
                    normal: vec3(0.0, 0.0, 1.0),
                    all_solid: false,
                    start_solid: false,
                },
            }
        };
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(100.0, 100.0, 0.0);
        let mut end_velocity = vec3(100.0, 100.0, -20.0);
        let paired = PairedResponse {
            seeds: vec![normalize3_or_zero(velocity)],
            enter_threshold: 0.1,
            end_velocity,
            duplicate_threshold: Some(0.99),
        };
        let mut impact = 0.0;
        let stop = sweep_body_paired(
            &mut origin,
            &mut velocity,
            &mut end_velocity,
            1.0,
            &paired,
            &CollisionPolicy::q3(),
            false,
            &mut impact,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        assert!(
            velocity.x.abs() < 0.05,
            "v.x={} kept first plane",
            velocity.x
        );
        assert!(
            velocity.y.abs() < 0.05,
            "v.y={} clipped second plane",
            velocity.y
        );
    }

    #[test]
    fn paired_duplicate_plane_recovers() {
        // Same normal twice: duplicate-plane recover adds the normal to
        // velocity (0.99 threshold) instead of clipping a second time.
        let mut calls = 0;
        let mut trace = |start: Vec3, end: Vec3| {
            calls += 1;
            if calls <= 2 {
                BodyTrace {
                    fraction: 0.0,
                    end: start,
                    normal: vec3(-1.0, 0.0, 0.0),
                    all_solid: false,
                    start_solid: false,
                }
            } else {
                BodyTrace {
                    fraction: 1.0,
                    end,
                    normal: vec3(0.0, 0.0, 1.0),
                    all_solid: false,
                    start_solid: false,
                }
            }
        };
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(100.0, 0.0, 0.0);
        let mut end_velocity = vec3(100.0, 0.0, 0.0);
        let paired = PairedResponse {
            seeds: vec![],
            enter_threshold: 0.1,
            end_velocity,
            duplicate_threshold: Some(0.99),
        };
        let mut impact = 0.0;
        let stop = sweep_body_paired(
            &mut origin,
            &mut velocity,
            &mut end_velocity,
            1.0,
            &paired,
            &CollisionPolicy::q3(),
            false,
            &mut impact,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        // bump1 clip -> ~-0.1; bump2 duplicate -> adds (-1,0,0) -> ~-1.1
        assert!((velocity.x - (-1.1)).abs() < 0.05, "v.x={}", velocity.x);
    }

    #[test]
    fn paired_tracks_impact_speed() {
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(100.0, 50.0, 0.0);
        let mut end_velocity = vec3(100.0, 50.0, -20.0);
        let paired = PairedResponse {
            seeds: vec![],
            enter_threshold: 0.1,
            end_velocity,
            duplicate_threshold: Some(0.99),
        };
        let mut impact = 0.0;
        let mut trace = wall(5.0);
        let stop = sweep_body_paired(
            &mut origin,
            &mut velocity,
            &mut end_velocity,
            1.0,
            &paired,
            &CollisionPolicy::q3(),
            false,
            &mut impact,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        assert!(impact > 90.0, "impact={impact}");
    }

    #[test]
    fn paired_ignores_start_solid_with_q3_policy() {
        // Q3 stopOnStartSolid=false: a start-solid (not all-solid) trace
        // proceeds instead of stopping solid.
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(10.0, 0.0, 0.0);
        let mut end_velocity = vec3(10.0, 0.0, 0.0);
        let paired = PairedResponse {
            seeds: vec![],
            enter_threshold: 0.1,
            end_velocity,
            duplicate_threshold: Some(0.99),
        };
        let mut impact = 0.0;
        let mut trace = |start: Vec3, end: Vec3| BodyTrace {
            fraction: 1.0,
            end,
            normal: vec3(0.0, 0.0, 1.0),
            all_solid: false,
            start_solid: true,
        };
        let stop = sweep_body_paired(
            &mut origin,
            &mut velocity,
            &mut end_velocity,
            1.0,
            &paired,
            &CollisionPolicy::q3(),
            false,
            &mut impact,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Complete);
        assert_eq!(velocity.x, 10.0);
    }

    #[test]
    fn all_solid_zeroes_z_only() {
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(50.0, 50.0, 50.0);
        let mut trace = |start: Vec3, _end: Vec3| BodyTrace {
            fraction: 0.0,
            end: start,
            normal: vec3(-1.0, 0.0, 0.0),
            all_solid: true,
            start_solid: true,
        };
        let stop = sweep_body(
            &mut origin,
            &mut velocity,
            1.0,
            &CollisionPolicy::q2(),
            false,
            &mut trace,
        );
        assert_eq!(stop, SweepStop::Solid);
        assert_eq!(velocity.z, 0.0);
        assert_eq!(velocity.x, 50.0);
    }
}
