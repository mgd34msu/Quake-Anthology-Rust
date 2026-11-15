// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon slot projection.
//! Port of `projectWeaponSlot` from
//! `src/app/bootstrap/simulation/weapon-slot-projection.ts`: the
//! outgoing weapon remains visible through its own drop animation.

use std::collections::HashMap;

use quake_contracts::session::SimulationPresentation;
use quake_persistence::recipe::ProviderReference;
use quake_persistence::unified_frame_values::{
    AmmoEntry, PlayerUi, PlayerUiItem, WeaponHudAmmo, WeaponHudStatus,
};
use quake_persistence::weapon_slot_checkpoints::{WeaponReference, WeaponSlotState};

#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentWeaponProjection {
    pub source: ProviderReference,
    pub weapon: WeaponReference,
    pub item: PlayerUiItem,
    pub model: Option<SimulationPresentation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeaponSlotProjection {
    pub active: Option<WeaponReference>,
    pub pending: Option<WeaponReference>,
    pub ui: PlayerUi,
    pub model: Option<SimulationPresentation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceWeaponProjection {
    pub provider: String,
    pub active: Option<WeaponReference>,
    pub pending: Option<WeaponReference>,
    pub items: Vec<PlayerUiItem>,
    pub weapon_status: Option<WeaponHudStatus>,
    pub ammo: Option<AmmoEntry>,
    pub model: Option<SimulationPresentation>,
}

fn state_provider(state: &WeaponSlotState, primary: &WeaponSlotProjection, equipment: &Option<EquipmentWeaponProjection>) -> Option<String> {
    match state {
        WeaponSlotState::Active { provider } => Some(provider.clone()),
        WeaponSlotState::Switching { from, .. } | WeaponSlotState::Activating { from, .. } => Some(from.clone()),
        WeaponSlotState::Primary => primary
            .active
            .as_ref()
            .map(|weapon| weapon.provider.clone()),
        WeaponSlotState::Equipment => equipment
            .as_ref()
            .map(|equipment| equipment.weapon.provider.clone()),
        WeaponSlotState::HolsteringPrimary { .. } => primary
            .active
            .as_ref()
            .map(|weapon| weapon.provider.clone()),
        WeaponSlotState::HolsteringEquipment { .. } => equipment
            .as_ref()
            .map(|equipment| equipment.weapon.provider.clone()),
    }
}

fn state_next(state: &WeaponSlotState) -> Option<WeaponReference> {
    match state {
        WeaponSlotState::Switching { next, .. }
        | WeaponSlotState::Activating { next, .. }
        | WeaponSlotState::HolsteringPrimary { next }
        | WeaponSlotState::HolsteringEquipment { next } => Some(next.clone()),
        WeaponSlotState::Active { .. } | WeaponSlotState::Primary | WeaponSlotState::Equipment => None,
    }
}

/// `projectWeaponSlot`.
pub fn project_weapon_slot(
    state: &WeaponSlotState,
    primary: WeaponSlotProjection,
    equipment: Option<EquipmentWeaponProjection>,
    sources: Vec<SourceWeaponProjection>,
) -> WeaponSlotProjection {
    let mut projections = sources;
    if let Some(equipment) = &equipment {
        projections.push(SourceWeaponProjection {
            provider: equipment.weapon.provider.clone(),
            active: Some(equipment.weapon.clone()),
            pending: None,
            items: vec![equipment.item.clone()],
            model: equipment.model.clone(),
            ammo: None,
            weapon_status: Some(WeaponHudStatus {
                source: equipment.source.clone(),
                item: equipment.weapon.item.clone(),
                label: equipment.item.label.clone(),
                ammo: WeaponHudAmmo::Unmetered,
            }),
        });
    }

    let provider = state_provider(state, &primary, &equipment);
    let visible = projections
        .iter()
        .find(|source| Some(&source.provider) == provider.as_ref());

    let mut supplied = Vec::new();
    let mut supplied_index: HashMap<String, usize> = HashMap::new();
    for source in &projections {
        for item in &source.items {
            if let Some(index) = supplied_index.get(&item.id) {
                supplied[*index] = item.clone();
            } else {
                supplied_index.insert(item.id.clone(), supplied.len());
                supplied.push(item.clone());
            }
        }
    }
    let mut items: Vec<PlayerUiItem> = primary
        .ui
        .items
        .iter()
        .filter(|item| !supplied_index.contains_key(&item.id))
        .cloned()
        .collect();
    items.extend(supplied);

    let active_is_active_state = matches!(state, WeaponSlotState::Active { .. });
    let pending = if !active_is_active_state {
        state_next(state)
    } else if let Some(visible) = visible {
        visible.pending.clone()
    } else {
        primary.pending.clone()
    };

    WeaponSlotProjection {
        active: visible.map(|source| source.active.clone()).unwrap_or_else(|| primary.active.clone()),
        pending,
        ui: PlayerUi {
            items,
            weapon_status: visible.map(|source| source.weapon_status.clone()).unwrap_or_else(|| primary.ui.weapon_status.clone()),
            active_weapon: visible
                .map(|source| source.active.as_ref().map(|weapon| weapon.item.clone()))
                .unwrap_or_else(|| primary.ui.active_weapon.clone()),
            ammo: visible.map(|source| source.ammo.clone()).unwrap_or_else(|| primary.ui.ammo.clone()),
            ..primary.ui.clone()
        },
        model: visible.map(|source| source.model.clone()).unwrap_or_else(|| primary.model.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_persistence::armor::{ArmorState, PoweredProtection, RegularArmor};

    fn ui(items: Vec<PlayerUiItem>, active: Option<&str>) -> PlayerUi {
        PlayerUi {
            selected_arsenal: false,
            native_inventory: None,
            health: 100.0,
            armor: ArmorState {
                regular: RegularArmor::None,
                powered: PoweredProtection::None,
            },
            active_weapon: active.map(|value| value.to_string()),
            ammo: None,
            inventory: Vec::new(),
            arsenal_warning: "none".to_string(),
            powerups: Vec::new(),
            items,
            weapon_status: None,
        }
    }

    fn item(id: &str) -> PlayerUiItem {
        PlayerUiItem {
            id: id.to_string(),
            label: id.to_string(),
            kind: "weapon".to_string(),
            source_ordinal: 1,
            owned: true,
            has_ammo: true,
            count: None,
            warning_count: 0.0,
        }
    }

    fn weapon(provider: &str, item: &str) -> WeaponReference {
        WeaponReference {
            provider: provider.to_string(),
            item: item.to_string(),
        }
    }

    #[test]
    fn active_source_replaces_primary_item() {
        let primary = WeaponSlotProjection {
            active: Some(weapon("q2", "q2:weapon/shotgun")),
            pending: None,
            ui: ui(vec![item("q2:weapon/shotgun")], Some("q2:weapon/shotgun")),
            model: None,
        };
        let source = SourceWeaponProjection {
            provider: "q3".to_string(),
            active: Some(weapon("q3", "q3:weapon/railgun")),
            pending: None,
            items: vec![item("q2:weapon/shotgun"), item("q3:weapon/railgun")],
            weapon_status: None,
            ammo: None,
            model: None,
        };
        let projected = project_weapon_slot(
            &WeaponSlotState::Active {
                provider: "q3".to_string(),
            },
            primary,
            None,
            vec![source],
        );
        assert_eq!(projected.active.as_ref().unwrap().item, "q3:weapon/railgun");
        assert_eq!(projected.ui.items.len(), 2);
        assert_eq!(projected.ui.items[0].id, "q2:weapon/shotgun");
        assert_eq!(projected.ui.items[1].id, "q3:weapon/railgun");
        assert_eq!(projected.ui.active_weapon.as_deref(), Some("q3:weapon/railgun"));
    }

    #[test]
    fn switching_prefers_state_next() {
        let primary = WeaponSlotProjection {
            active: Some(weapon("q2", "q2:weapon/shotgun")),
            pending: Some(weapon("q2", "q2:weapon/railgun")),
            ui: ui(Vec::new(), Some("q2:weapon/shotgun")),
            model: None,
        };
        let projected = project_weapon_slot(
            &WeaponSlotState::Switching {
                from: "q2".to_string(),
                next: weapon("q3", "q3:weapon/railgun"),
            },
            primary,
            None,
            Vec::new(),
        );
        assert_eq!(projected.pending.as_ref().unwrap().item, "q3:weapon/railgun");
    }

    #[test]
    fn equipment_source_is_appended() {
        let primary = WeaponSlotProjection {
            active: Some(weapon("q2", "q2:weapon/shotgun")),
            pending: None,
            ui: ui(Vec::new(), None),
            model: None,
        };
        let equipment = EquipmentWeaponProjection {
            source: ProviderReference {
                provider: "q2".to_string(),
                content: "q2:baseq2".to_string(),
            },
            weapon: weapon("q2", "q2:weapon/grapple"),
            item: item("q2:weapon/grapple"),
            model: None,
        };
        let projected = project_weapon_slot(
            &WeaponSlotState::Active {
                provider: "q2".to_string(),
            },
            primary,
            Some(equipment),
            Vec::new(),
        );
        assert_eq!(projected.ui.items.len(), 1);
        assert!(projected.ui.weapon_status.is_some());
    }
}
