// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 hipnotic hazard kernels. Pure core of
//! `src/content/q1/missionpacks/world/hipnotic-hazards.ts`.

/// Lava ball default damage: 30.
pub const LAVA_BALL_DAMAGE: i32 = 30;
/// Shub damage.
pub const SHUB_DAMAGE: i32 = 10000;
/// Shub speed.
pub const SHUB_SPEED: i32 = 210;
/// Gore heal.
pub const GORE_HEAL: i32 = 10;
/// Wetsuit hazard speed scale.
pub const WETSUIT_SPEED_SCALE: f64 = 0.6;

/// Skill damage: 2 + 5*skill.
pub fn skill_damage(skill: i32) -> i32 {
    2 + 5 * skill
}
/// Hazard speed with wetsuit flag.
pub fn hazard_speed(speed: f64, wet: bool) -> f64 {
    if wet {
        speed * 0.6
    } else {
        speed
    }
}
/// Lava ball damage default.
pub fn lava_damage(given: i32) -> i32 {
    if given == 0 {
        30
    } else {
        given
    }
}
/// Shub damage/speed defaults.
pub fn shub_defaults(damage: i32, speed: i32) -> (i32, i32) {
    (
        if damage == 0 { SHUB_DAMAGE } else { damage },
        if speed == 0 { SHUB_SPEED } else { speed },
    )
}
/// Gore heal target.
pub fn gore_heal(health: i32) -> i32 {
    health + GORE_HEAL
}

#[cfg(test)]
mod q1_hazards_tests {
    use super::*;

    #[test]
    fn damages() {
        assert_eq!(LAVA_BALL_DAMAGE, 30);
        assert_eq!(SHUB_DAMAGE, 10000);
        assert_eq!(SHUB_SPEED, 210);
        assert_eq!(skill_damage(0), 2);
        assert_eq!(skill_damage(3), 17);
        assert_eq!(lava_damage(0), 30);
        assert_eq!(lava_damage(40), 40);
        assert_eq!(shub_defaults(0, 0), (10000, 210));
        assert_eq!(shub_defaults(50, 300), (50, 300));
        assert_eq!(gore_heal(20), 30);
    }

    #[test]
    fn speeds() {
        assert_eq!(WETSUIT_SPEED_SCALE, 0.6);
        assert_eq!(hazard_speed(100.0, true), 60.0);
        assert_eq!(hazard_speed(100.0, false), 100.0);
    }
}
