// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 landmark placement.
//! Port of `src/content/q2/base/player/landmarks.ts`
//! (`rotateQ2Landmark`, `fixQ2StuckPlayer`, `placeQ2Landmark`).

use quake_contracts::math::Vec3;

fn axis_value(vector: Vec3, axis: usize) -> f32 {
    match axis {
        0 => vector.x,
        1 => vector.y,
        _ => vector.z,
    }
}

fn axis_set(vector: Vec3, axis: usize, value: f32) -> Vec3 {
    match axis {
        0 => Vec3 { x: value, ..vector },
        1 => Vec3 { y: value, ..vector },
        _ => Vec3 { z: value, ..vector },
    }
}

fn add(left: Vec3, right: Vec3) -> Vec3 {
    Vec3 { x: left.x + right.x, y: left.y + right.y, z: left.z + right.z }
}

fn subtract(left: Vec3, right: Vec3) -> Vec3 {
    Vec3 { x: left.x - right.x, y: left.y - right.y, z: left.z - right.z }
}

fn scale(vector: Vec3, value: f32) -> Vec3 {
    Vec3 { x: vector.x * value, y: vector.y * value, z: vector.z * value }
}

fn dot(left: Vec3, right: Vec3) -> f32 {
    left.x * right.x + left.y * right.y + left.z * right.z
}

/// `rotateQ2Landmark`: pitch-then-roll-then-yaw rotation in degrees.
pub fn rotate_q2_landmark(vector: Vec3, angles: Vec3) -> Vec3 {
    let pitch = (angles.x * std::f32::consts::PI) / 180.0;
    let roll = (angles.z * std::f32::consts::PI) / 180.0;
    let yaw = (angles.y * std::f32::consts::PI) / 180.0;
    let x = Vec3 {
        x: vector.x,
        y: vector.y * pitch.cos() - vector.z * pitch.sin(),
        z: vector.y * pitch.sin() + vector.z * pitch.cos(),
    };
    let y = Vec3 {
        x: x.x * roll.cos() + x.z * roll.sin(),
        y: x.y,
        z: -x.x * roll.sin() + x.z * roll.cos(),
    };
    Vec3 {
        x: y.x * yaw.cos() - y.y * yaw.sin(),
        y: y.x * yaw.sin() + y.y * yaw.cos(),
        z: y.z,
    }
}

/// One trace probe answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkTrace {
    pub start_solid: bool,
    pub end: Vec3,
}

/// `fixQ2StuckPlayer`: the p_move face-probe walk, including the
/// final-unsorted-candidate quirk. Traces are supplied by the caller.
pub fn fix_q2_stuck_player(
    origin: Vec3,
    bounds: (Vec3, Vec3),
    mut trace: impl FnMut(Vec3, (Vec3, Vec3), Vec3) -> LandmarkTrace,
) -> Option<Vec3> {
    if !trace(origin, bounds, origin).start_solid {
        return Some(origin);
    }
    let sides: [(usize, f32); 6] = [(2, 1.0), (2, -1.0), (0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)];
    let mut good: Vec<(Vec3, f32)> = Vec::new();
    for (side_axis, side_sign) in sides {
        let component = if side_sign < 0.0 {
            axis_value(bounds.0, side_axis)
        } else {
            axis_value(bounds.1, side_axis)
        };
        let mut start = axis_set(origin, side_axis, axis_value(origin, side_axis) + component);
        let face = (
            axis_set(bounds.0, side_axis, 0.0),
            axis_set(bounds.1, side_axis, 0.0),
        );
        let mut hit = trace(start, face, start);
        let mut epsilon: Option<(usize, f32)> = None;
        if hit.start_solid {
            for axis in 0..3 {
                if axis == side_axis {
                    continue;
                }
                let positive = axis_set(start, axis, axis_value(start, axis) + 1.0);
                let first = trace(positive, face, positive);
                if !first.start_solid {
                    start = positive;
                    hit = first;
                    epsilon = Some((axis, 1.0));
                    break;
                }
                let negative = axis_set(start, axis, axis_value(start, axis) - 1.0);
                let second = trace(negative, face, negative);
                if !second.start_solid {
                    start = negative;
                    hit = second;
                    epsilon = Some((axis, -1.0));
                    break;
                }
            }
        }
        if hit.start_solid {
            continue;
        }
        let opposite_component = if side_sign < 0.0 {
            axis_value(bounds.1, side_axis)
        } else {
            axis_value(bounds.0, side_axis)
        };
        let mut opposite = axis_set(origin, side_axis, axis_value(origin, side_axis) + opposite_component);
        if let Some((epsilon_axis, epsilon_distance)) = epsilon {
            opposite = axis_set(opposite, epsilon_axis, axis_value(opposite, epsilon_axis) + epsilon_distance);
        }
        hit = trace(start, face, opposite);
        if hit.start_solid {
            continue;
        }
        let normal = axis_set(Vec3 { x: 0.0, y: 0.0, z: 0.0 }, side_axis, side_sign);
        let delta = subtract(add(hit.end, scale(normal, 0.125)), opposite);
        let mut position = add(origin, delta);
        if let Some((epsilon_axis, epsilon_distance)) = epsilon {
            position = axis_set(position, epsilon_axis, axis_value(position, epsilon_axis) + epsilon_distance);
        }
        if !trace(position, bounds, position).start_solid {
            good.push((position, dot(delta, delta)));
        }
    }
    if good.len() > 1 {
        let last = good.pop().unwrap();
        good.sort_by(|left, right| left.1.total_cmp(&right.1));
        good.push(last);
    }
    good.first().map(|(origin, _)| *origin)
}

/// Landmark placement result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkPlacement {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
}

/// `placeQ2Landmark` decision core with traces supplied by the caller.
pub fn place_q2_landmark(
    bounds: (Vec3, Vec3),
    relative_origin: Vec3,
    relative_velocity: Vec3,
    relative_view_angles: Vec3,
    reference_origin: Vec3,
    reference_angles: Vec3,
    spawnflags_zero_bit: bool,
    spawn_origin_z: f32,
    trace: impl FnMut(Vec3, (Vec3, Vec3), Vec3) -> LandmarkTrace,
) -> Option<LandmarkPlacement> {
    let mut origin = add(rotate_q2_landmark(relative_origin, reference_angles), reference_origin);
    if spawnflags_zero_bit {
        origin.z = spawn_origin_z;
    }
    let clear = fix_q2_stuck_player(origin, bounds, trace)?;
    Some(LandmarkPlacement {
        origin: clear,
        velocity: rotate_q2_landmark(relative_velocity, reference_angles),
        angles: add(relative_view_angles, reference_angles),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_angles_pass_through() {
        let vector = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let rotated = rotate_q2_landmark(vector, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        assert_eq!(rotated, vector);
    }

    #[test]
    fn yaw_quarter_turn_moves_axes() {
        let rotated = rotate_q2_landmark(Vec3 { x: 1.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 90.0, z: 0.0 });
        assert!((rotated.x).abs() < 1e-6);
        assert!((rotated.y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn unblocked_origin_wins() {
        let bounds = (Vec3 { x: -8.0, y: -8.0, z: -8.0 }, Vec3 { x: 8.0, y: 8.0, z: 8.0 });
        let origin = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(
            fix_q2_stuck_player(origin, bounds, |_, _, _| LandmarkTrace { start_solid: false, end: origin }),
            Some(origin)
        );
    }

    #[test]
    fn placed_landmark_rotates_velocity() {
        let bounds = (Vec3 { x: -8.0, y: -8.0, z: -8.0 }, Vec3 { x: 8.0, y: 8.0, z: 8.0 });
        let placed = place_q2_landmark(
            bounds,
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 90.0, z: 0.0 },
            false,
            5.0,
            |_, _, start| LandmarkTrace { start_solid: false, end: start },
        )
        .unwrap();
        assert!((placed.velocity.x + 1.0).abs() < 1e-6);
        assert!((placed.origin.x).abs() < 1e-6);
        assert!((placed.origin.y - 1.0).abs() < 1e-6);
    }
}
