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

fn state_provider(
    state: &WeaponSlotState,
    primary: &WeaponSlotProjection,
    equipment: &Option<EquipmentWeaponProjection>,
) -> Option<String> {
    match state {
        WeaponSlotState::Active { provider } => Some(provider.clone()),
        WeaponSlotState::Switching { from, .. } | WeaponSlotState::Activating { from, .. } => {
            Some(from.clone())
        }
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
        WeaponSlotState::Active { .. } | WeaponSlotState::Primary | WeaponSlotState::Equipment => {
            None
        }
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
        active: visible
            .map(|source| source.active.clone())
            .unwrap_or_else(|| primary.active.clone()),
        pending,
        ui: PlayerUi {
            items,
            weapon_status: visible
                .map(|source| source.weapon_status.clone())
                .unwrap_or_else(|| primary.ui.weapon_status.clone()),
            active_weapon: visible
                .map(|source| source.active.as_ref().map(|weapon| weapon.item.clone()))
                .unwrap_or_else(|| primary.ui.active_weapon.clone()),
            ammo: visible
                .map(|source| source.ammo.clone())
                .unwrap_or_else(|| primary.ui.ammo.clone()),
            ..primary.ui.clone()
        },
        model: visible
            .map(|source| source.model.clone())
            .unwrap_or_else(|| primary.model.clone()),
    }
}
