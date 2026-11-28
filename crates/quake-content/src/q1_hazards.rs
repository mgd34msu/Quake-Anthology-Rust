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
