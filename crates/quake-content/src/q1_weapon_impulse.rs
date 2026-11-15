// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon impulse.
//! Port of the selection kernels in
//! `src/content/composition/q1/commands.ts` (weapons.qc
//! `W_ChangeWeapon`, `CycleWeaponCommand`): impulse mapping,
//! ammo minima, and CTF cycle order.

/// Q1 base weapons in impulse order.
pub const WEAPONS: &[&str] = &[
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];

/// Impulse weapon (1..=8).
pub fn impulse_weapon(impulse: i32) -> Option<&'static str> {
    if (1..=8).contains(&impulse) {
        Some(WEAPONS[(impulse - 1) as usize])
    } else {
        None
    }
}

/// Ammo minimum for a weapon.
pub fn ammo_minimum(weapon: &str) -> usize {
    if matches!(weapon, "supershotgun" | "supernailgun") {
        2
    } else {
        1
    }
}

/// `W_ChangeWeapon` outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponImpulse {
    NoWeapon,
    NotEnoughAmmo,
    Selected,
    Unhandled,
}

/// `q1WeaponImpulse` direct-selection leg.
pub fn impulse_outcome(impulse: i32, owned: bool, has_ammo: bool) -> WeaponImpulse {
    let Some(weapon) = impulse_weapon(impulse) else {
        if impulse == 10 || impulse == 12 {
            return WeaponImpulse::Unhandled;
        }
        return WeaponImpulse::Unhandled;
    };
    let _ = weapon;
    if !owned {
        WeaponImpulse::NoWeapon
    } else if !has_ammo {
        WeaponImpulse::NotEnoughAmmo
    } else {
        WeaponImpulse::Selected
    }
}

/// Cycle selection (impulses 10/12): the next owned weapon with
/// enough ammo.
pub fn cycle_weapon(
    current_index: usize,
    reverse: bool,
    owns: &impl Fn(&str) -> bool,
    has_ammo: &impl Fn(&str) -> bool,
    weapons: &[&str],
) -> Option<String> {
    let count = weapons.len();
    for offset in 1..=count {
        let index = if reverse {
            (current_index + count * 2 - offset) % count
        } else {
            (current_index + offset) % count
        };
        let weapon = weapons[index];
        if owns(weapon) && has_ammo(weapon) {
            return Some(weapon.to_string());
        }
    }
    None
}

/// CTF cycle insertion: grapple sits between axe and shotgun.
pub fn ctf_weapon_order<'a>(weapons: &'a [&'a str], grapple: &'a str) -> Vec<(&'a str, Option<&'a str>)> {
    let mut order: Vec<(&str, Option<&str>)> = vec![("q1:weapon/axe", Some("axe"))];
    order.push((grapple, None));
    for weapon in weapons {
        if *weapon == "axe" {
            continue;
        }
        order.push((weapon, Some(weapon)));
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulses() {
        assert_eq!(impulse_weapon(1), Some("axe"));
        assert_eq!(impulse_weapon(8), Some("lightning"));
        assert_eq!(impulse_weapon(9), None);
        assert_eq!(ammo_minimum("supershotgun"), 2);
        assert_eq!(ammo_minimum("shotgun"), 1);
        assert_eq!(impulse_outcome(1, false, true), WeaponImpulse::NoWeapon);
        assert_eq!(impulse_outcome(1, true, false), WeaponImpulse::NotEnoughAmmo);
        assert_eq!(impulse_outcome(1, true, true), WeaponImpulse::Selected);
        let next = cycle_weapon(0, false, &|weapon| weapon == "shotgun", &|_| true, WEAPONS);
        assert_eq!(next, Some("shotgun".to_string()));
        let next = cycle_weapon(1, true, &|weapon| weapon == "axe", &|_| true, WEAPONS);
        assert_eq!(next, Some("axe".to_string()));
        let order = ctf_weapon_order(WEAPONS, "q1:weapon/grapple");
        assert_eq!(order[1].0, "q1:weapon/grapple");
        assert_eq!(order[1].1, None);
    }
}
