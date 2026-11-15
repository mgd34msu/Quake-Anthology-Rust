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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays() {
        let mut overlay = HipnoticOverlay::new();
        overlay
            .entries
            .push(("q2:weapon_bfg".to_string(), vec!["q1:weapon/hipnotic:mjolnir".to_string()]));
        assert_eq!(overlay.destinations("q2:weapon_bfg").len(), 1);
        let weapons = vec![PickupAmmoDestination {
            source: "q2:weapon_bfg".to_string(),
            destinations: vec!["q1:weapon/lightning".to_string()],
        }];
        let overlaid = overlay_weapons(&weapons, &overlay);
        assert_eq!(overlaid[0].destinations.len(), 2);
        let owners = overlay_owners(&overlay);
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0].item, "q1:weapon/hipnotic:mjolnir");
    }
}
