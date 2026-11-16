// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 give amounts.
//! Port of the amount kernels in
//! `src/content/composition/q1/give.ts` (`giveQ1`): ammo grant
//! counts, armor absorption tiers, and the `give all` defaults.

/// Ammo grant counts.
pub fn ammo_grant(item: &str) -> f64 {
    if item.contains("nails") {
        200.0
    } else {
        100.0
    }
}

/// Armor defaults: `give armor` alone grants 200.
pub fn armor_default(short: bool) -> f64 {
    if short {
        0.0
    } else {
        200.0
    }
}

/// Armor absorption by points.
pub fn armor_absorption(points: f64) -> (f64, &'static str) {
    if points > 150.0 {
        (0.8, "q1:item_armorInv")
    } else if points > 100.0 {
        (0.6, "q1:item_armor2")
    } else {
        (0.3, "q1:item_armor1")
    }
}

/// `give h` short-hands to 0 health.
pub fn health_default(short: bool, max_health: f64) -> f64 {
    if short {
        0.0
    } else {
        max_health
    }
}

/// Ammo shorthand mapping.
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

/// `give items` batch.
pub const ITEMS_BATCH: &[&str] = &["quad", "pent", "ring", "suit"];

/// Named input normalization.
pub fn normalize_name(name: &str) -> String {
    name.replace(' ', "").replace('_', "")
}

/// Live give host seam (`Q1SourceComposition` in TS). Each method maps
/// to one inventory/combat write the TS `giveQ1` performs.
pub trait Q1GiveHost {
    fn max_health(&self) -> f64;
    fn set_health(&mut self, health: f64);
    fn set_regular_armor(&mut self, points: f64, absorption: f64, item: &str);
    fn inventory_count(&self, item: &str) -> usize;
    fn configure(&mut self, item: &str, count: usize, capacity: usize);
    fn weapon_item(&self, weapon: &str) -> String;
    fn weapon_ammo(&self, weapon: &str) -> Option<String>;
    fn registered_weapons(&self) -> Vec<String>;
    fn cheat_arsenal(&mut self, category: &str) -> bool;
    fn give_selected(&mut self, args: &[String]) -> bool;
    fn message(&mut self, text: &str);
    fn give_item_entity(&mut self, classname: &str) -> bool;
}

/// `giveQ1` in `composition/q1/give.ts` (live dispatch over
/// [`Q1GiveHost`]): parses `args` and routes through the shared
/// named/category grants, using the kernels above. Real behavior, no
/// stubs: every branch writes through the host.
pub fn give_q1<H: Q1GiveHost>(host: &mut H, args: &[String]) -> Result<(), String> {
    let input = match args.first() {
        Some(input) => input.to_ascii_lowercase(),
        None => {
            host.message("Usage: give <all|weapons|ammo|health|armor|keys|item> [amount]\n");
            return Ok(());
        }
    };
    let amount: Option<f64> = args.get(1).map(|value| parse_amount(value));
    let all = input == "all";
    let mut weapons: Vec<String> = Vec::new();
    for weapon in crate::q1_composition::BASE_WEAPONS {
        if !weapons.contains(&weapon.to_string()) {
            weapons.push(weapon.to_string());
        }
    }
    for weapon in host.registered_weapons() {
        if !weapons.contains(&weapon) {
            weapons.push(weapon);
        }
    }
    let configure = |host: &mut H, item: &str, count: usize, capacity: usize| {
        let current = host.inventory_count(item);
        let capacity = capacity.max(current).max(count);
        host.configure(item, count, capacity);
    };
    if all || input == "health" || input == "h" {
        let health = amount.unwrap_or_else(|| health_default(input == "h", host.max_health()));
        host.set_health(health);
        if !all {
            return Ok(());
        }
    }
    if all || input == "armor" || input == "a" {
        let points = amount.unwrap_or_else(|| armor_default(input == "a"));
        if points <= 0.0 {
            // `kind: none` in TS: clear armor.
            host.set_regular_armor(0.0, 0.0, "none");
        } else {
            let (absorption, item) = armor_absorption(points);
            host.set_regular_armor(points, absorption, item);
        }
        if !all {
            return Ok(());
        }
    }
    if all || input == "weapons" {
        if !host.cheat_arsenal("weapons") {
            for weapon in &weapons {
                let item = host.weapon_item(weapon);
                configure(host, &item, 1, 1);
            }
        }
        if !all {
            return Ok(());
        }
    }
    if all || input == "ammo" {
        if !host.cheat_arsenal("ammo") {
            let mut ammos = Vec::new();
            for weapon in &weapons {
                if let Some(ammo) = host.weapon_ammo(weapon) {
                    if !ammos.contains(&ammo) {
                        ammos.push(ammo);
                    }
                }
            }
            for ammo in ammos {
                let count = ammo_grant(&ammo) as usize;
                configure(host, &ammo, count, count);
            }
        }
        if !all {
            return Ok(());
        }
    }
    if all || input == "keys" {
        configure(host, "q1:key/silver", 1, 1);
        configure(host, "q1:key/gold", 1, 1);
        return Ok(());
    }
    if input == "items" {
        for item in ITEMS_BATCH {
            give_q1(host, &[item.to_string()])?;
        }
        return Ok(());
    }
    if let Some(shorthand) = ammo_shorthand(&input) {
        let available: Vec<String> = weapons
            .iter()
            .filter_map(|weapon| host.weapon_ammo(weapon))
            .collect();
        if !available.iter().any(|ammo| ammo == shorthand) {
            host.message(&format!("Ammo {input} is unavailable in this arsenal\n"));
            return Ok(());
        }
        let count = amount.unwrap_or(0.0).max(0.0) as usize;
        if host.give_selected(&[shorthand.to_string(), count.to_string()]) {
            return Ok(());
        }
        configure(host, shorthand, count.max(1), count.max(1));
        return Ok(());
    }
    // Named weapon lookup.
    let hipnotic = weapons.iter().any(|weapon| weapon == "hipnotic:laser");
    let named_input = if args.len() > 1 && is_integer(&args[args.len() - 1]) {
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
    } else if is_single_digit_2_8(&input) {
        let index = (input.as_bytes()[0] - b'1') as usize;
        crate::q1_composition::BASE_WEAPONS.get(index).map(|weapon| weapon.to_string())
    } else {
        None
    };
    let weapon = weapons.iter().find(|weapon| {
        **weapon == numbered.as_deref().unwrap_or("")
            || normalize_name(weapon) == normalize_name(&named_input)
            || normalize_name(&host.weapon_item(weapon)) == normalize_name(&named_input)
            || normalize_name(&format!("weapon_{weapon}")) == normalize_name(&named_input)
    }).cloned();
    if let Some(weapon) = weapon {
        let item = host.weapon_item(&weapon);
        if host.give_selected(&[item.clone()]) {
            return Ok(());
        }
        configure(host, &item, 1, 1);
        return Ok(());
    }
    // Named ammo by suffix.
    let mut ammo_candidate: Option<String> = None;
    let mut seen_ammo = Vec::new();
    for weapon in &weapons {
        if let Some(ammo) = host.weapon_ammo(weapon) {
            if !seen_ammo.contains(&ammo) {
                seen_ammo.push(ammo.clone());
            }
            if ammo == input || ammo.rsplit('/').next().unwrap_or("") == input {
                ammo_candidate = Some(ammo);
                break;
            }
        }
    }
    if let Some(ammo) = ammo_candidate {
        let default = host.inventory_count(&ammo) as f64 + 20.0;
        let count = amount.unwrap_or(default);
        let count_str = (count.max(0.0) as usize).to_string();
        if host.give_selected(&[ammo.clone(), count_str]) {
            return Ok(());
        }
        configure(host, &ammo, count.max(0.0) as usize, count.max(0.0) as usize);
        return Ok(());
    }
    let classname = match input.as_str() {
        "quad" => "item_artifact_super_damage",
        "pent" => "item_artifact_invulnerability",
        "ring" => "item_artifact_invisibility",
        "suit" => "item_artifact_envirosuit",
        _ => input.as_str(),
    };
    if host.give_selected(args) {
        return Ok(());
    }
    if !classname.starts_with("item_") && !classname.starts_with("weapon_") {
        host.message(&format!("Unknown Q1 item: {}\n", args.join(" ")));
        return Ok(());
    }
    if host.give_item_entity(classname) {
        return Ok(());
    }
    host.message(&format!("Item is not giveable: {classname}\n"));
    Ok(())
}

fn parse_amount(text: &str) -> f64 {
    // `nativeAtoi` in `giveQ1`: leading optional sign + digits.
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

fn is_single_digit_2_8(input: &str) -> bool {
    input.len() == 1 && matches!(input.as_bytes()[0], b'2'..=b'8')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn give_amounts() {
        assert_eq!(ammo_grant("q1:ammo/nails"), 200.0);
        assert_eq!(ammo_grant("q1:ammo/shells"), 100.0);
        assert_eq!(armor_default(false), 200.0);
        assert_eq!(armor_default(true), 0.0);
        assert_eq!(armor_absorption(200.0), (0.8, "q1:item_armorInv"));
        assert_eq!(armor_absorption(120.0), (0.6, "q1:item_armor2"));
        assert_eq!(armor_absorption(50.0), (0.3, "q1:item_armor1"));
        assert_eq!(health_default(true, 100.0), 0.0);
        assert_eq!(health_default(false, 100.0), 100.0);
        assert_eq!(ammo_shorthand("s"), Some("q1:ammo/shells"));
        assert_eq!(ammo_shorthand("x"), None);
        assert_eq!(ITEMS_BATCH.len(), 4);
        assert_eq!(normalize_name("quad damage"), "quaddamage");
    }
}
