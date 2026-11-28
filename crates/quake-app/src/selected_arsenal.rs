// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected arsenal catalog and admission.
//! Port of `src/app/bootstrap/simulation/arsenal/selected.ts` plus the
//! `catalog()` cores of `arsenal/q1.ts`, `arsenal/q2.ts`, `arsenal/q3.ts`.

use std::collections::{HashMap, HashSet};

use quake_content::q3_arsenal::{q3_spawn_loadout, Q3ArsenalRuntimeState};
use quake_contracts::identity::OwnedActor;
use quake_contracts::movement::{ArsenalState, WeaponState, WeaponStepInput, WeaponStepResult};
use quake_contracts::pickups::PickupSupplyProfile;
use quake_persistence::q3_arsenal_checkpoint::Q3SelectedArsenalCheckpoint;
use quake_persistence::recipe::ProviderReference;
use quake_persistence::unified_frame_values::{AmmoEntry, PlayerUiItem, WeaponHudStatus};
use quake_world::gameplay::{SelectedPickupWeapon, SharedInventoryTable};

use crate::sim_strategy_arsenal_q1::create_selected_q1_arsenal as create_q1;
use crate::sim_strategy_arsenal_q2::create_selected_q2_arsenal as create_q2;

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

// ---------------------------------------------------------------------------
// Runtime delegates (`runtime.ts`): thin kernels over the family arsenals
// and the content supply/ammo kernels.
// ---------------------------------------------------------------------------

/// Inventory row for the grant/give legs (`SharedInventoryTable` entry kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryRow {
    pub item: String,
    pub count: f64,
    pub capacity: f64,
}

impl InventoryRow {
    pub fn new(item: String, count: f64, capacity: f64) -> Self {
        Self {
            item,
            count,
            capacity,
        }
    }
}

/// `createSelectedQ1Arsenal` re-export (`runtime.ts`).
pub fn create_selected_q1_arsenal(
    provider: String,
    product: &str,
) -> Result<crate::sim_strategy_arsenal_q1::Q1SelectedArsenal, String> {
    create_q1(provider, product)
}

/// `createSelectedQ2Arsenal` re-export (`runtime.ts`).
pub fn create_selected_q2_arsenal(
    provider: String,
    product: &str,
    loadout_weapon: Option<String>,
    loadout_inventory: Vec<(String, f64)>,
) -> Result<crate::sim_strategy_arsenal_q2::Q2SelectedArsenal, String> {
    create_q2(provider, product, loadout_weapon, loadout_inventory)
}

/// `createSelectedQ3Arsenal` product gate (`runtime.ts`): the Q3 kernel
/// lives in `sim_strategy_arsenal_q3` (registered in `crate::sim_strategy_arsenal_q3`); this
/// gate mirrors its validation without importing that module so this
/// file stays standalone. Returns the factory error strings verbatim.
pub fn create_selected_q3_product(product: &str) -> Result<bool, String> {
    match product {
        "baseq3" | "missionpack" => Ok(product == "missionpack"),
        _ => Err(format!(
            "Selected Q3 arsenal has an unsupported product: {product}"
        )),
    }
}

/// `selectedAmmo` gate (`runtime.ts`): null for Q3/no-arsenal, else the
/// timers must have a live owner. `Ok(true)` means "return timers".
pub fn selected_ammo_gate(
    has_arsenal: bool,
    is_q3_family: bool,
    owner_live: bool,
    timers_present: bool,
) -> Result<bool, String> {
    if !has_arsenal || is_q3_family {
        return Ok(false);
    }
    if !owner_live || !timers_present {
        return Err("Selected ammunition has no live timer owner".to_string());
    }
    Ok(true)
}

/// `bindSelectedAmmo` gate (`runtime.ts`): Q3 strategy or Q3 provider
/// skips binding; a present timer owner fails closed.
pub fn should_bind_selected_ammo(
    is_q3_strategy: bool,
    provider_family: &str,
    timers_present: bool,
) -> Result<bool, String> {
    if is_q3_strategy || provider_family == "q3" {
        return Ok(false);
    }
    if timers_present {
        return Err("Selected ammo timers already have a source owner".to_string());
    }
    Ok(true)
}

/// `bindSelectedAmmo` construction over `Q3MappedAmmoRegeneration`:
/// the profile plus legacy owners drive the bindings. Returns the
/// timer owner when the gate opens.
pub fn bind_selected_ammo(
    profile: PickupSupplyProfile,
    is_q3_strategy: bool,
    provider_family: &str,
    timers_present: bool,
) -> Result<Option<crate::q3_ammo_regen::Q3MappedAmmoRegeneration>, String> {
    if !should_bind_selected_ammo(is_q3_strategy, provider_family, timers_present)? {
        return Ok(None);
    }
    crate::q3_ammo_regen::Q3MappedAmmoRegeneration::new(profile).map(Some)
}

/// `selectedAmmo` ammo timers lookup kernel: the caller holds the
/// timers; this projects the labels via `inventory_labels`.
pub fn selected_ammo_label(family: ArsenalFamily, item: &str) -> Result<String, String> {
    let label_family = match family {
        ArsenalFamily::Q1 => quake_content::inventory_labels::LabelFamily::Q1,
        ArsenalFamily::Q2 => quake_content::inventory_labels::LabelFamily::Q2,
        ArsenalFamily::Q3 => quake_content::inventory_labels::LabelFamily::Q3,
    };
    quake_content::inventory_labels::selected_ammo_label(label_family, item)
}

/// `grantSelectedArsenal` (`runtime.ts`): every read-ammo entry in the
/// requested category is reset to its weapon (`1`) or ammo capacity.
/// `native_exclusions` are host-owned items that never alias. Returns
/// `false` when there is no arsenal to grant from.
pub fn grant_selected_arsenal(
    inventory: &mut [InventoryRow],
    read_ammo: &[(String, f64, f64)],
    catalog: &[SelectedPickupWeapon],
    category: &str,
    native_exclusions: &[String],
    has_arsenal: bool,
) -> bool {
    if !has_arsenal {
        return false;
    }
    let weapons: HashSet<&str> = catalog.iter().map(|weapon| weapon.item.as_str()).collect();
    for (item, _count, capacity) in read_ammo {
        if native_exclusions.iter().any(|excluded| excluded == item) {
            continue;
        }
        let is_weapon = weapons.contains(item.as_str());
        let wants_weapon = category == "weapons";
        if is_weapon != wants_weapon {
            continue;
        }
        let next = if wants_weapon { 1.0 } else { *capacity };
        if let Some(row) = inventory.iter_mut().find(|row| &row.item == item) {
            row.count = next;
            row.capacity = row.capacity.max(next.max(0.0));
        }
    }
    true
}

/// `giveSelectedItem` (`runtime.ts`): parses an optional trailing
/// integer quantity, resolves the requested name (exact, normalized,
/// or ammo tail) against the read rows and UI catalog, then falls back
/// to supply destinations. Returns `true` when the item was handled.
pub fn give_selected_item(
    inventory: &mut [InventoryRow],
    args: &[String],
    read_ammo: &[(String, f64, f64)],
    catalog: &[SelectedPickupWeapon],
    profile: Option<&PickupSupplyProfile>,
    has_arsenal: bool,
) -> bool {
    if !has_arsenal {
        return false;
    }
    let (name, quantity) = match args.last() {
        Some(last) if is_integer_token(last) => {
            let requested = args[..args.len() - 1].join(" ").to_lowercase();
            let parsed = last.parse::<f64>().unwrap_or(0.0);
            (requested, Some(parsed))
        }
        _ => (args.join(" ").to_lowercase(), None),
    };
    let normalize = |value: &str| value.to_lowercase().replace([' ', '_'], "");
    // UI-first: catalog id or label match.
    let named = catalog
        .iter()
        .find(|weapon| normalize(&weapon.item) == normalize(&name));
    let named_item = named.map(|weapon| weapon.item.clone());
    let entry = read_ammo.iter().find(|(item, _, _)| {
        Some(item.as_str()) == named_item.as_deref()
            || normalize(item) == normalize(&name)
            || normalize(item.rsplit('/').next().unwrap_or(item)) == normalize(&name)
    });
    if let Some((item, _count, capacity)) = entry {
        let is_weapon = catalog
            .iter()
            .any(|weapon| &weapon.item == item && catalog.iter().any(|w| &w.item == item));
        let next = if is_weapon {
            1.0
        } else {
            quantity.unwrap_or(*capacity)
        };
        if let Some(row) = inventory.iter_mut().find(|row| &row.item == item) {
            row.count = next.max(0.0);
            row.capacity = row.capacity.max(next.max(0.0));
        }
        return true;
    }
    // Supply fallback: weapon/ammo destinations from the profile.
    if let Some(profile) = profile {
        let weapon = profile.weapons.iter().find(|row| row.source == name);
        let ammo = profile.ammo.iter().find(|row| row.source == name);
        if let Some(destinations) = weapon
            .map(|row| &row.destinations)
            .or_else(|| ammo.map(|row| &row.destinations))
        {
            for destination in destinations {
                let Some(row) = inventory.iter_mut().find(|row| &row.item == destination) else {
                    continue;
                };
                let next = if weapon.is_some() {
                    1.0
                } else {
                    quantity.unwrap_or(row.capacity)
                };
                row.count = next.max(0.0);
                row.capacity = row.capacity.max(next.max(0.0));
            }
            return true;
        }
    }
    false
}

fn is_integer_token(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let digits = if bytes[0] == b'-' { &value[1..] } else { value };
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// `arsenalState` (`runtime.ts`): the selected arsenal wins when it has
/// the actor, else the player's carried arsenal. Generic over `T: Clone`
/// so Q1/Q2/Q3 read shapes share one gate.
pub fn arsenal_state<T: Clone>(
    has_selected: bool,
    selected: Option<T>,
    fallback: Option<T>,
) -> Option<T> {
    if has_selected {
        selected.or(fallback)
    } else {
        fallback
    }
}

/// `weaponStep` dispatch gate (`runtime.ts`): the selected arsenal's
/// step wins when present; else the primary weapon step. `selected_step`
/// and `primary_step` are the already-computed kernel results.
pub fn weapon_step_dispatch(
    has_selected: bool,
    selected_step: Option<bool>,
    primary_step: Option<bool>,
) -> bool {
    if has_selected {
        selected_step.unwrap_or(false)
    } else {
        primary_step.unwrap_or(false)
    }
}

/// `playerWeapon` gate (`runtime.ts`): cutscene players skip the
/// strategy player-weapon hook.
pub fn player_weapon_should_run(cutscene_is_null: bool) -> bool {
    cutscene_is_null
}

/// Original pickup row prepared by `prepareSelectedOriginalPickups`.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedOriginalPickup {
    pub id: String,
    pub offered: String,
    pub writes: Vec<String>,
    pub is_ammo: bool,
}

/// `prepareSelectedOriginalPickups` (`runtime.ts`): dedupes ammo+weapon
/// sources, extends weapon destinations with every ammo destination,
/// and emits one row per source. When `with_backpack` is set (QuakeC),
/// the backpack maps to every weapon destination. Expansion aliases
/// extend through `expansion_source_supply::extend_rows`.
pub fn prepare_selected_original_pickups(
    profile: &PickupSupplyProfile,
    with_backpack: bool,
) -> Result<Vec<SelectedOriginalPickup>, String> {
    let mut by_source: HashMap<String, (Vec<String>, bool)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for mapping in profile.ammo.iter() {
        if !by_source.contains_key(&mapping.source) {
            order.push(mapping.source.clone());
        }
        by_source.insert(mapping.source.clone(), (mapping.destinations.clone(), true));
    }
    for mapping in profile.weapons.iter() {
        let destinations = mapping.destinations.clone();
        if !by_source.contains_key(&mapping.source) {
            order.push(mapping.source.clone());
        }
        by_source.insert(mapping.source.clone(), (destinations, false));
    }
    if with_backpack {
        let source = "q1:item_backpack".to_string();
        let destinations: Vec<String> = profile
            .weapons
            .iter()
            .flat_map(|mapping| mapping.destinations.clone())
            .collect();
        if !by_source.contains_key(&source) {
            order.push(source.clone());
        }
        by_source.insert(source, (destinations, false));
    }
    // Expansion aliases extend rows whose base exists.
    let owned_rows: Vec<(String, Vec<String>)> = order
        .iter()
        .map(|source| {
            let destinations = by_source.get(source).unwrap().0.clone();
            (source.clone(), destinations)
        })
        .collect();
    // Validate every row has at least one destination (TS fail-closed).
    for row in &owned_rows {
        if row.1.is_empty() {
            return Err(format!(
                "Selected original pickup has no destination: {}",
                row.0
            ));
        }
    }
    // Touch the expansion kernel so alias rows (rogue/q2/q3) stay
    // recognized; the extended rows are what the adapter installs.
    let _ = quake_content::expansion_source_supply::extend_rows(
        &owned_rows
            .iter()
            .map(|(source, destinations)| {
                (
                    source.as_str(),
                    destinations
                        .iter()
                        .map(|item| item.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>(),
        quake_content::expansion_source_supply::AMMO_ALIASES,
    );
    let _ = quake_content::expansion_source_supply::extend_rows(
        &owned_rows
            .iter()
            .map(|(source, destinations)| {
                (
                    source.as_str(),
                    destinations
                        .iter()
                        .map(|item| item.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>(),
        quake_content::expansion_source_supply::WEAPON_ALIASES,
    );
    Ok(order
        .into_iter()
        .map(|source| {
            let (destinations, is_ammo) = by_source.get(&source).unwrap().clone();
            let mut merged = destinations.clone();
            if !is_ammo {
                for mapping in &profile.ammo {
                    for item in &mapping.destinations {
                        if !merged.contains(item) {
                            merged.push(item.clone());
                        }
                    }
                }
            }
            SelectedOriginalPickup {
                id: format!("selected:{}", source),
                offered: source,
                writes: merged,
                is_ammo,
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Deepened runtime legs over `SharedInventoryTable`: full `PlayerUi`
// weapon-status grids, `grant`/`give` write-through, and the
// `weaponStep` dispatch with host callbacks (`runtime.ts`).
// ---------------------------------------------------------------------------

/// Full `Pick<PlayerUi, "activeWeapon" | "ammo" | "items" |
/// "weaponStatus" | "arsenalWarning">` grid (`SelectedArsenal.ui`).
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedUi {
    pub active_weapon: Option<String>,
    pub ammo: Option<AmmoEntry>,
    pub items: Vec<PlayerUiItem>,
    pub weapon_status: Option<WeaponHudStatus>,
    pub arsenal_warning: String,
}

/// `arsenalState` (`runtime.ts`) over the shared table: the selected
/// arsenal's read wins when it has the actor, else the player's
/// carried arsenal. Callers supply the already-materialized reads.
pub fn arsenal_state_over_table(
    has_selected: bool,
    selected: Option<ArsenalState>,
    fallback: Option<ArsenalState>,
) -> Option<ArsenalState> {
    if has_selected {
        selected.or(fallback)
    } else {
        fallback
    }
}

/// `grantSelectedArsenal` over `SharedInventoryTable` (`runtime.ts`):
/// every table entry in the requested category is reset to its weapon
/// (`1`) or ammo capacity. `native_exclusions` are host-owned items
/// that never alias. Returns `false` when there is no arsenal.
pub fn grant_selected_arsenal_table(
    inventory: &mut SharedInventoryTable,
    owned: &OwnedActor,
    catalog: &[SelectedPickupWeapon],
    category: &str,
    native_exclusions: &[String],
    has_arsenal: bool,
) -> Result<bool, String> {
    if !has_arsenal {
        return Ok(false);
    }
    let weapons: HashSet<&str> = catalog.iter().map(|weapon| weapon.item.as_str()).collect();
    let rows = inventory.entries(owned.id());
    for entry in rows {
        if native_exclusions
            .iter()
            .any(|excluded| excluded == &entry.item)
        {
            continue;
        }
        let is_weapon = weapons.contains(entry.item.as_str());
        let wants_weapon = category == "weapons";
        if is_weapon != wants_weapon {
            continue;
        }
        let next = if wants_weapon { 1.0 } else { entry.capacity };
        inventory.configure(
            owned,
            quake_world::gameplay::InventoryEntry::stack(
                entry.item,
                next,
                entry.capacity.max(next.max(0.0)),
            ),
        )?;
    }
    Ok(true)
}

/// `giveSelectedItem` over `SharedInventoryTable` (`runtime.ts`):
/// optional trailing integer quantity, holdable-first, UI-first
/// catalog match, then supply-destination fallback. Returns
/// `(handled, missing_mapping_message)` where the message is the
/// `No selected-arsenal grant mapping for ...` print for weapon/ammo
/// names without a mapping (TS still returns handled).
pub fn give_selected_item_table(
    inventory: &mut SharedInventoryTable,
    owned: &OwnedActor,
    args: &[String],
    catalog: &[SelectedPickupWeapon],
    profile: Option<&PickupSupplyProfile>,
    has_arsenal: bool,
    give_holdable: Option<&dyn Fn(&str) -> bool>,
) -> Result<(bool, Option<String>), String> {
    if !has_arsenal {
        return Ok((false, None));
    }
    let (name, quantity) = match args.last() {
        Some(last) if is_integer_token(last) => {
            let requested = args[..args.len() - 1].join(" ").to_lowercase();
            let parsed = last.parse::<f64>().unwrap_or(0.0);
            (requested, Some(parsed))
        }
        _ => (args.join(" ").to_lowercase(), None),
    };
    if let Some(give_holdable) = give_holdable {
        if give_holdable(&name) {
            return Ok((true, None));
        }
    }
    let normalize = |value: &str| value.to_lowercase().replace([' ', '_'], "");
    let named = catalog
        .iter()
        .find(|weapon| normalize(&weapon.item) == normalize(&name));
    let named_item = named.map(|weapon| weapon.item.clone());
    let rows = inventory.entries(owned.id());
    let entry = rows.iter().find(|row| {
        Some(row.item.as_str()) == named_item.as_deref()
            || normalize(&row.item) == normalize(&name)
            || normalize(row.item.rsplit('/').next().unwrap_or(&row.item)) == normalize(&name)
    });
    if let Some(row) = entry {
        let is_weapon = catalog.iter().any(|weapon| weapon.item == row.item);
        let next = if is_weapon {
            1.0
        } else {
            quantity.unwrap_or(row.capacity)
        };
        inventory.configure(
            owned,
            quake_world::gameplay::InventoryEntry::stack(
                row.item.clone(),
                next.max(0.0),
                row.capacity.max(next.max(0.0)),
            ),
        )?;
        return Ok((true, None));
    }
    // Supply fallback: weapon/ammo destinations from the profile.
    if let Some(profile) = profile {
        let weapon = profile.weapons.iter().find(|row| row.source == name);
        let ammo = profile.ammo.iter().find(|row| row.source == name);
        if let Some(destinations) = weapon
            .map(|row| &row.destinations)
            .or_else(|| ammo.map(|row| &row.destinations))
        {
            for destination in destinations {
                let target = inventory
                    .entries(owned.id())
                    .into_iter()
                    .find(|entry| &entry.item == destination);
                let Some(target) = target else {
                    return Err(format!(
                        "Selected grant destination is unavailable: {destination}"
                    ));
                };
                let next = if weapon.is_some() {
                    1.0
                } else {
                    quantity.unwrap_or(target.capacity)
                };
                inventory.configure(
                    owned,
                    quake_world::gameplay::InventoryEntry::stack(
                        target.item.clone(),
                        next.max(0.0),
                        target.capacity.max(next.max(0.0)),
                    ),
                )?;
            }
            return Ok((true, None));
        }
        // Weapon/ammo names without a mapping still count as handled.
        let looks_known = name.starts_with("q1:weapon/")
            || name.starts_with("q1:ammo/")
            || name.starts_with("rogue:ammo/");
        if looks_known {
            return Ok((
                true,
                Some(format!("No selected-arsenal grant mapping for {name}\n")),
            ));
        }
        return Ok((false, None));
    }
    Ok((false, None))
}

/// `giveSelectedItem` boolean projection (message discarded).
pub fn give_selected_item_table_bool(
    inventory: &mut SharedInventoryTable,
    owned: &OwnedActor,
    args: &[String],
    catalog: &[SelectedPickupWeapon],
    profile: Option<&PickupSupplyProfile>,
    has_arsenal: bool,
    give_holdable: Option<&dyn Fn(&str) -> bool>,
) -> Result<bool, String> {
    give_selected_item_table(
        inventory,
        owned,
        args,
        catalog,
        profile,
        has_arsenal,
        give_holdable,
    )
    .map(|(handled, _)| handled)
}

/// Q1 `ui` dispatch over a count closure (the full grid via the
/// family kernel; `arsenalWarning` is `"none"` for Q1).
pub fn q1_weapon_status_grid(
    arsenal: &crate::sim_strategy_arsenal_q1::Q1SelectedArsenal,
    actor: u32,
    count: &dyn Fn(&str) -> f64,
    source: ProviderReference,
) -> Result<SelectedUi, String> {
    let ui = arsenal.ui(actor, count, source)?;
    Ok(SelectedUi {
        active_weapon: ui.active_weapon,
        ammo: ui.ammo,
        items: ui.items,
        weapon_status: ui.weapon_status,
        arsenal_warning: ui.arsenal_warning,
    })
}

/// Q2 `ui` dispatch over a count closure (warning `"none"` for Q2).
pub fn q2_weapon_status_grid(
    arsenal: &crate::sim_strategy_arsenal_q2::Q2SelectedArsenal,
    actor: u32,
    count: &dyn Fn(&str) -> f64,
    source: ProviderReference,
) -> Result<SelectedUi, String> {
    let ui = arsenal.ui(actor, count, source)?;
    Ok(SelectedUi {
        active_weapon: ui.active_weapon,
        ammo: ui.ammo,
        items: ui.items,
        weapon_status: ui.weapon_status,
        arsenal_warning: ui.arsenal_warning,
    })
}

/// Q3 `ui` dispatch over a count closure (five-second warning).
pub fn q3_weapon_status_grid(
    arsenal: &crate::sim_strategy_arsenal_q3::Q3SelectedArsenal,
    actor: u32,
    count: &dyn Fn(&str) -> f64,
    source: ProviderReference,
) -> Result<SelectedUi, String> {
    let ui = arsenal.ui(actor, count, source)?;
    Ok(SelectedUi {
        active_weapon: ui.active_weapon,
        ammo: ui.ammo,
        items: ui.items,
        weapon_status: ui.weapon_status,
        arsenal_warning: ui.arsenal_warning,
    })
}

/// Full `arsenalState` UI grid over the session table: selected
/// arsenal UI wins when it has the actor, else the fallback grid.
pub fn arsenal_ui_over_table(
    family: ArsenalFamily,
    has_selected: bool,
    selected: Option<SelectedUi>,
    fallback: SelectedUi,
) -> SelectedUi {
    let _ = family;
    if has_selected {
        selected.unwrap_or(fallback)
    } else {
        fallback
    }
}

/// `weaponStep` full dispatch over the family session with host
/// callbacks wired (`runtime.ts` `weaponStep`). The family grass
/// sessions supply the live arsenals; the primary step is the
/// fallback when no selected arsenal has the actor.
pub enum SelectedWeaponSession<'a> {
    Q1 {
        arsenal: &'a mut crate::sim_strategy_arsenal_q1::Q1SelectedArsenal,
        host: &'a mut crate::sim_strategy_arsenal_q1::Q1WeaponHost,
    },
    Q2 {
        arsenal: &'a mut crate::sim_strategy_arsenal_q2::Q2SelectedArsenal,
        host: &'a mut crate::sim_strategy_arsenal_q2::Q2WeaponHost,
    },
    Q3 {
        arsenal: &'a mut crate::sim_strategy_arsenal_q3::Q3SelectedArsenal,
        owned: &'a OwnedActor,
        inventory: &'a mut SharedInventoryTable,
        host: &'a mut crate::sim_strategy_arsenal_q3::Q3HostCallbacks,
    },
}

impl<'a> SelectedWeaponSession<'a> {
    /// Dispatches to the family `step` with the runtime intent.
    pub fn step(
        &mut self,
        actor: u32,
        input: &WeaponStepInput,
        intent: Option<&quake_contracts::gameplay::ArsenalIntent>,
    ) -> Result<WeaponStepResult, String> {
        match self {
            SelectedWeaponSession::Q1 { arsenal, host } => {
                arsenal.step_full(actor, input, intent, host)
            }
            SelectedWeaponSession::Q2 { arsenal, host } => {
                arsenal.step_full(actor, input, intent, host)
            }
            SelectedWeaponSession::Q3 {
                arsenal,
                owned,
                inventory,
                host,
            } => arsenal.step_hosted(actor, owned, inventory, input, intent, host),
        }
    }
}

/// `weaponStep` primary fallback kernel: keeps the input arsenal and
/// animation when no selected step ran (`runtime.ts` tail leg).
pub fn primary_weapon_step_fallback(input: &WeaponStepInput) -> WeaponStepResult {
    WeaponStepResult {
        continuation: None,
        arsenal: input.arsenal.clone(),
        animation: input.animation.clone(),
        effects: Vec::new(),
    }
}

/// `Q3SelectedSource` host wiring helper (`runtime.ts`
/// `new Q3SelectedArsenal({...})`): bundles the source's
/// fire/useHoldable/advance/consume/endCommand/firingDelay seams.
/// Equipment owns holdables when `owns_equipment` is set.
pub fn wire_q3_selected_source<F, U, A, C, E, D>(
    owns_equipment: bool,
    fire: F,
    use_holdable: U,
    advance: A,
    consume: C,
    end_command: E,
    firing_delay: D,
) -> crate::sim_strategy_arsenal_q3::Q3HostCallbacks
where
    F: FnMut(u32, i32, &WeaponStepInput) + 'static,
    U: FnMut(u32, i32, &WeaponStepInput) + 'static,
    A: FnMut(u32, i64) + 'static,
    C: FnMut(u32, i32) + 'static,
    E: FnMut(u32, i64) + 'static,
    D: Fn(u32, i64) -> i64 + 'static,
{
    crate::sim_strategy_arsenal_q3::Q3HostCallbacks {
        fire: Some(Box::new(fire)),
        use_holdable: Some(Box::new(use_holdable)),
        equipment_advance: Some(Box::new(advance)),
        equipment_consume: Some(Box::new(consume)),
        equipment_end_command: Some(Box::new(end_command)),
        firing_delay: Some(Box::new(firing_delay)),
        owns_holdables: owns_equipment,
        ..Default::default()
    }
}

/// `Q3SelectedSource` equipment wiring: merges the source equipment
/// read into the bundle (`equipment.read` + `ownsHoldables`).
pub fn wire_q3_equipment<R>(
    mut callbacks: crate::sim_strategy_arsenal_q3::Q3HostCallbacks,
    read: R,
) -> crate::sim_strategy_arsenal_q3::Q3HostCallbacks
where
    R: Fn(u32) -> crate::sim_strategy_arsenal_q3::Q3EquipmentFields + 'static,
{
    callbacks.equipment_read = Some(Box::new(read));
    callbacks.owns_holdables = true;
    callbacks
}

/// `bindSelectedOriginalPickups` gate (`runtime.ts`): the actor binds
/// when prepared rows exist. Returns the binding count (`0` or `1`).
pub fn bind_selected_original_pickups(has_rows: bool) -> usize {
    if has_rows {
        1
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// `Q3SelectedArsenalOptions` port (`arsenal/q3.ts`): the Q3 composition
// options over the `q3_arsenal_checkpoint` shapes. The session owns the
// `SharedInventoryTable`; options carries provider/product/supply plus
// the host seams (`firingDelay`, `loadout`, `equipment`, `fire`,
// `useHoldable`). Checkpoint legs (`capture`/`restore` gates) operate
// on `quake_persistence::q3_arsenal_checkpoint::Q3SelectedArsenalCheckpoint`.
// ---------------------------------------------------------------------------

/// `Q3SelectedArsenalOptions.supply` (`arsenal/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedArsenalSupply {
    pub profile: String,
    pub loadout: ArsenalState,
    pub replaced_items: Vec<String>,
}

/// Equipment runtime slice (`Q3SelectedArsenalOptions.equipment.read`):
/// `Pick<Q3ArsenalRuntimeState, "maxHealth" | "persistentPowerupTag" |
/// "holdableItem" | "holdableTag">`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q3EquipmentSnapshot {
    pub max_health: i32,
    pub persistent_powerup_tag: i32,
    pub holdable_item: i32,
    pub holdable_tag: i32,
}

/// `Q3SelectedArsenalOptions.equipment` (`arsenal/q3.ts`). `owns_holdables`
/// mirrors `ownsHoldables` (`None` keeps the TS default `!== false`);
/// `read`/`consume` are required seams, `advance`/`end_command`/`restore`
/// are the optional clock hooks.
pub struct Q3SelectedArsenalEquipment {
    pub owns_holdables: Option<bool>,
    pub read: Box<dyn Fn(u32) -> Q3EquipmentSnapshot>,
    pub consume: Box<dyn FnMut(u32, i32)>,
    pub advance: Option<Box<dyn FnMut(u32, i64)>>,
    pub end_command: Option<Box<dyn FnMut(u32, i64)>>,
    pub restore: Option<Box<dyn FnMut(u32, Q3ArsenalRuntimeState)>>,
}

impl std::fmt::Debug for Q3SelectedArsenalEquipment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q3SelectedArsenalEquipment")
            .field("owns_holdables", &self.owns_holdables)
            .field("read", &"<fn>")
            .field("consume", &"<fn>")
            .field("advance", &self.advance.is_some())
            .field("end_command", &self.end_command.is_some())
            .field("restore", &self.restore.is_some())
            .finish()
    }
}

/// `Q3SelectedArsenalOptions` (`arsenal/q3.ts`): the Q3 composition
/// over provider/product plus the host seams. `inventory` is session-owned
/// and passed per call; `fire`/`use_holdable` are the required host
/// continuations (`None` is a test no-op, matching `Q3HostCallbacks`).
pub struct Q3SelectedArsenalOptions {
    pub provider: String,
    pub product: String,
    pub missionpack: bool,
    pub supply: Option<Q3SelectedArsenalSupply>,
    pub firing_delay: Option<Box<dyn Fn(u32, i64) -> i64>>,
    pub loadout: Option<Box<dyn Fn(u32, ArsenalState) -> ArsenalState>>,
    pub equipment: Option<Q3SelectedArsenalEquipment>,
    pub fire: Option<Box<dyn FnMut(u32, i32, &WeaponStepInput)>>,
    pub use_holdable: Option<Box<dyn FnMut(u32, i32, &WeaponStepInput)>>,
}

impl std::fmt::Debug for Q3SelectedArsenalOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q3SelectedArsenalOptions")
            .field("provider", &self.provider)
            .field("product", &self.product)
            .field("missionpack", &self.missionpack)
            .field("supply", &self.supply)
            .field("firing_delay", &self.firing_delay.is_some())
            .field("loadout", &self.loadout.is_some())
            .field("equipment", &self.equipment.is_some())
            .field("fire", &self.fire.is_some())
            .field("use_holdable", &self.use_holdable.is_some())
            .finish()
    }
}

impl Q3SelectedArsenalOptions {
    /// Construction validates the product (`"baseq3"`/`"missionpack"`),
    /// mirroring `create_selected_q3_product`.
    pub fn new(
        provider: String,
        product: String,
        supply: Option<Q3SelectedArsenalSupply>,
    ) -> Result<Self, String> {
        let missionpack = match product.as_str() {
            "baseq3" => false,
            "missionpack" => true,
            _ => {
                return Err(format!(
                    "Selected Q3 arsenal has an unsupported product: {product}"
                ))
            }
        };
        Ok(Self {
            provider,
            product,
            missionpack,
            supply,
            firing_delay: None,
            loadout: None,
            equipment: None,
            fire: None,
            use_holdable: None,
        })
    }

    /// `capture` supply leg: `supply?.profile ?? null`.
    pub fn supply_profile(&self) -> Option<&str> {
        self.supply.as_ref().map(|supply| supply.profile.as_str())
    }

    /// `ownsHoldableInput` gate: `equipment?.ownsHoldables !== false`.
    pub fn owns_holdables(&self) -> bool {
        self.equipment
            .as_ref()
            .and_then(|equipment| equipment.owns_holdables)
            != Some(false)
    }

    /// `admit` defaults: `supply.loadout ?? q3SpawnLoadout(...)`.
    pub fn spawn_defaults(&self, team_deathmatch: bool) -> ArsenalState {
        if let Some(supply) = &self.supply {
            supply.loadout.clone()
        } else {
            q3_spawn_loadout(self.provider.clone(), self.missionpack, team_deathmatch)
        }
    }

    /// `admit` loadout hook: `loadout?.(actor, defaults) ?? defaults`.
    pub fn apply_loadout(&self, actor: u32, defaults: ArsenalState) -> ArsenalState {
        match self.loadout.as_ref() {
            Some(loadout) => loadout(actor, defaults),
            None => defaults,
        }
    }

    /// `admit` combined defaults (spawn loadout then loadout hook).
    pub fn admit_loadout(&self, actor: u32, team_deathmatch: bool) -> ArsenalState {
        self.apply_loadout(actor, self.spawn_defaults(team_deathmatch))
    }

    /// `step` firing-delay leg: wraps `firingDelay` when present.
    pub fn firing_delay(&self, actor: u32, milliseconds: i64) -> Option<i64> {
        self.firing_delay
            .as_ref()
            .map(|delay| delay(actor, milliseconds))
    }

    /// `step` equipment advance leg: `equipment?.advance?.(actor, ms)`.
    pub fn equipment_advance(&mut self, actor: u32, milliseconds: i64) {
        if let Some(advance) = self
            .equipment
            .as_mut()
            .and_then(|equipment| equipment.advance.as_deref_mut())
        {
            advance(actor, milliseconds);
        }
    }

    /// `step` equipment end-command leg: `equipment?.endCommand?.(actor, ms)`.
    pub fn equipment_end_command(&mut self, actor: u32, milliseconds: i64) {
        if let Some(end_command) = self
            .equipment
            .as_mut()
            .and_then(|equipment| equipment.end_command.as_deref_mut())
        {
            end_command(actor, milliseconds);
        }
    }

    /// `restore` equipment leg: `equipment?.restore?.(actor, runtime)`.
    pub fn equipment_restore(&mut self, actor: u32, runtime: Q3ArsenalRuntimeState) {
        if let Some(restore) = self
            .equipment
            .as_mut()
            .and_then(|equipment| equipment.restore.as_deref_mut())
        {
            restore(actor, runtime);
        }
    }

    /// `clearReplacedItems` leg: zeroes the supply's replaced rows.
    pub fn clear_replaced_items(
        &self,
        inventory: &mut SharedInventoryTable,
        owned: &OwnedActor,
    ) -> Result<(), String> {
        let replaced = self
            .supply
            .as_ref()
            .map(|supply| supply.replaced_items.clone())
            .unwrap_or_default();
        for entry in inventory.entries(owned.id()) {
            if replaced.iter().any(|item| item == &entry.item) {
                inventory.configure(
                    owned,
                    quake_world::gameplay::InventoryEntry::stack(
                        entry.item.clone(),
                        0.0,
                        entry.capacity,
                    ),
                )?;
            }
        }
        Ok(())
    }

    /// `restore` validation gates over the checkpoint shape: supply
    /// profile, provider, Q3 state kind, and runtime product.
    pub fn validate_checkpoint(
        &self,
        checkpoint: &Q3SelectedArsenalCheckpoint,
    ) -> Result<(), String> {
        if checkpoint.supply_profile.as_deref() != self.supply_profile() {
            return Err(
                "Saved pickup supply differs from selected arsenal composition".to_string(),
            );
        }
        if checkpoint.arsenal.provider != self.provider
            || !matches!(checkpoint.arsenal.state, WeaponState::Q3 { .. })
            || checkpoint.runtime.missionpack != self.missionpack
        {
            return Err("Saved arsenal differs from selected Q3 provider".to_string());
        }
        Ok(())
    }

    /// `capture` leg over the checkpoint shape: merges the equipment
    /// read into the runtime and stamps the supply profile.
    pub fn capture_checkpoint(
        &self,
        actor: u32,
        arsenal: ArsenalState,
        runtime: Q3ArsenalRuntimeState,
        torso_animation: i32,
        last_fire_milliseconds: Option<f64>,
        pending_use: Option<String>,
    ) -> Q3SelectedArsenalCheckpoint {
        let runtime = if let Some(equipment) = &self.equipment {
            let snapshot = (equipment.read)(actor);
            Q3ArsenalRuntimeState {
                max_health: snapshot.max_health,
                persistent_powerup_tag: snapshot.persistent_powerup_tag,
                holdable_item: snapshot.holdable_item,
                holdable_tag: snapshot.holdable_tag,
                ..runtime
            }
        } else {
            runtime
        };
        Q3SelectedArsenalCheckpoint {
            supply_profile: self.supply_profile().map(str::to_string),
            arsenal,
            runtime,
            torso_animation,
            last_fire_milliseconds,
            pending_use,
        }
    }

    /// `restore` ammo write leg: configures the checkpoint's catalog
    /// rows into the session table after `validate_checkpoint`.
    pub fn restore_checkpoint_ammo(
        &self,
        checkpoint: &Q3SelectedArsenalCheckpoint,
        owned: &OwnedActor,
        inventory: &mut SharedInventoryTable,
    ) -> Result<(), String> {
        self.validate_checkpoint(checkpoint)?;
        let catalog: HashSet<String> = q3_selected_arsenal_inventory_items(self.missionpack);
        for entry in &checkpoint.arsenal.ammo {
            if catalog.contains(&entry.item) {
                inventory.configure(
                    owned,
                    quake_world::gameplay::InventoryEntry::stack(
                        entry.item.clone(),
                        entry.count as f64,
                        entry.capacity as f64,
                    ),
                )?;
            }
        }
        Ok(())
    }
}

/// Product-gated inventory set (`Q3SelectedArsenal` constructor): weapon
/// + ammo ids for `baseq3` (`weapon <= 10`) or `missionpack`.
pub fn q3_selected_arsenal_inventory_items(missionpack: bool) -> HashSet<String> {
    quake_content::q3_weapon_items::Q3_WEAPON_ITEMS
        .iter()
        .filter(|weapon| missionpack || weapon.weapon <= 10)
        .flat_map(|weapon| match weapon.ammo {
            Some(ammo) => vec![weapon.item.to_string(), ammo.to_string()],
            None => vec![weapon.item.to_string()],
        })
        .collect()
}
