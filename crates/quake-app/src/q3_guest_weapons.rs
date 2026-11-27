// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest weapon catalogs.
//! Port of `src/content/q3/guest-items.ts` standard/base catalogs.

use quake_content::q3_arsenal::WEAPON_ITEMS;
use quake_content::q3_guest_items as content_guest_items;
use quake_content::{item_list, ItemType};
use quake_contracts::mods::ModuleIdentity;
use quake_guest::qvm_item_catalog::{
    QvmCatalogRecord as GuestCatalogRecord, QvmItemLayout as GuestQvmItemLayout,
    QvmSourceItemCatalogLive, QvmTableCount as GuestTableCount,
    QvmTablePointer as GuestTablePointer,
};
use quake_guest::qvm_item_storage::QvmItemStorage;
use quake_guest::qvm_memory::QvmMemory;
use std::collections::HashSet;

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
        None => definitions
            .iter()
            .find(|weapon| weapon.weapon == state.weapon),
    };
    let count = |item: &str| -> f64 {
        if let Some(inventory) = &inventory {
            inventory
                .iter()
                .find(|entry| entry.item == item)
                .map(|entry| entry.count)
                .unwrap_or(0.0)
        } else {
            let definition = definitions
                .iter()
                .find(|weapon| weapon.item == item || weapon.ammo.as_deref() == Some(item));
            let Some(definition) = definition else {
                return 0.0;
            };
            if definition.item == item {
                if (state.stats.get(schema.weapons) & (1 << definition.weapon)) != 0 {
                    1.0
                } else {
                    0.0
                }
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
    let weapon_status =
        weapon.map(
            |weapon| quake_persistence::unified_frame_values::WeaponHudStatus {
                source: source.clone(),
                item: weapon.item.clone(),
                label: weapon.label.clone(),
                ammo: match &weapon.ammo {
                    None => quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered,
                    Some(ammo) if count(ammo) == -1.0 => {
                        quake_persistence::unified_frame_values::WeaponHudAmmo::Unmetered
                    }
                    Some(ammo) => quake_persistence::unified_frame_values::WeaponHudAmmo::Finite {
                        item: ammo.clone(),
                        count: count(ammo),
                        has_ammo_to_start: count(ammo) > 0.0,
                        low: false,
                    },
                },
            },
        );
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
        ammo: weapon.and_then(|value| value.ammo.clone()).map(|item| {
            quake_persistence::unified_frame_values::AmmoEntry {
                item: item.clone(),
                count: count(&item),
            }
        }),
        inventory: inventory.clone().unwrap_or_else(|| {
            definitions
                .iter()
                .flat_map(|value| {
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
                })
                .collect()
        }),
        arsenal_warning: "none".to_string(),
        powerups: powerups
            .into_iter()
            .map(
                |timer| quake_persistence::unified_frame_values::ActivePowerupTimer {
                    item: timer.item,
                    label: timer.label,
                    remaining_seconds: timer.remaining_seconds,
                },
            )
            .collect(),
        items: definitions
            .iter()
            .map(
                |value| quake_persistence::unified_frame_values::PlayerUiItem {
                    id: value.item.clone(),
                    label: value.label.clone(),
                    kind: "weapon".to_string(),
                    source_ordinal: value.weapon as i64,
                    owned: count(&value.item) > 0.0,
                    has_ammo: value.ammo.is_none() || count(value.ammo.as_ref().unwrap()) != 0.0,
                    count: value.ammo.as_ref().map(|ammo| count(ammo)),
                    warning_count: 0.0,
                },
            )
            .collect(),
        weapon_status,
    }
}

/// `QvmModuleOptions["artifact"]` bytecode form (`module` / `image.initializedData` / `known.product`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GuestQvmArtifact {
    pub module: ModuleIdentity,
    pub initialized_data: Vec<u8>,
    pub product: Option<String>,
}

/// Original module plus artifact (`source` in `Q3GuestCatalog`).
pub struct Q3GuestSource {
    pub artifact: Q3GuestQvmArtifact,
    pub module: ModuleIdentity,
    pub memory: QvmMemory,
}

fn guest_layout_to_content(layout: &GuestQvmItemLayout) -> content_guest_items::QvmItemLayout {
    let address = match layout.address {
        GuestTablePointer::Immediate(value) => {
            content_guest_items::QvmItemAddress::Immediate(value)
        }
        GuestTablePointer::Global(value) => content_guest_items::QvmItemAddress::Global(value),
    };
    let count = match layout.count {
        GuestTableCount::Immediate(value) => content_guest_items::QvmItemCount::Immediate(value),
        GuestTableCount::Global { global, maximum } => {
            content_guest_items::QvmItemCount::Global { global, maximum }
        }
    };
    content_guest_items::QvmItemLayout {
        address,
        count,
        source_live: layout.live_source,
        stride: layout.stride as i32,
        fields: content_guest_items::QvmItemFields {
            class_name: layout.fields.class_name as i32,
            pickup_name: layout.fields.pickup_name as i32,
            item_type: layout.fields.type_offset as i32,
            tag: layout.fields.tag as i32,
        },
        weapon_type: layout.weapon_type,
        ammo_type: layout.ammo_type,
    }
}

fn guest_records_to_content_items(
    records: &[GuestCatalogRecord],
) -> Vec<content_guest_items::QvmCatalogItem> {
    records
        .iter()
        .map(|record| content_guest_items::QvmCatalogItem {
            class_name: record.item.class_name.clone(),
            pickup_name: record.item.pickup_name.clone(),
            item_type: record.item.type_id,
            tag: record.item.tag,
        })
        .collect()
}

/// `q3GuestWeapons` in `content/q3/guest-items.ts`: the static
/// item-table loader. A declared layout wins; otherwise
/// `qvm-items.json` from the mount seam supplies it; otherwise
/// the product default list (`standard_q3_guest_weapons` for
/// missionpack, `base_q3_guest_weapons` otherwise). A live
/// layout from `qvm-items.json` is rejected (live discovery
/// needs the declared primary interface); a declared live
/// layout yields no weapons, since the live catalog owns it.
/// The `qvm-items.json` read, the layout parse, the initialized
/// data read and `catalogWeapons` are reused from
/// `quake_content::q3_guest_items`; only the app artifact,
/// the guest layout and the app weapon types are bridged here.
pub fn q3_guest_weapons<R: content_guest_items::MountReader>(
    artifact: &Q3GuestQvmArtifact,
    mounts: &mut R,
    declared_layout: Option<GuestQvmItemLayout>,
    private_inventory: bool,
) -> Result<Vec<Q3GuestWeapon>, String> {
    let info = content_guest_items::ArtifactInfo {
        digest: artifact.module.digest.clone(),
        product: artifact.product.clone().unwrap_or_default(),
    };
    let declared = declared_layout.as_ref().map(guest_layout_to_content);
    let weapons = content_guest_items::q3_guest_weapons(
        &info,
        mounts,
        declared,
        &artifact.initialized_data,
        private_inventory,
        None,
    )?;
    Ok(weapons
        .into_iter()
        .map(|weapon| Q3GuestWeapon {
            weapon: weapon.weapon,
            item: weapon.item,
            ammo: weapon.ammo,
            label: weapon.label,
        })
        .collect())
}

/// One live original module owns discovery; preparation never executes a second game initialization.
/// A native module has no readable item table, so it carries the weapons it was prepared with.
pub struct Q3GuestCatalog {
    table: Option<QvmSourceItemCatalogLive>,
    closed: bool,
    previous: Option<Vec<GuestCatalogRecord>>,
    weapons: Vec<Q3GuestWeapon>,
    private_items: Option<HashSet<String>>,
    artifact: Option<Q3GuestQvmArtifact>,
    layout: Option<GuestQvmItemLayout>,
    selection: Option<Vec<(i32, String)>>,
}

impl Q3GuestCatalog {
    pub fn new(
        source: Option<Q3GuestSource>,
        layout: Option<GuestQvmItemLayout>,
        initial: Vec<Q3GuestWeapon>,
        selection: Option<Vec<(i32, String)>>,
        inventory: Option<&[QvmItemStorage]>,
    ) -> Result<Self, String> {
        if source.is_none() && layout.is_some() {
            return Err("A native module has no readable item table".to_string());
        }
        let (artifact, table) = match source {
            None => (None, None),
            Some(source) => {
                let Q3GuestSource {
                    artifact,
                    module: module_identity,
                    memory,
                } = source;
                if module_identity.digest != artifact.module.digest
                    || module_identity.id != artifact.module.id
                    || module_identity.artifact_path != artifact.module.artifact_path
                    || module_identity.revision != artifact.module.revision
                {
                    return Err(
                        "QVM item catalog belongs to a different original module".to_string()
                    );
                }
                let table = match &layout {
                    Some(item_layout) => Some(QvmSourceItemCatalogLive::new(
                        item_layout.clone(),
                        memory,
                        artifact.initialized_data.clone(),
                    )),
                    None => None,
                };
                (Some(artifact), table)
            }
        };
        let private_items = inventory.map(|storage| {
            let mut items = HashSet::new();
            for entry in storage {
                match entry {
                    QvmItemStorage::Counter { item, .. } => {
                        items.insert(item.clone());
                    }
                    QvmItemStorage::Bits { items: packed, .. } => {
                        for (item, _) in packed {
                            items.insert(item.clone());
                        }
                    }
                }
            }
            items
        });
        let catalog = Self {
            table,
            closed: false,
            previous: None,
            weapons: initial,
            private_items,
            artifact,
            layout,
            selection,
        };
        catalog.validate(&catalog.weapons)?;
        Ok(catalog)
    }

    pub fn records(&mut self) -> Result<Vec<GuestCatalogRecord>, String> {
        if self.closed {
            return Err("QVM item catalog owner is retired".to_string());
        }
        let Some(table) = &mut self.table else {
            return Err("QVM source has no declared item table".to_string());
        };
        Ok(table.records()?.to_vec())
    }

    pub fn weapons(&mut self) -> Result<Vec<Q3GuestWeapon>, String> {
        if self.closed {
            return Err("QVM item catalog owner is retired".to_string());
        }
        if self.table.is_none()
            || self.artifact.is_none()
            || self.layout.is_none()
            || !self
                .layout
                .as_ref()
                .is_some_and(|layout| layout.live_source)
        {
            return Ok(self.weapons.clone());
        }
        let entries = {
            let table = self
                .table
                .as_mut()
                .ok_or_else(|| "QVM source has no declared item table".to_string())?;
            table.records()?.to_vec()
        };
        if self.previous.as_ref() == Some(&entries) {
            return Ok(self.weapons.clone());
        }
        let digest = self
            .artifact
            .as_ref()
            .map(|artifact| artifact.module.digest.clone())
            .unwrap_or_default();
        let layout = self
            .layout
            .as_ref()
            .ok_or_else(|| "QVM source has no declared item table".to_string())?
            .clone();
        let content_layout = guest_layout_to_content(&layout);
        let content_items = guest_records_to_content_items(&entries);
        let catalog = content_guest_items::catalog_weapons(
            &digest,
            content_layout,
            &content_items,
            self.selection.as_deref(),
        );
        let weapons = catalog
            .into_iter()
            .map(|weapon| Q3GuestWeapon {
                weapon: weapon.weapon,
                item: weapon.item,
                ammo: weapon.ammo,
                label: weapon.label,
            })
            .collect::<Vec<_>>();
        self.validate(&weapons)?;
        self.previous = Some(entries);
        self.weapons = weapons;
        Ok(self.weapons.clone())
    }

    fn validate(&self, weapons: &[Q3GuestWeapon]) -> Result<(), String> {
        for weapon in weapons {
            if weapon.weapon < 1 || (self.private_items.is_none() && weapon.weapon > 15) {
                return Err(
                    "QVM item cannot be represented by its declared inventory storage".to_string(),
                );
            }
            if let Some(selection) = &self.selection {
                if !selection
                    .iter()
                    .any(|(value, item)| *value == weapon.weapon && *item == weapon.item)
                {
                    return Err("QVM weapon has no declared original selection value".to_string());
                }
            }
            if let Some(private_items) = &self.private_items {
                if !private_items.contains(&weapon.item)
                    || weapon
                        .ammo
                        .as_ref()
                        .is_some_and(|ammo| !private_items.contains(ammo))
                {
                    return Err("QVM item has no declared original inventory storage".to_string());
                }
            }
        }
        Ok(())
    }

    pub fn reset(&mut self) {
        if let Some(table) = &mut self.table {
            table.reset();
        }
        self.previous = None;
    }

    pub fn close(&mut self) {
        if let Some(table) = &mut self.table {
            table.close();
        }
        self.previous = None;
        self.closed = true;
    }
}
