// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Hipnotic rotation kernels. Pure core of
//! `src/content/q1/missionpacks/world/hipnotic-rotate.ts`. Entity wiring,
//! sounds, and target events stay host-bound.

/// Continuous think scale for states 2 (ramping up) and 3 (winding down).
pub fn continuous_scale(state: i32, count: f64, cnt_rate: f64, elapsed: f64) -> (f64, f64, bool) {
    match state {
        2 => {
            let count = (count + cnt_rate * elapsed).min(1.0);
            (count, elapsed * count, false)
        }
        3 => {
            let count = count - cnt_rate * elapsed;
            if count < 0.0 {
                (count, 0.0, true)
            } else {
                (count, elapsed * count, false)
            }
        }
        _ => (count, elapsed, false),
    }
}

/// Continuous-use next state given (state, spawnflags bit 1, speed).
pub fn continuous_use(state: i32, spawnflags: i32, speed: f64) -> i32 {
    match state {
        0 => {
            if spawnflags & 1 != 0 {
                if speed != 0.0 {
                    3
                } else {
                    1
                }
            } else {
                0
            }
        }
        1 => {
            if speed != 0.0 {
                2
            } else {
                0
            }
        }
        2 if spawnflags & 1 != 0 => 3,
        2 => 2,
        _ => 2,
    }
}

/// Reversed-door angular velocity: `vscale(vsub(dest, start), 1 / speed)`.
pub fn reverse_rotate(dest: [f64; 3], start: [f64; 3], speed: f64) -> [f64; 3] {
    let inverse = 1.0 / speed;
    [
        (dest[0] - start[0]) * inverse,
        (dest[1] - start[1]) * inverse,
        (dest[2] - start[2]) * inverse,
    ]
}

/// Reversed-door end time: `time + speed - (endtime - time)`.
pub fn reverse_endtime(time: f64, speed: f64, endtime: f64) -> f64 {
    time + speed - (endtime - time)
}

/// Train travel time: `(spawnflags & 32) != 0 ? speed : distance / entity_speed`.
pub fn train_travel(spawnflags: i32, speed: f64, distance: f64, entity_speed: f64) -> f64 {
    if spawnflags & 32 != 0 {
        speed
    } else {
        distance / entity_speed
    }
}

/// Train travel below 0.1 snaps (endtime = ltime + 0.1).
pub const TRAIN_TRAVEL_MIN: f64 = 0.1;
/// Rotate entity spawn cadence (cnt = 1/speed when moving).
pub fn rotate_entity_cadence(speed: f64) -> f64 {
    1.0 / speed
}
/// Think delays used by the rotation/trains (0.02 continuous, 0.01 door, 0.1 first).
pub const ROTATE_THINK: f64 = 0.02;
pub const ROTATE_DOOR_THINK: f64 = 0.01;
pub const ROTATE_FIRST_DELAY: f64 = 0.1;

#[cfg(test)]
mod missionpack_rotate_tests {
    use super::*;

    #[test]
    fn think_and_use() {
        let (count, elapsed, done) = continuous_scale(2, 0.2, 0.5, 0.4);
        assert!(((count - 0.4).abs()) < 1e-9);
        assert!(((elapsed - 0.16).abs()) < 1e-9);
        assert!(!done);
        let (_, _, done) = continuous_scale(3, 0.1, 0.5, 0.4);
        assert!(done);
        assert_eq!(continuous_use(0, 1, 10.0), 3);
        assert_eq!(continuous_use(0, 1, 0.0), 1);
        assert_eq!(continuous_use(0, 0, 10.0), 0);
        assert_eq!(continuous_use(1, 0, 10.0), 2);
        assert_eq!(continuous_use(1, 0, 0.0), 0);
        assert_eq!(continuous_use(2, 1, 10.0), 3);
        assert_eq!(continuous_use(2, 0, 10.0), 2);
        assert_eq!(continuous_use(9, 0, 10.0), 2);
        assert_eq!(continuous_use(3, 0, 10.0), 2);
    }

    #[test]
    fn door_and_train() {
        assert_eq!(
            reverse_rotate([10.0, 0.0, 0.0], [0.0, 0.0, 0.0], 2.0),
            [5.0, 0.0, 0.0]
        );
        assert_eq!(reverse_endtime(100.0, 10.0, 105.0), 105.0);
        assert_eq!(train_travel(32, 4.0, 100.0, 10.0), 4.0);
        assert_eq!(train_travel(0, 4.0, 100.0, 10.0), 10.0);
        assert_eq!(TRAIN_TRAVEL_MIN, 0.1);
        assert_eq!(rotate_entity_cadence(2.0), 0.5);
        assert_eq!(ROTATE_THINK, 0.02);
        assert_eq!(ROTATE_DOOR_THINK, 0.01);
        assert_eq!(ROTATE_FIRST_DELAY, 0.1);
    }
}
