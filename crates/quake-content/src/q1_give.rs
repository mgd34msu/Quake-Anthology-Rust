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
