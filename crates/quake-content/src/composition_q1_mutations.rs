// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 composition inventory + impulse mutation bodies.
//! Port of the mutation half of `src/content/composition/q1/commands.ts`
//! (`q1WeaponImpulse`, `q1CtfWeaponCycle`, `baseQ1Impulse`) and
//! `src/content/composition/q1/give.ts` (`giveQ1` dispatch with its
//! `configure`/`ammoCount` inventory writes) over a narrow host seam.
//!
//! The TS dispatch reads/writes through `Q1EntityServices`, `Q1Foundation`
//! (`host.inventory`, `host.combat`) and `Q1SourceComposition` (`services`).
//! Each method here maps to exactly one of those writes; every branch
//! performs its write through the host.

/// Base Q1 weapons in impulse order (`WEAPONS` in `q1/foundation/types.ts`).
pub const BASE_WEAPONS: &[&str] = &[
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];

/// Impulse weapon index for impulses 1-8.
pub fn impulse_weapon_index(impulse: i32) -> Option<usize> {
    if (1..=8).contains(&impulse) {
        Some((impulse - 1) as usize)
    } else {
        None
    }
}

/// Cycle direction: 10 -> +1, 12 -> -1.
pub fn cycle_direction(impulse: i32) -> Option<i32> {
    match impulse {
        10 => Some(1),
        12 => Some(-1),
        _ => None,
    }
}

/// Cycle probe: `(current + direction * offset) mod len` in the
/// `+ len * 2` positive form used by the TS loop.
pub fn cycle_probe(current: usize, direction: i32, offset: usize, len: usize) -> usize {
    let len_i32 = len as i32;
    ((current as i32 + direction * offset as i32 + len_i32 * 2) % len_i32) as usize
}

/// Ammo minimum for a weapon.
pub fn ammo_minimum(weapon: &str) -> usize {
    if weapon == "supershotgun" || weapon == "supernailgun" {
        2
    } else {
        1
    }
}

/// Impulse-11 campaign flag step: `Math.fround(flags * 2 + 1)`.
pub fn impulse11_flags(flags: f64) -> f64 {
    (flags * 2.0 + 1.0) as f32 as f64
}

/// Host seam for Q1 composition mutations. Each method is one TS write.
pub trait CompositionQ1Host {
    fn edition_is_classic(&self) -> bool;
    fn inventory_count(&self, item: &str) -> usize;
    fn inventory_capacity(&self, item: &str) -> usize;
    fn configure_inventory(&mut self, item: &str, count: usize, capacity: usize);
    fn weapon_item(&self, weapon: &str) -> String;
    fn weapon_ammo(&self, weapon: &str) -> Option<String>;
    fn registered_weapons(&self) -> Vec<String>;
    fn message(&mut self, text: &str);
    fn select_weapon(&mut self, weapon: &str) -> bool;
    fn current_weapon(&self) -> Option<String>;
    fn selected_item(&self) -> Option<String>;
    fn read_flags(&self) -> f64;
    fn write_flags(&mut self, flags: f64);
    fn is_deathmatch(&self) -> bool;
    fn is_coop(&self) -> bool;
    fn cvar(&self, name: &str) -> f64;
    fn cheat_arsenal(&self, category: &str) -> bool;
    fn set_health(&mut self, health: f64);
    fn max_health(&self) -> f64;
    fn set_regular_armor(&mut self, points: f64, absorption: f64, item: &str);
    fn give_powerup(&mut self, kind: &str, duration: i32);
    fn emit_developer(&mut self, text: &str);
    fn selected_program(&self) -> &str;
    fn is_ctf_program(&self) -> bool;
}

fn ammunition_ok<H: CompositionQ1Host>(host: &H, weapon: &str) -> bool {
    match host.weapon_ammo(weapon) {
        None => true,
        Some(ammo) => host.inventory_count(&ammo) >= ammo_minimum(weapon),
    }
}

/// `configure` in `give.ts`: count clamps at zero, capacity never shrinks
/// below the previous capacity or the new count.
pub fn configure_count(
    host: &mut impl CompositionQ1Host,
    item: &str,
    count: usize,
    capacity: usize,
) {
    let capacity = capacity.max(host.inventory_capacity(item)).max(count);
    host.configure_inventory(item, count, capacity);
}

/// `setCount` in `commands.ts`: same growth rule, written unconditionally.
pub fn set_count(
    host: &mut impl CompositionQ1Host,
    item: &str,
    count: usize,
    capacity: usize,
) {
    configure_count(host, item, count, capacity);
}

/// `q1WeaponImpulse` in `composition/q1/commands.ts`.
pub fn q1_weapon_impulse<H: CompositionQ1Host>(host: &mut H, impulse: i32) -> bool {
    if let Some(index) = impulse_weapon_index(impulse) {
        let weapon = match BASE_WEAPONS.get(index) {
            Some(w) => *w,
            None => return false,
        };
        let item = host.weapon_item(weapon);
        if host.inventory_count(&item) == 0 {
            let text = if host.edition_is_classic() {
                "no weapon.\n"
            } else {
                "$qc_no_weapon"
            };
            host.message(text);
        } else if !ammunition_ok(host, weapon) {
            let text = if host.edition_is_classic() {
                "not enough ammo.\n"
            } else {
                "$qc_not_enough_ammo"
            };
            host.message(text);
        } else {
            host.select_weapon(weapon);
        }
        return true;
    }
    if let Some(direction) = cycle_direction(impulse) {
        let current = host
            .current_weapon()
            .as_deref()
            .and_then(|weapon| BASE_WEAPONS.iter().position(|w| *w == weapon))
            .unwrap_or(0);
        for offset in 1..=BASE_WEAPONS.len() {
            let index = cycle_probe(current, direction, offset, BASE_WEAPONS.len());
            let weapon = BASE_WEAPONS[index];
            if ammunition_ok(host, weapon) && host.select_weapon(weapon) {
                break;
            }
        }
        return true;
    }
    false
}

/// `q1CtfWeaponCycle` in `composition/q1/commands.ts`: the grapple sits
/// between the axe and the remaining weapons.
pub fn q1_ctf_weapon_cycle<H: CompositionQ1Host>(
    host: &mut H,
    reverse: bool,
    grapple: &str,
    mut select: impl FnMut(&mut H, &str, Option<&str>) -> bool,
) -> bool {
    let mut order: Vec<(String, Option<String>)> =
        vec![(host.weapon_item("axe"), Some("axe".to_string()))];
    order.push((grapple.to_string(), None));
    for weapon in BASE_WEAPONS.iter().filter(|w| **w != "axe") {
        order.push((host.weapon_item(weapon), Some(weapon.to_string())));
    }
    let current = host
        .selected_item()
        .and_then(|selected| order.iter().position(|(item, _)| *item == selected))
        .unwrap_or(0);
    let len = order.len();
    for step in 1..=len {
        let index = ((current as i32 + if reverse { -(step as i32) } else { step as i32 }
            + (len as i32) * 2)
            % (len as i32)) as usize;
        let (item, weapon) = order[index].clone();
        if host.inventory_count(&item) == 0 {
            continue;
        }
        if let Some(weapon_id) = weapon.as_deref() {
            if !ammunition_ok(host, weapon_id) {
                continue;
            }
        }
        if select(host, &item, weapon.as_deref()) {
            return true;
        }
    }
    true
}

/// `baseQ1Impulse` in `composition/q1/commands.ts`: impulses 11, 9, 255.
pub fn base_q1_impulse<H: CompositionQ1Host>(host: &mut H, impulse: i32) -> bool {
    if impulse == 11 {
        host.write_flags(impulse11_flags(host.read_flags()));
        return true;
    }
    if impulse == 9 {
        if (host.is_deathmatch() || host.is_coop())
            && (host.edition_is_classic() || host.cvar("sv_cheats") == 0.0)
        {
            return true;
        }
        let foreign = host.cheat_arsenal("weapons");
        if !foreign {
            for weapon in BASE_WEAPONS {
                let item = host.weapon_item(weapon);
                set_count(host, &item, 1, 1);
            }
            set_count(host, "q1:ammo/shells", 100, 100);
            set_count(host, "q1:ammo/nails", 200, 200);
            set_count(host, "q1:ammo/rockets", 100, 100);
            set_count(host, "q1:ammo/cells", 200, 100);
        }
        set_count(host, "q1:key/silver", 1, 1);
        set_count(host, "q1:key/gold", 1, 1);
        if host.is_ctf_program() {
            set_count(host, "q1:ctf/weapon/grapple", 1, 1);
        }
        if !host.edition_is_classic()
            && (host.selected_program() == "id1" || host.selected_program() == "ctf")
        {
            host.set_regular_armor(200.0, 0.8, "q1:item_armorInv");
        }
        if !foreign {
            host.select_weapon("rocketlauncher");
        }
        return true;
    }
    if impulse == 255 {
        let source_cheats = !host.edition_is_classic()
            && (host.selected_program() == "id1" || host.selected_program() == "ctf");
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

/// Armor tier for `give armor` in `give.ts`.
pub fn armor_tier(points: f64) -> (f64, &'static str) {
    if points > 150.0 {
        (0.8, "q1:item_armorInv")
    } else if points > 100.0 {
        (0.6, "q1:item_armor2")
    } else {
        (0.3, "q1:item_armor1")
    }
}

/// Ammo shorthand for `give s/n/r/c/l/m/p` in `give.ts`.
pub fn ammo_shorthand(input: &str) -> Option<&'static str> {
    match input {
        "s" => Some("q1:ammo/shells"),
        "n" => Some("q1:ammo/nails"),
        "r" => Some("q1:ammo/rockets"),
        "c" => Some("q1:ammo/cells"),
        "l" => Some("rogue:ammo/lava-nails"),
        "m" => Some("rogue:ammo/multi-rockets"),
        "p" => Some("rogue:ammo/plasma"),
        _ => None,
    }
}

/// `giveQ1` inventory mutation dispatch in `composition/q1/give.ts`
/// (health/armor/weapons/ammo/keys/items/shorthand/named legs). The
/// item-entity spawn leg (`create`/`givePickup`) stays host-side via the
/// `give_item_entity` seam at the call site.
pub fn give_q1_inventory<H: CompositionQ1Host>(
    host: &mut H,
    args: &[String],
) -> Result<Option<String>, String> {
    let input = match args.first() {
        Some(input) => input.to_ascii_lowercase(),
        None => {
            host.message("Usage: give <all|weapons|ammo|health|armor|keys|item> [amount]\n");
            return Ok(None);
        }
    };
    let amount: Option<f64> = args.get(1).map(|v| native_atoi(v));
    let all = input == "all";
    let mut weapons: Vec<String> = Vec::new();
    for weapon in BASE_WEAPONS {
        if !weapons.contains(&weapon.to_string()) {
            weapons.push(weapon.to_string());
        }
    }
    for weapon in host.registered_weapons() {
        if !weapons.contains(&weapon) {
            weapons.push(weapon);
        }
    }
    if all || input == "health" || input == "h" {
        let health = amount.unwrap_or_else(|| if input == "h" { 0.0 } else { host.max_health() });
        host.set_health(health);
        if !all {
            return Ok(None);
        }
    }
    if all || input == "armor" || input == "a" {
        let points = amount.unwrap_or_else(|| if input == "a" { 0.0 } else { 200.0 });
        if points <= 0.0 {
            host.set_regular_armor(0.0, 0.0, "none");
        } else {
            let (absorption, item) = armor_tier(points);
            host.set_regular_armor(points, absorption, item);
        }
        if !all {
            return Ok(None);
        }
    }
    if all || input == "weapons" {
        if !host.cheat_arsenal("weapons") {
            for weapon in &weapons {
                let item = host.weapon_item(weapon);
                configure_count(host, &item, 1, 1);
            }
        }
        if !all {
            return Ok(None);
        }
    }
    if all || input == "ammo" {
        if !host.cheat_arsenal("ammo") {
            let mut ammos: Vec<String> = Vec::new();
            for weapon in &weapons {
                if let Some(ammo) = host.weapon_ammo(weapon) {
                    if !ammos.contains(&ammo) {
                        ammos.push(ammo);
                    }
                }
            }
            for ammo in ammos {
                let count = if ammo.contains("nails") { 200 } else { 100 };
                configure_count(host, &ammo, count, count);
            }
        }
        if !all {
            return Ok(None);
        }
    }
    if all || input == "keys" {
        configure_count(host, "q1:key/silver", 1, 1);
        configure_count(host, "q1:key/gold", 1, 1);
        return Ok(None);
    }
    if input == "items" {
        for item in ["quad", "pent", "ring", "suit"] {
            give_q1_inventory(host, &[item.to_string()])?;
        }
        return Ok(None);
    }
    if let Some(shorthand) = ammo_shorthand(&input) {
        let available: Vec<String> = weapons
            .iter()
            .filter_map(|w| host.weapon_ammo(w))
            .collect();
        if !available.iter().any(|a| a == shorthand) {
            host.message(&format!("Ammo {input} is unavailable in this arsenal\n"));
            return Ok(None);
        }
        let count = amount.unwrap_or(0.0).max(0.0) as usize;
        configure_count(host, shorthand, count.max(1), count.max(1));
        return Ok(None);
    }
    if let Some(weapon) = find_named_weapon(host, &weapons, args, &input) {
        let item = host.weapon_item(&weapon);
        configure_count(host, &item, 1, 1);
        return Ok(None);
    }
    let mut ammo_candidate: Option<String> = None;
    for weapon in &weapons {
        if let Some(ammo) = host.weapon_ammo(weapon) {
            if ammo == input || ammo.rsplit('/').next().unwrap_or("") == input {
                ammo_candidate = Some(ammo);
                break;
            }
        }
    }
    if let Some(ammo) = ammo_candidate {
        let default = host.inventory_count(&ammo) as f64 + 20.0;
        let count = amount.unwrap_or(default).max(0.0) as usize;
        configure_count(host, &ammo, count, count);
        return Ok(None);
    }
    Ok(Some(input))
}

fn normalize_name(name: &str) -> String {
    name.replace(' ', "").replace('_', "")
}

fn find_named_weapon<H: CompositionQ1Host>(
    host: &H,
    weapons: &[String],
    args: &[String],
    input: &str,
) -> Option<String> {
    let hipnotic = weapons.iter().any(|w| w == "hipnotic:laser");
    let last = args.last();
    let named_input = if args.len() > 1
        && last.is_some_and(|v| is_integer(v))
    {
        args[..args.len() - 1].join(" ").to_ascii_lowercase()
    } else {
        args.join(" ").to_ascii_lowercase()
    };
    let numbered: Option<String> = if hipnotic && input == "6a" {
        Some("hipnotic:proximity".to_string())
    } else if hipnotic && input == "9" {
        Some("hipnotic:laser".to_string())
    } else if hipnotic && input == "0" {
        Some("hipnotic:mjolnir".to_string())
    } else if input.len() == 1 && matches!(input.as_bytes()[0], b'2'..=b'8') {
        let index = (input.as_bytes()[0] - b'1') as usize;
        BASE_WEAPONS.get(index).map(|w| w.to_string())
    } else {
        None
    };
    weapons
        .iter()
        .find(|weapon| {
            **weapon == numbered.as_deref().unwrap_or("")
                || normalize_name(weapon) == normalize_name(&named_input)
                || normalize_name(&host.weapon_item(weapon)) == normalize_name(&named_input)
                || normalize_name(&format!("weapon_{weapon}")) == normalize_name(&named_input)
        })
        .cloned()
}

fn native_atoi(text: &str) -> f64 {
    let mut index = 0usize;
    let bytes = text.as_bytes();
    if index < bytes.len() && (bytes[index] == b'-' || bytes[index] == b'+') {
        index += 1;
    }
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == 0 {
        return 0.0;
    }
    text[..index].parse::<f64>().unwrap_or(0.0)
}

fn is_integer(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut chars = trimmed.chars();
    if let Some(first) = chars.next() {
        if first == '-' || first == '+' {
            let rest: String = chars.collect();
            return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
        }
    }
    trimmed.chars().all(|c| c.is_ascii_digit())
}
