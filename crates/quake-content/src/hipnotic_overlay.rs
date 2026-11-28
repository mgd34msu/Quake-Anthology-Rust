// SPDX-License-Identifier: GPL-2.0-or-later
//! Hipnotic overlays.
//! Port of `src/content/composition/hipnotic-overlay.ts`:
//! overlay maps plus weapon/owner overlay helpers.

use quake_contracts::pickups::{PickupAmmoDestination, PickupOwnerPair};

/// Hipnotic weapons a foreign weapon also grants: source weapon
/// to the Hipnotic items stacked on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HipnoticOverlay {
    pub entries: Vec<(String, Vec<String>)>,
}

impl HipnoticOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn destinations(&self, source: &str) -> &[String] {
        self.entries
            .iter()
            .find(|(entry, _)| entry == source)
            .map(|(_, destinations)| destinations.as_slice())
            .unwrap_or(&[])
    }
}

/// `overlayWeapons` in `src/content/composition/hipnotic-overlay.ts`.
pub fn overlay_weapons(
    weapons: &[PickupAmmoDestination],
    overlay: &HipnoticOverlay,
) -> Vec<PickupAmmoDestination> {
    weapons
        .iter()
        .map(|entry| {
            let mut destinations = entry.destinations.clone();
            destinations.extend(overlay.destinations(&entry.source).iter().cloned());
            PickupAmmoDestination {
                source: entry.source.clone(),
                destinations,
            }
        })
        .collect()
}

/// `overlayOwners` in `src/content/composition/hipnotic-overlay.ts`.
pub fn overlay_owners(overlay: &HipnoticOverlay) -> Vec<PickupOwnerPair> {
    overlay
        .entries
        .iter()
        .flat_map(|(source, destinations)| {
            destinations
                .iter()
                .map(|item| PickupOwnerPair {
                    item: item.clone(),
                    source: source.clone(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}
