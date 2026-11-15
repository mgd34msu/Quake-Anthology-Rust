// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player pose + character kernels. Pure core of
//! `src/content/q3/foundation/player-pose.ts` and `character.ts`.

/// Pain twitch window in ms.
pub const PAIN_TWITCH_TIME: i32 = 200;
/// EF_DEAD flag.
pub const DEAD_ENTITY_FLAG: i32 = 1;
/// Movement direction offsets.
pub const MOVEMENT_OFFSETS: [i32; 8] = [0, 22, 45, -22, 0, 22, -45, -22];
/// Character bounds min.z.
pub const BOUNDS_MIN: [f64; 3] = [-15.0, -15.0, -24.0];
/// Character bounds max.
pub const BOUNDS_MAX: [f64; 3] = [15.0, 15.0, 32.0];
/// Combat mass.
pub const COMBAT_MASS: i32 = 200;
/// Regular armor protection.
pub const ARMOR_PROTECTION: f64 = 0.66;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Max health from a handicap string: 1..=100 else 100.
pub fn maximum_health(handicap: i32) -> i32 {
    if !(1..=100).contains(&handicap) {
        100
    } else {
        handicap
    }
}

/// Initial combat health: max health + 25.
pub fn initial_combat_health(handicap: i32) -> i32 {
    maximum_health(handicap) + 25
}

/// Angle difference normalized to (-180, 180].
pub fn angle_subtract(first: f64, second: f64) -> f64 {
    let mut angle = f(first - second);
    if angle.abs() > 16777216.0 {
        angle = f(angle % 360.0);
    }
    while angle > 180.0 {
        angle = f(angle - 360.0);
    }
    while angle < -180.0 {
        angle = f(angle + 360.0);
    }
    angle
}

/// Angle modulo into [0, 360).
pub fn angle_mod(angle: f64) -> f64 {
    let mut result = f(angle) % 360.0;
    if result < 0.0 {
        result += 360.0;
    }
    f(result)
}

/// Swing scale: half below half tolerance, full below tolerance, else 2.
pub fn swing_scale(distance: f64, tolerance: f64) -> f64 {
    if distance < f(f(tolerance) * 0.5) {
        0.5
    } else if distance < tolerance {
        1.0
    } else {
        2.0
    }
}

/// Swing one angle toward its destination. Returns (angle, swinging).
pub fn swing_angles(
    destination: f64,
    swing_tolerance: f64,
    clamp_tolerance: f64,
    speed: f64,
    frame_time_ms: i32,
    angle: f64,
    swinging: bool,
) -> (f64, bool) {
    let mut swinging = swinging;
    if !swinging {
        let swing = angle_subtract(angle, destination);
        if swing > swing_tolerance || swing < -swing_tolerance {
            swinging = true;
        }
    }
    if !swinging {
        return (f(angle), false);
    }
    let swing = angle_subtract(destination, angle);
    let distance = swing.abs();
    let scale = swing_scale(distance, swing_tolerance);
    let mut result_angle: f64;
    if swing >= 0.0 {
        let mut move_amount = f(f(frame_time_ms as f64 * scale) * f(speed));
        if move_amount >= swing {
            move_amount = swing;
            swinging = false;
        }
        result_angle = angle_mod(f(angle + move_amount));
    } else {
        let mut move_amount = f(f(frame_time_ms as f64 * scale) * f(-speed));
        if move_amount <= swing {
            move_amount = swing;
            swinging = false;
        }
        result_angle = angle_mod(f(angle + move_amount));
    }
    let remaining = angle_subtract(destination, result_angle);
    if remaining > clamp_tolerance {
        result_angle = angle_mod(f(destination - f(clamp_tolerance - 1.0)));
    } else if remaining < -clamp_tolerance {
        result_angle = angle_mod(f(destination + f(clamp_tolerance - 1.0)));
    }
    (result_angle, swinging)
}

/// Pain twitch roll: 20 * remaining fraction over 200ms.
pub fn pain_roll(time_ms: i32, pain_time: i32, direction: bool) -> f64 {
    let elapsed = time_ms - pain_time;
    if elapsed >= PAIN_TWITCH_TIME {
        return 0.0;
    }
    let fraction = f(1.0 - f(f(elapsed as f64) / PAIN_TWITCH_TIME as f64));
    let roll = f(20.0 * fraction);
    if direction {
        roll
    } else {
        -roll
    }
}

/// Movement offset for a direction, 0 when dead.
pub fn movement_offset(eflags: i32, direction: i32) -> i32 {
    if (eflags & DEAD_ENTITY_FLAG) != 0 {
        0
    } else if (0..MOVEMENT_OFFSETS.len()).contains(&(direction as usize)) {
        MOVEMENT_OFFSETS[direction as usize]
    } else {
        0
    }
}

/// Legs destination from head yaw + offset.
pub fn legs_destination(head_yaw: f64, offset: i32) -> f64 {
    f(head_yaw + offset as f64)
}

/// Torso destination from head yaw + quarter offset.
pub fn torso_destination(head_yaw: f64, offset: i32) -> f64 {
    f(head_yaw + f(0.25 * offset as f64))
}

/// Pitch destination: wraps negative, then scales 0.75.
pub fn pitch_destination(head_pitch: f64) -> f64 {
    if head_pitch > 180.0 {
        f(f(-360.0 + head_pitch) * 0.75)
    } else {
        f(head_pitch * 0.75)
    }
}

/// `PoseLerpFrame` (`LerpFrame` + swing state).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseLerpFrame {
    pub frame: crate::q3_animation::LerpFrame,
    pub yaw_angle: f64,
    pub yawing: bool,
    pub pitch_angle: f64,
    pub pitching: bool,
}

impl PoseLerpFrame {
    pub fn new() -> PoseLerpFrame {
        PoseLerpFrame {
            frame: crate::q3_animation::LerpFrame::new(),
            yaw_angle: 0.0,
            yawing: false,
            pitch_angle: 0.0,
            pitching: false,
        }
    }
}

/// `PlayerPoseState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerPoseState {
    pub legs: PoseLerpFrame,
    pub torso: PoseLerpFrame,
    pub pain_time: i32,
    pub pain_direction: bool,
}

/// `createPlayerPoseState`.
pub fn create_player_pose_state() -> PlayerPoseState {
    PlayerPoseState {
        legs: PoseLerpFrame::new(),
        torso: PoseLerpFrame::new(),
        pain_time: 0,
        pain_direction: false,
    }
}

/// `PlayerPose` (legs/torso/head axes).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerPose {
    pub legs: quake_contracts::math::Axis,
    pub torso: quake_contracts::math::Axis,
    pub head: quake_contracts::math::Axis,
}

/// `calculatePlayerPose` input (entity subset).
#[derive(Clone, Copy, Debug)]
pub struct PoseInput {
    pub e_flags: i32,
    pub velocity: [f64; 3],
    pub movement_direction: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub lerp_angles: [f64; 3],
    pub time_ms: i32,
    pub frame_time_ms: i32,
    pub swing_speed: f64,
    pub fixed_legs: bool,
    pub fixed_torso: bool,
}

fn subtract_angles(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [
        angle_subtract(first[0], second[0]),
        angle_subtract(first[1], second[1]),
        angle_subtract(first[2], second[2]),
    ]
}

/// `calculatePlayerPose`: hierarchical legs/torso/head axes while
/// updating owned swing state.
pub fn calculate_player_pose(state: &mut PlayerPoseState, input: PoseInput) -> PlayerPose {
    let head_angles = [input.lerp_angles[0], angle_mod(input.lerp_angles[1]), input.lerp_angles[2]];
    let mut legs_angles = [0.0, 0.0, 0.0];
    let mut torso_angles = [0.0, 0.0, 0.0];

    if (input.legs_anim & !crate::q3_animation::ANIMATION_TOGGLE_BIT) != 22
        || (input.torso_anim & !crate::q3_animation::ANIMATION_TOGGLE_BIT) != 11
    {
        state.torso.yawing = true;
        state.torso.pitching = true;
        state.legs.yawing = true;
    }

    let offset = movement_offset(input.e_flags, input.movement_direction);
    let legs_destination_value = legs_destination(head_angles[1], offset);
    let torso_destination_value = torso_destination(head_angles[1], offset);
    let (torso_yaw, swinging) = swing_angles(
        torso_destination_value,
        25.0,
        90.0,
        input.swing_speed,
        input.frame_time_ms,
        state.torso.yaw_angle,
        state.torso.yawing,
    );
    state.torso.yaw_angle = torso_yaw;
    state.torso.yawing = swinging;
    let (legs_yaw, swinging) = swing_angles(
        legs_destination_value,
        40.0,
        90.0,
        input.swing_speed,
        input.frame_time_ms,
        state.legs.yaw_angle,
        state.legs.yawing,
    );
    state.legs.yaw_angle = legs_yaw;
    state.legs.yawing = swinging;
    torso_angles = [0.0, torso_yaw, 0.0];
    legs_angles = [0.0, legs_yaw, 0.0];

    let pitch_destination_value = pitch_destination(head_angles[0]);
    let (pitch_angle, swinging) = swing_angles(
        pitch_destination_value,
        15.0,
        30.0,
        0.1,
        input.frame_time_ms,
        state.torso.pitch_angle,
        state.torso.pitching,
    );
    state.torso.pitch_angle = pitch_angle;
    state.torso.pitching = swinging;
    torso_angles = [pitch_angle, torso_angles[1], torso_angles[2]];

    if input.fixed_torso {
        torso_angles = [0.0, torso_angles[1], torso_angles[2]];
    }

    let speed = length3(input.velocity);
    if speed != 0.0 {
        let velocity = normalize3(input.velocity);
        let lean_speed = f(speed * f(0.05));
        let legs_axis = quake_core::math::qvm_angles_to_axis(legs_angles_arr(legs_angles));
        let side = f(lean_speed * dot3(velocity, vec3_arr(legs_axis.left)));
        let forward = f(lean_speed * dot3(velocity, vec3_arr(legs_axis.forward)));
        legs_angles = [
            legs_angles[0] + forward,
            legs_angles[1],
            legs_angles[2] - side,
        ];
    }

    if input.fixed_legs {
        legs_angles = [0.0, torso_angles[1], 0.0];
    }
    torso_angles = add_pain_twitch(
        torso_angles,
        input.time_ms,
        state.pain_time,
        state.pain_direction,
    );
    let head_local = subtract_angles(head_angles, torso_angles);
    let torso_local = subtract_angles(torso_angles, legs_angles);
    PlayerPose {
        legs: quake_core::math::qvm_angles_to_axis(legs_angles_arr(legs_angles)),
        torso: quake_core::math::qvm_angles_to_axis(legs_angles_arr(torso_local)),
        head: quake_core::math::qvm_angles_to_axis(legs_angles_arr(head_local)),
    }
}

fn vec3_arr(value: quake_contracts::math::Vec3) -> [f64; 3] {
    [value.x as f64, value.y as f64, value.z as f64]
}

fn legs_angles_arr(angles: [f64; 3]) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: angles[0] as f32,
        y: angles[1] as f32,
        z: angles[2] as f32,
    }
}

fn length3(value: [f64; 3]) -> f64 {
    (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

fn normalize3(value: [f64; 3]) -> [f64; 3] {
    let length = length3(value);
    if length == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    [value[0] / length, value[1] / length, value[2] / length]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `addPainTwitch`.
pub fn add_pain_twitch(torso_angles: [f64; 3], time_ms: i32, pain_time: i32, direction: bool) -> [f64; 3] {
    let roll = pain_roll(time_ms, pain_time, false).abs();
    [
        torso_angles[0],
        torso_angles[1],
        if direction { torso_angles[2] + roll } else { torso_angles[2] - roll },
    ]
}

#[cfg(test)]
mod q3_pose_tests {
    use super::*;

    #[test]
    fn health_and_bounds() {
        assert_eq!(maximum_health(0), 100);
        assert_eq!(maximum_health(50), 50);
        assert_eq!(maximum_health(100), 100);
        assert_eq!(maximum_health(101), 100);
        assert_eq!(initial_combat_health(50), 75);
        assert_eq!(BOUNDS_MIN, [-15.0, -15.0, -24.0]);
        assert_eq!(BOUNDS_MAX, [15.0, 15.0, 32.0]);
        assert_eq!(COMBAT_MASS, 200);
        assert_eq!(MOVEMENT_OFFSETS, [0, 22, 45, -22, 0, 22, -45, -22]);
    }

    #[test]
    fn angles() {
        assert_eq!(angle_subtract(10.0, 5.0), 5.0);
        assert_eq!(angle_subtract(5.0, 10.0), -5.0);
        assert_eq!(angle_subtract(350.0, 10.0), -20.0);
        assert_eq!(angle_mod(370.0), 10.0);
        assert_eq!(angle_mod(-10.0), 350.0);
        assert_eq!(swing_scale(2.0, 25.0), 0.5);
        assert_eq!(swing_scale(20.0, 25.0), 1.0);
        assert_eq!(swing_scale(30.0, 25.0), 2.0);
        let (angle, swinging) = swing_angles(100.0, 25.0, 90.0, 0.1, 100, 0.0, false);
        assert!(swinging && angle > 0.0 && angle < 100.0);
        let (settled, done) = swing_angles(10.0, 25.0, 90.0, 0.1, 100, 0.0, false);
        assert!(!done && settled == 0.0);
        let (still, _) = swing_angles(3.0, 25.0, 90.0, 0.1, 100, 0.0, false);
        assert_eq!(still, 0.0);
        assert_eq!(movement_offset(0, 2), 45);
        assert_eq!(movement_offset(DEAD_ENTITY_FLAG, 2), 0);
        assert_eq!(movement_offset(0, 9), 0);
        assert_eq!(legs_destination(90.0, 22), 112.0);
        assert_eq!(torso_destination(90.0, 22), 95.5);
        assert_eq!(pitch_destination(181.0), f(-179.0 * 0.75));
        assert_eq!(pain_roll(100, 0, true), 10.0);
        assert_eq!(pain_roll(100, 0, false), -10.0);
        assert_eq!(pain_roll(250, 0, true), 0.0);
        assert_eq!(PAIN_TWITCH_TIME, 200);
    }

    #[test]
    fn pose_swings_toward_destination() {
        let mut state = create_player_pose_state();
        let pose = calculate_player_pose(&mut state, PoseInput {
            e_flags: 0,
            velocity: [0.0, 0.0, 0.0],
            movement_direction: 2,
            legs_anim: 22,
            torso_anim: 11,
            lerp_angles: [0.0, 0.0, 0.0],
            time_ms: 100,
            frame_time_ms: 16,
            swing_speed: 1.0,
            fixed_legs: false,
            fixed_torso: false,
        });
        assert!(state.legs.yawing || state.legs.yaw_angle != 0.0);
        let _ = pose;
        let twitched = add_pain_twitch([0.0, 0.0, 0.0], 100, 0, true);
        assert_eq!(twitched[2], 10.0);
        let settled = add_pain_twitch([0.0, 0.0, 0.0], 300, 0, true);
        assert_eq!(settled[2], 0.0);
    }
}