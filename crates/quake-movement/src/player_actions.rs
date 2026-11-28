// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player jump/swim actions.
//! Pure core of `src/movement/q1/player-actions.ts` (`q1PlayerJump`).
//! The trace-dependent water-jump half is deferred with its callers.

use quake_contracts::movement::Q1MovementState;

/// Q1 movement flags (`src/movement/q1/types.ts`).
pub const Q1_FLAG_ONGROUND: u32 = 512;
pub const Q1_FLAG_WATERJUMP: u32 = 2048;
pub const Q1_FLAG_JUMPRELEASED: u32 = 4096;

/// Q1 point contents used by the swim rule.
pub const Q1_CONTENTS_WATER: i32 = -3;
pub const Q1_CONTENTS_SLIME: i32 = -4;

/// Jump/swim outcome action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpAction {
    None,
    Jump,
    Swim,
}

/// Port of `Q1JumpResult`: `q1PlayerJump`'s resulting state and action.
#[derive(Debug, Clone, PartialEq)]
pub struct Q1JumpResult {
    pub state: Q1MovementState,
    pub action: JumpAction,
}

/// Port of `q1PlayerJump`: swim kick in deep water, ground jump on
/// released-button ground state, else no-op.
pub fn q1_player_jump(
    flags: u32,
    water_level: i32,
    water_type: i32,
    velocity_z: f32,
) -> (u32, f32, JumpAction) {
    if flags & Q1_FLAG_WATERJUMP != 0 {
        return (flags, velocity_z, JumpAction::None);
    }
    if water_level >= 2 {
        let vertical = if water_type == Q1_CONTENTS_WATER {
            100.0
        } else if water_type == Q1_CONTENTS_SLIME {
            80.0
        } else {
            50.0
        };
        return (flags, vertical, JumpAction::Swim);
    }
    if flags & Q1_FLAG_ONGROUND == 0 || flags & Q1_FLAG_JUMPRELEASED == 0 {
        return (flags, velocity_z, JumpAction::None);
    }
    (
        flags & !(Q1_FLAG_ONGROUND | Q1_FLAG_JUMPRELEASED),
        velocity_z + 270.0,
        JumpAction::Jump,
    )
}

/// Water-jump trace outcome: hit fraction and the plane the trace read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterTrace {
    pub fraction: f32,
    pub plane: [f32; 3],
}

/// `q1CheckWaterJump` decision core: the traces themselves are supplied by
/// the caller (scene traces in the live host). `bounds_max_z` is the
/// state bounds max z; `time` is the frame time in seconds.
/// Returns `Some((flags, velocity, direction, teleport_time_override))`,
/// where `teleport_time_override` is `None` if `high_fraction != 1.0` so
/// active `teleport_time` is not clobbered (matching `client.qc:874-888`).
pub fn q1_check_water_jump(
    flags: u32,
    velocity: [f32; 3],
    low_fraction: f32,
    low_plane: [f32; 3],
    high_fraction: f32,
    bounds_max_z: f32,
    time: f64,
) -> Option<(u32, [f32; 3], [f32; 3], Option<f64>)> {
    if low_fraction == 1.0 {
        return None;
    }
    let direction = [
        -50.0 * low_plane[0],
        -50.0 * low_plane[1],
        -50.0 * low_plane[2],
    ];
    if high_fraction != 1.0 {
        return Some((flags, velocity, direction, None));
    }
    let _ = bounds_max_z;
    Some((
        (flags | Q1_FLAG_WATERJUMP) & !Q1_FLAG_JUMPRELEASED,
        [velocity[0], velocity[1], 225.0],
        direction,
        Some(time + 2.0),
    ))
}
