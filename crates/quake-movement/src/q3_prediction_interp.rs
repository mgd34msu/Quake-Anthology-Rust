// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 prediction interpolation kernels.
//! Pure core of `src/movement/q3/prediction.ts`: snapshot interpolation
//! (`interpolateVector`, bob cycle, frame fraction), fixed-time command
//! rounding, movement-milliseconds clamping, command-window and backup
//! predicates, and the predict-vs-interpolate gate.
//!
//! `Q3PredictionRuntime.predict` (movement replay, error decay, effect
//! accumulation) stays host-side. `Q3CommandHistory` and
//! `updateQ3PredictionView` live in their own modules.

use quake_core::numeric::qvm_float_to_int;

fn f32(v: f64) -> f32 {
    v as f32
}

/// Interpolation fraction between two server timestamps, or `None` when the
/// caller must return the previous snapshot (teleport/no-next paths).
pub fn interpolation_fraction(time_ms: i32, previous_ms: i32, next_ms: i32) -> Option<f32> {
    if next_ms <= previous_ms {
        return None;
    }
    let elapsed = f32((time_ms - previous_ms) as f64);
    let span = f32((next_ms - previous_ms) as f64);
    Some(elapsed / span)
}

/// `interpolateVector` with per-component binary32 rounding.
pub fn interpolate_vector(a: [f64; 3], b: [f64; 3], fraction: f32) -> [f64; 3] {
    let mut out = [0.0f64; 3];
    for i in 0..3 {
        let start = a[i] as f32;
        let diff = (b[i] as f32) - start;
        out[i] = (start + fraction * diff) as f64;
    }
    out
}

/// Bob-cycle interpolation: the next cycle wraps past 256 when it trails.
pub fn interpolate_bob_cycle(previous: i32, next: i32, fraction: f32) -> i32 {
    let cycle = if next < previous { next + 256 } else { next };
    let start = previous as f32;
    let delta = (cycle - previous) as f32;
    qvm_float_to_int((start + fraction * delta) as f64)
}

/// Clamped `movementMilliseconds` (8..=33) and whether it changed.
pub fn clamp_movement_milliseconds(milliseconds: i32) -> (i32, bool) {
    if milliseconds < 8 {
        (8, true)
    } else if milliseconds > 33 {
        (33, true)
    } else {
        (milliseconds, false)
    }
}

/// Fixed-step command-time rounding: `imul(ceil(t / ms), ms)` with i32 wrap.
pub fn round_up_fixed_time(server_time_ms: i32, movement_ms: i32) -> i32 {
    let steps = server_time_ms.wrapping_add(movement_ms - 1) / movement_ms;
    steps.wrapping_mul(movement_ms)
}

/// Whether a command replays: after the state time, not past the latest.
pub fn in_command_window(command_time: i32, state_time: i32, latest_time: i32) -> bool {
    command_time > state_time && command_time <= latest_time
}

/// Whether the oldest retained command predates the snapshot window.
pub fn is_backup_exceeded(oldest_time: i32, snapshot_time: i32, frame_time: i32) -> bool {
    oldest_time > snapshot_time && oldest_time < frame_time
}

/// Which path `predict` takes for these settings/flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionGate {
    Interpolated,
    Predicted,
}

pub fn prediction_gate(
    demo: bool,
    follow: bool,
    no_predict: bool,
    synchronous: bool,
) -> PredictionGate {
    if demo || follow || no_predict || synchronous {
        PredictionGate::Interpolated
    } else {
        PredictionGate::Predicted
    }
}
