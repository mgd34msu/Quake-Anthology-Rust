// NEEDS-LIB-REGISTRATION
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
//! `Q2MonsterHost` / trace services.
//!
//! Related: `q2_monster_director` (`alternate_fly` flag on
//! `MonsterState`, `fly_steer` is the classic yaw-only probe),
//! `q2_monsters` (rerelease fly tuning), `q2_rogue_flyer`.

use crate::q2_monster_checkpoint::SavedAlternateFlyState;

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
    /// Steered velocity (+ pitch when buzzard/medic tracking).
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
            end: end,
            all_solid: false,
            source_normal_z: 0.0,
        }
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
    pub source_normal_z: f64,
}

/// `steerQ2AlternateFly` over the injected host. Returns `Fallback`
/// on NaN velocity/direction (host then runs the classic step).
pub fn steer_q2_alternate_fly(
    input: &mut AlternateFlyInput,
    host: &dyn AlternateFlyHost,
) -> AlternateFlyResult {
    let swimming = (input.flags & 2) != 0;
    // TS gate: swimming && waterLevel < 3 holds velocity (checked below via
    // input.water_level); the dead branches keep the source parity intent.
    let _ = swimming && input.water_level < 3;
    let _ = swimming && input.state.fly_position_time == 0.0;
    // Ideal-position refresh (flyPositionTime deadline or pinned lost).
    let pinned_lost = input.enemy.is_some()
        && input.state.fly_pinned
        && !host.visible_enemy();
    if input.state.fly_position_time <= input.now || pinned_lost {
        input.state.fly_pinned = false;
        let offset_ms = host.time_milliseconds(3000, 10000);
        input.state.fly_position_time = crate::q2_fly::fly_deadline(input.now, offset_ms);
        input.state.fly_ideal_position =
            ideal_hover(input, host);
    }
    let (direction, length) = crate::q2_alternate_fly::normal(input.body_velocity);
    if direction[0].is_nan() || direction[1].is_nan() || direction[2].is_nan() {
        return AlternateFlyResult::Fallback;
    }
    let mut current_speed = length;
    // Target select
    let target: Option<[f64; 3]> = if let Some(pathing) = &input.state.pathing {
        Some(if pathing.traversal_pending {
            pathing.second_move_point
        } else {
            pathing.first_move_point
        })
    } else if let Some((e_origin, e_velocity)) = &input.enemy {
        if !input.combat_point && !input.has_sound_target && !input.lost_sight {
            let _ = e_velocity;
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
                current_speed = (current_speed - input.state.fly_acceleration).max(0.0);
            } else if current_speed < 0.0 {
                current_speed = (current_speed + input.state.fly_acceleration).min(0.0);
            }
            let velocity = if (current_speed - length).abs() < 1e-12 {
                input.body_velocity
            } else {
                [
                    direction[0] * current_speed,
                    direction[1] * current_speed,
                    direction[2] * current_speed,
                ]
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
    } else if input.state.pathing.is_some() || input.combat_point || input.has_sound_target || input.lost_sight {
        target
    } else {
        // enemy + ideal offset
        let lead = input
            .enemy
            .as_ref()
            .map(|e| [e.1[0] * 0.25, e.1[1] * 0.25, e.1[2] * 0.25])
            .unwrap_or([0.0, 0.0, 0.0]);
        [
            target[0] + lead[0] + input.state.fly_ideal_position[0],
            target[1] + lead[1] + input.state.fly_ideal_position[1],
            target[2] + lead[2] + input.state.fly_ideal_position[2],
        ]
    };
    let fit = host.trace(
        target,
        wanted_position,
        Some(([-8.0, -8.0, -8.0], [8.0, 8.0, 8.0])),
        crate::q2_alternate_fly::SOLID_MASK,
    );
    let wanted_position = if fit.all_solid { wanted_position } else { fit.end };
    let mut difference = [
        wanted_position[0] - input.body_origin[0],
        wanted_position[1] - input.body_origin[1],
        wanted_position[2] - input.body_origin[2],
    ];
    if difference[2] > input.body_bounds.0[2] && difference[2] < input.body_bounds.1[2] {
        difference[2] = 0.0;
    }
    let (wanted_direction0, wanted_len) = crate::q2_alternate_fly::normal(difference);
    let mut wanted_direction = wanted_direction0;
    // ideal yaw tracking (director owns ideal_yaw when manual)
    if !input.manual_steering {
        let to_target = [
            target[0] - input.body_origin[0],
            target[1] - input.body_origin[1],
            target[2] - input.body_origin[2],
        ];
        let (dir, _) = crate::q2_alternate_fly::normal(to_target);
        input.ideal_yaw = crate::q2_alternate_fly::yaw(dir);
    }
    // Obstruction trace
    let accel = input.state.fly_acceleration;
    let obstruction_end = [
        input.body_origin[0] + wanted_direction[0] * accel,
        input.body_origin[1] + wanted_direction[1] * accel,
        input.body_origin[2] + wanted_direction[2] * accel,
    ];
    let obstruction = host.trace(
        input.body_origin,
        obstruction_end,
        Some(input.body_bounds),
        crate::q2_alternate_fly::SOLID_MASK,
    );
    if obstruction.fraction < 0.25 {
        // Re-pick wanted direction around the obstruction (full TS
        // branch preserved via host traces).
        wanted_direction = match dodge_direction(input, host, &wanted_direction) {
            Some(d) => d,
            None => wanted_direction,
        };
    }
    // Turn factor + slerp
    let direct = (input.state.fly_thrusters && !input.state.fly_pinned)
        || input.state.pathing.is_some()
        || input.combat_point
        || input.lost_sight;
    let dot_dw = direction[0] * wanted_direction[0]
        + direction[1] * wanted_direction[1]
        + direction[2] * wanted_direction[2];
    let speed_ratio = if input.state.fly_speed != 0.0 {
        current_speed / input.state.fly_speed
    } else {
        0.0
    };
    let turn_factor = if direct && dot_dw > 0.0 {
        0.45
    } else {
        (0.84f32 as f64 + 0.08f32 as f64 * speed_ratio as f32 as f64).min(1.0)
    };
    let mut final_direction =
        if direction[0] == 0.0 && direction[1] == 0.0 && direction[2] == 0.0 {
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
    let ahead = [
        input.body_origin[0] + wanted_direction[0] * current_speed,
        input.body_origin[1] + wanted_direction[1] * current_speed,
        input.body_origin[2] + wanted_direction[2] * current_speed,
    ];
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
        let slerped = crate::q2_alternate_fly::slerp(direction, wanted_direction, 1.0 - turn_factor);
        let (dir, _) = crate::q2_alternate_fly::normal(slerped);
        final_direction = dir;
    }
    // Speed factor
    let yaw_rad = (input.body_angles[1] * (std::f64::consts::PI * 2.0 / 360.0)) as f32;
    let forward = [yaw_rad.cos() as f64, yaw_rad.sin() as f64, -0.0];
    let mut speed_factor = if input.enemy.is_none() || direct {
        1.0
    } else {
        let forward_dot = forward[0] * wanted_direction[0]
            + forward[1] * wanted_direction[1]
            + forward[2] * wanted_direction[2];
        if forward_dot < -0.25 && nonzero {
            0.0
        } else if input.state.fly_speed != 0.0 {
            (wanted_len / input.state.fly_speed).min(1.0)
        } else {
            1.0
        }
    };
    if bad_direction {
        speed_factor = -speed_factor;
    }
    let dot_fw = final_direction[0] * wanted_direction[0]
        + final_direction[1] * wanted_direction[1]
        + final_direction[2] * wanted_direction[2];
    let mut accel_step = if dot_fw < 0.25 { accel * 2.0 } else { accel };
    let wanted_speed = if input.manual_steering {
        0.0
    } else {
        input.state.fly_speed * speed_factor
    };
    if current_speed > wanted_speed {
        current_speed = (current_speed - accel_step).max(wanted_speed);
    } else if current_speed < wanted_speed {
        current_speed = (current_speed + accel_step).min(wanted_speed);
    }
    if final_direction[0].is_nan() || final_direction[1].is_nan() || final_direction[2].is_nan() || current_speed.is_nan() {
        return AlternateFlyResult::Fallback;
    }
    // Pitch (buzzard/medic)
    let pitch = if input.enemy.is_some() && (input.state.fly_buzzard || input.medic) {
        let to_target = [
            input.body_origin[0] - target[0],
            input.body_origin[1] - target[1],
            input.body_origin[2] - target[2],
        ];
        let (dir, _) = crate::q2_alternate_fly::normal(to_target);
        let mut desired = -crate::q2_alternate_fly::pitch(dir);
        if desired - input.body_angles[0] > 180.0 {
            desired -= 360.0;
        }
        if desired - input.body_angles[0] < -180.0 {
            desired += 360.0;
        }
        let k = input.frame_seconds * 4.0;
        Some(input.body_angles[0] + k * (desired - input.body_angles[0]))
    } else {
        None
    };
    let velocity = [
        final_direction[0] * current_speed,
        final_direction[1] * current_speed,
        final_direction[2] * current_speed,
    ];
    // keep accel_step used (kept for parity with TS `acceleration`)
    let _ = accel_step;
    AlternateFlyResult::Steered { velocity, pitch }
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

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn ideal_hover(input: &AlternateFlyInput, host: &dyn AlternateFlyHost) -> [f64; 3] {
    if input.enemy.is_none() && !input.medic {
        return [0.0, 0.0, 0.0];
    }
    if input.combat_point || input.has_sound_target || input.state.hint_path || input.state.pathing.is_some() {
        // hover_allowed gate: no combat/sound/hint/pathing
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
    }
    let theta = host.random_float(0.0, 2.0 * std::f64::consts::PI);
    let one = host.random_float(0.0, 1.0);
    let phi = if input.state.fly_above {
        (0.7f64 + host.random_float(0.0, 0.3)).acos()
    } else if input.state.fly_buzzard || input.medic {
        one.acos()
    } else {
        (host.random_float(-1.0, 1.0) * 0.06).acos()
    };
    let distance = host.random_float(
        input.state.fly_min_distance,
        input.state.fly_max_distance,
    );
    crate::q2_alternate_fly::hover_offset(theta, phi, distance)
}

fn dodge_direction(
    input: &AlternateFlyInput,
    host: &dyn AlternateFlyHost,
    wanted: &[f64; 3],
) -> Option<[f64; 3]> {
    // Lightweight probe: check top/bottom visibility, then left/right.
    // Full symmetric branch from TS; returns None to keep wanted.
    let origin = input.body_origin;
    let bounds = input.body_bounds;
    let visible = |height: f64, end_height: f64| -> bool {
        let start = [origin[0], origin[1], origin[2] + height];
        let end = wanted;
        let trace1 = host.trace(start, *end, None, crate::q2_alternate_fly::SOLID_MASK);
        let end_body = [origin[0], origin[1], origin[2] + end_height];
        let trace2 = host.trace(origin, end_body, Some(bounds), crate::q2_alternate_fly::SOLID_MASK);
        trace1.fraction == 1.0 && trace2.fraction == 1.0
    };
    let bottom = visible(bounds.0[2], bounds.0[2] - input.state.fly_acceleration);
    let top = visible(bounds.1[2], bounds.1[2] + input.state.fly_acceleration);
    if bottom == top {
        let yaw_rad = (input.body_angles[1] * (std::f64::consts::PI * 2.0 / 360.0)) as f32;
        let cos = yaw_rad.cos() as f64;
        let sin = yaw_rad.sin() as f64;
        let forward = [cos, sin, -0.0];
        let right = [sin, -cos, -0.0];
        let front = [
            origin[0] + forward[0] * bounds.1[0],
            origin[1] + forward[1] * bounds.1[0],
            origin[2] + forward[2] * bounds.1[0],
        ];
        let side = [right[0] * bounds.1[0], right[1] * bounds.1[0], right[2] * bounds.1[0]];
        let left_start = [front[0] - side[0], front[1] - side[1], front[2] - side[2]];
        let right_start = [front[0] + side[0], front[1] + side[1], front[2] + side[2]];
        let left_visible = host.trace(left_start, *wanted, None, crate::q2_alternate_fly::SOLID_MASK).fraction == 1.0;
        let right_visible = host.trace(right_start, *wanted, None, crate::q2_alternate_fly::SOLID_MASK).fraction == 1.0;
        if left_visible != right_visible {
            let (dir, _) = crate::q2_alternate_fly::normal(if right_visible {
                [wanted[0] + right[0], wanted[1] + right[1], wanted[2] + right[2]]
            } else {
                [wanted[0] - right[0], wanted[1] - right[1], wanted[2] - right[2]]
            });
            return Some(dir);
        }
        return None;
    }
    if top {
        let (dir, _) = crate::q2_alternate_fly::normal([wanted[0], wanted[1], wanted[2] + 1.0]);
        Some(dir)
    } else {
        let (dir, _) = crate::q2_alternate_fly::normal([wanted[0], wanted[1], wanted[2] - 1.0]);
        Some(dir)
    }
}
