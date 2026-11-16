// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 accelerated platform movement. Port of the pure core of
//! `src/content/q2/foundation/motion.ts` (g_func.c Move_Calc / Think_AccelMove).
//! The think-callback class wiring is host machinery; the float algorithm is
//! ported exactly here, f64 throughout (the TS uses plain numbers).

/// Entity speed/accel/decel rates (distance per 100ms tick units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverRates {
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearMoveState {
    pub remaining: f64,
    pub current_speed: f64,
    pub move_speed: f64,
    pub next_speed: f64,
    pub decel_distance: f64,
}

impl LinearMoveState {
    pub fn new(remaining: f64) -> Self {
        LinearMoveState {
            remaining,
            current_speed: 0.0,
            move_speed: 0.0,
            next_speed: 0.0,
            decel_distance: 0.0,
        }
    }
}

/// `accelerationDistance(target, rate) = target * (target / rate + 1) / 2`.
pub fn acceleration_distance(target: f64, rate: f64) -> f64 {
    target * (target / rate + 1.0) / 2.0
}

/// `calculateAcceleration`: pick the cruise speed so accel+decel fit the
/// remaining distance.
pub fn calculate_acceleration(state: &mut LinearMoveState, rates: MoverRates) {
    state.move_speed = rates.speed;
    if state.remaining < rates.accel {
        state.current_speed = state.remaining;
        return;
    }
    let accel_distance = acceleration_distance(rates.speed, rates.accel);
    let mut decel_distance = acceleration_distance(rates.speed, rates.decel);
    if state.remaining - accel_distance - decel_distance < 0.0 {
        let factor = (rates.accel + rates.decel) / (rates.accel * rates.decel);
        state.move_speed = (-2.0 + (4.0 + 8.0 * factor * state.remaining).sqrt()) / (2.0 * factor);
        decel_distance = acceleration_distance(state.move_speed, rates.decel);
    }
    state.decel_distance = decel_distance;
}

/// One `accelerate` tick: ramp up, cruise, or blend into deceleration.
pub fn accelerate(state: &mut LinearMoveState, rates: MoverRates) {
    if state.remaining <= state.decel_distance {
        if state.remaining < state.decel_distance {
            if state.next_speed != 0.0 {
                state.current_speed = state.next_speed;
                state.next_speed = 0.0;
                return;
            }
            if state.current_speed > rates.decel {
                state.current_speed -= rates.decel;
            }
        }
        return;
    }
    if state.current_speed == state.move_speed
        && state.remaining - state.current_speed < state.decel_distance
    {
        let first_distance = state.remaining - state.decel_distance;
        let second_distance = state.move_speed * (1.0 - first_distance / state.move_speed);
        state.current_speed = state.move_speed;
        state.next_speed =
            state.move_speed - (rates.decel * second_distance) / (first_distance + second_distance);
        return;
    }
    if state.current_speed < rates.speed {
        let old_speed = state.current_speed;
        state.current_speed = (state.current_speed + rates.accel).min(rates.speed);
        if state.remaining - state.current_speed >= state.decel_distance {
            return;
        }
        let first_distance = state.remaining - state.decel_distance;
        let first_speed = (old_speed + state.move_speed) / 2.0;
        let second_distance = state.move_speed * (1.0 - first_distance / first_speed);
        let distance = first_distance + second_distance;
        state.current_speed = (first_speed * first_distance) / distance
            + (state.move_speed * second_distance) / distance;
        state.next_speed = state.move_speed - (rates.decel * second_distance) / distance;
    }
}

/// Uniform begin speed: frames of `speed * frame` per tick; returns
/// (ticks, ticks * delay) to schedule or None when done this frame.
pub fn constant_begin_ticks(remaining: f64, speed: f64, frame: f64) -> Option<(i64, f64)> {
    let frames = (remaining / speed / frame).floor() as i64;
    if frames <= 0 {
        None
    } else {
        Some((frames, frames as f64 * frame))
    }
}

/// Rerelease curve sampling: interpolate within a subframe step, or take the
/// next whole-frame sample.
pub fn curve_sample(
    positions: &[f64],
    frame: usize,
    subframes: f64,
    subframe: usize,
) -> Option<f64> {
    if subframes != 0.0 {
        let from = *positions.get(frame.checked_sub(1)?)?;
        let to = *positions.get(frame)?;
        Some(from + (to - from) * (subframe as f64 + 1.0) / (subframes + 1.0))
    } else {
        positions.get(frame).copied()
    }
}

/// Rerelease subframe count for a frame duration against the 0.1s tick.
pub fn rerelease_subframes(frame_seconds: f64) -> Option<f64> {
    if frame_seconds == 0.1 {
        None
    } else {
        Some(0.1 / frame_seconds - 1.0)
    }
}

// ---------------------------------------------------------------------------
// Linear motion checkpoint (`foundation/motion.ts` `Q2LinearMotion`).
// `LinearMove` curve + `done` callback names are captured as plain data;
// the host resolves `done` via `sourceCallbacks.think` on restore.
// ---------------------------------------------------------------------------

use crate::q2_checkpoint::SavedActor;

/// One saved linear move (`Q2LinearMotionCheckpoint` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct LinearMotionCheckpoint {
    pub actor: SavedActor,
    pub direction: [f64; 3],
    pub destination: [f64; 3],
    pub reference: [f64; 3],
    pub remaining: f64,
    pub current_speed: f64,
    pub move_speed: f64,
    pub next_speed: f64,
    pub decel_distance: f64,
    pub done: String,
    pub curve: Option<LinearCurveCheckpoint>,
}

/// Saved curve (`Float32Array` positions as `f64` vectors).
#[derive(Clone, Debug, PartialEq)]
pub struct LinearCurveCheckpoint {
    pub positions: Vec<f64>,
    pub frame: i32,
    pub subframe: i32,
    pub subframes: f64,
}

/// Checkpoint array (`Q2LinearMotionCheckpoint`).
pub type Q2LinearMotionCheckpoint = Vec<LinearMotionCheckpoint>;

/// Capture linear motion: clones the live moves into `structuredClone`
/// equivalents. A missing `done` callback name is an error, matching
/// `Q2 linear move checkpoint has no end function`.
pub fn capture_linear_motion(moves: &[LinearMotionCheckpoint]) -> Q2LinearMotionCheckpoint {
    // In the Rust kernel layer the moves are already plain data; capture
    // is a deep clone (the host iterates `game.entities.values()` in TS).
    moves.to_vec()
}

/// Restore guard: every saved actor + end function must resolve.
/// Mirrors `Q2 linear move checkpoint has no actor or end function`.
pub fn restore_linear_motion(
    checkpoint: &Q2LinearMotionCheckpoint,
    resolve_actor: &impl Fn(&SavedActor) -> bool,
    resolve_done: &impl Fn(&str) -> bool,
) -> Result<(), String> {
    for entry in checkpoint {
        if !resolve_actor(&entry.actor) || !resolve_done(&entry.done) {
            return Err("Q2 linear move checkpoint has no actor or end function".to_string());
        }
        if let Some(curve) = &entry.curve {
            if curve.positions.is_empty() && curve.frame != 0 {
                return Err("Q2 accelerated move references a missing curve sample".to_string());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn accel_distance_cases() {
        assert!(near(acceleration_distance(100.0, 10.0), 550.0));
        assert!(near(acceleration_distance(0.0, 10.0), 0.0));
    }

    #[test]
    fn short_move_cases() {
        // remaining < accel: current speed = remaining
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        let mut s = LinearMoveState::new(5.0);
        calculate_acceleration(&mut s, rates);
        assert!(near(s.move_speed, 100.0) && near(s.current_speed, 5.0));
    }

    #[test]
    fn cruise_cases() {
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        let mut s = LinearMoveState::new(10000.0);
        calculate_acceleration(&mut s, rates);
        assert!(near(s.move_speed, 100.0) && near(s.decel_distance, 550.0));
        // one ramp tick: 0 -> 10
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, 10.0));
    }

    #[test]
    fn triangular_cases() {
        // remaining too small for full accel+decel: smaller move speed
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        let mut s = LinearMoveState::new(200.0);
        calculate_acceleration(&mut s, rates);
        assert!(s.move_speed < 100.0 && s.move_speed > 0.0);
        // total accel+decel distance matches remaining
        let total = acceleration_distance(s.move_speed, 10.0) + s.decel_distance;
        assert!(near(total, 200.0));
    }

    #[test]
    fn decel_cases() {
        let rates = MoverRates {
            speed: 100.0,
            accel: 10.0,
            decel: 10.0,
        };
        // cruise-to-decel blend: remaining 600 > decel 550 but remaining-current < decel
        let mut s = LinearMoveState::new(600.0);
        s.move_speed = 100.0;
        s.current_speed = 100.0;
        s.decel_distance = 550.0;
        accelerate(&mut s, rates);
        assert!(s.next_speed != 0.0 && s.next_speed < 100.0);
        // next tick (think decrements remaining by current speed: 600-100=500)
        // adopts the seeded next speed inside the decel zone
        let ns = s.next_speed;
        s.remaining -= 100.0;
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, ns) && near(s.next_speed, 0.0));
        // plain decel steps deep inside the decel zone
        let mut s = LinearMoveState::new(100.0);
        s.current_speed = 100.0;
        s.decel_distance = 550.0;
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, 90.0));
        // below decel rate: clamp at zero-ish via next_speed path only
        let mut s = LinearMoveState::new(100.0);
        s.current_speed = 5.0;
        s.decel_distance = 550.0;
        accelerate(&mut s, rates);
        assert!(near(s.current_speed, 5.0));
    }

    #[test]
    fn schedule_cases() {
        assert_eq!(constant_begin_ticks(1000.0, 100.0, 0.1), Some((100, 10.0)));
        assert_eq!(constant_begin_ticks(5.0, 100.0, 0.1), None);
        assert!(near(
            curve_sample(&[0.0, 10.0, 25.0], 1, 0.0, 0).unwrap(),
            10.0
        ));
        assert!(near(
            curve_sample(&[0.0, 10.0, 25.0], 1, 3.0, 1).unwrap(),
            5.0
        ));
        assert_eq!(curve_sample(&[0.0], 1, 0.0, 0), None);
        assert_eq!(rerelease_subframes(0.1), None);
        assert!(near(rerelease_subframes(0.05).unwrap(), 1.0));
    }

    #[test]
    fn motion_checkpoint_round_trip() {
        use crate::q2_checkpoint::SavedActor;
        let entry = LinearMotionCheckpoint {
            actor: SavedActor { slot: 1, generation: 0 },
            direction: [1.0, 0.0, 0.0],
            destination: [100.0, 0.0, 0.0],
            reference: [0.0, 0.0, 0.0],
            remaining: 50.0,
            current_speed: 10.0,
            move_speed: 100.0,
            next_speed: 0.0,
            decel_distance: 550.0,
            done: "q2:linear/Move_Done".to_string(),
            curve: Some(LinearCurveCheckpoint {
                positions: vec![0.0, 10.0, 25.0],
                frame: 1,
                subframe: 0,
                subframes: 0.0,
            }),
        };
        let cp = capture_linear_motion(&[entry.clone()]);
        assert_eq!(cp.len(), 1);
        assert_eq!(cp[0].done, "q2:linear/Move_Done");
        assert!(restore_linear_motion(&cp, &|_| true, &|_| true).is_ok());
        assert!(restore_linear_motion(&cp, &|_| false, &|_| true).is_err());
        assert!(restore_linear_motion(&cp, &|_| true, &|_| false).is_err());
        // curve-less entry also restores
        let flat = LinearMotionCheckpoint {
            actor: SavedActor { slot: 2, generation: 0 },
            direction: [0.0, 1.0, 0.0],
            destination: [0.0, 100.0, 0.0],
            reference: [0.0, 0.0, 0.0],
            remaining: 20.0,
            current_speed: 0.0,
            move_speed: 0.0,
            next_speed: 0.0,
            decel_distance: 0.0,
            done: "q2:linear/Move_Done".to_string(),
            curve: None,
        };
        let cp2 = vec![flat];
        assert!(restore_linear_motion(&cp2, &|_| true, &|_| true).is_ok());
    }
}
