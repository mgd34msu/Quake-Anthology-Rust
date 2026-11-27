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
