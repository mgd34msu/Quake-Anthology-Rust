// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease berserk kernels. Pure core of
//! `src/content/q2/rerelease/monsters/berserk.ts`. AI wiring, trace, and
//! damage delivery stay host-bound.

/// Berserk species stats.
pub const BERSERK_HEALTH: f64 = 240.0;
pub const BERSERK_GIB: f64 = -60.0;
pub const BERSERK_MASS: f64 = 250.0;
pub const BERSERK_SCALE: f64 = 1.0;
pub const BERSERK_MODEL: &str = "models/monsters/berserk/tris.md2";
pub const BERSERK_CLASSNAME: &str = "monster_berserk";
pub const BERSERK_KIND: &str = "berserk";
pub const BERSERK_INITIAL_MOVE: &str = "berserk_move_stand";

/// Slam damage/kick/radius.
pub const SLAM_DAMAGE: f64 = 8.0;
pub const SLAM_KICK: f64 = 300.0;
pub const SLAM_RADIUS: f64 = 165.0;
/// Slam falloff: `min(1, 1 - distance / radius)`.
pub fn slam_amount(distance: f64, radius: f64) -> f64 {
    (1.0 - distance / radius).min(1.0)
}
/// Slam damage applies `max(1, damage * amount^2)` truncated.
pub fn slam_damage(damage: f64, amount: f64) -> f64 {
    (damage * amount * amount).max(1.0).trunc()
}
/// Slam victim pop-up floor (z 270) and wall-trace mask (3).
pub const SLAM_POP: f64 = 270.0;
pub const SLAM_MASK: i32 = 3;

/// High-gravity multiplier: falling 2.25x, rising 5.25x, scaled by 800/gravity.
pub fn high_gravity(falling: bool, gravity: f64) -> f64 {
    let base = if falling { 2.25 } else { 5.25 };
    base * (800.0 / gravity)
}

/// Melee within 80 units.
pub const MELEE_RANGE: f64 = 80.0;
/// Strike jump beyond 150 units, 50% chance, 5s cooldown.
pub const STRIKE_RANGE: f64 = 150.0;
pub const STRIKE_CHANCE: f64 = 0.5;
pub const STRIKE_COOLDOWN: f64 = 5.0;
/// Run attack within 500 units.
pub const RUN_ATTACK_RANGE: f64 = 500.0;
/// Pain choice: damage <= 50 or 50% chance -> pain1, else pain2.
pub fn pain_choice(damage: f64, random: f64) -> bool {
    damage <= 50.0 || random < 0.5
}
/// Pain window (3s).
pub const PAIN_WINDOW: f64 = 3.0;

#[cfg(test)]
mod berserk_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(BERSERK_HEALTH, 240.0);
        assert_eq!(BERSERK_GIB, -60.0);
        assert_eq!(BERSERK_MASS, 250.0);
        assert_eq!(BERSERK_SCALE, 1.0);
        assert_eq!(BERSERK_MODEL, "models/monsters/berserk/tris.md2");
        assert_eq!(BERSERK_CLASSNAME, "monster_berserk");
        assert_eq!(BERSERK_INITIAL_MOVE, "berserk_move_stand");
    }

    #[test]
    fn slam_and_attack() {
        assert_eq!(SLAM_DAMAGE, 8.0);
        assert_eq!(SLAM_KICK, 300.0);
        assert_eq!(SLAM_RADIUS, 165.0);
        assert_eq!(slam_amount(0.0, 165.0), 1.0);
        assert!((slam_amount(82.5, 165.0) - 0.5).abs() < 1e-9);
        assert_eq!(slam_damage(8.0, 1.0), 8.0);
        assert_eq!(slam_damage(8.0, 0.5), 2.0);
        assert_eq!(slam_damage(8.0, 0.1), 1.0);
        assert_eq!(SLAM_POP, 270.0);
        assert_eq!(SLAM_MASK, 3);
        assert_eq!(high_gravity(true, 800.0), 2.25);
        assert_eq!(high_gravity(false, 800.0), 5.25);
        assert_eq!(high_gravity(true, 400.0), 4.5);
        assert_eq!(MELEE_RANGE, 80.0);
        assert_eq!(STRIKE_RANGE, 150.0);
        assert_eq!(STRIKE_COOLDOWN, 5.0);
        assert_eq!(RUN_ATTACK_RANGE, 500.0);
        assert!(pain_choice(40.0, 0.9));
        assert!(pain_choice(100.0, 0.4));
        assert!(!pain_choice(100.0, 0.9));
        assert_eq!(PAIN_WINDOW, 3.0);
    }
}
