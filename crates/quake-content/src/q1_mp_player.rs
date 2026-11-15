// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack player kernels. Pure core of
//! `src/content/q1/missionpacks/player.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Vengeance sphere damage.
pub const VENGEANCE_DAMAGE: usize = 1000;
/// Quad armor scale: lava_spike 0.7 else 0.3.
pub fn quad_scale(lava_spike: bool) -> f64 {
    if lava_spike {
        0.7
    } else {
        0.3
    }
}
/// Quad scaled damage.
pub fn quad_damage(damage: f64, lava_spike: bool) -> f64 {
    f(damage * quad_scale(lava_spike))
}
/// Empathy reflect: half.
pub fn empathy_reflect(damage: f64) -> f64 {
    f(damage / 2.0)
}
/// Reflected contribution floor.
pub fn reflected_floor() -> i32 {
    1
}

#[cfg(test)]
mod q1_mp_player_tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(VENGEANCE_DAMAGE, 1000);
        assert_eq!(quad_scale(true), 0.7);
        assert_eq!(quad_scale(false), 0.3);
        assert_eq!(quad_damage(100.0, true), 70.0);
        assert_eq!(quad_damage(100.0, false), 30.0);
        assert_eq!(empathy_reflect(80.0), 40.0);
        assert_eq!(reflected_floor(), 1);
    }
}
