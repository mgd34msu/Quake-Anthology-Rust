// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 turrets. Port of the pure core of `src/content/q2/base/entities/turrets.ts`
//! (g_turret.c). Think/die callbacks are host wiring; the aiming math is exact.

/// Default turret_breach speed and damage.
pub const BREACH_DEFAULT_SPEED: f64 = 50.0;
pub const BREACH_DEFAULT_DAMAGE: i32 = 10;
/// Fire spawnflag bit: set by the driver think, cleared by the breach think.
pub const FIRE_FLAG: i32 = 65536;
/// Rocket damage 100..149, speed 550 + 50*skill.
pub const FIRE_BASE_DAMAGE: f64 = 100.0;
pub const FIRE_DAMAGE_SPREAD: f64 = 50.0;
pub const FIRE_BASE_SPEED: f64 = 550.0;

/// Snap to the nearest 1/8 with halves away from zero.
pub fn snap_q2_turret_eighth(value: f64) -> f64 {
    (value * 8.0 + if value > 0.0 { 0.5 } else { -0.5 }).trunc() * 0.125
}

/// Normalize an angle into [0, 360] (source quirk: >360, not >=).
pub fn normalize_angle(value: f64) -> f64 {
    let mut value = value;
    while value > 360.0 {
        value -= 360.0;
    }
    while value < 0.0 {
        value += 360.0;
    }
    value
}

/// Shortest signed angle in [-180, 180].
pub fn short_angle(value: f64) -> f64 {
    if value < -180.0 {
        value + 360.0
    } else if value > 180.0 {
        value - 360.0
    } else {
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreachLimits {
    pub pitch_max: f64,
    pub pitch_min: f64,
    pub yaw_min: f64,
    pub yaw_max: f64,
}

/// Spawn limits: pitch max/min negate the authored fields (defaults -30/+30
/// so the effective max is 30, min -30); yaw min defaults 0, max 360.
pub fn breach_limits(minpitch: f64, maxpitch: f64, minyaw: f64, maxyaw: f64) -> BreachLimits {
    BreachLimits {
        pitch_max: -(if minpitch != 0.0 { minpitch } else { -30.0 }),
        pitch_min: -(if maxpitch != 0.0 { maxpitch } else { 30.0 }),
        yaw_min: minyaw,
        yaw_max: if maxyaw != 0.0 { maxyaw } else { 360.0 },
    }
}

/// Clamp the goal pitch into [pitch_min, pitch_max] after the >180 flip.
pub fn clamp_goal_pitch(pitch: f64, pitch_min: f64, pitch_max: f64) -> f64 {
    let mut pitch = normalize_angle(pitch);
    if pitch > 180.0 {
        pitch -= 360.0;
    }
    pitch.max(pitch_min).min(pitch_max)
}

/// Snap a goal yaw outside [yaw_min, yaw_max] to the closer limit.
pub fn clamp_goal_yaw(yaw: f64, yaw_min: f64, yaw_max: f64) -> f64 {
    let yaw = normalize_angle(yaw);
    if yaw < yaw_min || yaw > yaw_max {
        let min = short_angle((yaw_min - yaw).abs()).abs();
        let max = short_angle((yaw_max - yaw).abs()).abs();
        if min < max {
            yaw_min
        } else {
            yaw_max
        }
    } else {
        yaw
    }
}

/// Angular velocity for one axis toward the goal, capped at speed*frame.
pub fn angular_step(goal: f64, current: f64, speed: f64, frame: f64) -> f64 {
    let delta = short_angle(goal - normalize_angle(current));
    (delta).clamp(-speed * frame, speed * frame) / frame
}

/// Driver seating target: circle position snapped to 1/8, height follows the
/// breach pitch tangent plus the link height.
pub fn driver_target(
    breach_origin: [f64; 3],
    breach_angles: [f64; 3],
    radius: f64,
    yaw_offset: f64,
    height: f64,
) -> [f64; 3] {
    let radians = (breach_angles[1] + yaw_offset) * std::f64::consts::PI / 180.0;
    [
        snap_q2_turret_eighth(breach_origin[0] + radians.cos() * radius),
        snap_q2_turret_eighth(breach_origin[1] + radians.sin() * radius),
        snap_q2_turret_eighth(
            breach_origin[2]
                + radius * (breach_angles[0] * std::f64::consts::PI / 180.0).tan()
                + height,
        ),
    ]
}

/// Attack reaction time: 3 - skill (skill 0..3).
pub fn reaction_time(skill: i32) -> f64 {
    3.0 - skill as f64
}

/// Rocket fire parameters for one turret shot.
pub fn fire_params(random: f64, skill: i32) -> (i32, f64) {
    (
        (FIRE_BASE_DAMAGE + random * FIRE_DAMAGE_SPREAD).trunc() as i32,
        FIRE_BASE_SPEED + 50.0 * skill as f64,
    )
}

/// Driver link: horizontal radius and yaw offset from the breach to the driver.
pub fn link_geometry(delta: [f64; 3]) -> (f64, f64, f64) {
    let radius = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
    let yaw_offset = normalize_angle(
        quake_core::math::vector_to_angles_rule(
            quake_contracts::math::Vec3 {
                x: delta[0] as f32,
                y: delta[1] as f32,
                z: delta[2] as f32,
            },
            quake_core::math::VectorToAnglesRule::Native,
        )
        .y as f64,
    );
    (radius, yaw_offset, delta[2])
}

#[cfg(test)]
mod turret_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn snap_cases() {
        assert!(near(snap_q2_turret_eighth(1.0625), 1.125));
        assert!(near(snap_q2_turret_eighth(1.13), 1.125));
        assert!(near(snap_q2_turret_eighth(-1.13), -1.125));
        assert!(near(snap_q2_turret_eighth(0.0), 0.0));
        assert!(near(short_angle(270.0), -90.0));
        assert!(near(short_angle(-270.0), 90.0));
        assert!(near(short_angle(180.0), 180.0));
        assert!(near(normalize_angle(720.0), 360.0));
        assert!(near(normalize_angle(-30.0), 330.0));
    }

    #[test]
    fn limit_cases() {
        let b = breach_limits(0.0, 0.0, 0.0, 0.0);
        assert!(near(b.pitch_max, 30.0) && near(b.pitch_min, -30.0) && near(b.pitch_max, 30.0));
        assert!(near(b.yaw_min, 0.0) && near(b.yaw_max, 360.0));
        let b = breach_limits(-45.0, 45.0, 10.0, 350.0);
        assert!(near(b.pitch_max, 45.0) && near(b.pitch_min, -45.0));
        assert!(near(clamp_goal_pitch(30.0, -30.0, 30.0), 30.0));
        assert!(near(clamp_goal_pitch(200.0, -30.0, 30.0), -30.0));
        assert!(near(clamp_goal_pitch(100.0, -30.0, 30.0), 30.0));
        assert!(near(clamp_goal_yaw(200.0, 0.0, 360.0), 200.0));
        assert!(near(clamp_goal_yaw(400.0, 0.0, 300.0), 40.0));
        assert!(near(clamp_goal_yaw(350.0, 0.0, 300.0), 0.0));
    }

    #[test]
    fn step_cases() {
        // 50 deg/s at 0.1s frame: capped at 5 deg -> 50 deg/s
        assert!(near(angular_step(10.0, 0.0, 50.0, 0.1), 50.0));
        // short way around: goal 350 from 0 -> -10 delta -> -50 deg/s
        assert!(near(angular_step(350.0, 0.0, 50.0, 0.1), -50.0));
        // uncongested: 2 deg in one frame -> 20 deg/s
        assert!(near(angular_step(2.0, 0.0, 50.0, 0.1), 20.0));
    }

    #[test]
    fn geometry_cases() {
        // breach at origin aiming north, driver at radius 20
        let target = driver_target([0.0, 0.0, 0.0], [0.0, 90.0, 0.0], 20.0, 0.0, 5.0);
        assert!(near(target[0], 0.0) && near(target[1], 20.0) && near(target[2], 5.0));
        assert!(near(reaction_time(0), 3.0) && near(reaction_time(3), 0.0));
        let (dmg, spd) = fire_params(0.5, 2);
        assert_eq!(dmg, 125);
        assert!(near(spd, 650.0));
        assert_eq!(BREACH_DEFAULT_SPEED, 50.0);
        assert_eq!(FIRE_FLAG, 65536);
        let (r, y, h) = link_geometry([10.0, 0.0, 4.0]);
        assert!(near(r, 10.0) && near(y, 0.0) && near(h, 4.0));
    }
}
