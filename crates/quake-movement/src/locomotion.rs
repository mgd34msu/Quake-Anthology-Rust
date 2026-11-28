// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 locomotion selection.
//! Pure core of the locomotion rule in `src/movement/q1/result.ts`
//! (`finishMovement`).

/// Locomotion kind selected for the animation step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Locomotion {
    Swim,
    Jump,
    Run,
    Backward,
    Idle,
}

/// Port of `finishMovement`'s locomotion rule.
pub fn q1_locomotion(
    water_level: i32,
    ground_none: bool,
    horizontal_speed: f32,
    forward_move: f32,
) -> Locomotion {
    if water_level >= 2 {
        return Locomotion::Swim;
    }
    if ground_none {
        return Locomotion::Jump;
    }
    if horizontal_speed > 0.0 {
        if forward_move < 0.0 {
            return Locomotion::Backward;
        }
        return Locomotion::Run;
    }
    Locomotion::Idle
}
