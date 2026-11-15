// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon presentation kernels. Pure core of
//! `src/content/q3/presentation/weapons.ts` (cg_weapons.c): impact sounds,
//! surface masks, and weapon selection cycling.

pub const IMPACT_DEFAULT: i32 = 0;
pub const IMPACT_METAL: i32 = 1;
pub const IMPACT_FLESH: i32 = 2;
pub const CONTENTS_WATER: i32 = 32;
pub const MASK_SHOT: i32 = 1 | 0x200_0000 | 0x400_0000;
pub const SURF_NOIMPACT: i32 = 16;
pub const SURF_METALSTEPS: i32 = 4096;
pub const WEAPON_SLOTS: i32 = 16;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Impact sound for a wall hit: metal steps get METAL.
pub fn impact_sound(surface_flags: i32) -> i32 {
    if (surface_flags & SURF_METALSTEPS) != 0 {
        IMPACT_METAL
    } else {
        IMPACT_DEFAULT
    }
}

/// Whether a trace hit rejects impacts.
pub fn no_impact(surface_flags: i32) -> bool {
    (surface_flags & SURF_NOIMPACT) != 0
}

/// Weapon cycling step with wrap over 16 slots.
pub fn cycle_step(selected: i32, direction: i32) -> i32 {
    (selected + direction + WEAPON_SLOTS) % WEAPON_SLOTS
}

/// Out-of-ammo fallback scan: first selectable below the current index.
pub fn out_of_ammo_scan(selectable: &[bool; 16], from: i32) -> i32 {
    let mut index = from.min(15);
    while index > 0 {
        if selectable[index as usize] {
            return index;
        }
        index -= 1;
    }
    -1
}

/// Selectable weapon numbers: 1..=15 with ammo and ownership.
pub fn is_selectable(number: i32, ammo: i32, owned_bit: bool) -> bool {
    (1..=15).contains(&number) && ammo != 0 && owned_bit
}

#[cfg(test)]
mod q3_weapons_tests {
    use super::*;

    #[test]
    fn impacts() {
        assert_eq!(IMPACT_DEFAULT, 0);
        assert_eq!(IMPACT_METAL, 1);
        assert_eq!(IMPACT_FLESH, 2);
        assert_eq!(CONTENTS_WATER, 32);
        assert_eq!(MASK_SHOT, 1 | 0x2000000 | 0x4000000);
        assert_eq!(SURF_NOIMPACT, 16);
        assert_eq!(SURF_METALSTEPS, 4096);
        assert_eq!(impact_sound(4096), 1);
        assert_eq!(impact_sound(0), 0);
        assert!(no_impact(16));
        assert!(!no_impact(4096));
    }

    #[test]
    fn selection() {
        assert_eq!(cycle_step(1, 1), 2);
        assert_eq!(cycle_step(1, -1), 0);
        assert_eq!(cycle_step(15, 1), 0);
        assert_eq!(WEAPON_SLOTS, 16);
        let mut selectable = [false; 16];
        selectable[3] = true;
        selectable[7] = true;
        assert_eq!(out_of_ammo_scan(&selectable, 10), 7);
        assert_eq!(out_of_ammo_scan(&selectable, 4), 3);
        assert_eq!(out_of_ammo_scan(&selectable, 3), 3);
        assert_eq!(out_of_ammo_scan(&selectable, 2), -1);
        assert!(is_selectable(5, 10, true));
        assert!(!is_selectable(5, 0, true));
        assert!(!is_selectable(0, 10, true));
        assert!(!is_selectable(16, 10, true));
    }
}
