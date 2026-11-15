// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon pure kernels (PM_Weapon).
//! Pure core of `src/movement/q3/weapon.ts`: firing-delay scaling,
//! weapon-validity/cap rules, per-weapon fire intervals, and the
//! holdable-use decision (`stepQ3Holdable`).
//!
//! The stateful `WeaponStep` machine (external holster slot phases,
//! torso events, ammo side effects) stays host-side.

/// Powerup tags used by `q3WeaponDelay`.
pub const PW_SCOUT: i32 = 10;
pub const PW_AMMOREGEN: i32 = 13;
/// Holdable tag for the medkit exception.
pub const HI_MEDKIT: i32 = 2;
/// Event base for use-item events (`EV_USE_ITEM0`).
pub const EV_USE_ITEM0: i32 = 24;
/// Move flag marking a held use-item.
pub const USE_ITEM_HELD: i32 = 1024;

/// Product variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    BaseQ3,
    MissionPack,
}

/// Weapon enum values (`WP_*`).
pub const WP_NONE: i32 = 0;
pub const WP_GAUNTLET: i32 = 1;
pub const WP_MACHINEGUN: i32 = 2;
pub const WP_SHOTGUN: i32 = 3;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_LIGHTNING: i32 = 6;
pub const WP_RAILGUN: i32 = 7;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const WP_CHAINGUN: i32 = 13;

/// Exclusive weapon bound: 14 for missionpack, 11 for base Q3.
pub fn weapon_limit(product: Product) -> i32 {
    match product {
        Product::MissionPack => 14,
        Product::BaseQ3 => 11,
    }
}

/// `q3WeaponDelay`: scout divides by 1.5, amm regen/haste by 1.3 (truncated).
pub fn weapon_delay(milliseconds: i32, persistent: i32, haste: bool) -> i32 {
    if persistent == PW_SCOUT {
        ((milliseconds as f64) / 1.5).trunc() as i32
    } else if persistent == PW_AMMOREGEN || haste {
        ((milliseconds as f64) / 1.3).trunc() as i32
    } else {
        milliseconds
    }
}

/// Whether `weapon` is a named enum value (1..=13); 0 is NONE.
pub fn is_named_weapon(weapon: i32) -> bool {
    (1..=13).contains(&weapon)
}

/// Canonicalize a requested weapon the way `finishWeaponChange` does:
/// unnamed values fall back to NONE.
pub fn canonical_weapon(requested: i32) -> i32 {
    if requested == WP_NONE || is_named_weapon(requested) {
        requested
    } else {
        WP_NONE
    }
}

/// Apply product cap and ownership bit after canonicalization.
pub fn finalize_weapon(requested: i32, product: Product, owned_weapons: i32) -> i32 {
    let mut weapon = canonical_weapon(requested);
    if weapon >= weapon_limit(product) {
        weapon = WP_NONE;
    }
    if owned_weapons & (1 << weapon) == 0 {
        weapon = WP_NONE;
    }
    weapon
}

/// Whether `beginWeaponChange` starts a drop for this request.
pub fn begins_weapon_change(
    requested: i32,
    product: Product,
    owned_weapons: i32,
    weapon_state: i32,
) -> bool {
    const WEAPON_DROPPING: i32 = 2;
    if requested <= WP_NONE
        || requested >= weapon_limit(product)
        || owned_weapons & (1 << requested) == 0
        || weapon_state == WEAPON_DROPPING
    {
        return false;
    }
    true
}

/// Fire interval (`addTime`) per weapon; missionpack adjusts nail/prox/chain.
pub fn firing_interval(weapon: i32, product: Product) -> i32 {
    match weapon {
        WP_LIGHTNING => 50,
        WP_SHOTGUN => 1000,
        WP_MACHINEGUN | WP_PLASMAGUN => 100,
        WP_GRENADE_LAUNCHER | WP_ROCKET_LAUNCHER => 800,
        WP_RAILGUN => 1500,
        WP_BFG => 200,
        WP_NAILGUN => {
            if product == Product::MissionPack {
                1000
            } else {
                400
            }
        }
        WP_PROX_LAUNCHER => {
            if product == Product::MissionPack {
                800
            } else {
                400
            }
        }
        WP_CHAINGUN => {
            if product == Product::MissionPack {
                30
            } else {
                400
            }
        }
        _ => 400,
    }
}

/// Holdable-use decision outcome for `stepQ3Holdable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldableOutcome {
    /// Already held: consumes the step without raising a new event.
    ConsumedWhileHeld,
    /// Fresh press consumed the item; event code follows.
    UsedNow(i32),
    /// Not consumed (button released path also clears the held flag).
    NotConsumed,
}

/// Pure decision part of `stepQ3Holdable`. Caller applies the flag/item/tag
/// mutation and emits the event for `UsedNow`.
pub fn step_holdable_decision(
    pm_flags: i32,
    pressed: bool,
    holdable_tag: i32,
    health: i32,
    max_health: i32,
) -> HoldableOutcome {
    if !pressed {
        return HoldableOutcome::NotConsumed;
    }
    if pm_flags & USE_ITEM_HELD != 0 {
        return HoldableOutcome::ConsumedWhileHeld;
    }
    if holdable_tag == HI_MEDKIT && health >= max_health + 25 {
        // Medkit at overheal cap: consumed without effect.
        return HoldableOutcome::ConsumedWhileHeld;
    }
    HoldableOutcome::UsedNow(EV_USE_ITEM0 + holdable_tag)
}

#[cfg(test)]
mod q3_weapon_tests {
    use super::*;

    #[test]
    fn delay_scaling() {
        assert_eq!(weapon_delay(100, PW_SCOUT, false), 66);
        assert_eq!(weapon_delay(100, PW_AMMOREGEN, false), 76);
        assert_eq!(weapon_delay(100, 0, true), 76);
        assert_eq!(weapon_delay(100, 0, false), 100);
        assert_eq!(weapon_limit(Product::MissionPack), 14);
        assert_eq!(weapon_limit(Product::BaseQ3), 11);
    }

    #[test]
    fn canonical_and_finalize() {
        assert_eq!(canonical_weapon(5), 5);
        assert_eq!(canonical_weapon(0), 0);
        assert_eq!(canonical_weapon(99), 0);
        assert_eq!(canonical_weapon(-1), 0);
        let owned = (1 << 5) | (1 << 0);
        assert_eq!(finalize_weapon(5, Product::BaseQ3, owned), 5);
        // Unowned falls back to NONE (bit 0 set).
        assert_eq!(finalize_weapon(6, Product::BaseQ3, owned), 0);
        // Missionpack-only weapon capped in base Q3.
        assert_eq!(finalize_weapon(11, Product::BaseQ3, owned | (1 << 11)), 0);
        assert_eq!(
            finalize_weapon(11, Product::MissionPack, owned | (1 << 11)),
            11
        );
    }

    #[test]
    fn begin_change_guard() {
        let owned = 1 << 5;
        assert!(begins_weapon_change(5, Product::BaseQ3, owned, 0));
        assert!(!begins_weapon_change(0, Product::BaseQ3, owned, 0));
        assert!(!begins_weapon_change(6, Product::BaseQ3, owned, 0));
        assert!(!begins_weapon_change(5, Product::BaseQ3, owned, 2));
    }

    #[test]
    fn intervals() {
        assert_eq!(firing_interval(WP_LIGHTNING, Product::BaseQ3), 50);
        assert_eq!(firing_interval(WP_SHOTGUN, Product::BaseQ3), 1000);
        assert_eq!(firing_interval(WP_RAILGUN, Product::BaseQ3), 1500);
        assert_eq!(firing_interval(WP_CHAINGUN, Product::BaseQ3), 400);
        assert_eq!(firing_interval(WP_CHAINGUN, Product::MissionPack), 30);
        assert_eq!(firing_interval(WP_NAILGUN, Product::MissionPack), 1000);
        assert_eq!(firing_interval(0, Product::BaseQ3), 400);
    }

    #[test]
    fn holdable_decision() {
        // Released: not consumed.
        assert_eq!(
            step_holdable_decision(0, false, 1, 100, 100),
            HoldableOutcome::NotConsumed
        );
        // Already held: consumed, no new event.
        assert_eq!(
            step_holdable_decision(USE_ITEM_HELD, true, 1, 100, 100),
            HoldableOutcome::ConsumedWhileHeld
        );
        // Normal teleporter press.
        assert_eq!(
            step_holdable_decision(0, true, 1, 100, 100),
            HoldableOutcome::UsedNow(EV_USE_ITEM0 + 1)
        );
        // Medkit below overheal cap still fires.
        assert_eq!(
            step_holdable_decision(0, true, HI_MEDKIT, 100, 100),
            HoldableOutcome::UsedNow(EV_USE_ITEM0 + HI_MEDKIT)
        );
        // Medkit at overheal cap: consumed without event.
        assert_eq!(
            step_holdable_decision(0, true, HI_MEDKIT, 125, 100),
            HoldableOutcome::ConsumedWhileHeld
        );
    }
}
