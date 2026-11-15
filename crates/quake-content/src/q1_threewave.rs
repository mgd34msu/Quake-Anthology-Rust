// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 threewave grapple kernels. Pure core of
//! `src/content/q1/equipment/threewave-grapple.ts`,
//! `threewave-weapon.ts`.

/// Hook lifetime: 5 seconds.
pub const HOOK_LIFETIME: f64 = 5.0;
/// Hook think interval: 0.1.
pub const HOOK_THINK: f64 = 0.1;
/// Hook touch damage: 10.
pub const HOOK_TOUCH_DAMAGE: usize = 10;
/// Pull pulse damage: 1.
pub const PULL_DAMAGE: usize = 1;
/// Hook state id.
pub const HOOK_STATE_ID: &str = "q1:equipment:threewave-grapple";

/// Hook alive: time < fired + 5.
pub fn hook_alive(time: f64, fired: f64) -> bool {
    time < fired + HOOK_LIFETIME
}
/// Hook release gate: release input or dead owner.
pub fn hook_vanish(release: bool, owner_health: i32) -> bool {
    release || owner_health <= 0
}
/// Hook link class.
pub const HOOK_LINK_CLASS: &str = "ctf_hook_link";

/// `threewaveCharacterPose` receiver gate: the target drives, the hook is
/// the receiver, and neither side has an active weapon posture.
pub fn threewave_pose_receiver(hook_active: bool, hooked: bool, weapon_posture: bool) -> bool {
    hook_active && hooked && !weapon_posture
}

/// `threewaveCharacterPose` model index.
pub const THREEWAVE_POSE_MODEL: &str = "model_index:9";

/// `ThreewaveWeapon.movingFrame`: fast hook-moving frame 4, else 3.
pub fn threewave_moving_frame(velocity_length: f64) -> u32 {
    if velocity_length >= 750.0 { 4 } else { 3 }
}

/// `ThreewaveGrapple.pull` speed law: distance-scaled up to 1000.
pub fn threewave_pull_speed(distance: f64) -> f64 {
    if distance <= 100.0 { distance * 10.0 } else { 1000.0 }
}

/// `ThreewaveGrapple.pull` velocity: normalized relative vector at pull speed.
pub fn threewave_pull_velocity(relative: [f64; 3]) -> [f64; 3] {
    let distance = (relative[0] * relative[0] + relative[1] * relative[1] + relative[2] * relative[2]).sqrt();
    if distance == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let speed = threewave_pull_speed(distance);
    [
        relative[0] / distance * speed,
        relative[1] / distance * speed,
        relative[2] / distance * speed,
    ]
}

/// `ThreewaveGrapple.pull` chain style toggle: moving styles 3->2, then 2->3.
pub fn threewave_style_next(traveled: f64, style: i32) -> i32 {
    if traveled > 10.0 && style == 3 {
        2
    } else if traveled < 10.0 && style == 2 {
        3
    } else {
        style
    }
}

/// `ThreewaveGrapple.fire` hook speed and spin.
pub const HOOK_FLY_SPEED: f64 = 800.0;
/// Hook model.
pub const HOOK_MODEL: &str = "progs/star.mdl";
/// Hook angular velocity z.
pub const HOOK_ANGULAR_Z: f64 = -500.0;
/// Classic chain link model.
pub const HOOK_LINK_MODEL: &str = "progs/bit.mdl";

/// `ThreewaveGrapple.fire` yaw/pitch from direction (degrees).
pub fn threewave_fire_angles(direction: [f64; 3]) -> (f64, f64) {
    let yaw = direction[1].atan2(direction[0]) * 180.0 / std::f64::consts::PI;
    let pitch = direction[2]
        .atan2((direction[0] * direction[0] + direction[1] * direction[1]).sqrt())
        * 180.0
        / std::f64::consts::PI;
    let yaw = if yaw < 0.0 { yaw + 360.0 } else { yaw };
    (yaw, pitch)
}

/// Classic chain link parameters for `number` in 1..=3.
pub fn threewave_link_params(number: f64) -> (f64, [f64; 3], [f64; 3]) {
    let weapon = number / 4.0;
    let angular = [310.0, 410.0, 510.0];
    let angles = [31.0 * number, 41.0 * number, 51.0 * number];
    (weapon, angular, angles)
}

/// Pull pulse particle color.
pub const PULSE_COLOR: u32 = 73;
/// Pull pulse spray count.
pub const PULSE_COUNT: usize = 40;
/// Touch impact particle count.
pub const TOUCH_COUNT: usize = 20;
/// Particle direction scale.
pub const PARTICLE_SCALE: f64 = 0.1;
/// Trail beam offset back from hook forward.
pub const TRAIL_BACK: f64 = -7.0;
/// Trail beam height above owner origin.
pub const TRAIL_HEIGHT: f64 = 16.0;

/// `ThreewaveGrapple.pull` spray base vector from unit randoms.
pub fn threewave_spray(rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    [100.0 * (rx * 2.0 - 1.0), 100.0 * (ry * 2.0 - 1.0), 100.0 * (rz * 2.0 - 1.0) + 50.0]
}

/// `threewaveCharacterPose` frame mapping. `time_since_fired` is
/// `game.time - hook ctf.fired`.
pub fn threewave_pose_frame(weapon_frame: u32, hook_present: bool, time_since_fired: f64) -> Option<u32> {
    match weapon_frame {
        2 => Some(137),
        3 => Some(if hook_present && time_since_fired < 0.1 { 138 } else { 139 }),
        4 => Some(73),
        5 => Some(140),
        _ => None,
    }
}

#[cfg(test)]
mod q1_threewave_tests {
    use super::*;

    #[test]
    fn hooks() {
        assert_eq!(HOOK_LIFETIME, 5.0);
        assert_eq!(HOOK_THINK, 0.1);
        assert_eq!(HOOK_TOUCH_DAMAGE, 10);
        assert_eq!(PULL_DAMAGE, 1);
        assert!(hook_alive(4.0, 0.0));
        assert!(!hook_alive(5.0, 0.0));
        assert!(hook_vanish(true, 100));
        assert!(hook_vanish(false, 0));
        assert!(!hook_vanish(false, 100));
        assert_eq!(HOOK_LINK_CLASS, "ctf_hook_link");
        assert_eq!(HOOK_STATE_ID, "q1:equipment:threewave-grapple");
        assert!(threewave_pose_receiver(true, true, false));
        assert!(!threewave_pose_receiver(true, true, true));
        assert!(!threewave_pose_receiver(false, true, false));
        assert_eq!(THREEWAVE_POSE_MODEL, "model_index:9");
        assert_eq!(threewave_moving_frame(749.9), 3);
        assert_eq!(threewave_moving_frame(750.0), 4);
        assert_eq!(threewave_pose_frame(2, false, 0.0), Some(137));
        assert_eq!(threewave_pose_frame(3, true, 0.05), Some(138));
        assert_eq!(threewave_pose_frame(3, true, 0.1), Some(139));
        assert_eq!(threewave_pose_frame(3, false, 0.05), Some(139));
        assert_eq!(threewave_pose_frame(4, true, 0.0), Some(73));
        assert_eq!(threewave_pose_frame(5, false, 0.0), Some(140));
        assert_eq!(threewave_pose_frame(0, false, 0.0), None);
        assert_eq!(threewave_pull_speed(50.0), 500.0);
        assert_eq!(threewave_pull_speed(100.0), 1000.0);
        assert_eq!(threewave_pull_speed(200.0), 1000.0);
        assert_eq!(threewave_pull_velocity([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        assert_eq!(threewave_pull_velocity([0.0, 0.0, 50.0]), [0.0, 0.0, 500.0]);
        assert_eq!(threewave_style_next(20.0, 3), 2);
        assert_eq!(threewave_style_next(5.0, 2), 3);
        assert_eq!(threewave_style_next(20.0, 2), 2);
        assert_eq!(HOOK_FLY_SPEED, 800.0);
        assert_eq!(HOOK_MODEL, "progs/star.mdl");
        assert_eq!(HOOK_LINK_MODEL, "progs/bit.mdl");
        assert_eq!(threewave_fire_angles([1.0, 0.0, 0.0]), (0.0, 0.0));
        assert_eq!(threewave_fire_angles([0.0, -1.0, 0.0]).0, 270.0);
        assert_eq!(threewave_link_params(2.0), (0.5, [310.0, 410.0, 510.0], [62.0, 82.0, 102.0]));
        assert_eq!(PULSE_COLOR, 73);
        assert_eq!(PULSE_COUNT, 40);
        assert_eq!(TOUCH_COUNT, 20);
        assert_eq!(threewave_spray(0.5, 0.5, 0.5), [0.0, 0.0, 50.0]);
    }
}
