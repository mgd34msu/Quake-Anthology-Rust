// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon wheel.
//! Pure core of `src/ui/hud/q1-wheel.ts` and `src/app/bootstrap/q1-wheel.ts`:
//! `parseQ1WeaponWheel` over the wwheel.txt grammar, `q1WheelSlotItem`
//! impulse mapping, and the slot item list (`q1WheelItems`). Asset
//! loading stays host-side.

use std::collections::BTreeMap;

use crate::common_parse::{Token, Tokenizer};

/// One wheel slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WheelSlot {
    pub slot: f64,
    pub impulse: Option<f64>,
    pub icon: Option<String>,
    pub selected_icon: Option<String>,
    pub ammo_icon: Option<String>,
    pub entity_var_offs: Option<f64>,
    pub weapon_bits: Option<f64>,
    pub unknown: BTreeMap<String, Vec<String>>,
}

/// Parse result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WheelParse {
    pub slots: Vec<Q1WheelSlot>,
    pub errors: Vec<String>,
}

fn next(parser: &mut Tokenizer, line_breaks: bool) -> Option<Token> {
    match parser.next_token(line_breaks) {
        Ok(token) => token,
        Err(_) => None,
    }
}

/// `parseQ1WeaponWheel`.
pub fn parse_q1_weapon_wheel(text: &str) -> WheelParse {
    let mut parser = Tokenizer::named(text, "wwheel.txt");
    let mut slots = Vec::new();
    let mut errors = Vec::new();
    while let Some(header) = next(&mut parser, true) {
        let ordinal = next(&mut parser, true);
        let opening = next(&mut parser, true);
        let slot: f64 = ordinal
            .as_ref()
            .map(|t| t.value.parse::<f64>().unwrap_or(f64::NAN))
            .unwrap_or(f64::NAN);
        if header.value != "slot"
            || ordinal.is_none()
            || !slot.is_finite()
            || slot.fract() != 0.0
            || opening.as_ref().map(|t| t.value.as_str()) != Some("{")
        {
            errors.push(format!("line {}: expected slot N {{", header.line));
            break;
        }
        let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut closed = false;
        while !closed {
            let key = next(&mut parser, true);
            let key = match key {
                None => {
                    errors.push(format!("line {}: unclosed slot {slot}", header.line));
                    break;
                }
                Some(key) => key,
            };
            if key.value == "}" {
                closed = true;
                break;
            }
            let mut values = Vec::new();
            loop {
                let value = next(&mut parser, false);
                match value {
                    None => break,
                    Some(value) if value.value == "}" => {
                        closed = true;
                        break;
                    }
                    Some(value) => values.push(value.value),
                }
            }
            fields.insert(key.value, values);
        }

        fn take_string(
            fields: &mut BTreeMap<String, Vec<String>>,
            slot: f64,
            errors: &mut Vec<String>,
            key: &str,
        ) -> Option<String> {
            let values = fields.remove(key)?;
            if values.len() != 1 {
                errors.push(format!("slot {slot}: {key} expects one value"));
                return None;
            }
            values.into_iter().next()
        }

        fn take_integer(
            fields: &mut BTreeMap<String, Vec<String>>,
            slot: f64,
            errors: &mut Vec<String>,
            key: &str,
        ) -> Option<f64> {
            let value = take_string(fields, slot, errors, key)?;
            let numeric: f64 = value.parse().unwrap_or(f64::NAN);
            if !numeric.is_finite() || numeric.fract() != 0.0 {
                errors.push(format!("slot {slot}: {key} expects an integer"));
                return None;
            }
            Some(numeric)
        }

        let impulse = take_integer(&mut fields, slot, &mut errors, "impulse");
        let icon = take_string(&mut fields, slot, &mut errors, "icon");
        let selected_icon = take_string(&mut fields, slot, &mut errors, "icon_sel");
        let ammo_icon = take_string(&mut fields, slot, &mut errors, "ammoicon");
        let entity_var_offs = take_integer(&mut fields, slot, &mut errors, "entvaroffs");
        let weapon_bits = take_integer(&mut fields, slot, &mut errors, "weaponnum");
        slots.push(Q1WheelSlot {
            slot,
            impulse,
            icon,
            selected_icon,
            ammo_icon,
            entity_var_offs,
            weapon_bits,
            unknown: fields,
        });
        if !closed {
            break;
        }
    }
    WheelParse { slots, errors }
}

/// `q1WheelSlotItem`: impulse to item id for a campaign.
pub fn q1_wheel_slot_item(impulse: Option<f64>, campaign: &str) -> Option<&'static str> {
    let impulse = impulse?;
    let base = [
        "q1:weapon/axe",
        "q1:weapon/shotgun",
        "q1:weapon/supershotgun",
        "q1:weapon/nailgun",
        "q1:weapon/supernailgun",
        "q1:weapon/grenadelauncher",
        "q1:weapon/rocketlauncher",
        "q1:weapon/lightning",
    ];
    if (1.0..=8.0).contains(&impulse) {
        return base[(impulse - 1.0) as usize..].first().copied();
    }
    match campaign {
        "hipnotic" => match impulse {
            225.0 => Some("q1:weapon/hipnotic:laser"),
            226.0 => Some("q1:weapon/hipnotic:mjolnir"),
            227.0 => Some("q1:weapon/hipnotic:proximity"),
            228.0 => Some("q1:weapon/grenadelauncher"),
            _ => None,
        },
        "mg3" => {
            if impulse == 225.0 {
                Some("q1:weapon/mg3:laser")
            } else {
                None
            }
        }
        "ctf" => {
            if impulse == 22.0 {
                Some("q1:weapon/ctf:grapple")
            } else {
                None
            }
        }
        "rogue" => {
            if impulse == 22.0 {
                return Some("q1:weapon/rogue:grapple");
            }
            let powered = [
                "q1:weapon/rogue:lava-nailgun",
                "q1:weapon/rogue:lava-supernailgun",
                "q1:weapon/rogue:multi-grenade",
                "q1:weapon/rogue:multi-rocket",
                "q1:weapon/rogue:plasma",
            ];
            if (60.0..=64.0).contains(&impulse) {
                return powered[(impulse - 60.0) as usize..]
                    .first()
                    .copied();
            }
            if (65.0..=68.0).contains(&impulse) {
                return base[(impulse - 62.0) as usize..].first().copied();
            }
            None
        }
        _ => None,
    }
}

/// One wheel item for the HUD list.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelItem {
    pub slot: f64,
    pub label: String,
    pub owned: bool,
    pub count: Option<f64>,
    pub icon: Option<String>,
    pub selected_icon: Option<String>,
}

/// `q1WheelItems`: per-slot display items.
pub fn q1_wheel_items(
    slots: &[Q1WheelSlot],
    items_bits: f64,
    entity_float: &dyn Fn(f64) -> f64,
    label: &dyn Fn(&Q1WheelSlot) -> String,
) -> Vec<WheelItem> {
    slots
        .iter()
        .map(|slot| {
            let count = slot.entity_var_offs.map(|offs| entity_float(offs));
            WheelItem {
                slot: slot.slot,
                label: label(slot),
                owned: slot
                    .weapon_bits
                    .is_some_and(|bits| items_bits as i64 & bits as i64 != 0),
                count,
                icon: slot.icon.clone(),
                selected_icon: slot.selected_icon.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod q1_wheel_tests {
    use super::*;

    const WHEEL: &str = "\
slot 0 {
    impulse 1
    icon \"sprites/base/icon1.tga\"
    weaponnum 1
    entvaroffs 32
}
slot 1 {
    impulse 5
    icon \"sprites/base/icon5.tga\"
    icon_sel \"sprites/base/icon5s.tga\"
    weaponnum 16
    extra thing
}
";

    #[test]
    fn parses() {
        let parsed = parse_q1_weapon_wheel(WHEEL);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.slots.len(), 2);
        let first = &parsed.slots[0];
        assert_eq!(first.slot, 0.0);
        assert_eq!(first.impulse, Some(1.0));
        assert_eq!(first.icon.as_deref(), Some("sprites/base/icon1.tga"));
        assert_eq!(first.weapon_bits, Some(1.0));
        assert_eq!(first.entity_var_offs, Some(32.0));
        assert_eq!(parsed.slots[1].selected_icon.as_deref(), Some("sprites/base/icon5s.tga"));
        assert!(parsed.slots[1].unknown.contains_key("extra"));
    }

    #[test]
    fn errors_surface() {
        let parsed = parse_q1_weapon_wheel("bogus 0 { impulse 1 }");
        assert!(!parsed.errors.is_empty());
        let parsed = parse_q1_weapon_wheel("slot 0 {\n impulse 1.5\n}");
        assert!(parsed.errors.iter().any(|e| e.contains("expects an integer")));
        let parsed = parse_q1_weapon_wheel("slot 0 {\n impulse 1");
        assert!(parsed.errors.iter().any(|e| e.contains("unclosed slot")));
    }

    #[test]
    fn slot_items() {
        assert_eq!(q1_wheel_slot_item(Some(1.0), ""), Some("q1:weapon/axe"));
        assert_eq!(q1_wheel_slot_item(Some(8.0), ""), Some("q1:weapon/lightning"));
        assert_eq!(q1_wheel_slot_item(None, ""), None);
        assert_eq!(
            q1_wheel_slot_item(Some(225.0), "hipnotic"),
            Some("q1:weapon/hipnotic:laser")
        );
        assert_eq!(
            q1_wheel_slot_item(Some(225.0), "mg3"),
            Some("q1:weapon/mg3:laser")
        );
        assert_eq!(
            q1_wheel_slot_item(Some(60.0), "rogue"),
            Some("q1:weapon/rogue:lava-nailgun")
        );
        assert_eq!(
            q1_wheel_slot_item(Some(68.0), "rogue"),
            Some("q1:weapon/rocketlauncher")
        );
        assert_eq!(q1_wheel_slot_item(Some(99.0), "ctf"), None);
    }

    #[test]
    fn items_list() {
        let parsed = parse_q1_weapon_wheel(WHEEL);
        let items = q1_wheel_items(&parsed.slots, 3.0, &|offs| offs / 2.0, &|slot| format!("S{}", slot.slot));
        assert_eq!(items.len(), 2);
        assert!(items[0].owned);
        assert!(!items[1].owned);
        assert_eq!(items[0].count, Some(16.0));
        assert_eq!(items[1].count, None);
    }
}
