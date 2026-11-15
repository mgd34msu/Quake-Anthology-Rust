// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC player weapon UI.
//! Port of `src/app/bootstrap/simulation/quakec-player-ui.ts`
//! (`quakeCWeaponUi`): the source selects its displayed ammo category
//! in items and reports the selected weapon directly.

use quake_persistence::unified_frame_values::{AmmoEntry, PlayerUiItem, WeaponHudStatus};

/// `QuakeCWeaponUiBinding`.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCWeaponUiBinding {
    pub item: String,
    pub label: String,
    pub bit: i64,
    pub impulse: i64,
}

/// `Pick<PlayerUi, "activeWeapon" | "ammo" | "items" | "weaponStatus" | "arsenalWarning">`.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCWeaponUi {
    pub active_weapon: Option<String>,
    pub ammo: Option<AmmoEntry>,
    pub items: Vec<PlayerUiItem>,
    pub weapon_status: Option<WeaponHudStatus>,
    pub arsenal_warning: String,
}

/// `quakeCWeaponUi`.
pub fn quake_c_weapon_ui(
    items: i64,
    weapon: i64,
    current_ammo: f64,
    bindings: &[QuakeCWeaponUiBinding],
) -> QuakeCWeaponUi {
    let active_index = bindings.iter().position(|binding| binding.bit == weapon);
    let ammunition: [(i64, &str); 4] = [
        (256, "q1:ammo/shells"),
        (512, "q1:ammo/nails"),
        (1024, "q1:ammo/rockets"),
        (2048, "q1:ammo/cells"),
    ];
    let category = ammunition.iter().find(|(bit, _)| (items & bit) != 0);
    let ammo = category.map(|(_, item)| AmmoEntry { item: (*item).to_string(), count: current_ammo });

    QuakeCWeaponUi {
        active_weapon: active_index.map(|index| bindings[index].item.clone()),
        ammo: ammo.clone(),
        items: bindings
            .iter()
            .enumerate()
            .map(|(index, binding)| PlayerUiItem {
                id: binding.item.clone(),
                label: binding.label.clone(),
                kind: "weapon".to_string(),
                source_ordinal: binding.impulse,
                owned: (items & binding.bit) != 0,
                has_ammo: Some(index) != active_index || ammo.is_none() || ammo.as_ref().map(|item| item.count).unwrap_or(0.0) > 0.0,
                count: if Some(index) == active_index { ammo.as_ref().map(|item| item.count) } else { None },
                warning_count: 0.0,
            })
            .collect(),
        weapon_status: None,
        arsenal_warning: "none".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_weapon_and_category_selects_ammo() {
        let bindings = vec![
            QuakeCWeaponUiBinding { item: "q1:weapon/shotgun".to_string(), label: "Shotgun".to_string(), bit: 2, impulse: 2 },
            QuakeCWeaponUiBinding { item: "q1:weapon/rocketlauncher".to_string(), label: "RPG".to_string(), bit: 8, impulse: 7 },
        ];
        let ui = quake_c_weapon_ui(2 | 8 | 1024, 8, 12.0, &bindings);
        assert_eq!(ui.active_weapon.as_deref(), Some("q1:weapon/rocketlauncher"));
        assert_eq!(ui.ammo, Some(AmmoEntry { item: "q1:ammo/rockets".to_string(), count: 12.0 }));
        assert_eq!(ui.items.len(), 2);
        assert_eq!(ui.items[1].owned, true);
        assert_eq!(ui.items[1].count, Some(12.0));
        assert_eq!(ui.items[0].count, None);
    }

    #[test]
    fn empty_active_weapon_has_no_ammo_count() {
        let bindings = vec![
            QuakeCWeaponUiBinding { item: "q1:weapon/shotgun".to_string(), label: "Shotgun".to_string(), bit: 2, impulse: 2 },
        ];
        let ui = quake_c_weapon_ui(2, 99, 0.0, &bindings);
        assert_eq!(ui.active_weapon, None);
        assert_eq!(ui.ammo, None);
        assert_eq!(ui.items[0].has_ammo, true);
    }
}
