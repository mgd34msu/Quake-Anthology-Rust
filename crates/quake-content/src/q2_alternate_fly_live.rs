// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 alternate-fly live dispatch. Port of the live layer of
//! `src/content/q2/foundation/monsters/alternate-fly-state.ts`
//! (`Q2AlternateFlyState`, `createAlternateFlyState`) and
//! `src/content/q2/foundation/monsters/alternate-fly.ts`
//! (`steerQ2AlternateFly`, `alternateFlyStep`) over the existing
//! monster-director seams.
//!
//! Pure vector math stays in `q2_alternate_fly` (normal/yaw/pitch/slerp/
//! hover sampling) and `q2_fly` (deadline/fit/mask kernels); checkpoint
//! capture/restore stays in `q2_monster_checkpoint`. This module owns
//! only the live factory and the steer/step services that execute over
//! the injected [`AlternateFlyHost`] trace/random services. Director
//! wiring (`q2_monster_director::fly_steer` is still the classic
//! yaw-only probe) and trace `ignore` binding stay host-side.
//!
//! Related: `q2_monster_director` (`alternate_fly` flag on
//! `MonsterState`, `fly_steer` is the classic yaw-only probe),
//! `q2_monsters` (rerelease fly tuning), `q2_rogue_flyer`.

use crate::q2_monster_checkpoint::SavedAlternateFlyState;

/// Binary32 rounding (`alternate-fly.ts` `f = Math.fround`).
fn f(x: f64) -> f64 {
    (x as f32) as f64
}
/// TS `minimum`: `b < a ? b : a` (NaN `b` yields `a`).
fn minimum(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}
/// TS `maximum`: `a < b ? b : a`.
fn maximum(a: f64, b: f64) -> f64 {
    if a < b {
        b
    } else {
        a
    }
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(f(f(a[0] * b[0]) + f(a[1] * b[1])) + f(a[2] * b[2]))
}
fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}
fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}
fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}
/// Component-wise product (TS `scaled`).
fn vscaled(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] * b[0]), f(a[1] * b[1]), f(a[2] * b[2])]
}

// ---------------------------------------------------------------------------
// Live state factory (`alternate-fly-state.ts` `createAlternateFlyState`).
// ---------------------------------------------------------------------------

/// Live fly-state type alias. The persisted shape
/// (`q2_monster_checkpoint::SavedAlternateFlyState`) is field-identical
/// to the live `Q2AlternateFlyState`; the alias keeps intent explicit.
pub type Q2AlternateFlyState = SavedAlternateFlyState;

/// `createAlternateFlyState`: all-zero fly state (rerelease fly fields
/// start unset; `pathing` is `None`).
pub fn create_alternate_fly_state() -> Q2AlternateFlyState {
    SavedAlternateFlyState {
        alternate_fly: false,
        fly_min_distance: 0.0,
        fly_max_distance: 0.0,
        fly_acceleration: 0.0,
        fly_speed: 0.0,
        fly_ideal_position: [0.0, 0.0, 0.0],
        fly_position_time: 0.0,
        fly_buzzard: false,
        fly_above: false,
        fly_pinned: false,
        fly_thrusters: false,
        fly_recovery_time: 0.0,
        fly_recovery_direction: [0.0, 0.0, 0.0],
        hint_path: false,
        pathing: None,
    }
}

/// Default fly tuning for a newly admitted monster: factory state with
/// the alternate-fly switch off until the director enables it by kind.
/// Pure alias over [`create_alternate_fly_state`]; hosts overlay species
/// tuning afterwards.
pub fn default_alternate_fly_state() -> Q2AlternateFlyState {
    create_alternate_fly_state()
}

/// Monster admission gate: rerelease flyers start with `alternate_fly`
/// on. Mirrors `q2_monster_director` setting `alternate_fly` from
/// `locomotion == Fly` at spawn.
pub fn alternate_fly_for_locomotion(is_fly: bool) -> bool {
    is_fly
}

// ---------------------------------------------------------------------------
// Steer/step services (`alternate-fly.ts` `steerQ2AlternateFly` /
// `alternateFlyStep`). Trace/random/point-contents stay host services;
// this module composes the pure `q2_alternate_fly` / `q2_fly` kernels.
// ---------------------------------------------------------------------------

/// Alternate-fly input (host-supplied body/enemy/goal snapshot).
#[derive(Clone, Debug, PartialEq)]
pub struct AlternateFlyInput {
    pub state: Q2AlternateFlyState,
    pub body_origin: [f64; 3],
    pub body_velocity: [f64; 3],
    pub body_angles: [f64; 3],
    pub body_bounds: ([f64; 3], [f64; 3]),
    pub enemy: Option<([f64; 3], [f64; 3])>,
    pub goal: Option<[f64; 3]>,
    pub flags: i32,
    pub now: f64,
    pub frame_seconds: f64,
    pub medic: bool,
    pub combat_point: bool,
    pub has_sound_target: bool,
    pub lost_sight: bool,
    pub manual_steering: bool,
    pub water_level: i32,
    pub ideal_yaw: f64,
}

/// Steer outcome (`Q2AlternateFlyResult`).
#[derive(Clone, Debug, PartialEq)]
pub enum AlternateFlyResult {
    /// NaN/invalid velocity — host falls back to the shared physics step.
    Fallback,
    /// Steered velocity (+ pitch; `None` only on the swimming /
    /// no-target velocity holds, `Some(0)` on the untracked main path).
    Steered {
        velocity: [f64; 3],
        pitch: Option<f64>,
    },
}

/// Steer dispatch over the pure kernels. Order preserved from TS:
/// swimming early-out, ideal-position refresh, target select, fit
/// trace, obstruction dodge, water avoidance, slerp turn, speed step,
/// buzzard pitch. Trace/random are injected via the host trait so the
/// kernel stays pure and testable.
pub trait AlternateFlyHost {
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        bounds: Option<([f64; 3], [f64; 3])>,
        mask: i32,
    ) -> Trace {
        let _ = (start, end, bounds, mask);
        Trace {
            fraction: 1.0,
            end,
            all_solid: false,
            source_normal: [0.0, 0.0, 0.0],
            source_normal_z: 0.0,
        }
    }
    /// Shared rerelease random stream presence. `alternateFlyStep`
    /// throws when the host provides none; hosts without the stream
    /// return `false` so the step reports [`ALTERNATE_FLY_RANDOM_ERROR`].
    fn has_rerelease_random(&self) -> bool {
        true
    }
    fn point_contents(&self, point: [f64; 3]) -> i32 {
        let _ = point;
        0
    }
    fn visible_enemy(&self) -> bool {
        true
    }
    fn random_float(&self, min: f64, max: f64) -> f64 {
        let _ = (min, max);
        (min + max) * 0.5
    }
    fn time_milliseconds(&self, min_ms: i64, max_ms: i64) -> i64 {
        let _ = (min_ms, max_ms);
        min_ms
    }
}

/// Minimal trace shape for the live services.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub all_solid: bool,
    /// TS `TraceResult.sourcePlane.normal` (obstruction dodge fallback).
    pub source_normal: [f64; 3],
    pub source_normal_z: f64,
}

/// `alternateFlyStep` missing-stream throw message.
pub const ALTERNATE_FLY_RANDOM_ERROR: &str =
    "Rerelease alternate flying requires the shared rerelease random stream";
/// `alternateFlyStep` `visibleEnemy` trace mask (`1 | 8 | 16`).
pub const VISIBLE_TRACE_MASK: i32 = 1 | 8 | 16;
/// `alternateFlyStep` enemy view-height default (`?? 22`).
pub const DEFAULT_ENEMY_VIEW_HEIGHT: f64 = 22.0;

/// `alternateFlyStep` `visibleEnemy` closure: eye-to-eye trace from
/// `origin + viewHeight` to the enemy eye (`enemy_view_height`
/// defaults to 22), visible iff the trace completes (`fraction === 1`).
/// Hosts bind `ignore: actor id` inside their `trace` implementation.
pub fn visible_enemy_by_trace(
    host: &dyn AlternateFlyHost,
    body_origin: [f64; 3],
    view_height: f64,
    enemy_origin: [f64; 3],
    enemy_view_height: Option<f64>,
) -> bool {
    let start = vadd(body_origin, [0.0, 0.0, view_height]);
    let end = vadd(
        enemy_origin,
        [
            0.0,
            0.0,
            enemy_view_height.unwrap_or(DEFAULT_ENEMY_VIEW_HEIGHT),
        ],
    );
    host.trace(start, end, None, VISIBLE_TRACE_MASK).fraction == 1.0
}

/// `steerQ2AlternateFly` over the injected host. Returns `Fallback`
/// on NaN velocity/direction (host then runs the classic step).
pub fn steer_q2_alternate_fly(
    input: &mut AlternateFlyInput,
    host: &dyn AlternateFlyHost,
) -> AlternateFlyResult {
    let swimming = (input.flags & 2) != 0;
    // Swimming above full submersion holds the current velocity.
    if swimming && input.water_level < 3 {
        return AlternateFlyResult::Steered {
            velocity: input.body_velocity,
            pitch: None,
        };
    }
    // Ideal-position refresh (deadline, or pinned with sight lost;
    // `visible_enemy` stays short-circuited as in TS).
    if input.state.fly_position_time <= input.now
        || (input.enemy.is_some() && input.state.fly_pinned && !host.visible_enemy())
    {
        input.state.fly_pinned = false;
        let offset_ms = host.time_milliseconds(3000, 10000);
        input.state.fly_position_time = crate::q2_fly::fly_deadline(input.now, offset_ms);
        input.state.fly_ideal_position = ideal_hover(input, host);
    }
    let (direction, length) = crate::q2_alternate_fly::normal(input.body_velocity);
    if direction[0].is_nan() || direction[1].is_nan() || direction[2].is_nan() {
        return AlternateFlyResult::Fallback;
    }
    let mut current_speed = length;
    // Target select (`targetVelocity` only leads on the enemy branch).
    let mut target_velocity = [0.0, 0.0, 0.0];
    let target: Option<[f64; 3]> = if let Some(pathing) = &input.state.pathing {
        Some(if pathing.traversal_pending {
            pathing.second_move_point
        } else {
            pathing.first_move_point
        })
    } else if let Some((e_origin, e_velocity)) = &input.enemy {
        if !input.combat_point && !input.has_sound_target && !input.lost_sight {
            target_velocity = *e_velocity;
            Some(*e_origin)
        } else {
            input.goal
        }
    } else {
        input.goal
    };
    let target = match target {
        None => {
            if current_speed > 0.0 {
                current_speed = maximum(0.0, f(current_speed - input.state.fly_acceleration));
            } else if current_speed < 0.0 {
                current_speed = minimum(0.0, f(current_speed + input.state.fly_acceleration));
            }
            let velocity = if current_speed == length {
                input.body_velocity
            } else {
                vscale(direction, current_speed)
            };
            return AlternateFlyResult::Steered {
                velocity,
                pitch: None,
            };
        }
        Some(t) => t,
    };
    let wanted_position = if input.state.fly_pinned {
        input.state.fly_ideal_position
    } else if input.state.pathing.is_some()
        || input.combat_point
        || input.has_sound_target
        || input.lost_sight
    {
        target
    } else {
        vadd(
            vadd(target, vscale(target_velocity, f(0.25))),
            input.state.fly_ideal_position,
        )
    };
    let fit = host.trace(
        target,
        wanted_position,
        Some(([-8.0, -8.0, -8.0], [8.0, 8.0, 8.0])),
        crate::q2_alternate_fly::SOLID_MASK,
    );
    let wanted_position = if fit.all_solid {
        wanted_position
    } else {
        fit.end
    };
    let mut difference = vsub(wanted_position, input.body_origin);
    if difference[2] > input.body_bounds.0[2] && difference[2] < input.body_bounds.1[2] {
        difference[2] = 0.0;
    }
    let (wanted_direction0, wanted_len) = crate::q2_alternate_fly::normal(difference);
    let mut wanted_direction = wanted_direction0;
    // ideal yaw tracking (director owns ideal_yaw when manual)
    if !input.manual_steering {
        let (dir, _) = crate::q2_alternate_fly::normal(vsub(target, input.body_origin));
        input.ideal_yaw = crate::q2_alternate_fly::yaw(dir);
    }
    // Obstruction trace; forward/right frame reused by dodge + speed.
    let accel = input.state.fly_acceleration;
    let obstruction_end = vadd(input.body_origin, vscale(wanted_direction, accel));
    let obstruction = host.trace(
        input.body_origin,
        obstruction_end,
        Some(input.body_bounds),
        crate::q2_alternate_fly::SOLID_MASK,
    );
    let pi = f(std::f64::consts::PI);
    let angle = f(input.body_angles[1] * f(f(pi * 2.0) / 360.0));
    let (sine, cosine) = (f(angle.sin()), f(angle.cos()));
    let forward = [cosine, sine, -0.0];
    let right = [sine, -cosine, -0.0];
    if obstruction.fraction < f(0.25) {
        wanted_direction = dodge_direction(
            input,
            host,
            wanted_position,
            wanted_direction,
            forward,
            right,
            obstruction.source_normal,
        );
    }
    // Turn factor + slerp (zero fly speed divides to inf/NaN as in TS;
    // `minimum(1, ..)` then yields 1).
    let direct = (input.state.fly_thrusters && !input.state.fly_pinned)
        || input.state.pathing.is_some()
        || input.combat_point
        || input.lost_sight;
    let turn_factor = if direct && dot(direction, wanted_direction) > 0.0 {
        f(0.45)
    } else {
        minimum(
            1.0,
            f(f(0.84) + f(f(0.08) * f(current_speed / input.state.fly_speed))),
        )
    };
    let mut final_direction = if direction[0] == 0.0 && direction[1] == 0.0 && direction[2] == 0.0 {
        wanted_direction
    } else {
        direction
    };
    if final_direction[0].is_nan() || final_direction[1].is_nan() || final_direction[2].is_nan() {
        return AlternateFlyResult::Fallback;
    }
    // Water avoidance
    let flying_flag = (input.flags & 1) != 0;
    let avoid_water = swimming || (flying_flag && input.water_level < 3);
    let ahead = vadd(input.body_origin, vscale(wanted_direction, current_speed));
    let water_ahead = avoid_water && (host.point_contents(ahead) & 32) != 0;
    let bad_direction = if swimming {
        !water_ahead
    } else {
        flying_flag && input.water_level < 3 && water_ahead
    };
    if bad_direction {
        if input.state.fly_recovery_time < input.now {
            let rx = host.random_float(-1.0, 1.0);
            let ry = host.random_float(-1.0, 1.0);
            let rz = host.random_float(-1.0, 1.0);
            let (dir, _) = crate::q2_alternate_fly::normal([rx, ry, rz]);
            input.state.fly_recovery_direction = dir;
            input.state.fly_recovery_time =
                ((input.now * 1000.0).round() as i64 + 1000) as f64 / 1000.0;
        }
        wanted_direction = input.state.fly_recovery_direction;
    }
    let nonzero = direction[0] != 0.0 || direction[1] != 0.0 || direction[2] != 0.0;
    if nonzero && turn_factor > 0.0 {
        let slerped =
            crate::q2_alternate_fly::slerp(direction, wanted_direction, f(1.0 - turn_factor));
        let (dir, _) = crate::q2_alternate_fly::normal(slerped);
        final_direction = dir;
    }
    // Speed factor (zero fly speed divides as in TS; see turn factor).
    let mut speed_factor = if input.enemy.is_none() || direct {
        1.0
    } else if dot(forward, wanted_direction) < -0.25 && nonzero {
        0.0
    } else {
        minimum(1.0, f(wanted_len / input.state.fly_speed))
    };
    if bad_direction {
        speed_factor = -speed_factor;
    }
    let accel_step = if dot(final_direction, wanted_direction) < f(0.25) {
        f(accel * 2.0)
    } else {
        accel
    };
    let wanted_speed = if input.manual_steering {
        0.0
    } else {
        f(input.state.fly_speed * speed_factor)
    };
    if current_speed > wanted_speed {
        current_speed = maximum(wanted_speed, f(current_speed - accel_step));
    } else if current_speed < wanted_speed {
        current_speed = minimum(wanted_speed, f(current_speed + accel_step));
    }
    if final_direction[0].is_nan()
        || final_direction[1].is_nan()
        || final_direction[2].is_nan()
        || current_speed.is_nan()
    {
        return AlternateFlyResult::Fallback;
    }
    // Pitch: TS `newPitch` defaults to 0 and the main path always
    // returns it (only the swimming / no-target holds return null).
    let mut new_pitch = 0.0;
    if input.enemy.is_some() && (input.state.fly_buzzard || input.medic) {
        let (dir, _) = crate::q2_alternate_fly::normal(vsub(input.body_origin, target));
        let mut desired = -crate::q2_alternate_fly::pitch(dir);
        if f(desired - input.body_angles[0]) > 180.0 {
            desired = f(desired - 360.0);
        }
        if f(desired - input.body_angles[0]) < -180.0 {
            desired = f(desired + 360.0);
        }
        new_pitch = f(input.body_angles[0]
            + f(f(f(input.frame_seconds) * 4.0) * f(desired - input.body_angles[0])));
    }
    AlternateFlyResult::Steered {
        velocity: vscale(final_direction, current_speed),
        pitch: Some(new_pitch),
    }
}

/// `alternateFlyStep` over the host body write. Calls
/// [`steer_q2_alternate_fly`] then writes velocity/pitch. Returns
/// `false` when the steer falls back (host keeps the classic step).
/// Velocity/pitch application stays with the host caller via the
/// returned plan; this validates the contract and never panics.
pub fn alternate_fly_step(
    input: &mut AlternateFlyInput,
    host: &dyn AlternateFlyHost,
) -> Option<AlternateFlyResult> {
    let result = steer_q2_alternate_fly(input, host);
    match result {
        AlternateFlyResult::Fallback => None,
        other => Some(other),
    }
}

/// Body write planned by `alternateFlyStep` (`game.move`): velocity
/// always; full angles only when the steer carried a pitch (TS moves
/// `{ velocity, angles: { ...body.angles, x: pitch } }`, else
/// `{ velocity }`).
#[derive(Clone, Debug, PartialEq)]
pub struct AlternateFlyMove {
    pub velocity: [f64; 3],
    pub angles: Option<[f64; 3]>,
}

/// `alternateFlyStep` move plan: the missing-stream throw becomes
/// `Err(ALTERNATE_FLY_RANDOM_ERROR)` (checked before steering, as in
/// TS), fallback becomes `Ok(None)` (TS `false`), and a steered
/// result becomes the [`AlternateFlyMove`] the host applies (TS
/// `true`). Body/enemy/goal reads arrive pre-assembled in
/// [`AlternateFlyInput`]; hosts compose `visible_enemy` from
/// [`visible_enemy_by_trace`].
pub fn alternate_fly_step_move(
    input: &mut AlternateFlyInput,
    host: &dyn AlternateFlyHost,
) -> Result<Option<AlternateFlyMove>, &'static str> {
    if !host.has_rerelease_random() {
        return Err(ALTERNATE_FLY_RANDOM_ERROR);
    }
    match steer_q2_alternate_fly(input, host) {
        AlternateFlyResult::Fallback => Ok(None),
        AlternateFlyResult::Steered { velocity, pitch } => Ok(Some(AlternateFlyMove {
            velocity,
            angles: pitch.map(|p| [p, input.body_angles[1], input.body_angles[2]]),
        })),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn ideal_hover(input: &AlternateFlyInput, host: &dyn AlternateFlyHost) -> [f64; 3] {
    // TS zero gate: (no enemy && !medic) || combat || sound || hint || pathing.
    if !crate::q2_alternate_fly::hover_allowed(
        input.enemy.is_some(),
        input.medic,
        input.combat_point,
        input.has_sound_target,
        input.state.hint_path,
        input.state.pathing.is_some(),
    ) {
        return [0.0, 0.0, 0.0];
    }
    // One draw each for theta, phi gather, distance — in TS order.
    let theta = host.random_float(0.0, f(2.0 * f(std::f64::consts::PI)));
    let gather = if input.state.fly_above {
        f(f(0.7) + host.random_float(0.0, f(0.3)))
    } else if input.state.fly_buzzard || input.medic {
        host.random_float(0.0, 1.0)
    } else {
        f(host.random_float(-1.0, 1.0) * f(0.06))
    };
    let phi = f(gather.acos());
    let distance = host.random_float(input.state.fly_min_distance, input.state.fly_max_distance);
    crate::q2_alternate_fly::hover_offset(theta, phi, distance)
}

fn dodge_direction(
    input: &AlternateFlyInput,
    host: &dyn AlternateFlyHost,
    wanted_position: [f64; 3],
    wanted_direction: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    source_normal: [f64; 3],
) -> [f64; 3] {
    // Visibility probes run toward the wanted *position* (TS
    // `wantedPosition`), top/bottom first, then left/right.
    let origin = input.body_origin;
    let bounds = input.body_bounds;
    let mask = crate::q2_alternate_fly::SOLID_MASK;
    let visible_position = |height: f64, end_height: f64| -> bool {
        let start = vadd(origin, [0.0, 0.0, height]);
        host.trace(start, wanted_position, None, mask).fraction == 1.0
            && host
                .trace(
                    origin,
                    vadd(origin, [0.0, 0.0, end_height]),
                    Some(bounds),
                    mask,
                )
                .fraction
                == 1.0
    };
    let accel = input.state.fly_acceleration;
    let bottom_visible = visible_position(bounds.0[2], f(bounds.0[2] - accel));
    let top_visible = visible_position(bounds.1[2], f(bounds.1[2] + accel));
    let dodged = if bottom_visible == top_visible {
        let front = vadd(origin, vscaled(forward, bounds.1));
        let side = vscaled(right, bounds.1);
        let left_visible = host
            .trace(vsub(front, side), wanted_position, None, mask)
            .fraction
            == 1.0;
        let right_visible = host
            .trace(vadd(front, side), wanted_position, None, mask)
            .fraction
            == 1.0;
        if left_visible != right_visible {
            if right_visible {
                vadd(wanted_direction, right)
            } else {
                vsub(wanted_direction, right)
            }
        } else {
            source_normal
        }
    } else if top_visible {
        vadd(wanted_direction, [0.0, 0.0, 1.0])
    } else {
        vsub(wanted_direction, [0.0, 0.0, 1.0])
    };
    crate::q2_alternate_fly::normal(dodged).0
}
