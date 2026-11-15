// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 entity vector kernels. Pure core of
//! `src/content/q1/foundation/entity.ts`: vector parsing, source
//! angles, and move-direction sentinels.

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Parse a whitespace-separated vector: missing/non-finite -> 0.
pub fn parse_vector(text: &str) -> [f64; 3] {
    let numbers: Vec<f64> = text
        .split_whitespace()
        .map(|value| value.parse::<f64>().unwrap_or(f64::NAN))
        .collect();
    let component = |index: usize| -> f64 {
        match numbers.get(index) {
            Some(value) if value.is_finite() => f(*value),
            _ => 0.0,
        }
    };
    [component(0), component(1), component(2)]
}

/// Source angles: explicit angles field wins, else the scalar angle in y.
pub fn source_angles(angles: Option<&str>, angle: f64) -> [f64; 3] {
    if let Some(text) = angles {
        parse_vector(text)
    } else {
        [0.0, f(angle), 0.0]
    }
}

/// Move direction sentinels: y -1 up, y -2 down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoveHint {
    Forward,
    Up,
    Down,
}

/// Move hint classification.
pub fn move_hint(angles: [f64; 3]) -> MoveHint {
    if angles[1] == -1.0 && angles[0] == 0.0 && angles[2] == 0.0 {
        MoveHint::Up
    } else if angles[1] == -2.0 && angles[0] == 0.0 && angles[2] == 0.0 {
        MoveHint::Down
    } else {
        MoveHint::Forward
    }
}

/// Move direction from a hint: up [0,0,1], down [0,0,-1], else forward.
pub fn move_direction(hint: MoveHint, forward: [f64; 3]) -> [f64; 3] {
    match hint {
        MoveHint::Up => [0.0, 0.0, 1.0],
        MoveHint::Down => [0.0, 0.0, -1.0],
        MoveHint::Forward => forward,
    }
}

/// `dropQ1Punch`: punch decay 10 units/sec of the original magnitude.
/// The direction is normalized, then re-scaled by the remaining magnitude.
pub fn drop_q1_punch(angles: [f64; 3], elapsed: f64) -> [f64; 3] {
    let magnitude = (angles[0] * angles[0] + angles[1] * angles[1] + angles[2] * angles[2]).sqrt();
    let remaining = (magnitude - 10.0 * elapsed).max(0.0);
    if magnitude == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let scale = remaining / magnitude;
    [angles[0] * scale, angles[1] * scale, angles[2] * scale]
}

/// Targetname epoch initial value.
pub const TARGETNAME_EPOCH: i32 = 0;

#[cfg(test)]
mod q1_vectors_tests {
    use super::*;

    #[test]
    fn parsing() {
        assert_eq!(parse_vector("1 2 3"), [1.0, 2.0, 3.0]);
        assert_eq!(parse_vector("1 2"), [1.0, 2.0, 0.0]);
        assert_eq!(parse_vector("abc def"), [0.0, 0.0, 0.0]);
        assert_eq!(parse_vector("1e400 2 3"), [0.0, 2.0, 3.0]);
        assert_eq!(parse_vector(""), [0.0, 0.0, 0.0]);
        assert_eq!(source_angles(Some("10 20 30"), 99.0), [10.0, 20.0, 30.0]);
        assert_eq!(source_angles(None, 90.0), [0.0, 90.0, 0.0]);
    }

    #[test]
    fn directions() {
        assert_eq!(move_hint([0.0, -1.0, 0.0]), MoveHint::Up);
        assert_eq!(move_hint([0.0, -2.0, 0.0]), MoveHint::Down);
        assert_eq!(move_hint([10.0, 20.0, 30.0]), MoveHint::Forward);
        assert_eq!(
            move_direction(MoveHint::Up, [1.0, 1.0, 1.0]),
            [0.0, 0.0, 1.0]
        );
        assert_eq!(
            move_direction(MoveHint::Down, [1.0, 1.0, 1.0]),
            [0.0, 0.0, -1.0]
        );
        assert_eq!(
            move_direction(MoveHint::Forward, [1.0, 0.0, 0.0]),
            [1.0, 0.0, 0.0]
        );
        assert_eq!(TARGETNAME_EPOCH, 0);
    }

    #[test]
    fn punch_decay() {
        assert_eq!(drop_q1_punch([10.0, 0.0, 0.0], 0.0), [10.0, 0.0, 0.0]);
        assert_eq!(drop_q1_punch([10.0, 0.0, 0.0], 0.5), [5.0, 0.0, 0.0]);
        assert_eq!(drop_q1_punch([10.0, 0.0, 0.0], 2.0), [0.0, 0.0, 0.0]);
        assert_eq!(drop_q1_punch([0.0, 0.0, 0.0], 1.0), [0.0, 0.0, 0.0]);
        let diagonal = drop_q1_punch([6.0, 8.0, 0.0], 0.5);
        assert_eq!(diagonal, [3.0, 4.0, 0.0]);
    }
}
