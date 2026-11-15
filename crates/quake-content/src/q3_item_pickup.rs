// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 item pickup kernels. Pure core of
//! `src/content/q3/base/game/item-pickup.ts` (g_items.c): respawn times,
//! ammo caps, health/armor limits, and powerup sight gates.

pub const RESPAWN_AMMO: i32 = 40;
pub const RESPAWN_ARMOR: i32 = 25;
pub const RESPAWN_HEALTH: i32 = 35;
pub const RESPAWN_HOLDABLE: i32 = 60;
pub const RESPAWN_MEGAHEALTH: i32 = 35;
pub const RESPAWN_POWERUP: i32 = 120;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const DENIED_REWARD: i32 = 0x0001;
pub const AMMO_CAP: i32 = 200;
pub const GRAPPLE_AMMO: i32 = -1;
pub const POWERUP_SIGHT_RADIUS: f64 = 192.0;
pub const POWERUP_SIGHT_DOT: f64 = 0.4;
pub const GT_TEAM: i32 = 3;

pub const IT_WEAPON: i32 = 1;
pub const IT_AMMO: i32 = 2;
pub const IT_ARMOR: i32 = 3;
pub const IT_HEALTH: i32 = 4;
pub const IT_POWERUP: i32 = 5;
pub const IT_HOLDABLE: i32 = 6;
pub const IT_PERSISTANT_POWERUP: i32 = 7;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Ammo total after adding, capped at 200.
pub fn add_ammo(current: i32, count: i32) -> i32 {
    let total = current.wrapping_add(count);
    if total > AMMO_CAP {
        AMMO_CAP
    } else {
        total
    }
}

/// Respawn seconds by item type (persistent powerups never respawn).
pub fn respawn_seconds(
    item_type: i32,
    quantity: i32,
    team_game: bool,
    weapon_respawn: i32,
    team_weapon_respawn: i32,
) -> Option<i32> {
    match item_type {
        IT_WEAPON => Some(if team_game {
            team_weapon_respawn
        } else {
            weapon_respawn
        }),
        IT_AMMO => Some(RESPAWN_AMMO),
        IT_ARMOR => Some(RESPAWN_ARMOR),
        IT_HEALTH => Some(if quantity == 100 {
            RESPAWN_MEGAHEALTH
        } else {
            RESPAWN_HEALTH
        }),
        IT_HOLDABLE => Some(RESPAWN_HOLDABLE),
        IT_POWERUP => Some(RESPAWN_POWERUP),
        IT_PERSISTANT_POWERUP => Some(-1),
        _ => None,
    }
}

/// Weapon pickup quantity: negative counts yield nothing, non-team
/// top-ups grant only the missing amount (minimum 1).
pub fn weapon_pickup_quantity(
    count: i32,
    quantity: i32,
    dropped: bool,
    team_game: bool,
    current_ammo: i32,
) -> i32 {
    if count < 0 {
        return 0;
    }
    let quantity = if count != 0 { count } else { quantity };
    if !dropped && !team_game {
        if current_ammo < quantity {
            quantity - current_ammo
        } else {
            1
        }
    } else {
        quantity
    }
}

/// Health limit: guard or mid-size packs stop at max, small/mega double.
pub fn health_limit(max_health: i32, guard: bool, quantity: i32) -> i32 {
    if guard || (quantity != 5 && quantity != 100) {
        max_health
    } else {
        max_health * 2
    }
}

/// Armor limit: guard stops at max, otherwise double.
pub fn armor_limit(max_health: i32, guard: bool) -> i32 {
    if guard {
        max_health
    } else {
        max_health * 2
    }
}

/// Guard persistent-powerup max health: twice the handicap.
pub fn guard_max_health(handicap: f64) -> i32 {
    f(2.0 * handicap) as i32
}

/// Powerup sight gate: within radius and looking towards the item.
pub fn powerup_in_sight(distance: f64, forward_dot: f64) -> bool {
    distance <= POWERUP_SIGHT_RADIUS && forward_dot >= POWERUP_SIGHT_DOT
}

/// Powerup expiration after a pickup: old expiry or rounded time plus
/// quantity seconds.
pub fn powerup_expiration(existing: i32, time: i32, quantity: i32) -> i32 {
    let base = if existing == 0 {
        time - (time % 1000)
    } else {
        existing
    };
    base.wrapping_add(quantity.wrapping_mul(1000))
}

#[cfg(test)]
mod q3_item_pickup_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(RESPAWN_AMMO, 40);
        assert_eq!(RESPAWN_ARMOR, 25);
        assert_eq!(RESPAWN_HEALTH, 35);
        assert_eq!(RESPAWN_HOLDABLE, 60);
        assert_eq!(RESPAWN_MEGAHEALTH, 35);
        assert_eq!(RESPAWN_POWERUP, 120);
        assert_eq!(EF_KAMIKAZE, 0x200);
        assert_eq!(AMMO_CAP, 200);
        assert_eq!(GRAPPLE_AMMO, -1);
    }

    #[test]
    fn pickups() {
        assert_eq!(add_ammo(180, 50), 200);
        assert_eq!(add_ammo(10, 5), 15);
        assert_eq!(respawn_seconds(IT_WEAPON, 0, true, 30, 15), Some(15));
        assert_eq!(respawn_seconds(IT_WEAPON, 0, false, 30, 15), Some(30));
        assert_eq!(respawn_seconds(IT_AMMO, 0, false, 30, 15), Some(40));
        assert_eq!(respawn_seconds(IT_HEALTH, 100, false, 30, 15), Some(35));
        assert_eq!(respawn_seconds(IT_HEALTH, 25, false, 30, 15), Some(35));
        assert_eq!(
            respawn_seconds(IT_PERSISTANT_POWERUP, 0, false, 30, 15),
            Some(-1)
        );
        assert_eq!(respawn_seconds(99, 0, false, 30, 15), None);
        assert_eq!(weapon_pickup_quantity(-1, 10, false, false, 0), 0);
        assert_eq!(weapon_pickup_quantity(0, 100, false, false, 30), 70);
        assert_eq!(weapon_pickup_quantity(0, 100, false, false, 100), 1);
        assert_eq!(weapon_pickup_quantity(0, 100, true, false, 30), 100);
        assert_eq!(weapon_pickup_quantity(0, 100, false, true, 30), 100);
        assert_eq!(weapon_pickup_quantity(5, 100, false, false, 30), 1);
        assert_eq!(weapon_pickup_quantity(5, 100, true, false, 30), 5);
        assert_eq!(health_limit(100, false, 25), 100);
        assert_eq!(health_limit(100, false, 5), 200);
        assert_eq!(health_limit(100, false, 100), 200);
        assert_eq!(health_limit(100, true, 5), 100);
        assert_eq!(armor_limit(100, false), 200);
        assert_eq!(armor_limit(100, true), 100);
        assert_eq!(guard_max_health(50.0), 100);
        assert!(powerup_in_sight(192.0, 0.4));
        assert!(!powerup_in_sight(193.0, 0.9));
        assert!(!powerup_in_sight(100.0, 0.39));
        assert_eq!(powerup_expiration(0, 12345, 30), 42000);
        assert_eq!(powerup_expiration(20000, 12345, 5), 25000);
    }
}
