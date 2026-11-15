// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic/rerelease view angles.
//! Pure core of `src/movement/q2/view.ts` (`classicViewAngles`,
//! `rereleaseViewAngles`).

/// PMF_TIME_TELEPORT flag value.
pub const PMF_TIME_TELEPORT: i32 = 32;

/// Angle unit scale for classic 65536-quantized angles.
pub const Q2_ANGLE_SCALE: f32 = 360.0 / 65536.0;

/// Pitch clamp: 89 above 89, 271 at/above 180.
fn clamp_pitch(view: &mut [f32; 3]) {
    if view[0] > 89.0 && view[0] < 180.0 {
        view[0] = 89.0;
    } else if view[0] < 271.0 && view[0] >= 180.0 {
        view[0] = 271.0;
    }
}

fn clamp_pitch_f64(view: &mut [f64; 3], numeric: &dyn quake_contracts::numeric::NumericOperations) {
    if view[0] > 89.0 && view[0] < 180.0 {
        view[0] = numeric.store(89.0);
    } else if view[0] < 271.0 && view[0] >= 180.0 {
        view[0] = numeric.store(271.0);
    }
}

/// Numeric-profile view angles for the classic edge (`classicViewAngles`).
pub fn classic_view_angles_f64(
    angles: [f64; 3],
    delta: [f64; 3],
    flags: i32,
    numeric: &dyn quake_contracts::numeric::NumericOperations,
) -> [f64; 3] {
    let mut view = [0.0f64; 3];
    if flags & PMF_TIME_TELEPORT != 0 {
        view[1] = numeric.store(numeric.multiply(numeric.add(angles[1], delta[1]), 360.0 / 65536.0));
        view[0] = numeric.store(0.0);
        view[2] = numeric.store(0.0);
        return view;
    }
    for axis in 0..3 {
        let word = numeric.to_int32(numeric.add(angles[axis], delta[axis])) as i16 as f64;
        view[axis] = numeric.store(numeric.multiply(word, 360.0 / 65536.0));
    }
    clamp_pitch_f64(&mut view, numeric);
    view
}

/// Numeric-profile view angles for rerelease (`rereleaseViewAngles`).
pub fn rerelease_view_angles_f64(
    angles: [f64; 3],
    delta: [f64; 3],
    flags: i32,
    numeric: &dyn quake_contracts::numeric::NumericOperations,
) -> [f64; 3] {
    let mut view = [0.0f64; 3];
    if flags & PMF_TIME_TELEPORT != 0 {
        view[1] = numeric.store(numeric.add(angles[1], delta[1]));
        view[0] = numeric.store(0.0);
        view[2] = numeric.store(0.0);
        return view;
    }
    for axis in 0..3 {
        view[axis] = numeric.store(numeric.add(angles[axis], delta[axis]));
    }
    clamp_pitch_f64(&mut view, numeric);
    view
}

/// Port of `classicViewAngles`.
pub fn classic_view_angles(angles: [f32; 3], delta: [f32; 3], flags: i32) -> [f32; 3] {
    let mut view = [0.0f32; 3];
    if flags & PMF_TIME_TELEPORT != 0 {
        view[1] = (angles[1] + delta[1]) * Q2_ANGLE_SCALE;
        return view;
    }
    for axis in 0..3 {
        let word = ((angles[axis] + delta[axis]) as i32 as i16) as f32;
        view[axis] = word * Q2_ANGLE_SCALE;
    }
    clamp_pitch(&mut view);
    view
}

/// Port of `rereleaseViewAngles`.
pub fn rerelease_view_angles(angles: [f32; 3], delta: [f32; 3], flags: i32) -> [f32; 3] {
    let mut view = [0.0f32; 3];
    if flags & PMF_TIME_TELEPORT != 0 {
        view[1] = angles[1] + delta[1];
        return view;
    }
    for axis in 0..3 {
        view[axis] = angles[axis] + delta[axis];
    }
    clamp_pitch(&mut view);
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_teleport() {
        assert_eq!(
            classic_view_angles([100.0, 16384.0, 5.0], [0.0; 3], PMF_TIME_TELEPORT),
            [0.0, 90.0, 0.0]
        );
    }

    #[test]
    fn classic_quantized_clamp() {
        assert_eq!(classic_view_angles([0.0, 16384.0, 0.0], [0.0; 3], 0)[1], 90.0);
        assert_eq!(classic_view_angles([20000.0, 0.0, 0.0], [0.0; 3], 0)[0], 89.0);
        assert_eq!(classic_view_angles([34000.0, 0.0, 0.0], [0.0; 3], 0)[0], -173.232421875);
    }

    #[test]
    fn rerelease_passthrough() {
        assert_eq!(
            rerelease_view_angles([5.0, 30.0, 5.0], [0.0, 10.0, 0.0], PMF_TIME_TELEPORT),
            [0.0, 40.0, 0.0]
        );
        assert_eq!(
            rerelease_view_angles([10.0, 20.0, 30.0], [1.0, 2.0, 3.0], 0),
            [11.0, 22.0, 33.0]
        );
        assert_eq!(rerelease_view_angles([100.0, 0.0, 0.0], [0.0; 3], 0)[0], 89.0);
    }

    #[test]
    fn numeric_profile_views() {
        use quake_contracts::numeric::Binary64Numeric;
        let numeric = Binary64Numeric;
        assert_eq!(
            classic_view_angles_f64([100.0, 16384.0, 5.0], [0.0; 3], PMF_TIME_TELEPORT, &numeric),
            [0.0, 90.0, 0.0]
        );
        assert_eq!(
            classic_view_angles_f64([0.0, 16384.0, 0.0], [0.0; 3], 0, &numeric),
            [0.0, 90.0, 0.0]
        );
        assert_eq!(
            rerelease_view_angles_f64([10.0, 20.0, 30.0], [1.0, 2.0, 3.0], 0, &numeric),
            [11.0, 22.0, 33.0]
        );
    }
}
