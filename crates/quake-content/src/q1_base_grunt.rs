// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base grunt/dog kernels. Pure core of
//! `src/content/q1/base/grunt.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Trooper melee damage roll: (r1+r2+r3)*8.
pub fn trooper_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    f((r1 + r2 + r3) * 8.0)
}
/// Grunt ranged chance ladder: dist <120 -> .9, <500 -> .4, else .05.
pub fn grunt_ranged_chance(distance: f64) -> f64 {
    if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    }
}
/// Dog bite damage: 10 + 10*r.
/// Army fire: lead 0.2, spread 0.1 pellets.
pub const ARMY_FIRE_LEAD: f64 = 0.2;
pub const ARMY_FIRE_SPREAD: f64 = 0.1;
/// Dog bite gate range.
pub const DOG_BITE_RANGE: f64 = 100.0;
/// Army check-attack chance by distance.
pub fn army_check_chance(distance: f64) -> f64 {
    if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    }
}

/// Dog bite damage roll gate helper.
pub fn dog_bite_damage(r: f64) -> f64 {
    f(10.0 + 10.0 * r)
}
/// Dog jump velocity: forward*300 + z 200.
pub const DOG_JUMP_FORWARD: f64 = 300.0;
pub const DOG_JUMP_Z: f64 = 200.0;
/// Dog pain branch: r > 0.5 -> pain1 else painb1.
pub fn dog_pain_frame(r: f64) -> &'static str {
    if r > 0.5 {
        "dog_pain1"
    } else {
        "dog_painb1"
    }
}
/// Grunt lefty flip chance.
pub const LEFTY_CHANCE: f64 = 0.3;
/// Melee attack finished: 1 + r.
pub fn attack_finished(r: f64) -> f64 {
    1.0 + r
}
/// Spawn time clamp for v5 grunt/dog cursors (pure index core).
pub fn legacy_frame(first: usize, index: usize) -> usize {
    first + index
}

#[cfg(test)]
mod q1_base_grunt_tests {
    use super::*;

    #[test]
    fn damage() {
        assert_eq!(trooper_damage(1.0, 1.0, 1.0), 24.0);
        assert_eq!(grunt_ranged_chance(100.0), 0.9);
        assert_eq!(grunt_ranged_chance(300.0), 0.4);
        assert_eq!(grunt_ranged_chance(600.0), 0.05);
    }

    #[test]
    fn dog() {
        assert_eq!(dog_bite_damage(0.5), 15.0);
        assert_eq!(DOG_JUMP_FORWARD, 300.0);
        assert_eq!(DOG_JUMP_Z, 200.0);
        assert_eq!(dog_pain_frame(0.6), "dog_pain1");
        assert_eq!(dog_pain_frame(0.4), "dog_painb1");
        assert_eq!(LEFTY_CHANCE, 0.3);
        assert_eq!(attack_finished(0.5), 1.5);
        assert_eq!(legacy_frame(4, 2), 6);
    }
}
