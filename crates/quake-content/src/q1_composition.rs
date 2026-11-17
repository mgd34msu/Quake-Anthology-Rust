// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 composition kernels and live impulse dispatch.
//! Port of `src/content/composition/q1/commands.ts` (`q1WeaponImpulse`,
//! `q1CtfWeaponCycle`, `baseQ1Impulse`, private `ammunition`/`setCount`)
//! plus the `configure` helper of `src/content/composition/q1/give.ts`.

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
/// Cycle probe in `q1WeaponImpulse`: `WEAPONS[(index +
/// direction * offset + len * 2) % len]`. `current` is the
/// `findIndex` of the player's weapon, so it is `-1` when the
/// current weapon is not a base weapon.
pub fn cycle_probe(current: i32, direction: i32, offset: usize, len: usize) -> usize {
    (current + direction * offset as i32).rem_euclid(len as i32) as usize
}
/// `WEAPONS.findIndex(weapon => weapon === player.weapon)`: index of
/// `weapon` in [`BASE_WEAPONS`], or `-1` when absent.
pub fn weapon_position(weapon: Option<&str>) -> i32 {
    match weapon.and_then(|weapon| BASE_WEAPONS.iter().position(|candidate| *candidate == weapon)) {
        Some(index) => index as i32,
        None => -1,
    }
}
/// Impulse-9 ammo table.
pub const IMPULSE9_AMMO: [(&str, usize, usize); 4] = [
    ("q1:ammo/shells", 100, 100),
    ("q1:ammo/nails", 200, 200),
    ("q1:ammo/rockets", 100, 100),
    ("q1:ammo/cells", 200, 100),
];

/// Base weapons in order (`WEAPONS` in `q1/foundation/types.ts`).
pub const BASE_WEAPONS: &[&str] = &["axe", "shotgun", "supershotgun", "nailgun", "supernailgun", "grenadelauncher", "rocketlauncher", "lightning"];

/// Live composition host seam for Q1 impulses (`Q1EntityServices` +
/// `Q1Foundation` + `Q1SourceComposition` in TS). Each method maps to
/// one host write the TS dispatch performs.
pub trait Q1ImpulseHost {
    fn edition_is_classic(&self) -> bool;
    fn inventory_count(&self, item: &str) -> usize;
    /// Capacity of the existing inventory entry for `item`
    /// (`entries(...).find(entry => entry.item === item)`), or
    /// `None` when no such entry exists.
    fn inventory_capacity(&self, item: &str) -> Option<usize>;
    /// `host.inventory.configure(actor, { item, count, capacity })`.
    fn configure_inventory(&mut self, item: &str, count: usize, capacity: usize);
    fn weapon_item(&self, weapon: &str) -> String;
    fn weapon_ammo(&self, weapon: &str) -> Option<String>;
    fn message(&mut self, text: &str);
    /// Foundation `game.selectWeapon(actor, weapon)`, by weapon id.
    fn select_weapon(&mut self, weapon: &str) -> bool;
    /// Composition `services.selectWeapon(actor, item)`, by item id.
    fn select_weapon_item(&mut self, item: &str) -> bool;
    /// `player.weapon`.
    fn current_weapon(&self) -> Option<String>;
    fn read_flags(&self) -> f64;
    fn write_flags(&mut self, flags: f64);
    fn is_deathmatch(&self) -> bool;
    fn is_coop(&self) -> bool;
    fn cvar(&self, name: &str) -> f64;
    fn cheat_arsenal(&self) -> bool;
    fn set_regular_armor(&mut self, points: usize, absorption: f64, item: &str);
    fn give_powerup(&mut self, kind: &str, duration: i32);
    fn emit_developer(&mut self, text: &str);
    fn selected_program(&self) -> &str;
    fn is_ctf_program(&self) -> bool;
}

fn ammunition_ok<H: Q1ImpulseHost>(host: &H, weapon: &str) -> bool {
    let ammo = match host.weapon_ammo(weapon) {
        Some(ammo) => ammo,
        None => return true,
    };
    ammo_ok(host.inventory_count(&ammo), weapon)
}

/// `setCount` in `commands.ts`: an existing entry keeps its own
/// capacity (`{ ...previous, count }`); the supplied `capacity`
/// applies only when no entry for `item` exists yet.
pub fn set_count<H: Q1ImpulseHost>(host: &mut H, item: &str, count: usize, capacity: usize) {
    let capacity = host.inventory_capacity(item).unwrap_or(capacity);
    host.configure_inventory(item, count, capacity);
}

/// `configure` in `give.ts`: unlike `setCount`, the capacity grows
/// to `max(capacity, previous capacity or 0, count)` (raw `count`)
/// while the stored count clamps at zero.
pub fn configure_count<H: Q1ImpulseHost>(host: &mut H, item: &str, count: i64, capacity: i64) {
    let previous = host.inventory_capacity(item).map(|capacity| capacity as i64).unwrap_or(0);
    let capacity = capacity.max(previous).max(count).max(0) as usize;
    host.configure_inventory(item, count.max(0) as usize, capacity);
}

/// `q1WeaponImpulse` in `composition/q1/commands.ts`: impulses 1-8
/// select a weapon (with ammo/ownership messages), 10/12 cycle.
pub fn q1_weapon_impulse<H: Q1ImpulseHost>(host: &mut H, impulse: i32) -> bool {
    if let Some(index) = impulse_weapon(impulse) {
        let weapon = match BASE_WEAPONS.get(index) {
            Some(weapon) => *weapon,
            None => return false,
        };
        let item = host.weapon_item(weapon);
        if host.inventory_count(&item) == 0 {
            let text = if host.edition_is_classic() { "no weapon.\n" } else { "$qc_no_weapon" };
            host.message(text);
        } else if !ammunition_ok(host, weapon) {
            let text = if host.edition_is_classic() { "not enough ammo.\n" } else { "$qc_not_enough_ammo" };
            host.message(text);
        } else {
            host.select_weapon(weapon);
        }
        return true;
    }
    if let Some(direction) = cycle_direction(impulse) {
        let current = host.current_weapon();
        let index = weapon_position(current.as_deref());
        for offset in 1..=BASE_WEAPONS.len() {
            let weapon = BASE_WEAPONS[cycle_probe(index, direction, offset, BASE_WEAPONS.len())];
            if ammunition_ok(host, weapon) && host.select_weapon(weapon) {
                break;
            }
        }
        return true;
    }
    false
}

/// `q1CtfWeaponCycle` in `composition/q1/commands.ts`: cycle through
/// axe + grapple + remaining weapons.
pub fn q1_ctf_weapon_cycle<H: Q1ImpulseHost>(
    host: &mut H,
    selected_item: Option<&str>,
    reverse: bool,
    grapple: &str,
    mut select: impl FnMut(&mut H, &str, Option<&str>) -> bool,
) -> bool {
    let mut order: Vec<(String, Option<String>)> = vec![(host.weapon_item("axe"), Some("axe".to_string()))];
    order.push((grapple.to_string(), None));
    for weapon in BASE_WEAPONS.iter().filter(|weapon| **weapon != "axe") {
        order.push((host.weapon_item(weapon), Some(weapon.to_string())));
    }
    let current = selected_item
        .and_then(|selected| order.iter().position(|(item, _)| item == selected))
        .unwrap_or(0);
    for step in 1..=order.len() {
        let index = cycle_probe(current as i32, if reverse { -1 } else { 1 }, step, order.len());
        let (item, weapon) = &order[index];
        if host.inventory_count(item) == 0 {
            continue;
        }
        if let Some(weapon_id) = weapon {
            if !ammunition_ok(host, weapon_id) {
                continue;
            }
        }
        if select(host, item, weapon.as_deref()) {
            return true;
        }
    }
    true
}

/// `baseQ1Impulse` in `composition/q1/commands.ts`: impulses 11
/// (campaign flag step), 9 (all-weapons cheat), 255 (quad cheat).
pub fn base_q1_impulse<H: Q1ImpulseHost>(host: &mut H, impulse: i32) -> bool {
    if impulse == 11 {
        host.write_flags(impulse11_flags(host.read_flags()));
        return true;
    }
    if impulse == 9 {
        if (host.is_deathmatch() || host.is_coop()) && (host.edition_is_classic() || host.cvar("sv_cheats") == 0.0) {
            return true;
        }
        let foreign = host.cheat_arsenal();
        if !foreign {
            for weapon in BASE_WEAPONS {
                let item = host.weapon_item(weapon);
                set_count(host, &item, 1, 1);
            }
            for (item, count, capacity) in IMPULSE9_AMMO {
                set_count(host, item, count, capacity);
            }
        }
        set_count(host, "q1:key/silver", 1, 1);
        set_count(host, "q1:key/gold", 1, 1);
        if host.is_ctf_program() {
            set_count(host, "q1:ctf/weapon/grapple", 1, 1);
        }
        if !host.edition_is_classic() && (host.selected_program() == "id1" || host.selected_program() == "ctf") {
            host.set_regular_armor(200, 0.8, "q1:item_armorInv");
        }
        if !foreign {
            let item = host.weapon_item("rocketlauncher");
            host.select_weapon_item(&item);
        }
        return true;
    }
    if impulse == 255 {
        let source_cheats = !host.edition_is_classic() && (host.selected_program() == "id1" || host.selected_program() == "ctf");
        if source_cheats {
            if host.cvar("sv_cheats") == 0.0 {
                return true;
            }
        } else if host.is_deathmatch() || host.is_coop() {
            return true;
        }
        host.give_powerup("quad", 30);
        host.emit_developer("quad cheat\n");
        return true;
    }
    false
}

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
