// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player jump/swim actions.
//! Pure core of `src/movement/q1/player-actions.ts` (`q1PlayerJump`).
//! The trace-dependent water-jump half is deferred with its callers.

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
pub fn q1_check_water_jump(
    flags: u32,
    velocity: [f32; 3],
    low_fraction: f32,
    low_plane: [f32; 3],
    high_fraction: f32,
    bounds_max_z: f32,
    time: f64,
) -> Option<(u32, [f32; 3], [f32; 3], f64)> {
    if low_fraction == 1.0 {
        return None;
    }
    let direction = [-50.0 * low_plane[0], -50.0 * low_plane[1], -50.0 * low_plane[2]];
    if high_fraction != 1.0 {
        return Some((flags, velocity, direction, 0.0));
    }
    let _ = bounds_max_z;
    Some((
        (flags | Q1_FLAG_WATERJUMP) & !Q1_FLAG_JUMPRELEASED,
        [velocity[0], velocity[1], 225.0],
        direction,
        time + 2.0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waterjump_blocks_jump() {
        let (flags, z, action) =
            q1_player_jump(Q1_FLAG_ONGROUND | Q1_FLAG_JUMPRELEASED | Q1_FLAG_WATERJUMP, 0, 0, 5.0);
        assert_eq!(action, JumpAction::None);
        assert_eq!(flags, Q1_FLAG_ONGROUND | Q1_FLAG_JUMPRELEASED | Q1_FLAG_WATERJUMP);
        assert_eq!(z, 5.0);
    }

    #[test]
    fn swim_velocities() {
        assert_eq!(
            q1_player_jump(0, 2, Q1_CONTENTS_WATER, 0.0),
            (0, 100.0, JumpAction::Swim)
        );
        assert_eq!(
            q1_player_jump(0, 3, Q1_CONTENTS_SLIME, 0.0),
            (0, 80.0, JumpAction::Swim)
        );
        assert_eq!(q1_player_jump(0, 2, -5, 0.0), (0, 50.0, JumpAction::Swim));
        assert_eq!(q1_player_jump(0, 1, Q1_CONTENTS_WATER, 7.0).2, JumpAction::None);
    }

    #[test]
    fn jump_clears_flags_and_adds_270() {
        let (flags, z, action) = q1_player_jump(Q1_FLAG_ONGROUND | Q1_FLAG_JUMPRELEASED, 0, 0, 10.0);
        assert_eq!(action, JumpAction::Jump);
        assert_eq!(flags, 0);
        assert_eq!(z, 280.0);
        assert_eq!(q1_player_jump(Q1_FLAG_ONGROUND, 0, 0, 10.0).2, JumpAction::None);
        assert_eq!(q1_player_jump(0, 0, 0, 10.0).2, JumpAction::None);
    }
}

#[cfg(test)]
mod water_jump_tests {
    use super::*;

    #[test]
    fn decisions_follow_traces() {
        // Low trace clear: no action.
        assert_eq!(q1_check_water_jump(0, [0.0, 0.0, 0.0], 1.0, [0.0, 0.0, 1.0], 1.0, 64.0, 1.0), None);
        // High trace hit: direction only, no state change.
        let out = q1_check_water_jump(0, [1.0, 2.0, 3.0], 0.5, [1.0, 0.0, 0.0], 0.9, 64.0, 1.0).unwrap();
        assert_eq!(out.0, 0);
        assert_eq!(out.1, [1.0, 2.0, 3.0]);
        assert_eq!(out.2, [-50.0, 0.0, 0.0]);
        // Both traces hit: the 225 impulse with waterjump flags set.
        let out = q1_check_water_jump(0, [1.0, 2.0, 3.0], 0.5, [0.0, 1.0, 0.0], 1.0, 64.0, 1.0).unwrap();
        assert_eq!(out.0, Q1_FLAG_WATERJUMP);
        assert_eq!(out.1, [1.0, 2.0, 225.0]);
        assert_eq!(out.3, 3.0);
    }
}
