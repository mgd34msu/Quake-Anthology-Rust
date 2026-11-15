// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest weapon catalogs.
//! Port of `src/content/q3/guest-items.ts` standard/base catalogs.

use quake_content::{item_list, ItemType};
use quake_content::q3_arsenal::WEAPON_ITEMS;

/// Guest weapon catalog binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GuestWeapon {
    pub weapon: i32,
    pub item: String,
    pub ammo: Option<String>,
    pub label: String,
}

/// `standardQ3GuestWeapons`.
pub fn standard_q3_guest_weapons() -> Vec<Q3GuestWeapon> {
    let items = item_list("missionpack");
    WEAPON_ITEMS
        .iter()
        .map(|(weapon, item, ammo)| Q3GuestWeapon {
            weapon: *weapon,
            item: (*item).to_string(),
            ammo: ammo.map(|value| value.to_string()),
            label: items
                .iter()
                .find(|entry| entry.item_type == ItemType::Weapon && entry.tag == *weapon)
                .and_then(|entry| entry.pickup_name)
                .unwrap_or(item)
                .to_string(),
        })
        .collect()
}

/// `baseQ3GuestWeapons`.
pub fn base_q3_guest_weapons() -> Vec<Q3GuestWeapon> {
    standard_q3_guest_weapons()
        .into_iter()
        .filter(|weapon| weapon.weapon <= 10)
        .collect()
}

/// `q3GuestPlayerUi`.
#[allow(clippy::too_many_arguments)]
pub fn q3_guest_player_ui(
    state: &quake_content::PlayerStateRecord,
    source: quake_persistence::recipe::ProviderReference,
    now_milliseconds: f64,
    catalog: Option<Vec<Q3GuestWeapon>>,
    product: &str,
    inventory: Option<Vec<quake_persistence::armor::InventoryEntry>>,
    active: Option<&str>,
) -> quake_persistence::unified_frame_values::PlayerUi {
    let definitions = catalog.unwrap_or_else(|| {
        if product == "missionpack" {
            standard_q3_guest_weapons()
        } else {
            base_q3_guest_weapons()
        }
    });
    let schema = quake_content::stat_schema(product);
    let weapon = match active {
        Some(active) => definitions.iter().find(|weapon| weapon.item == active),
        None => definitions.iter().find(|weapon| weapon.weapon == state.weapon),
    };
    let inventory = inventory;
    let count = |item: &str| -> f64 {
        if let Some(inventory) = &inventory {
            inventory.iter().find(|entry| entry.item == item).map(|entry| entry.count).unwrap_or(0.0)
        } else {
            let definition = definitions.iter().find(|weapon| weapon.item == item || weapon.ammo.as_deref() == Some(item));
            let Some(definition) = definition else { return 0.0 };
            if definition.item == item {
                if (state.stats.get(schema.weapons) & (1 << definition.weapon)) != 0 { 1.0 } else { 0.0 }
            } else {
                state.ammo.get(definition.weapon as usize) as f64
            }
        }
    };
    let armor = state.stats.get(schema.armor) as f64;
    let powerups = crate::powerup_timers::q3_public_powerup_timers(
        &|powerup| {
            if powerup < 0 || powerup as usize >= state.powerups.len() {
                0.0
            } else {
                state.powerups.get(powerup as usize) as f64
            }
        },
        now_milliseconds,
    );
    let weapon_status = weapon.map(|weapon| quake_persistence::unified_frame_values::WeaponHudStatus {
        source: source.clone(),
        item: weapon.item.clone(),
        label: weapon.label.clone(),
        ammo: match &weapon.ammo {
            None => quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered,
            Some(ammo) if count(ammo) == -1.0 => quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered,
            Some(ammo) => quake_persistence::unified_frame_values::WeaponHudAmmo::Finite {
                item: ammo.clone(),
                count: count(ammo),
                has_ammo_to_start: count(ammo) > 0.0,
                low: false,
            },
        },
    });
    quake_persistence::unified_frame_values::PlayerUi {
        selected_arsenal: false,
        native_inventory: None,
        health: state.stats.get(schema.health) as f64,
        armor: quake_persistence::armor::ArmorState {
            regular: if armor == 0.0 {
                quake_persistence::armor::RegularArmor::None
            } else {
                quake_persistence::armor::RegularArmor::Q3 {
                    points: armor,
                    protection: 0.66f32 as f64,
                }
            },
            powered: quake_persistence::armor::PoweredProtection::None,
        },
        active_weapon: weapon.map(|value| value.item.clone()),
        ammo: weapon.and_then(|value| value.ammo.clone()).map(|item| quake_persistence::unified_frame_values::AmmoEntry {
            item: item.clone(),
            count: count(&item),
        }),
        inventory: inventory.clone().unwrap_or_else(|| {
            definitions.iter().flat_map(|value| {
                let mut entries = vec![quake_persistence::armor::InventoryEntry {
                    item: value.item.clone(),
                    count: count(&value.item),
                    capacity: 1.0,
                    count_policy: None,
                }];
                if let Some(ammo) = &value.ammo {
                    entries.push(quake_persistence::armor::InventoryEntry {
                        item: ammo.clone(),
                        count: count(ammo),
                        capacity: 200.0,
                        count_policy: None,
                    });
                }
                entries
            }).collect()
        }),
        arsenal_warning: "none".to_string(),
        powerups: powerups
            .into_iter()
            .map(|timer| quake_persistence::unified_frame_values::ActivePowerupTimer {
                item: timer.item,
                label: timer.label,
                remaining_seconds: timer.remaining_seconds,
            })
            .collect(),
        items: definitions
            .iter()
            .map(|value| quake_persistence::unified_frame_values::PlayerUiItem {
                id: value.item.clone(),
                label: value.label.clone(),
                kind: "weapon".to_string(),
                source_ordinal: value.weapon as i64,
                owned: count(&value.item) > 0.0,
                has_ammo: value.ammo.is_none() || count(value.ammo.as_ref().unwrap()) != 0.0,
                count: value.ammo.as_ref().map(|ammo| count(ammo)),
                warning_count: 0.0,
            })
            .collect(),
        weapon_status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_and_base_catalogs() {
        let standard = standard_q3_guest_weapons();
        assert_eq!(standard.len(), 13);
        assert_eq!(standard[0].item, "q3:weapon/gauntlet");
        assert_eq!(standard[0].label, "Gauntlet");
        assert_eq!(standard[1].ammo.as_deref(), Some("q3:ammo/machinegun"));
        let base = base_q3_guest_weapons();
        assert_eq!(base.len(), 10);
        assert!(base.iter().all(|weapon| weapon.weapon <= 10));
    }

    #[test]
    fn guest_player_ui() {
        use quake_content::{stat_schema, PlayerState};
        let mut state = PlayerState::create("baseq3").record;
        state.weapon = 2;
        state.stats.set(stat_schema("baseq3").weapons, 1 << 2);
        state.ammo.set(2, 17);
        state.stats.set(stat_schema("baseq3").health, 88);
        state.stats.set(stat_schema("baseq3").armor, 25);
        state.powerups.set(1, 61_000);
        let source = quake_persistence::recipe::ProviderReference {
            provider: "q3:guest".to_string(),
            content: "id1".to_string(),
        };
        let ui = q3_guest_player_ui(&state, source, 60_000.0, None, "baseq3", None, None);
        assert_eq!(ui.active_weapon.as_deref(), Some("q3:weapon/machinegun"));
        assert_eq!(ui.ammo.as_ref().unwrap().count, 17.0);
        assert_eq!(ui.health, 88.0);
        assert_eq!(ui.powerups.len(), 1);
    }
}
