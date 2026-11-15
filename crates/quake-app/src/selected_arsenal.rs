// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected arsenal catalog and admission.
//! Port of `src/app/bootstrap/simulation/arsenal/selected.ts` plus the
//! `catalog()` cores of `arsenal/q1.ts`, `arsenal/q2.ts`, `arsenal/q3.ts`.

use std::collections::HashSet;

use quake_world::gameplay::SelectedPickupWeapon;

/// `SelectedArsenal` family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArsenalFamily {
    Q1,
    Q2,
    Q3,
}

impl ArsenalFamily {
    pub fn name(self) -> &'static str {
        match self {
            ArsenalFamily::Q1 => "q1",
            ArsenalFamily::Q2 => "q2",
            ArsenalFamily::Q3 => "q3",
        }
    }
}

/// Q1 catalog: base weapons with mapped ammo.
pub fn q1_catalog() -> Vec<SelectedPickupWeapon> {
    quake_content::q1_travel::WEAPONS
        .iter()
        .map(|weapon| {
            let item = format!("q1:weapon/{weapon}");
            let ammo = quake_content::q1_entity_services::ammo_item(weapon).map(str::to_string);
            SelectedPickupWeapon {
                item,
                ammo,
                drop: "supply".to_string(),
            }
        })
        .collect()
}

/// Q2 catalog: base weapons with definitions ammo.
pub fn q2_catalog() -> Vec<SelectedPickupWeapon> {
    quake_content::q2_weapon_definitions::Q2_BASE_WEAPONS
        .iter()
        .map(|weapon| SelectedPickupWeapon {
            item: weapon.item.to_string(),
            ammo: weapon.ammo.map(str::to_string),
            drop: "supply".to_string(),
        })
        .collect()
}

/// Q3 catalog: product-gated weapons. Gauntlet/grapple drop as "none".
pub fn q3_catalog(missionpack: bool) -> Vec<SelectedPickupWeapon> {
    quake_content::q3_weapon_items::Q3_WEAPON_ITEMS
        .iter()
        .filter(|weapon| missionpack || weapon.weapon <= 10)
        .map(|weapon| SelectedPickupWeapon {
            item: weapon.item.to_string(),
            ammo: weapon.ammo.map(str::to_string),
            drop: if weapon.item == "q3:weapon/gauntlet" || weapon.item == "q3:weapon/grapple" {
                "none".to_string()
            } else {
                "supply".to_string()
            },
        })
        .collect()
}

/// Catalog for a family (Q3 defaults to base product).
pub fn catalog(family: ArsenalFamily, missionpack: bool) -> Vec<SelectedPickupWeapon> {
    match family {
        ArsenalFamily::Q1 => q1_catalog(),
        ArsenalFamily::Q2 => q2_catalog(),
        ArsenalFamily::Q3 => q3_catalog(missionpack),
    }
}

/// Selected arsenal state: admitted actors and pending weapon.
#[derive(Clone, Debug, Default)]
pub struct SelectedArsenal {
    admitted: HashSet<u32>,
    pending: Option<String>,
}

impl SelectedArsenal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has(&self, actor_slot: u32) -> bool {
        self.admitted.contains(&actor_slot)
    }

    /// `admit`: throws when already admitted.
    pub fn admit(&mut self, actor_slot: u32) -> Result<(), String> {
        if self.admitted.contains(&actor_slot) {
            return Err("Selected arsenal already admitted".to_string());
        }
        self.admitted.insert(actor_slot);
        Ok(())
    }

    pub fn remove(&mut self, actor_slot: u32) {
        self.admitted.remove(&actor_slot);
    }

    /// `select`: the item must be in the catalog.
    pub fn select(&mut self, item: &str, catalog: &[SelectedPickupWeapon]) -> Result<(), String> {
        if catalog.iter().any(|weapon| weapon.item == item) {
            self.pending = Some(item.to_string());
            Ok(())
        } else {
            Err(format!("Unknown selected weapon: {item}"))
        }
    }

    pub fn pending_weapon(&self) -> Option<&str> {
        self.pending.as_deref()
    }

    pub fn clear_pending(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_cover_families() {
        assert_eq!(q1_catalog().len(), 8);
        assert_eq!(q1_catalog()[0].item, "q1:weapon/axe");
        assert_eq!(q1_catalog()[0].ammo, None);
        assert_eq!(q2_catalog().len(), 11);
        assert_eq!(q2_catalog()[0].item, "q2:weapon_blaster");
        assert!(q3_catalog(false).iter().all(|weapon| !weapon.item.contains("nailgun")));
        assert_eq!(q3_catalog(true).len(), 13);
        let catalog = q3_catalog(true);
        let grapple = catalog.iter().find(|weapon| weapon.item == "q3:weapon/grapple").unwrap();
        assert_eq!(grapple.drop, "none");
    }

    #[test]
    fn admit_select_pending() {
        let mut arsenal = SelectedArsenal::new();
        assert!(arsenal.admit(1).is_ok());
        assert!(arsenal.admit(1).is_err());
        assert!(arsenal.has(1));
        let catalog = q3_catalog(false);
        assert!(arsenal.select("q3:weapon/rocketlauncher", &catalog).is_ok());
        assert_eq!(arsenal.pending_weapon(), Some("q3:weapon/rocketlauncher"));
        assert!(arsenal.select("q3:weapon/nailgun", &catalog).is_err());
        arsenal.clear_pending();
        assert_eq!(arsenal.pending_weapon(), None);
        arsenal.remove(1);
        assert!(!arsenal.has(1));
    }
}
