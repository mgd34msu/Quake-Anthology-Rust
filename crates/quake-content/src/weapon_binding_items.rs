
// ---------------------------------------------------------------------------
// Weapon binding items
// ---------------------------------------------------------------------------
//
// Port of `baseWeaponBindingItems` (`input/weapon-bindings.ts`): the
// official boot catalog per family/campaign/edition. Q1 display names via
// `q1_weapon_display_name`; Q2 base names via the `weaponNames` table and
// mission names via the mission table (falling back to the definition
// name); Q3 slots 1..10 (missionpack adds the grapple at slot 11+ via the
// hook name fallback).

use crate::q1_weapon_names::q1_weapon_display_name;
use crate::q1_mission_weapons::MISSION_WEAPONS as Q1_MISSION_WEAPONS;
use crate::q2_weapon_definitions::Q2_BASE_WEAPONS;
use crate::q2_missionpack_weapons::{XATRIX_WEAPONS, ROGUE_WEAPONS};
use crate::q3_weapon_items::Q3_WEAPON_ITEMS;

/// Weapon binding item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBindingItem {
    pub id: String,
    pub label: String,
    pub kind: &'static str,
}

/// Q2 base weapon display name (null when unknown item).
pub fn q2_base_weapon_display_name(item: &str) -> Option<&'static str> {
    let weapon = Q2_BASE_WEAPONS.iter().find(|weapon| weapon.item == item)?;
    Some(match weapon.name {
        "blaster" => "Blaster",
        "shotgun" => "Shotgun",
        "supershotgun" => "Super Shotgun",
        "machinegun" => "Machinegun",
        "chaingun" => "Chaingun",
        "grenades" => "Grenades",
        "grenadelauncher" => "Grenade Launcher",
        "rocketlauncher" => "Rocket Launcher",
        "hyperblaster" => "HyperBlaster",
        "railgun" => "Railgun",
        "bfg" => "BFG10K",
        _ => weapon.name,
    })
}

/// Mission weapon display name (null when unknown).
pub fn q2_mission_weapon_display_name(name: &str) -> Option<&'static str> {
    match name {
        "ionripper" => Some("Ionripper"),
        "phalanx" => Some("Phalanx"),
        "etf_rifle" => Some("ETF Rifle"),
        "heatbeam" => Some("Plasma Beam"),
        "chainfist" => Some("Chainfist"),
        "disintegrator" => Some("Disruptor"),
        "proxlauncher" => Some("Prox Launcher"),
        _ => None,
    }
}

/// `baseWeaponBindingItems`.
pub fn base_weapon_binding_items(family: &str, campaign: &str, edition: &str) -> Vec<WeaponBindingItem> {
    match family {
        "q1" => {
            let mut weapons: Vec<&str> = crate::q1_travel::WEAPONS.to_vec();
            if campaign == "mg3" {
                weapons.extend(["mg3:laser", "mg3:mjolnir"]);
            }
            if campaign == "hipnotic" || campaign == "rogue" {
                for weapon in Q1_MISSION_WEAPONS.iter() {
                    if weapon.id.starts_with(&format!("{campaign}:")) {
                        weapons.push(weapon.id);
                    }
                }
            }
            weapons
                .iter()
                .map(|weapon| WeaponBindingItem {
                    id: format!("q1:weapon/{weapon}"),
                    label: q1_weapon_display_name(weapon),
                    kind: "weapon",
                })
                .collect()
        }
        "q2" => {
            let mut pairs: Vec<(&'static str, &'static str)> =
                Q2_BASE_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)).collect();
            if edition == "rerelease" && ["baseq2", "xatrix", "rogue", "mg2"].contains(&campaign) {
                pairs.extend(XATRIX_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)));
                pairs.extend(ROGUE_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)));
            } else if campaign == "xatrix" {
                pairs.extend(XATRIX_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)));
            } else if campaign == "rogue" {
                pairs.extend(ROGUE_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)));
            }
            pairs
                .iter()
                .map(|(item, name)| WeaponBindingItem {
                    id: (*item).to_string(),
                    label: q2_base_weapon_display_name(item)
                        .or_else(|| q2_mission_weapon_display_name(name))
                        .unwrap_or(name)
                        .to_string(),
                    kind: "weapon",
                })
                .collect()
        }
        "q3" => {
            let missionpack = campaign == "missionpack";
            Q3_WEAPON_ITEMS
                .iter()
                .filter(|weapon| missionpack || weapon.weapon <= 10)
                .map(|weapon| WeaponBindingItem {
                    id: weapon.item.to_string(),
                    // Q3 itemList lookup is campaign-registered content; the
                    // source fallback is the grappling hook name.
                    label: "Grappling Hook".to_string(),
                    kind: "weapon",
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// `defaultWeaponBindings`: number keys for Q1/Q2/Q3 weapon slots; Q2
/// grenades take `g` and do not consume a slot.
pub fn default_weapon_bindings(items: &[WeaponBindingItem]) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut append = |id: &str, key: &str, result: &mut Vec<(String, String)>| {
        if !result.iter().any(|(assigned, _)| assigned == key)
            && items.iter().any(|item| item.kind == "weapon" && item.id == id)
        {
            result.push((key.to_string(), format!("use {id}")));
        }
    };
    for (index, weapon) in crate::q1_travel::WEAPONS.iter().enumerate() {
        let id = format!("q1:weapon/{weapon}");
        append(&id, &format!("{}", index + 1), &mut result);
    }
    append("q1:weapon/hipnotic:laser", "9", &mut result);
    append("q1:weapon/hipnotic:mjolnir", "0", &mut result);
    append("q1:weapon/mg3:laser", "9", &mut result);
    let mut slot = 1;
    for weapon in Q2_BASE_WEAPONS.iter() {
        if weapon.name == "grenades" {
            append(weapon.item, "g", &mut result);
        } else {
            append(weapon.item, &format!("{}", slot % 10), &mut result);
            slot += 1;
        }
    }
    for weapon in Q3_WEAPON_ITEMS.iter() {
        if weapon.weapon <= 10 {
            append(weapon.item, &format!("{}", weapon.weapon % 10), &mut result);
        }
    }
    result
}

/// `resolveWeaponSelection`: resolve `use`/`weapon`/`impulse` to a catalog
/// item. `use` matches id/label/short-name; `weapon` is a Q3 number,
/// `impulse` a Q1 number (and bails when non-base weapons are present).
pub fn resolve_weapon_selection(command: &str, args: &[&str], items: &[WeaponBindingItem]) -> Option<(String, String)> {
    let name = command.to_lowercase();
    if name != "use" && name != "weapon" && name != "impulse" {
        return None;
    }
    if args.is_empty()
        || args.iter().any(|argument| {
            argument.chars().any(|c| c == ';' || c == '\r' || c == '\n' || c == '\\' || c == '"')
                || argument.contains("//")
                || argument.contains("/*")
        })
    {
        return None;
    }
    let normalized = |value: &str| value.to_lowercase().replace(' ', "");
    if name == "use" {
        let requested = normalized(&args.join(""));
        if let Some(canonical) = items.iter().find(|item| item.id == requested) {
            return Some((canonical.kind.to_string(), canonical.id.clone()));
        }
        let matching: Vec<&WeaponBindingItem> = items
            .iter()
            .filter(|item| {
                if normalized(&item.label) == requested {
                    return true;
                }
                let q1 = crate::q1_travel::WEAPONS
                    .iter()
                    .map(|weapon| weapon.to_string())
                    .chain(Q1_MISSION_WEAPONS.iter().map(|weapon| weapon.id.to_string()))
                    .find(|weapon| format!("q1:weapon/{weapon}") == item.id);
                if let Some(q1) = q1 {
                    if normalized(&q1) == requested || normalized(&q1_weapon_display_name(&q1)) == requested {
                        return true;
                    }
                }
                if let Some(q3) = Q3_WEAPON_ITEMS.iter().find(|weapon| weapon.item == item.id) {
                    if normalized(q3.item.strip_prefix("q3:weapon/").unwrap_or(q3.item)) == requested {
                        return true;
                    }
                }
                let q2_name = Q2_BASE_WEAPONS
                    .iter()
                    .map(|weapon| (weapon.item, weapon.name))
                    .chain(XATRIX_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)))
                    .chain(ROGUE_WEAPONS.iter().map(|weapon| (weapon.item, weapon.name)))
                    .find(|(weapon_item, _)| *weapon_item == item.id)
                    .map(|(_, weapon_name)| weapon_name.to_string());
                if let Some(q2_name) = q2_name {
                    let label = q2_base_weapon_display_name(&item.id)
                        .or_else(|| q2_mission_weapon_display_name(&q2_name));
                    if normalized(&q2_name) == requested
                        || label.map(|label| normalized(label) == requested).unwrap_or(false)
                    {
                        return true;
                    }
                }
                false
            })
            .collect();
        let item = if matching.len() == 1 { matching[0] } else { return None };
        return Some((item.kind.to_string(), item.id.clone()));
    }
    if args.len() != 1 {
        return None;
    }
    let argument = args[0];
    if argument.is_empty() || !argument.chars().all(|c| c.is_ascii_digit()) || argument.starts_with('0') {
        return None;
    }
    let number: i64 = argument.parse().ok()?;
    if name == "impulse"
        && items.iter().any(|item| {
            item.kind == "weapon"
                && !crate::q1_travel::WEAPONS.iter().any(|weapon| item.id == format!("q1:weapon/{weapon}"))
        })
    {
        return None;
    }
    let id = if name == "weapon" {
        Q3_WEAPON_ITEMS.iter().find(|weapon| weapon.weapon == number as i32).map(|weapon| weapon.item.to_string())
    } else {
        crate::q1_travel::WEAPONS.get((number - 1) as usize).map(|weapon| format!("q1:weapon/{weapon}"))
    };
    let id = id?;
    items.iter().find(|item| item.kind == "weapon" && item.id == id).map(|item| (item.kind.to_string(), item.id.clone()))
}

/// `weaponBindingItem`: resolve one embedded binding text (`use X` etc.).
pub fn weapon_binding_item(text: &str, items: &[WeaponBindingItem]) -> Option<String> {
    if text.chars().any(|c| c == ';' || c == '\r' || c == '\n' || c == '\\')
        || text.contains("//")
        || text.contains("/*")
    {
        return None;
    }
    let trimmed = text.trim();
    let (command_word, argument) = trimmed.split_once(char::is_whitespace)?;
    let command = command_word.to_lowercase();
    if !["use", "weapon", "impulse"].contains(&command.as_str()) {
        return None;
    }
    let argument = argument.trim();
    if argument.is_empty() || argument.chars().any(|c| c == '\r' || c == '\n') {
        return None;
    }
    let argument = argument
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(argument)
        .trim();
    if argument.is_empty() || argument.chars().any(|c| c == '"' || c == '\r' || c == '\n') {
        return None;
    }
    resolve_weapon_selection(&command, &[argument], items).map(|(_, item)| item)
}

#[cfg(test)]
mod tests_wn {
    use super::*;

    #[test]
    fn q1_items() {
        let items = base_weapon_binding_items("q1", "", "classic");
        assert_eq!(items.len(), 8);
        assert_eq!(items[0].id, "q1:weapon/axe");
        assert_eq!(items[0].label, "Axe");
        let mg3 = base_weapon_binding_items("q1", "mg3", "classic");
        assert_eq!(mg3.len(), 10);
        let hip = base_weapon_binding_items("q1", "hipnotic", "classic");
        assert!(hip.iter().any(|item| item.id == "q1:weapon/hipnotic:laser"));
    }

    #[test]
    fn q2_items() {
        let items = base_weapon_binding_items("q2", "baseq2", "classic");
        assert_eq!(items.len(), Q2_BASE_WEAPONS.len());
        assert_eq!(items[0].label, "Blaster");
        let all = base_weapon_binding_items("q2", "baseq2", "rerelease");
        assert!(all.len() > items.len());
        let xatrix = base_weapon_binding_items("q2", "xatrix", "classic");
        assert!(xatrix.iter().any(|item| q2_mission_weapon_display_name("ionripper").is_some()));
        assert!(xatrix.len() > items.len());
    }

    #[test]
    fn q3_items() {
        let items = base_weapon_binding_items("q3", "baseq3", "classic");
        assert!(items.iter().all(|item| {
            Q3_WEAPON_ITEMS
                .iter()
                .any(|weapon| weapon.item == item.id && weapon.weapon <= 10)
        }));
        let mp = base_weapon_binding_items("q3", "missionpack", "classic");
        assert_eq!(mp.len(), Q3_WEAPON_ITEMS.len());
        assert!(mp.iter().all(|item| item.label == "Grappling Hook"));
    }

    #[test]
    fn selection() {
        let q1 = base_weapon_binding_items("q1", "", "classic");
        assert_eq!(resolve_weapon_selection("use", &["q1:weapon/axe"], &q1), Some(("weapon".into(), "q1:weapon/axe".into())));
        assert_eq!(resolve_weapon_selection("use", &["Axe"], &q1).map(|(_, item)| item), Some("q1:weapon/axe".into()));
        assert_eq!(resolve_weapon_selection("impulse", &["1"], &q1).map(|(_, item)| item), Some("q1:weapon/axe".into()));
        assert_eq!(resolve_weapon_selection("impulse", &["0"], &q1), None);
        assert_eq!(resolve_weapon_selection("weapon", &["1"], &q1), None);
        let q3 = base_weapon_binding_items("q3", "baseq3", "classic");
        let first = q3[0].id.clone();
        assert_eq!(resolve_weapon_selection("weapon", &["1"], &q3).map(|(_, item)| item), Some(first));
        assert_eq!(weapon_binding_item("use q1:weapon/axe", &q1), Some("q1:weapon/axe".into()));
        assert_eq!(weapon_binding_item("  use \"Axe\"  ", &q1), Some("q1:weapon/axe".into()));
        assert_eq!(weapon_binding_item("use axe; quit", &q1), None);
        assert_eq!(weapon_binding_item("/impulse 2", &q1), None);
    }

    #[test]
    fn defaults() {
        let items = base_weapon_binding_items("q1", "", "classic");
        let defaults = default_weapon_bindings(&items);
        assert!(defaults.iter().any(|(key, value)| key == "1" && value == "use q1:weapon/axe"));
        assert!(defaults.iter().any(|(key, value)| key == "2" && value == "use q1:weapon/shotgun"));
        assert!(!defaults.iter().any(|(_, value)| value == "use q1:weapon/hipnotic:laser"));
    }
}
