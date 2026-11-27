// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2-Q3 pickup closures.
//! Port of the `pickup` closures in
//! `src/content/composition/q2-q3-items.ts` (`ammoPickup`,
//! `weaponPickup`, `powerupPickup`, `holdablePickup`) over a narrow
//! host seam. Destination lookups reuse the `Q3_Q2_SUPPLY_PROFILE`
//! tables in `q3_q2_supply.rs`; every other write goes through
//! [`Q2Q3PickupHost`] exactly as the TS closures write through
//! `Q2ForeignItemServices` / `Q2GameServices`.

// Q3 powerup tags (`Powerup` in `movement/q3/constants.ts`).
pub const PW_QUAD: i32 = 1;
pub const PW_BATTLESUIT: i32 = 2;
pub const PW_HASTE: i32 = 3;
pub const PW_INVIS: i32 = 4;
pub const PW_REGEN: i32 = 5;
pub const PW_FLIGHT: i32 = 6;
pub const PW_SCOUT: i32 = 10;
pub const PW_GUARD: i32 = 11;
pub const PW_DOUBLER: i32 = 12;
pub const PW_AMMOREGEN: i32 = 13;
pub const PW_INVULNERABILITY: i32 = 14;

// Q3 holdable tags (`Holdable` in `movement/q3/constants.ts`).
pub const HI_TELEPORTER: i32 = 1;
pub const HI_MEDKIT: i32 = 2;
pub const HI_KAMIKAZE: i32 = 3;
pub const HI_PORTAL: i32 = 4;
pub const HI_INVULNERABILITY: i32 = 5;

/// Persistent-powerup duration (seconds).
pub const PERSISTENT_DURATION: i64 = 3600;
/// Powerup duration (seconds).
pub const POWERUP_DURATION: i64 = 30;
/// Guard powerup health floor.
pub const GUARD_HEALTH: i64 = 100;
/// Max health when the player entity carries none.
pub const DEFAULT_MAX_HEALTH: i64 = 100;

/// Ammo destination for a Q3 ammo source (`Q3_Q2_SUPPLY_PROFILE.ammo`).
pub fn ammo_destination(source: &str) -> Option<&'static str> {
    crate::q3_q2_supply::AMMO
        .iter()
        .find(|(s, _)| *s == source)
        .and_then(|(_, destinations)| destinations.first().copied())
}

/// Weapon destination for a Q3 weapon source (`Q3_Q2_SUPPLY_PROFILE.weapons`).
pub fn weapon_destination(source: &str) -> Option<&'static str> {
    crate::q3_q2_supply::WEAPONS
        .iter()
        .find(|(s, _)| *s == source)
        .and_then(|(_, destinations)| destinations.first().copied())
}

/// Player powerup timers (`Q2PlayerPowerups` in TS).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Powers {
    pub quad_until: i64,
    pub enviro_until: i64,
    pub invulnerability_until: i64,
    pub haste_until: i64,
    pub invis_until: i64,
    pub flight_until: i64,
    pub regen_until: i64,
}

/// One ammo grant handed from a weapon pickup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmmoGrant {
    pub item: String,
    pub amount: i32,
}

/// Host seam for the Q2-Q3 pickup closures.
pub trait Q2Q3PickupHost {
    fn now(&self) -> i64;
    fn powers(&mut self) -> &mut Powers;
    fn set_invulnerable(&mut self, invulnerable: bool);
    fn read_health(&self) -> i64;
    fn set_health(&mut self, health: i64);
    fn player_max_health(&self) -> Option<i64>;
    fn player_entity_present(&self) -> bool;
    fn ensure_inventory(&mut self, item: &str, capacity: i32);
    fn give_inventory(&mut self, item: &str, count: i32) -> i32;
    fn native_capacity(&self, destination: &str, is_weapon: bool) -> i32;
    fn native_kind_ok(&self, destination: &str, is_weapon: bool) -> bool;
    fn weapon_owned(&self, destination: &str) -> i32;
    fn weapon_picked(&mut self, destination: &str, first: bool);
    fn weapon_ammo_grants(&self, entity_count: i32) -> Vec<AmmoGrant>;
    fn ammunition_items(&self) -> Vec<(String, i32)>;
    fn start_regen_timer(&mut self);
    fn kamikaze_damage(&mut self);
    fn teleport_random_player_start(&mut self) -> bool;
}

fn extend_until(current: i64, now: i64, duration: i64) -> i64 {
    current.max(now) + duration
}

/// `ammoPickup` in `composition/q2-q3-items.ts`. `capacity` comes from
/// the native Q2 ammo definition; the caller supplies the looked-up
/// destination (see [`ammo_destination`]).
pub fn ammo_pickup<H: Q2Q3PickupHost>(
    host: &mut H,
    destination: Option<&str>,
    entity_count: i32,
    quantity: i32,
    capacity: i32,
) -> bool {
    let Some(destination) = destination else {
        return false;
    };
    host.ensure_inventory(destination, capacity);
    let count = if entity_count != 0 {
        entity_count
    } else {
        quantity
    };
    host.give_inventory(destination, count) != 0
}

/// `weaponPickup` in `composition/q2-q3-items.ts`. `capacity` is the
/// native Q2 weapon capacity (32767 for the foreign definition).
pub fn weapon_pickup<H: Q2Q3PickupHost>(
    host: &mut H,
    destination: Option<&str>,
    entity_count: i32,
) -> bool {
    let Some(destination) = destination else {
        return false;
    };
    if !host.native_kind_ok(destination, true) {
        return false;
    }
    let previous = host.weapon_owned(destination);
    host.ensure_inventory(destination, 32767);
    host.give_inventory(destination, 1);
    let mut ammo_given = 0;
    for grant in host.weapon_ammo_grants(entity_count) {
        if !host.native_kind_ok(&grant.item, false) {
            continue;
        }
        let capacity = host.native_capacity(&grant.item, false);
        host.ensure_inventory(&grant.item, capacity);
        let count = if entity_count != 0 {
            entity_count
        } else {
            grant.amount
        };
        ammo_given += host.give_inventory(&grant.item, count);
    }
    if previous == 0 {
        host.weapon_picked(destination, true);
    }
    previous == 0 || ammo_given > 0
}

/// `powerupPickup` in `composition/q2-q3-items.ts`.
pub fn powerup_pickup<H: Q2Q3PickupHost>(host: &mut H, tag: i32, persistent: bool) -> bool {
    let now = host.now();
    let duration = if persistent {
        PERSISTENT_DURATION
    } else {
        POWERUP_DURATION
    };
    match tag {
        PW_QUAD | PW_DOUBLER => {
            host.powers().quad_until = extend_until(host.powers().quad_until, now, duration);
            true
        }
        PW_BATTLESUIT => {
            host.powers().enviro_until = extend_until(host.powers().enviro_until, now, duration);
            true
        }
        PW_INVULNERABILITY => {
            host.powers().invulnerability_until =
                extend_until(host.powers().invulnerability_until, now, duration);
            host.set_invulnerable(true);
            true
        }
        PW_HASTE | PW_SCOUT => {
            host.powers().haste_until = extend_until(host.powers().haste_until, now, duration);
            true
        }
        PW_INVIS => {
            host.powers().invis_until = extend_until(host.powers().invis_until, now, duration);
            true
        }
        PW_FLIGHT => {
            host.powers().flight_until = extend_until(host.powers().flight_until, now, duration);
            true
        }
        PW_REGEN | PW_GUARD => {
            host.powers().regen_until = extend_until(host.powers().regen_until, now, duration);
            if tag == PW_GUARD && host.read_health() < GUARD_HEALTH {
                host.set_health(GUARD_HEALTH);
            }
            host.start_regen_timer();
            true
        }
        PW_AMMOREGEN => {
            for (item, capacity) in host.ammunition_items() {
                host.ensure_inventory(&item, capacity);
                host.give_inventory(&item, 999);
            }
            true
        }
        _ => false,
    }
}

/// `holdablePickup` in `composition/q2-q3-items.ts`.
pub fn holdable_pickup<H: Q2Q3PickupHost>(host: &mut H, tag: i32) -> bool {
    match tag {
        HI_MEDKIT => {
            let health = host.read_health();
            let maximum = host
                .player_max_health()
                .filter(|m| *m != 0)
                .unwrap_or(DEFAULT_MAX_HEALTH);
            if health < 1 || health >= maximum {
                return false;
            }
            host.set_health(maximum);
            true
        }
        HI_INVULNERABILITY => {
            let now = host.now();
            host.powers().invulnerability_until =
                extend_until(host.powers().invulnerability_until, now, POWERUP_DURATION);
            host.set_invulnerable(true);
            true
        }
        HI_KAMIKAZE => {
            if !host.player_entity_present() {
                return false;
            }
            host.kamikaze_damage();
            true
        }
        HI_TELEPORTER | HI_PORTAL => host.teleport_random_player_start(),
        _ => false,
    }
}
