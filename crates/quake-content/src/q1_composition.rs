// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 composition kernels. Pure core of
//! `src/content/composition/q1/commands.ts`, `give.ts`.

/// Weapon cycle offset: 10 -> +1, 12 -> -1.
pub fn cycle_direction(impulse: i32) -> Option<i32> {
    match impulse {
        10 => Some(1),
        12 => Some(-1),
        _ => None,
    }
}
/// Impulse 1-8 selects weapon index.
pub fn impulse_weapon(impulse: i32) -> Option<usize> {
    if (1..=8).contains(&impulse) {
        Some((impulse - 1) as usize)
    } else {
        None
    }
}
/// Ammo minimum: supershotgun/supernailgun 2 else 1.
pub fn ammo_minimum(weapon: &str) -> usize {
    if weapon == "supershotgun" || weapon == "supernailgun" {
        2
    } else {
        1
    }
}
/// Amplitude: count >= minimum.
pub fn ammo_ok(count: usize, weapon: &str) -> bool {
    count >= ammo_minimum(weapon)
}
/// Armor absorption ladder.
pub fn armor_absorption(points: usize) -> f64 {
    if points > 150 {
        0.8
    } else if points > 100 {
        0.6
    } else {
        0.3
    }
}
/// Armor item by points.
pub fn armor_item(points: usize) -> &'static str {
    if points > 150 {
        "q1:item_armorInv"
    } else if points > 100 {
        "q1:item_armor2"
    } else {
        "q1:item_armor1"
    }
}
/// Impulse 11 flag step: fround(2*flags+1).
pub fn impulse11_flags(flags: f64) -> f64 {
    (flags * 2.0 + 1.0) as f32 as f64
}
/// Cycle next index among `len`.
pub fn cycle_next(current: usize, direction: i32, len: usize) -> usize {
    ((current as i32 + direction).rem_euclid(len as i32)) as usize
}
/// Impulse-9 ammo table.
pub const IMPULSE9_AMMO: [(&str, usize, usize); 4] = [
    ("q1:ammo/shells", 100, 100),
    ("q1:ammo/nails", 200, 200),
    ("q1:ammo/rockets", 100, 100),
    ("q1:ammo/cells", 200, 100),
];

#[cfg(test)]
mod q1_composition_tests {
    use super::*;

    #[test]
    fn impulses() {
        assert_eq!(cycle_direction(10), Some(1));
        assert_eq!(cycle_direction(12), Some(-1));
        assert_eq!(cycle_direction(11), None);
        assert_eq!(impulse_weapon(1), Some(0));
        assert_eq!(impulse_weapon(8), Some(7));
        assert_eq!(impulse_weapon(9), None);
        assert_eq!(cycle_next(0, -1, 8), 7);
        assert_eq!(cycle_next(7, 1, 8), 0);
    }

    #[test]
    fn ammo_and_armor() {
        assert_eq!(ammo_minimum("supershotgun"), 2);
        assert_eq!(ammo_minimum("supernailgun"), 2);
        assert_eq!(ammo_minimum("rocketlauncher"), 1);
        assert!(ammo_ok(2, "supershotgun"));
        assert!(!ammo_ok(1, "supershotgun"));
        assert_eq!(armor_absorption(200), 0.8);
        assert_eq!(armor_absorption(150), 0.6);
        assert_eq!(armor_absorption(101), 0.6);
        assert_eq!(armor_absorption(100), 0.3);
        assert_eq!(armor_item(200), "q1:item_armorInv");
        assert_eq!(armor_item(101), "q1:item_armor2");
        assert_eq!(armor_item(50), "q1:item_armor1");
        assert_eq!(impulse11_flags(5.0), 11.0);
        assert_eq!(IMPULSE9_AMMO.len(), 4);
    }
}
